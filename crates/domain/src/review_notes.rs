//! What the user has noted in a review and finds again wherever they look at it.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{ChangedFile, SessionId, Workbench};

/// What the user has noted about the changes of one worker.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Notes {
    /// The files the user has seen, with the content they had.
    seen: BTreeMap<String, String>,
    /// What the user has to say, as long as nobody has got it.
    pub comments: Vec<Comment>,
}

/// What the user has to say about some lines. It waits until it goes to the worker, or to its bot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comment {
    /// The [id](ChangedFile::id) of the file.
    pub file: String,
    /// Where it is, for whoever reads the message.
    pub path: String,
    pub from: Line,
    pub to: Line,
    /// The lines as they were, which tell what is meant after they have changed.
    pub lines: String,
    pub text: String,
}

/// A line of a changed file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    /// It is one of those that are gone.
    pub is_old: bool,
    pub number: usize,
}

impl Notes {
    /// The part of the settings that holds the notes on all reviews.
    pub const NAME: &str = "reviews";

    /// What is noted about `worker` in this part of the settings.
    pub fn of(part: Option<&Value>, worker: SessionId) -> Self {
        all(part).remove(&worker).unwrap_or_default()
    }

    /// This part of the settings once it holds these notes about `worker`. It forgets those on
    /// sessions that are gone.
    pub fn kept_in(&self, part: Option<&Value>, worker: SessionId, workbench: &Workbench) -> Value {
        let mut notes = all(part);
        notes.retain(|session, _| workbench.session(*session).is_some());
        if *self == Self::default() {
            notes.remove(&worker);
        } else {
            notes.insert(worker, self.clone());
        }
        serde_json::to_value(notes).expect("it consists of plain values")
    }

    /// Whether the user has seen a file as it is now.
    pub fn is_seen(&self, file: &ChangedFile) -> bool {
        self.seen.get(&file.id()) == Some(&content(file))
    }

    /// Notes down whether the user has seen a file as it is now.
    pub fn see(&mut self, file: &ChangedFile, seen: bool) {
        match seen {
            true => self.seen.insert(file.id(), content(file)),
            false => self.seen.remove(&file.id()),
        };
    }

    /// Has a comment say this. It is a new one unless it is there already. Without a word it is
    /// none.
    pub fn write(&mut self, comment: Comment, text: &str) {
        // The one that is changed can have been sent meanwhile.
        let nth = self.comments.iter().position(|it| *it == comment);
        let text = text.trim().to_owned();
        let comment = Comment { text, ..comment };
        match (nth, comment.text.is_empty()) {
            (None, true) => {}
            (None, false) => self.comments.push(comment),
            (Some(nth), true) => drop(self.comments.remove(nth)),
            (Some(nth), false) => self.comments[nth] = comment,
        }
    }
}

fn all(part: Option<&Value>) -> BTreeMap<SessionId, Notes> {
    // They are a convenience, so what cannot be understood is forgotten.
    part.and_then(|part| BTreeMap::deserialize(part).ok())
        .unwrap_or_default()
}

/// Another text for another content. A deleted file has none.
fn content(file: &ChangedFile) -> String {
    file.after.clone().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use jiff::Timestamp;
    use uuid::Uuid;

    use super::*;
    use crate::{AgentChoice, AgentId, Role, Session};

    fn comment(text: &str) -> Comment {
        let line = Line {
            is_old: false,
            number: 1,
        };
        Comment {
            file: "\"a.rs\"".into(),
            path: "a.rs".into(),
            from: line,
            to: line,
            lines: "let a = 1;\n".into(),
            text: text.into(),
        }
    }

    #[test]
    fn notes_are_found_again_until_their_session_is_gone() {
        let id = |n| SessionId::from(Uuid::from_u128(n));
        let agent = AgentChoice {
            agent: AgentId("pi".into()),
            selection: Default::default(),
        };
        let session = |n| Session::new(id(n), Role::Direct, agent.clone(), Timestamp::UNIX_EPOCH);
        let mut workbench = Workbench {
            sessions: vec![session(1), session(2)],
            ..Workbench::default()
        };
        let noted = |text| Notes {
            comments: vec![comment(text)],
            ..Notes::default()
        };
        let part = noted("One").kept_in(None, id(1), &workbench);
        let part = noted("Two").kept_in(Some(&part), id(2), &workbench);
        assert_eq!(Notes::of(Some(&part), id(1)), noted("One"));
        assert_eq!(Notes::of(Some(&part), id(2)), noted("Two"));

        workbench.sessions.remove(0);
        let part = Notes::default().kept_in(Some(&part), id(2), &workbench);
        assert_eq!(part, serde_json::json!({}));
        assert_eq!(Notes::of(Some(&"?".into()), id(1)), Notes::default());
    }

    #[test]
    fn a_comment_without_a_word_is_none() {
        let mut notes = Notes::default();
        notes.write(comment(""), " ");
        assert_eq!(notes.comments, []);
        notes.write(comment(""), " Why 1? ");
        notes.write(comment("Why 1?"), "Why not 2?");
        assert_eq!(notes.comments, [comment("Why not 2?")]);
        // It has been sent meanwhile.
        notes.write(comment("Why 1?"), "And 3?");
        assert_eq!(notes.comments.len(), 2);
        notes.write(comment("And 3?"), "");
        assert_eq!(notes.comments, [comment("Why not 2?")]);
    }
}
