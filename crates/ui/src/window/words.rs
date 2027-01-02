//! What several parts of the window say in the same words.

pub use mia_language::joined;

use super::desk::{Page, Panel};
use crate::Language;

impl Language {
    pub fn page(self, page: Page) -> &'static str {
        match page {
            Page::Inbox => self.waits_for_you(),
            Page::Overview => self.overview(),
            Page::Messages => self.messages(),
            Page::Automations => self.automations(),
            Page::Projects => self.projects(),
            Page::Settings => self.settings(),
            Page::Start => self.new_session(),
            Page::Profile(_) => self.profile(),
        }
    }

    pub fn panel(self, panel: Panel) -> &'static str {
        match panel {
            Panel::Items => self.items(),
            Panel::Brief => self.brief(),
            Panel::Script => self.script(),
            Panel::Changes => self.changes(),
            Panel::Browser => self.browser(),
            Panel::Files => self.files_of_bot(),
        }
    }
}
