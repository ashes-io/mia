//! What mia and an agent's program have said to each other, for whoever debugs mia.

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use jiff::Timestamp;
use serde::Serialize;

/// How many bytes are kept. What is older is forgotten.
const ROOM: usize = 1 << 20;

/// How much of a single message is kept. A picture in one would push out all the others.
const LONGEST: usize = ROOM / 16;

/// Listens in on a program. Usually nobody does, and then nothing is kept.
#[derive(Clone, Default)]
pub struct Tap(Option<Arc<Mutex<Tape>>>);

#[derive(Default)]
struct Tape {
    lines: VecDeque<Overheard>,
    length: usize,
    /// How many there were, with those that are forgotten.
    count: u64,
}

/// One message, as it went over the wire. A very long one ends with how much is missing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Overheard {
    /// They are counted from 1.
    pub number: u64,
    pub when: Timestamp,
    pub from: Speaker,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Speaker {
    Mia,
    Agent,
}

impl Tap {
    /// One that keeps what it hears.
    pub fn open() -> Self {
        Self(Some(Arc::default()))
    }

    /// `text` is asked for only if somebody listens.
    pub fn hear(&self, from: Speaker, text: impl FnOnce() -> String) {
        let Some(mut tape) = self.tape() else { return };
        let mut text = text();
        if text.len() > LONGEST {
            let rest = text.split_off(text.floor_char_boundary(LONGEST));
            text += &format!("… and {} more bytes", rest.len());
        }
        tape.length += text.len();
        tape.count += 1;
        let number = tape.count;
        tape.lines.push_back(Overheard {
            number,
            when: Timestamp::now(),
            from,
            text,
        });
        while tape.length > ROOM
            && let Some(oldest) = tape.lines.pop_front()
        {
            tape.length -= oldest.text.len();
        }
    }

    /// What came after the message with this number, oldest first.
    pub fn since(&self, number: u64) -> Vec<Overheard> {
        let Some(tape) = self.tape() else {
            return Vec::new();
        };
        let later = tape.lines.iter().filter(|it| it.number > number);
        later.cloned().collect()
    }

    fn tape(&self) -> Option<MutexGuard<'_, Tape>> {
        let tape = self.0.as_ref()?;
        Some(tape.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tap_keeps_the_last_things_that_were_said() {
        let tap = Tap::open();
        for _ in 0..=ROOM / LONGEST {
            tap.hear(Speaker::Mia, || "x".repeat(LONGEST));
        }
        tap.hear(Speaker::Agent, || "one".into());
        tap.hear(Speaker::Mia, || "two".into());
        let said = |number| -> Vec<_> {
            let said = tap.since(number).into_iter();
            said.map(|it| (it.number, it.from, it.text)).collect()
        };
        let last = (19, Speaker::Mia, "two".to_owned());
        let all = said(0);
        assert_eq!(all[0].0, 3, "the first two have made room");
        assert_eq!(
            all[15..],
            [(18, Speaker::Agent, "one".into()), last.clone()]
        );
        assert_eq!(said(18), [last]);
    }

    #[test]
    fn a_picture_leaves_room_for_the_rest() {
        let tap = Tap::open();
        tap.hear(Speaker::Mia, || "Look at this".into());
        tap.hear(Speaker::Mia, || "看".repeat(ROOM));
        let said = tap.since(0);
        assert_eq!(said[0].text, "Look at this");
        let missing = ROOM * 3 - LONGEST / 3 * 3;
        assert!(
            said[1]
                .text
                .ends_with(&format!("看… and {missing} more bytes"))
        );
    }

    #[test]
    fn where_nobody_listens_nothing_is_kept() {
        let tap = Tap::default();
        tap.hear(Speaker::Mia, || unreachable!());
        assert_eq!(tap.since(0), []);
    }
}
