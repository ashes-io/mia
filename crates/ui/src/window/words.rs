//! What several parts of the window say in the same words.

pub use mia_language::joined;

use mia_domain::BuiltIn;

use super::desk::{Page, Panel};
use crate::Language;

impl Language {
    /// What a command is for.
    pub fn built_in(self, built_in: BuiltIn) -> &'static str {
        match built_in {
            BuiltIn::Compact => self.to_compact_the_conversation(),
            BuiltIn::Review => self.to_review_the_changes(),
            BuiltIn::Init => self.to_describe_the_project(),
            BuiltIn::Goal => self.to_pursue_a_goal(),
            BuiltIn::Model => self.to_choose_the_model(),
            BuiltIn::NewSession => self.to_begin_a_session(),
            BuiltIn::Changes => self.to_see_the_changes(),
        }
    }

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
