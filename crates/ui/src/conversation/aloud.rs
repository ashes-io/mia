//! What a screen reader says by itself while the conversation goes on.

use gpui_kit::{component::live_region::LiveRegion, prelude::*, *};
use mia_domain::{Entry, Event, Notice, Outcome, Passage};

use super::Conversation;
use crate::{ActiveLanguage as _, Language, asking::question};

impl Conversation {
    /// Tells what so many new entries hold.
    pub(super) fn tell_aloud(&mut self, added: usize, cx: &App) {
        let l = cx.language();
        let events = self.closeup.read(cx).events().rev().take(added);
        if let Some(news) = l.news(events.map(|(_, event)| event)) {
            self.aloud = news.into();
        }
    }

    pub(super) fn ask_aloud(&mut self, cx: &App) {
        let who = self.state(cx).map(|it| self.desk.read(cx).who(it, cx));
        let inquiry = self.closeup.read(cx).live().inquiries.first();
        if let (Some(who), Some(inquiry)) = (who, inquiry) {
            self.aloud = question(inquiry, &who, cx.language());
        }
    }

    /// Takes no room, because all of it can be seen anyway.
    pub(super) fn aloud(&self) -> LiveRegion {
        LiveRegion::new("aloud", self.aloud.clone())
            .absolute()
            .size_0()
            .overflow_hidden()
    }
}

impl Language {
    /// The last thing that somebody would look up for.
    fn news<'a>(self, mut latest_first: impl Iterator<Item = &'a Event>) -> Option<String> {
        latest_first.find_map(|event| match &event.entry {
            Entry::Passage(Passage::Text(text)) => Some(text.clone()),
            Entry::Ended {
                outcome: Outcome::Failed { reason, .. },
                ..
            } => Some(format!(
                "{}: {reason}",
                self.pick("The turn failed", "这一回合失败了")
            )),
            Entry::Notice(Notice::Crashed(crash)) => Some(self.crashed(crash)),
            _ => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use jiff::Timestamp;
    use mia_domain::{Entry, Event, Outcome, Passage};

    use crate::Language;

    #[test]
    fn answers_and_failures_are_read_out_and_thoughts_are_not() {
        let event = |entry| Event::new(Timestamp::UNIX_EPOCH, entry);
        let failed = Outcome::Failed {
            reason: "Overloaded".into(),
            retry_at: None,
        };
        let events = [
            event(Entry::Passage(Passage::Text("Done".into()))),
            event(Entry::Passage(Passage::Reasoning("Hm".into()))),
            event(Entry::Ended {
                outcome: failed,
                usage: None,
            }),
        ];
        let news = |events: &[Event]| Language::English.news(events.iter().rev());
        assert_eq!(
            news(&events).as_deref(),
            Some("The turn failed: Overloaded")
        );
        assert_eq!(news(&events[..2]).as_deref(), Some("Done"));
        assert_eq!(news(&events[1..2]), None);
    }
}
