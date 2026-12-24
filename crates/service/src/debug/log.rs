//! What has changed in what mia knows, one thing after the other, for whoever debugs mia.

use std::{collections::VecDeque, mem};

use jiff::Timestamp;
use mia_domain::Workbench;
use serde::Serialize;
use serde_json::Value;

use super::knowledge::{all, shorten};

/// How many changes are kept.
const LAST: usize = 1000;

/// How many characters of a change are kept. All of it is where it leads to.
const ROOM: usize = 800;

#[derive(Default)]
pub struct Log {
    known: Value,
    changes: VecDeque<Change>,
    /// How many there were, with those that are no longer kept.
    count: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Change {
    /// They are counted from 1.
    pub number: u64,
    pub when: Timestamp,
    /// A JSON pointer into what mia knows.
    pub at: String,
    /// What is there now. Nothing if it is gone.
    pub now: Option<Value>,
}

impl Log {
    /// Notes how what mia knows now differs from what it knew the last time.
    pub fn note(&mut self, workbench: &Workbench, when: Timestamp) {
        let before = mem::replace(&mut self.known, all(workbench));
        if before.is_null() {
            return;
        }
        let mut found = Vec::new();
        compare(&before, &self.known, String::new(), &mut found);
        for (at, now) in found {
            self.count += 1;
            self.changes.push_back(Change {
                number: self.count,
                when,
                at,
                now: now.map(|now| shorten(now, ROOM)),
            });
        }
        let surplus = self.changes.len().saturating_sub(LAST);
        self.changes.drain(..surplus);
    }

    /// The changes after the one with this number, oldest first.
    pub fn since(&self, number: u64) -> Vec<Change> {
        let later = self.changes.iter().filter(|it| it.number > number);
        later.cloned().collect()
    }
}

/// Finds the smallest parts that differ.
fn compare<'a>(
    before: &Value,
    now: &'a Value,
    at: String,
    found: &mut Vec<(String, Option<&'a Value>)>,
) {
    match (before, now) {
        _ if before == now => {}
        (Value::Object(before), Value::Object(now)) => {
            for (name, now) in now {
                let at = format!("{at}/{name}");
                match before.get(name) {
                    Some(before) => compare(before, now, at, found),
                    None => found.push((at, Some(now))),
                }
            }
            let gone = before.keys().filter(|name| !now.contains_key(*name));
            found.extend(gone.map(|name| (format!("{at}/{name}"), None)));
        }
        _ => found.push((at, Some(now))),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn only_what_differs_is_noted() {
        let before = json!({"sessions": {
            "a": {"title": "One", "state": "Idle"},
            "b": {"title": "Two"},
        }});
        let now = json!({"sessions": {
            "a": {"title": "One", "state": {"Working": 1}},
            "c": {"title": "Three"},
        }});
        let mut found = Vec::new();
        compare(&before, &now, String::new(), &mut found);
        let found: Vec<_> = found
            .iter()
            .map(|(at, now)| (&**at, now.cloned()))
            .collect();
        let expected = [
            ("/sessions/a/state", Some(json!({"Working": 1}))),
            ("/sessions/c", Some(json!({"title": "Three"}))),
            ("/sessions/b", None),
        ];
        assert_eq!(found, expected);
    }
}
