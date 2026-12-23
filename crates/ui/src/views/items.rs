use gpui_kit::{component::StyledExt as _, prelude::*, *};
use jiff::Timestamp;
use mia_domain::{Item, ItemState, Session, Workbench};

use crate::{
    ActiveLanguage as _, ActivePalette as _, Language, TextSize as _, empty_state, section_label,
    spoken,
    window::{
        desk::{Desk, Shown},
        entries,
        words::joined,
    },
};

/// The item that is worked on in the current session.
pub fn open(desk: &Entity<Desk>, _: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        cx.observe(desk, |_, _, cx| cx.notify()).detach();
        Items(desk.clone())
    })
    .into()
}

/// Whether the item of the session waits for the user, who may decide it here.
pub fn matters(workbench: &Workbench, session: &Session) -> bool {
    let item = session.item().and_then(|item| workbench.item(item));
    item.is_some_and(|item| matches!(item.state(), ItemState::NeedsYou(_)))
}

struct Items(Entity<Desk>);

impl Render for Items {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let workbench = self.0.read(cx).workbench().clone();
        let current = self.0.read(cx).current();
        let Some(item) = current
            .and_then(Session::item)
            .and_then(|item| workbench.item(item))
        else {
            let title = l.pick("No item", "没有事项");
            let hint = l.pick(
                "This session is not part of tracked work.",
                "这个会话不属于任何事项。",
            );
            return empty_state(title, hint, cx).size_full().into_any_element();
        };
        let p = cx.palette();
        let sessions: Vec<_> = workbench.workers(item.id).map(|worker| worker.id).collect();

        div()
            .id("item")
            .size_full()
            .overflow_y_scroll()
            .v_flex()
            .p(px(14.))
            .gap(px(10.))
            .child(
                div()
                    .v_flex()
                    .gap(px(2.))
                    .child(spoken(l.standing(item)).label().text_color(p.faint))
                    .child(
                        spoken(item.title.clone())
                            .name()
                            .font_weight(FontWeight::MEDIUM),
                    ),
            )
            .children((!item.done_means.is_empty()).then(|| {
                div()
                    .v_flex()
                    .gap(px(2.))
                    .child(
                        spoken(l.pick("Done when", "完成的标准"))
                            .label()
                            .text_color(p.faint),
                    )
                    .child(spoken(item.done_means.clone()).list().text_color(p.soft))
            }))
            .children(entries::decision(&self.0, item, Shown::InPlace, window, cx))
            .children((!sessions.is_empty()).then(|| {
                div()
                    .v_flex()
                    .mx(px(-10.))
                    .child(section_label(
                        l.pick("Sessions", "会话"),
                        sessions.len(),
                        cx,
                    ))
                    .children(
                        sessions
                            .into_iter()
                            .filter_map(|session| entries::session(&self.0, session, cx)),
                    )
            }))
            .into_any_element()
    }
}

impl Language {
    /// Which item it is and how it stands, on one line.
    fn standing(self, item: &Item) -> SharedString {
        let state = match item.state() {
            ItemState::Planned => self.pick("Planned", "计划中"),
            ItemState::InProgress => self.pick("In progress", "进行中"),
            ItemState::Waiting { .. } => self.pick("Waiting", "等待外部"),
            ItemState::NeedsYou(_) => self.pick("Needs you", "等你决定"),
            ItemState::Done => self.pick("Done", "已完成"),
            ItemState::Canceled => self.pick("Canceled", "已取消"),
        };
        let time = self.elapsed(Timestamp::now().duration_since(item.since()));
        joined([&format!("#{}", item.number), state, &time])
    }
}
