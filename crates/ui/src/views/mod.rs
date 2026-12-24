//! What the window frames. Every view has a file of its own whose `open` builds it, and only
//! that file changes when the view does.
//!
//! A view is built once and usually lives until the user leaves it. It reads what mia knows from the
//! `Desk` it is given, observes it, and sends commands through it.

mod automations;
mod browser;
mod changes;
mod items;
pub mod messages;
mod new_bot;
pub mod new_item;
pub mod new_session;
mod profile;
mod projects;
mod session;
pub mod settings;

pub use session::SessionView;

use gpui_kit::{prelude::*, *};
use mia_domain::{BotId, Session, SessionId, Workbench};
use uuid::Uuid;

use crate::{
    ActiveLanguage as _, ActivePalette as _, Language, Measures as _, empty_state, pt,
    window::{
        MEDIUM,
        desk::{Desk, Page, Panel},
    },
};

/// Sets up the keys that work in one view only.
pub fn init(cx: &mut App) {
    changes::init(cx);
}

/// Opens the pages. Each takes all the room beside the rail.
#[derive(Default)]
pub struct Pages {
    /// The new bot that the user has begun to describe. It waits while they look elsewhere.
    new_bot: Option<(BotId, AnyView)>,
    /// What the user has changed there and not saved yet waits too.
    automations: Option<AnyView>,
    /// So do words that they have not sent yet.
    messages: Option<AnyView>,
}

impl Pages {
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

/// A session fills its part of the stage, between its tab and its status line.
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
        Panel::Changes => changes::open(desk, window, cx),
        Panel::Browser => browser::open(desk, window, cx),
        Panel::Items => items::open(desk, window, cx),
        Panel::Profile => profile::open(desk, window, cx),
    }
}

/// The panel that holds something the user should see now, if there is one. The side panel
/// opens itself for it.
pub fn panel_that_matters(workbench: &Workbench, session: &Session) -> Option<Panel> {
    let item = items::matters(workbench, session).then_some(Panel::Items);
    item.or_else(|| session.is_undecided().then_some(Panel::Changes))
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

/// Says that a part of mia is still missing.
struct Missing(fn(Language) -> &'static str);

impl Missing {
    fn open(title: fn(Language) -> &'static str, cx: &mut App) -> AnyView {
        cx.new(|_| Self(title)).into()
    }
}

impl Render for Missing {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let hint = l.pick(
            "This part of mia is not built yet.",
            "mia 的这一部分还没做好。",
        );
        empty_state((self.0)(l), hint, cx).size_full()
    }
}
