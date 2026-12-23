use std::collections::HashMap;

use jiff::{SignedDuration, Timestamp};
use mia_domain::{Entry, Inquiry, Running, Subject};

/// Tells how long the tools of one agent take.
#[derive(Default)]
pub struct Stopwatch {
    /// When each call began, by its id.
    began: HashMap<String, Timestamp>,
}

impl Stopwatch {
    /// A tool is at work, perhaps not for the first time.
    pub fn runs(&mut self, running: &Running, now: Timestamp) {
        self.began.entry(running.call.id.clone()).or_insert(now);
    }

    /// How long it took what has just become an entry. A tool does nothing while it waits for the
    /// user, so that time does not count.
    pub fn read(&mut self, entry: &Entry, now: Timestamp) -> Option<SignedDuration> {
        match entry {
            Entry::Tool { call, .. } => {
                let began = self.began.remove(&call.id)?;
                Some(now.duration_since(began))
            }
            Entry::Answered {
                inquiry:
                    Inquiry {
                        subject: Subject::Tool { call, .. },
                        ..
                    },
                ..
            } => {
                if let Some(began) = self.began.get_mut(&call.id) {
                    *began = now;
                }
                None
            }
            Entry::Ended { .. } => {
                self.began.clear();
                None
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use mia_domain::{InquiryId, Outcome, Response, ToolCall, ToolEnd, ToolKind};

    use super::*;

    fn call(id: &str) -> ToolCall {
        ToolCall {
            id: id.into(),
            kind: ToolKind::Run,
            title: "cargo test".into(),
            input: String::new(),
            changes: Vec::new(),
        }
    }

    fn running(id: &str, output: &str) -> Running {
        Running {
            call: call(id),
            output: output.into(),
        }
    }

    fn done(id: &str) -> Entry {
        Entry::Tool {
            call: call(id),
            end: ToolEnd::Succeeded,
            output: String::new(),
        }
    }

    fn at(second: i64) -> Timestamp {
        Timestamp::from_second(second).unwrap()
    }

    fn seconds(seconds: i64) -> Option<SignedDuration> {
        Some(SignedDuration::from_secs(seconds))
    }

    #[test]
    fn a_tool_takes_from_its_first_sign_of_work_to_its_end() {
        let mut watch = Stopwatch::default();
        watch.runs(&running("1", ""), at(10));
        watch.runs(&running("2", ""), at(12));
        watch.runs(&running("1", "Compiling"), at(15));
        assert_eq!(watch.read(&done("1"), at(20)), seconds(10));
        assert_eq!(watch.read(&done("2"), at(20)), seconds(8));
        assert_eq!(watch.read(&done("unheard of"), at(20)), None);
    }

    #[test]
    fn waiting_for_the_user_is_not_work() {
        let mut watch = Stopwatch::default();
        watch.runs(&running("1", ""), at(10));
        let answered = Entry::Answered {
            inquiry: Inquiry {
                id: InquiryId("1".into()),
                subject: Subject::Tool {
                    call: call("1"),
                    reason: None,
                    approvals: Vec::new(),
                },
            },
            response: Response::Approval("yes".into()),
        };
        assert_eq!(watch.read(&answered, at(500)), None);
        assert_eq!(watch.read(&done("1"), at(503)), seconds(3));
    }

    #[test]
    fn a_call_that_was_never_finished_does_not_count_for_the_next_turn() {
        let mut watch = Stopwatch::default();
        watch.runs(&running("1", ""), at(10));
        let ended = Entry::Ended {
            outcome: Outcome::Interrupted,
            usage: None,
        };
        watch.read(&ended, at(20));
        watch.runs(&running("1", ""), at(100));
        assert_eq!(watch.read(&done("1"), at(101)), seconds(1));
    }
}
