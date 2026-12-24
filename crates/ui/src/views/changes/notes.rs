//! What the user has noted in a review and finds again when mia is started again.

use std::collections::BTreeMap;

use gpui_kit::{App, Entity};
use mia_domain::{ChangedFile, SessionId};
use serde::{Deserialize, Serialize};

use super::{comments::Comment, files};
use crate::window::desk::Desk;

/// Where the notes on all reviews are kept among the settings.
const SETTING: &str = "reviews";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Notes {
    /// The files the user has seen, with the content they had.
    seen: BTreeMap<String, String>,
    /// What the user has to say, as long as nobody has got it.
    pub comments: Vec<Comment>,
}

impl Notes {
    pub fn of(worker: SessionId, desk: &Desk) -> Self {
        all(desk).remove(&worker).unwrap_or_default()
    }

    /// Keeps the notes, and forgets those on sessions that are gone.
    pub fn keep(&self, worker: SessionId, desk: &Entity<Desk>, cx: &mut App) {
        desk.update(cx, |desk, cx| {
            let mut notes = all(desk);
            notes.retain(|session, _| desk.workbench().session(*session).is_some());
            if *self == Self::default() {
                notes.remove(&worker);
            } else {
                notes.insert(worker, self.clone());
            }
            let notes = serde_json::to_value(notes).expect("it consists of plain values");
            desk.set(SETTING, notes, cx);
        });
    }

    /// Whether the user has seen a file as it is now.
    pub fn is_seen(&self, file: &ChangedFile) -> bool {
        self.seen.get(files::id(file).as_ref()) == Some(&content(file))
    }

    pub fn see(&mut self, file: &ChangedFile, seen: bool) {
        let id = files::id(file).to_string();
        match seen {
            true => self.seen.insert(id, content(file)),
            false => self.seen.remove(&id),
        };
    }
}

fn all(desk: &Desk) -> BTreeMap<SessionId, Notes> {
    let kept = desk.setting(SETTING).cloned();
    // They are a convenience, so what cannot be understood is forgotten.
    kept.and_then(|kept| serde_json::from_value(kept).ok())
        .unwrap_or_default()
}

/// Another text for another content. A deleted file has none.
fn content(file: &ChangedFile) -> String {
    file.after.clone().unwrap_or_default()
}
