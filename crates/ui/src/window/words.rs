//! What several parts of the window say in the same words.

pub use mia_language::joined;

use super::desk::{Page, Panel};
use crate::Language;

impl Language {
    pub fn page(self, page: Page) -> &'static str {
        match page {
            Page::Inbox => self.waits_for_you(),
            Page::NewBot => self.pick("New bot", "新建 bot"),
            Page::Overview => self.overview(),
            Page::Messages => self.pick("Messages", "消息"),
            Page::Automations => self.pick("Automations", "自动化"),
            Page::Projects => self.pick("Projects", "项目"),
            Page::Settings => self.pick("Settings", "设置"),
            Page::Profile(_) => self.pick("Profile", "档案"),
        }
    }

    pub fn inbox(self) -> &'static str {
        self.pick("Inbox", "收件箱")
    }

    pub fn panel(self, panel: Panel) -> &'static str {
        match panel {
            Panel::Changes => self.pick("Changes", "改动"),
            Panel::Browser => self.pick("Browser", "浏览器"),
            Panel::Items => self.pick("Items", "事项"),
            Panel::Profile => self.pick("Profile", "档案"),
        }
    }
}
