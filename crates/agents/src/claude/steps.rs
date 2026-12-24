//! The steps that Claude Code says its work has. It keeps them with tools of its own.

use std::collections::HashMap;

use mia_domain::{Step, StepState};
use serde_json::Value;

use crate::describe;

/// Gives all steps anew. A session has either this one or the others.
const WRITE: &str = "TodoWrite";
const CREATE: &str = "TaskCreate";
const UPDATE: &str = "TaskUpdate";

#[derive(Default)]
pub struct Steps {
    /// Each with the name that Claude Code has given it.
    known: Vec<(String, Step)>,
    /// The tools that are at work on them, and with what, by the call.
    calls: HashMap<String, (String, Value)>,
}

impl Steps {
    /// Notes a call that is about the steps. `false` if it is about something else.
    pub fn begin(&mut self, call: &str, tool: &str, input: &Value) -> bool {
        let is_theirs = [WRITE, CREATE, UPDATE].contains(&tool);
        if is_theirs {
            self.calls.insert(call.into(), (tool.into(), input.clone()));
        }
        is_theirs
    }

    /// A call is over. Returns all steps if that has changed them.
    pub fn finish(&mut self, call: &str, has_failed: bool, result: &Value) -> Option<Vec<Step>> {
        let (tool, input) = self.calls.remove(call)?;
        if has_failed {
            return None;
        }
        match tool.as_str() {
            WRITE => {
                let steps = describe::steps(&input["todos"], "content")?;
                self.known = steps.into_iter().map(|it| (String::new(), it)).collect();
            }
            CREATE => {
                let step = Step {
                    text: input["subject"].as_str()?.into(),
                    state: StepState::Ahead,
                };
                self.known
                    .push((result["task"]["id"].as_str()?.into(), step));
            }
            _ => {
                let is_meant = |(id, _): &(String, Step)| input["taskId"] == id.as_str();
                let nth = self.known.iter().position(is_meant)?;
                if input["status"] == "deleted" {
                    self.known.remove(nth);
                } else {
                    let step = &mut self.known[nth].1;
                    if let Some(text) = input["subject"].as_str() {
                        step.text = text.into();
                    }
                    if let Some(state) = describe::step_state(&input["status"]) {
                        step.state = state;
                    }
                }
            }
        }
        Some(self.known.iter().map(|(_, step)| step.clone()).collect())
    }

    /// The turn is over. What is done by then is no step of the next one.
    pub fn end_turn(&mut self) {
        self.calls.clear();
        self.known.retain(|(_, step)| step.state != StepState::Done);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn step(text: &str, state: StepState) -> Step {
        Step {
            text: text.into(),
            state,
        }
    }

    /// What is known after a tool has done this.
    fn after(steps: &mut Steps, tool: &str, input: Value, result: Value) -> Option<Vec<Step>> {
        assert!(steps.begin("call", tool, &input));
        steps.finish("call", false, &result)
    }

    #[test]
    fn a_list_is_replaced_as_a_whole() {
        let mut steps = Steps::default();
        let todo =
            |text: &str, status: &str| json!({"content": text, "status": status, "activeForm": ""});
        let first = json!({"todos": [todo("Read", "in_progress"), todo("Write", "pending")]});
        let expected = [
            step("Read", StepState::Now),
            step("Write", StepState::Ahead),
        ];
        let known = after(&mut steps, "TodoWrite", first, json!({}));
        assert_eq!(known.as_deref(), Some(&expected[..]));

        let second = json!({"todos": [todo("Write", "completed")]});
        let known = after(&mut steps, "TodoWrite", second, json!({}));
        assert_eq!(known, Some(vec![step("Write", StepState::Done)]));
    }

    #[test]
    fn steps_are_added_changed_and_taken_away_one_by_one() {
        let mut steps = Steps::default();
        for (id, subject) in [("1", "Read"), ("2", "Write")] {
            let result = json!({"task": {"id": id, "subject": subject}});
            after(
                &mut steps,
                "TaskCreate",
                json!({"subject": subject}),
                result,
            );
        }
        let change = json!({"taskId": "1", "status": "completed"});
        after(&mut steps, "TaskUpdate", change, json!({"success": true}));
        let change = json!({"taskId": "2", "status": "in_progress", "subject": "Write it"});
        let known = after(&mut steps, "TaskUpdate", change, json!({"success": true}));
        let expected = [
            step("Read", StepState::Done),
            step("Write it", StepState::Now),
        ];
        assert_eq!(known.as_deref(), Some(&expected[..]));

        let failed = json!({"taskId": "2", "status": "completed"});
        steps.begin("call", "TaskUpdate", &failed);
        assert_eq!(steps.finish("call", true, &json!("Not now")), None);
        let unknown = json!({"taskId": "3", "status": "completed"});
        assert_eq!(after(&mut steps, "TaskUpdate", unknown, json!({})), None);

        // What is done stays behind, and what is not goes on.
        steps.end_turn();
        let same = json!({"taskId": "2"});
        let known = after(&mut steps, "TaskUpdate", same, json!({"success": true}));
        assert_eq!(known, Some(vec![step("Write it", StepState::Now)]));
        let gone = json!({"taskId": "2", "status": "deleted"});
        let known = after(&mut steps, "TaskUpdate", gone, json!({"success": true}));
        assert_eq!(known, Some(vec![]));
    }

    #[test]
    fn other_tools_have_nothing_to_do_with_the_steps() {
        let mut steps = Steps::default();
        assert!(!steps.begin("call", "Bash", &json!({"command": "ls"})));
        assert_eq!(steps.finish("call", false, &json!({})), None);
    }
}
