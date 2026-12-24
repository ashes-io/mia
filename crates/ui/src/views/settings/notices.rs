//! What the desktop calls the user for.

use gpui_kit::{component::StyledExt as _, prelude::*, *};
use mia_domain::NoticeSettings;
use serde_json::json;

use super::head;
use crate::{ActiveLanguage as _, FormLine, Language, form, pt, switch, window::desk::Desk};

pub fn open(desk: &Entity<Desk>, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        cx.observe(desk, |_, _, cx| cx.notify()).detach();
        Page { desk: desk.clone() }
    })
    .into()
}

struct Page {
    desk: Entity<Desk>,
}

/// Something to be called for.
#[derive(Clone, Copy)]
pub enum Call {
    Questions,
    Changes,
    Trouble,
}

impl Call {
    pub const ALL: [Self; 3] = [Self::Questions, Self::Changes, Self::Trouble];

    fn of(self, settings: &mut NoticeSettings) -> &mut bool {
        match self {
            Self::Questions => &mut settings.questions,
            Self::Changes => &mut settings.changes,
            Self::Trouble => &mut settings.trouble,
        }
    }
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let now: NoticeSettings = self.desk.read(cx).part(NoticeSettings::NAME);
        let lines = Call::ALL.map(|call| {
            let (name, hint) = l.call(call);
            let desk = self.desk.clone();
            let is_on = *call.of(&mut { now });
            let toggle = switch(name, name, is_on).on_change(move |on, _, cx| {
                desk.update(cx, |desk, cx| {
                    let mut settings = desk.part(NoticeSettings::NAME);
                    *call.of(&mut settings) = *on;
                    desk.set(NoticeSettings::NAME, json!(settings), cx);
                });
            });
            FormLine::new(name, toggle).hint(hint)
        });
        div()
            .v_flex()
            .gap(pt(14.))
            .child(head(l.notifications(), l.notifications_when(), cx))
            .child(form(lines, cx))
    }
}

impl Language {
    /// What it is about, and when that is.
    pub(super) fn call(self, call: Call) -> (&'static str, &'static str) {
        match call {
            Call::Questions => (self.call_questions(), self.call_questions_when()),
            Call::Changes => (self.call_changes(), self.call_changes_when()),
            Call::Trouble => (self.call_trouble(), self.call_trouble_when()),
        }
    }
}
