//! The way from place to place: the inbox, every bot, and what bots have in common.

use super::desk::{Desk, Page, Place};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Icon, KeyboardRing as _, Language, Measures as _,
    Sign, count_badge, portrait, pt, radius, sign,
};
use gpui_kit::{
    base,
    component::{StyledExt as _, tooltip::Tooltip},
    prelude::*,
    *,
};
use jiff::Timestamp;
use mia_domain::Presence;

pub const WIDTH: f32 = 50.;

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
    let page = |page: Page, icon: Icon| {
        let content = icon.regular().into_any_element();
        stop(Place::Page(page), l.page(page).into(), content).size(pt(28.))
    };

    let inbox = Icon::Inbox.regular();
    let inbox = stop(
        Place::Inbox,
        l.inbox_with(needs.len()).into(),
        inbox.into_any_element(),
    )
    .size(pt(36.))
    .children((!needs.is_empty()).then(|| count(needs.len(), cx)));
    let bots = workbench.bots.iter().map(|bot| {
        let waits = needs.iter().any(|need| need.concerns(bot.id, workbench));
        let presence = workbench.presence(bot, now);
        let name = format!("{}, {}", l.bot(bot), l.presence(presence));
        // The sign stands beside the portrait and never on it.
        let state = Sign::of(presence).map(|it| sign(it, pt(11.), cx));
        let picture = div()
            .h_flex()
            .gap(pt(3.))
            .child(portrait(bot.portrait, pt(26.)))
            .child(div().w(pt(11.)).children(state));
        stop(Place::Bot(bot.id), name.into(), picture.into_any_element())
            .w(pt(46.))
            .h(pt(38.))
            .children((waits && presence != Presence::NeedsYou).then(|| dot(cx)))
    });
    base::Tabs::new("rail")
        .axis(Axis::Vertical)
        .v_flex()
        .flex_none()
        .w(pt(WIDTH))
        .h_full()
        .items_center()
        .pt(pt(4.))
        .pb(pt(8.))
        .gap(pt(6.))
        .child(inbox)
        .child(
            div()
                .id("bots")
                .v_flex()
                .items_center()
                .w_full()
                .min_h_0()
                .gap(pt(4.))
                .overflow_y_scroll()
                .children(bots)
                .child(new_bot(
                    stop(
                        Place::Page(Page::NewBot),
                        l.page(Page::NewBot).into(),
                        Icon::Add.regular().into_any_element(),
                    ),
                    cx,
                )),
        )
        .child(div().flex_1())
        .child(page(Page::Messages, Icon::Messages))
        .child(page(Page::Automations, Icon::Automations))
        .child(page(Page::Projects, Icon::Projects))
}

fn stop(
    desk: &Entity<Desk>,
    place: Place,
    name: SharedString,
    content: AnyElement,
    cx: &App,
) -> base::Tab {
    let l = cx.language();
    let p = cx.palette();
    let selected = match (desk.read(cx).place(), place) {
        (Place::Page(Page::Profile(shown)), Place::Bot(bot)) => shown == bot,
        (Place::Page(Page::Inbox | Page::Overview), Place::Inbox) => true,
        (here, place) => here == place,
    };
    let desk = desk.clone();
    let id = match place {
        Place::Inbox => "inbox".into(),
        Place::Bot(bot) => ElementId::Uuid(bot.into()),
        Place::Page(page) => ElementId::Name(l.page(page).into()),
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
        .rounded(radius::CARD)
        .text_color(if selected { p.ink } else { p.soft })
        .map(|stop| match selected {
            true => stop.bg(p.card),
            false => stop.hover(|stop| stop.bg(p.hover)),
        })
        .child(content)
}

fn new_bot(stop: base::Tab, cx: &App) -> base::Tab {
    let p = cx.palette();
    stop.size(pt(30.))
        .my(pt(4.))
        .border_1()
        .border_color(p.strong_line)
}

/// Says without a number that a bot needs the user.
fn dot(cx: &App) -> impl IntoElement {
    let p = cx.palette();
    div()
        .absolute()
        .top(pt(3.))
        .right(pt(3.))
        .size(pt(8.))
        .rounded_full()
        .border_2()
        .border_color(p.ground)
        .bg(p.coral.text)
}

fn count(needs: usize, cx: &App) -> impl IntoElement {
    let gap =
        BoxShadow::new(px(0.), px(0.), cx.palette().ground.into()).spread_radius(cx.pixels(pt(3.)));
    count_badge(needs, cx)
        .absolute()
        .bottom(pt(-2.))
        .right(pt(-3.))
        .shadow(vec![gap])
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
