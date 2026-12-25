use jsonschema::Validator;
use serde_json::{Map, Value};

/// How many mistakes are told at once.
const MOST: usize = 10;

/// Whether a result has the form that a script asks for with this JSON Schema. Tells the agent what
/// is wrong, in English.
pub fn check(schema: &Map<String, Value>, result: &Value) -> Result<(), String> {
    let form = form(schema)?;
    let wrong = form.iter_errors(result).take(MOST).map(|error| {
        let (place, wrong) = (error.instance_path(), error.masked());
        format!("the result{place}: {wrong}")
    });
    let wrong: Vec<_> = wrong.collect();
    match wrong.is_empty() {
        true => Ok(()),
        false => Err(wrong.join("\n")),
    }
}

/// `Err` says why no result can have that form.
pub fn form(schema: &Map<String, Value>) -> Result<Validator, String> {
    let schema = Value::Object(schema.clone());
    jsonschema::validator_for(&schema).map_err(|error| {
        let place = error.instance_path();
        format!("the schema{place}: {error}")
    })
}
