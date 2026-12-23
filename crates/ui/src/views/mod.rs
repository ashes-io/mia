//! What the window frames. Every view has a file of its own whose `open` builds it, and only
//! that file changes when the view does.
//!
//! A view is built once and lives until the user leaves it. It reads what mia knows from the
//! `Desk` it is given, observes it, and sends commands through it.

mod automations;
mod browser;
mod changes;
mod items;
mod messages;
mod new_bot;
mod profile;
mod projects;
mod session;
pub mod settings;

use gpui_kit::{prelude::*, *};
use mia_domain::{Session, SessionId, Workbench};

use crate::{
    ActiveLanguage as _, Language, empty_state,
    window::desk::{Desk, Page, Panel},
};

/// A page takes all the room beside the rail.
pub fn page(page: Page, desk: &Entity<Desk>, window: &mut Window, cx: &mut App) -> AnyView {
    match page {
        Page::NewBot => new_bot::open(desk, window, cx),
        Page::Messages => messages::open(desk, window, cx),
        Page::Automations => automations::open(desk, window, cx),
        Page::Projects => projects::open(desk, window, cx),
        Page::Settings => settings::open(desk, window, cx),
    }
}

/// A session fills its part of the stage, between its tab and its status line.
pub fn session(
    session: SessionId,
    desk: &Entity<Desk>,
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    session::open(session, desk, window, cx)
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
    items::matters(workbench, session).then_some(Panel::Items)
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
