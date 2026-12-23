//! What has finished while the user was looking elsewhere.

use gpui_kit::{
    assets::IconName,
    component::{StyledExt as _, popover::Popover},
    prelude::*,
    *,
};
use jiff::Timestamp;

use super::{desk::Desk, entries};
use crate::{
    ActiveLanguage as _, ActivePalette as _, TextSize as _, icon_button, section_label, spoken,
};

/// How many are worth telling at once.
const TOLD: usize = 8;

/// A bell that opens the list and is marked while the list holds something unseen.
pub fn news(desk: &Entity<Desk>, cx: &App) -> impl IntoElement {
    let l = cx.language();
    let p = cx.palette();
    let state = desk.read(cx);
    let closed = state.workbench().overview(None, Timestamp::now()).closed;
    let unseen = closed
        .first()
        .is_some_and(|item| item.since() > state.news_seen());
    let items: Vec<_> = closed.iter().take(TOLD).map(|item| item.id).collect();

    let name = match unseen {
        true => l.pick("Recently finished, with news", "最近完成，有新的"),
        false => l.pick("Recently finished", "最近完成"),
    };
    let (seen, shown) = (desk.clone(), desk.clone());
    let list = Popover::new("news")
        .anchor(Anchor::TopRight)
        .trigger(icon_button("bell", IconName::Bell, name))
        .on_open_change(move |open, _, cx| {
            // What was marked stays marked until the user has had time to see it.
            if !open {
                seen.update(cx, |desk, cx| desk.see_news(Timestamp::now(), cx));
            }
        })
        .p(px(8.))
        .content(move |_, _, cx| {
            let rows: Vec<_> = items
                .iter()
                .filter_map(|item| entries::item(&shown, *item, None, cx))
                .collect();
            let popover = cx.entity();
            div()
                .v_flex()
                .w(px(320.))
                .text_color(cx.palette().ink)
                .child(
                    section_label(l.pick("Recently finished", "最近完成"), rows.len(), cx)
                        .pt(px(4.)),
                )
                .when(rows.is_empty(), |list| {
                    list.child(
                        spoken(l.pick("Nothing has finished yet.", "还没有完成的事项。"))
                            .list()
                            .px(px(10.))
                            .pb(px(8.))
                            .text_color(cx.palette().faint),
                    )
                })
                .children(rows)
                .on_mouse_up(MouseButton::Left, move |_, window, cx| {
                    popover.update(cx, |popover, cx| popover.dismiss(window, cx));
                })
        });
    div().relative().child(list).children(unseen.then(|| {
        div()
            .absolute()
            .top(px(4.))
            .right(px(5.))
            .size(px(8.))
            .rounded_full()
            .border_1()
            .border_color(p.canvas)
            .bg(p.jade)
    }))
}
