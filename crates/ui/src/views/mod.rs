//! What the window frames. Every view has a file of its own whose `open` builds it, and only
//! that file changes when the view does.
//!
//! A view is built once and usually lives until the user leaves it. It reads what mia knows from the
//! `Desk` it is given, observes it, and sends commands through it.

mod automations;
mod bot_items;
mod browser;
mod changes;
mod files;
mod inbox;
mod items;
pub mod messages;
mod mission;
mod mission_panel;
mod new_bot;
pub mod new_item;
pub mod new_session;
pub mod overview;
mod page;
mod profile;
mod projects;
mod session;
pub mod settings;
mod start;

pub use browser::notes;
pub use mission::MissionView;
pub(crate) use mission_panel::open_keep_workflow_dialog;
pub use page::PageView;
pub use session::SessionView;

use gpui_kit::{component::StyledExt as _, prelude::*, *};
use mia_domain::{BotId, Session, SessionId};
use uuid::Uuid;

use crate::{
    ActivePalette as _, Measures as _, form_name, pt,
    window::{
        MEDIUM, PageHeader,
        desk::{Desk, Page, Panel},
    },
};

/// Sets up the keys that work in one view only.
pub fn init(cx: &mut App) {
    changes::init(cx);
    page::init(cx);
}

/// Opens the pages. Each takes the place of the panes.
#[derive(Default)]
pub struct Pages {
    /// The new bot that the user has begun to describe. It waits while they look elsewhere.
    new_bot: Option<(BotId, AnyView)>,
    /// What the user has changed there and not saved yet waits too.
    automations: Option<AnyView>,
    /// So do words that they have not sent yet.
    messages: Option<AnyView>,
    start: Option<AnyView>,
}

impl Pages {
    /// What there is while nothing is open.
    pub fn start(&mut self, desk: &Entity<Desk>, window: &mut Window, cx: &mut App) -> AnyView {
        let open = || start::open(desk, window, cx);
        self.start.get_or_insert_with(open).clone()
    }

    pub fn open(
        &mut self,
        page: Page,
        desk: &Entity<Desk>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyView {
        match page {
            Page::NewBot => {
                let is_there = |id| desk.read(cx).workbench().bot(id).is_some();
                self.new_bot.take_if(|(id, _)| is_there(*id));
                let begin = || {
                    let id = Uuid::now_v7().into();
                    (id, new_bot::open(id, desk, window, cx))
                };
                self.new_bot.get_or_insert_with(begin).1.clone()
            }
            Page::Inbox => inbox::open(desk, cx),
            Page::Overview => overview::open(desk, cx),
            Page::Messages => {
                let open = || messages::open(desk, window, cx);
                self.messages.get_or_insert_with(open).clone()
            }
            Page::Automations => {
                let open = || automations::open(desk, window, cx);
                self.automations.get_or_insert_with(open).clone()
            }
            Page::Projects => projects::open(desk, window, cx),
            Page::Settings => settings::open(desk, window, cx),
            Page::Profile(bot) => profile::page(bot, desk, window, cx),
        }
    }
}

/// A session fills its part of the stage, below its tab.
pub fn session(
    session: SessionId,
    desk: &Entity<Desk>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<SessionView> {
    cx.new(|cx| SessionView::new(session, desk, window, cx))
}

/// A panel is about whichever session is the current one.
pub fn panel(panel: Panel, desk: &Entity<Desk>, window: &mut Window, cx: &mut App) -> AnyView {
    match panel {
        Panel::Items => items::open(desk, window, cx),
        Panel::Brief | Panel::Script => mission_panel::open(desk, window, cx),
        Panel::Changes => changes::open(desk, window, cx),
        Panel::Files => files::open(desk, window, cx),
        Panel::Browser => browser::open(desk, window, cx),
    }
}

/// The panel that holds something the user should see now, if there is one. The side panel
/// opens itself for it.
pub fn panel_that_matters(session: &Session, desk: &Desk, cx: &App) -> Option<Panel> {
    let web = desk.web().read(cx);
    if items::matters(desk.workbench(), session) {
        Some(Panel::Items)
    } else if session.is_undecided() {
        Some(Panel::Changes)
    } else if !web.pages(session.id).is_empty() {
        Some(Panel::Browser)
    } else {
        None
    }
}

/// Whether there is room for a list and one entry of it side by side.
fn has_room_for_both(window: &Window, cx: &App) -> bool {
    cx.points(window.viewport_size().width) >= MEDIUM
}

/// A list with the entry of it that is open, or whichever of the two is there.
fn side_by_side(
    list: Option<impl IntoElement>,
    entry: Option<impl IntoElement>,
    cx: &App,
) -> impl IntoElement {
    let line = cx.palette().line;
    let list = list.map(|list| {
        let place = match &entry {
            Some(_) => div()
                .flex_none()
                .w(pt(256.))
                .border_r_1()
                .border_color(line),
            None => div().flex_1().min_w_0(),
        };
        place.child(list)
    });
    div()
        .flex()
        .size_full()
        .children(list)
        .children(entry.map(|entry| div().flex_1().min_w_0().child(entry)))
}

/// A page: its header, which stays, and what is below it, which scrolls.
fn page(id: &'static str, head: impl IntoElement, below: Div) -> Div {
    let below = below.v_flex().flex_none().px(pt(16.)).pb(pt(16.));
    div().v_flex().size_full().child(head).child(
        div()
            .id(id)
            .v_flex()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(below),
    )
}

/// The top of a page: its name, and beside it how things stand there.
fn head(
    name: impl Into<SharedString>,
    how: impl Into<SharedString>,
    desk: &Entity<Desk>,
) -> PageHeader {
    PageHeader::new(desk, name).about(how)
}

/// A part of a page: its name and what it is about, with what can be done there at the end.
fn section(
    name: impl Into<SharedString>,
    about: &'static str,
    buttons: Option<impl IntoElement>,
    cx: &App,
) -> Div {
    let name = form_name(name, Some(about), cx);
    let head = div()
        .flex()
        .flex_wrap()
        .items_end()
        .gap(pt(8.))
        .child(name.flex_basis(pt(184.)).flex_grow(1.).min_w_0())
        .children(buttons);
    div().v_flex().gap(pt(8.)).child(head)
}

/// Cards beside each other, all of the same width: as many as fit, but never more than `most`.
fn beside_each_other<T: Styled + IntoElement>(
    cards: impl IntoIterator<Item = T>,
    narrowest: Rems,
    most: usize,
) -> Div {
    const GAP: Rems = pt(12.);

    // One more than there may be would not fit.
    let share = relative(1. / (most as f32 + 0.5));
    let placed = |card: T| {
        let card = card.flex_1().flex_basis(share).min_w(narrowest);
        // A gap between the lines would show below the last one, where only fillers are.
        card.mt(GAP).into_any_element()
    };
    // They take the room of those that the last line lacks.
    let fillers = (1..most).map(|_| div().flex_1().flex_basis(share).min_w(narrowest));
    div()
        .flex()
        .flex_wrap()
        .gap_x(GAP)
        .children(cards.into_iter().map(placed))
        .children(fillers)
}
