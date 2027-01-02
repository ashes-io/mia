//! Examples of what goes over between two computers, as they were recorded and as they are now.

mod examples;

use std::fs;

use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};

use self::examples::examples;

/// The examples that are recorded, those that today's types make, and how they differ.
pub struct Recording {
    file: &'static str,
    recorded: Option<Map<String, Value>>,
    today: Vec<String>,
    differences: Vec<String>,
}

impl Recording {
    pub fn read(file: &'static str) -> Self {
        let recorded = fs::read(file).ok();
        Self {
            file,
            recorded: recorded.map(|it| serde_json::from_slice(&it).unwrap()),
            today: Vec::new(),
            differences: Vec::new(),
        }
    }

    pub fn compare<T: DeserializeOwned + Serialize>(&mut self, name: &str) {
        let today = examples::<T>();
        let recorded = self
            .recorded
            .iter()
            .filter_map(|it| it.get(name)?.as_array());
        let recorded: Vec<_> = recorded.flatten().collect();
        let mut differences: Vec<_> = recorded
            .iter()
            .filter_map(|was| match T::deserialize(*was) {
                Ok(read) => differs(
                    name.into(),
                    Some(was),
                    serde_json::to_value(read).ok().as_ref(),
                ),
                Err(error) => Some(format!("{name}: {was:.300} cannot be read: {error}")),
            })
            .collect();
        if differences.is_empty() {
            let new = today.iter().filter(|it| !recorded.contains(it));
            differences.extend(new.map(|it| format!("{name}: {it:.300} is new")));
        }
        differences.dedup();
        self.differences.append(&mut differences);
        let today: Vec<_> = today.iter().map(Value::to_string).collect();
        self.today
            .push(format!("\"{name}\": [\n{}\n]", today.join(",\n")));
    }

    pub fn conclude(self) {
        let file = self.file;
        if self.recorded.is_none() {
            fs::write(file, format!("{{\n{}\n}}\n", self.today.join(",\n"))).unwrap();
            panic!("{file} is made anew. See what has changed in it, and run this again.");
        }
        assert!(
            self.differences.is_empty(),
            "What goes over between two computers is no longer as it was recorded:\n\n{}\n\n\
             If a field has come that has a default, and that is all, then a mia without it and \
             this one still understand each other. Delete {file}, and run this twice to record \
             it anew.\nWith anything else they do not. Then raise `mia_link::remote::PROTOCOL` \
             as well.\n",
            self.differences.join("\n"),
        );
    }
}

/// The first place at which two values are not the same.
fn differs(at: String, was: Option<&Value>, is: Option<&Value>) -> Option<String> {
    let said = |it: Option<&Value>| it.map_or("nothing".into(), |it| format!("{it:.300}"));
    match (was, is) {
        (Some(Value::Object(one)), Some(Value::Object(other))) => {
            let mut keys = one.keys().chain(other.keys());
            keys.find_map(|key| differs(format!("{at}.{key}"), one.get(key), other.get(key)))
        }
        (Some(Value::Array(one)), Some(Value::Array(other))) => (0..one.len().max(other.len()))
            .find_map(|nth| differs(format!("{at}.{nth}"), one.get(nth), other.get(nth))),
        _ if was == is => None,
        _ => Some(format!("{at} was {} and is {}", said(was), said(is))),
    }
}
