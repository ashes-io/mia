//! The way from place to place: the inbox, every bot, and what bots have in common.

use gpui_kit::{
    assets::IconName,
    base,
    component::{Icon, StyledExt as _, tooltip::Tooltip},
    prelude::*,
    *,
};
use jiff::Timestamp;
use mia_domain::{Bot, Need};

use super::desk::{Desk, Page, Place};
use crate::{
    ActiveLanguage as _, ActivePalette as _, BotFace, KeyboardRing as _, Language, TextSize as _,
};

pub const WIDTH: Pixels = px(66.);

/// All places of the rail are one list of tabs, which the arrow keys move through.
pub fn rail(desk: &Entity<Desk>, cx: &App) -> impl IntoElement {
    let l = cx.language();
    let state = desk.read(cx);
    let workbench = state.workbench();
    let now = Timestamp::now();
    let needs = workbench.overview(None, now).needs_you;
    let stop = |place: Place, name: SharedString, content: AnyElement| {
        stop(desk, place, name, content, cx)
    };
    let page = |page: Page, icon: IconName| {
        let content = Icon::new(icon).size(px(18.)).into_any_element();
        stop(Place::Page(page), l.page(page).into(), content).size(px(36.))
    };

    let inbox = Icon::new(IconName::Inbox).size(px(20.));
    let inbox = stop(
        Place::Inbox,
        l.inbox_with(needs.len()).into(),
        inbox.into_any_element(),
    )
    .size(px(44.))
    .children((!needs.is_empty()).then(|| count(needs.len(), cx)));
    let bots = workbench.bots.iter().map(|bot| {
        let waits = needs.iter().any(|need| concerns(need, bot));
        let eyes = workbench.eyes(bot, now);
        let name = format!("{}, {}", l.bot(bot), l.eyes(eyes));
        let face = BotFace::new("face", bot.face, eyes, px(38.)).into_any_element();
        stop(Place::Bot(bot.id), name.into(), face)
            .size(px(48.))
            .children(waits.then(|| dot(cx)))
    });
    base::Tabs::new("rail")
        .axis(Axis::Vertical)
        .v_flex()
        .flex_none()
        .w(WIDTH)
        .h_full()
        .items_center()
        .pt(px(4.))
        .pb(px(10.))
        .gap(px(6.))
        .child(inbox)
        .child(
            div()
                .id("bots")
                .v_flex()
                .items_center()
                .w_full()
                .min_h_0()
                .gap(px(4.))
                .overflow_y_scroll()
                .children(bots)
                .child(new_bot(
                    stop(
                        Place::Page(Page::NewBot),
                        l.page(Page::NewBot).into(),
                        Icon::new(IconName::Plus).size(px(16.)).into_any_element(),
                    ),
                    cx,
                )),
        )
        .child(div().flex_1())
        .child(page(Page::Messages, IconName::MessagesSquare))
        .child(page(Page::Automations, IconName::CalendarClock))
        .child(page(Page::Projects, IconName::Folder))
}

fn stop(
    desk: &Entity<Desk>,
    place: Place,
    name: SharedString,
    content: AnyElement,
    cx: &App,
) -> base::Tab {
    let p = cx.palette();
    let selected = desk.read(cx).place() == place;
    let desk = desk.clone();
    let id = match place {
        Place::Inbox => "inbox".into(),
        Place::Bot(bot) => ElementId::Uuid(bot.into()),
        Place::Page(page) => ElementId::named_usize("page", page as usize),
    };
    base::Tab::new(id)
        .accessibility_label(name.clone())
        .selected(selected)
        .on_click(move |_, _, cx| desk.update(cx, |desk, cx| desk.go(place, cx)))
        .tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx))
        .keyboard_ring(cx)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(12.))
        .text_color(if selected { p.ink } else { p.soft })
        .map(|stop| match selected {
            true => stop.bg(p.raised).shadow_xs(),
            false => stop.hover(|stop| stop.bg(p.pressed(p.canvas))),
        })
        .child(content)
}

fn new_bot(stop: base::Tab, cx: &App) -> base::Tab {
    let p = cx.palette();
    stop.size(px(38.))
        .my(px(5.))
        .border_1()
        .border_dashed()
        .border_color(p.faint)
}

fn concerns(need: &Need, bot: &Bot) -> bool {
    match need {
        Need::Decision { item, .. } => item.owner == bot.id,
        Need::Session(session) => session.bot() == Some(bot.id),
        Need::Automation { automation, .. } => automation.bot == bot.id,
    }
}

/// Says without a number that a bot needs the user.
fn dot(cx: &App) -> impl IntoElement {
    let p = cx.palette();
    div()
        .absolute()
        .top(px(3.))
        .right(px(3.))
        .size(px(10.))
        .rounded_full()
        .border_2()
        .border_color(p.canvas)
        .bg(p.seal)
}

fn count(needs: usize, cx: &App) -> impl IntoElement {
    let p = cx.palette();
    div()
        .absolute()
        .top(px(-1.))
        .right(px(-3.))
        .flex()
        .items_center()
        .justify_center()
        .h(px(18.))
        .min_w(px(18.))
        .px(px(4.))
        .rounded_full()
        .bg(p.seal)
        .text_color(p.on_seal)
        .label()
        .font_weight(FontWeight::MEDIUM)
        .child(match needs {
            ..100 => needs.to_string(),
            _ => "99+".into(),
        })
}

impl Language {
    fn inbox_with(self, needs: usize) -> String {
        match needs {
            0 => self.inbox().into(),
            _ => match self {
                Self::English => format!("{}, {}", self.inbox(), self.needs_you(needs)),
                Self::Chinese => format!("{}，{}", self.inbox(), self.needs_you(needs)),
            },
        }
    }
}
