use std::collections::HashMap;

use jsonschema::Validator;
use mia_domain::coerce_to_schema;
use serde_json::{Map, Value};

/// How many mistakes are told at once.
const MOST: usize = 10;

/// How deep a schema or non-cyclic `$ref` chain may nest before it is refused.
const DEPTH: usize = 64;

/// Coerces a result to the JSON Schema that a script asks for and checks that it has that form.
/// Returns the coerced result, or tells the agent what is wrong, in English.
pub fn check(schema: &Map<String, Value>, result: Value) -> Result<Value, String> {
    let schema = Value::Object(schema.clone());
    let form = validator(&schema)?;
    let result = coerce_to_schema(&schema, result);
    let wrong = form.iter_errors(&result).take(MOST).map(|error| {
        let (place, wrong) = (error.instance_path(), error.masked());
        format!("the result{place}: {wrong}")
    });
    let wrong: Vec<_> = wrong.collect();
    match wrong.is_empty() {
        true => Ok(result),
        false => Err(wrong.join("\n")),
    }
}

/// `Err` says why no result can have that form.
pub fn form(schema: &Map<String, Value>) -> Result<Validator, String> {
    validator(&Value::Object(schema.clone()))
}

fn validator(schema: &Value) -> Result<Validator, String> {
    let mut active = Vec::new();
    let mut heights = HashMap::new();
    let height = schema_height(schema, schema, DEPTH, &mut active, &mut heights)?;
    if height > DEPTH {
        return Err("the schema: nested too deeply".to_owned());
    }
    jsonschema::validator_for(schema).map_err(|error| {
        let place = error.instance_path();
        format!("the schema{place}: {error}")
    })
}

fn schema_height<'a>(
    root: &'a Value,
    node: &'a Value,
    left: usize,
    active: &mut Vec<&'a str>,
    heights: &mut HashMap<&'a str, usize>,
) -> Result<usize, String> {
    if left == 0 {
        return Err("the schema: nested too deeply".to_owned());
    }
    let mut deepest = 0;
    match node {
        Value::Object(map) => {
            if let Some(target) = map.get("$ref").and_then(Value::as_str)
                && !active.contains(&target)
            {
                let ref_height = match heights.get(target).copied() {
                    Some(known) => known,
                    None => match target.strip_prefix('#').and_then(|ptr| root.pointer(ptr)) {
                        Some(resolved) => {
                            active.push(target);
                            let h = schema_height(root, resolved, left - 1, active, heights);
                            active.pop();
                            let h = h?;
                            heights.insert(target, h);
                            h
                        }
                        None => 0,
                    },
                };
                if ref_height >= left {
                    return Err("the schema: nested too deeply".to_owned());
                }
                deepest = deepest.max(1 + ref_height);
            }
            for (key, child) in map {
                if key == "$defs" || key == "definitions" {
                    if let Some(defs) = child.as_object() {
                        for (name, def) in defs {
                            let tag = format!("#/{key}/{name}");
                            if !heights.contains_key(tag.as_str()) {
                                let h = schema_height(root, def, DEPTH, active, heights)?;
                                if h > DEPTH {
                                    return Err("the schema: nested too deeply".to_owned());
                                }
                            }
                        }
                    }
                } else {
                    let h = schema_height(root, child, left - 1, active, heights)?;
                    deepest = deepest.max(1 + h);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                let h = schema_height(root, item, left - 1, active, heights)?;
                deepest = deepest.max(1 + h);
            }
        }
        _ => {}
    }
    Ok(deepest)
}
