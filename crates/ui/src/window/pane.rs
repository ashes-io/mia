//! What belongs to one pane besides what it shows: its header, the question what to show, and
//! how it looks while it is dragged.

use std::cmp::Reverse;

use gpui_kit::{
    component::{ActiveTheme as _, Selectable as _, StyledExt as _, tooltip::Tooltip},
    prelude::*,
    *,
};
use jiff::Timestamp;
use mia_domain::{
    Mode, PageId, Presence, Profile, Role as SessionRole, Session, SessionId, SessionState,
};
use serde::{Deserialize, Serialize};

use super::{
    desk::Desk,
    entries,
    frame::{column_button, window_buttons},
    panes::{Edge, PaneId, Panes, Target},
    words::joined,
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Called, Icon, Language, Measures as _, PLAIN, Sign,
    Surfaces as _, TextSize as _, button, choice, height, icon_button, pt, sign, spoken,
    views::new_session,
};

/// From this width on, in points, there is room for the choice between Chat and Terminal.
const ROOM_FOR_MODES: f32 = 380.;
/// From this width on there is room for words beside the sign, and for the side panel's button.
const ROOM_FOR_WORDS: f32 = 560.;

/// More than anyone reads through; the search finds the rest.
const OFFERED: usize = 40;

/// What a pane can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Content {
    Session(SessionId),
    /// One of the pages that a session has in the browser.
    Page(SessionId, PageId),
}

impl Content {
    /// The session it is, or belongs to.
    pub fn session(self) -> SessionId {
        match self {
            Self::Session(session) | Self::Page(session, _) => session,
        }
    }
}

impl From<SessionId> for Content {
    fn from(session: SessionId) -> Self {
        Self::Session(session)
    }
}

/// What the user holds with the mouse, to put it somewhere in the content area.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Held {
    Pane(PaneId),
    /// Something from beside the content area, which may have a pane already.
    Content(Content),
}

impl Held {
    pub fn put(self, panes: &mut Panes<Content>, target: Target) {
        match self {
            Self::Pane(pane) => panes.move_pane(pane, target),
            Self::Content(content) => panes.bring(content, target),
        }
    }
}

/// What the header of a pane has to know about its place.
#[derive(Clone, Copy, Debug)]
pub struct Seat {
    /// In points.
    pub width: f32,
    /// Whether the pointer is over the pane.
    pub is_pointed: bool,
    /// Whether it is at the upper left corner of the content area, where a side column that is
    /// folded away is brought back.
    pub is_first: bool,
    /// Whether it is at the upper right corner of the window, where the buttons of that are.
    pub is_last: bool,
}

/// The header of a pane. It has all buttons if the pane is active or the pointer is over it.
pub fn header(desk: &Entity<Desk>, pane: PaneId, seat: Seat, cx: &App) -> Div {
    let Seat {
        width, is_pointed, ..
    } = seat;
    let l = cx.language();
    let state = desk.read(cx);
    let panes = state.panes();
    let content = panes.shown(pane).copied();
    let is_active = panes.active() == pane;
    let session = content.and_then(|content| state.workbench().session(content.session()));
    let modes = session
        .filter(|session| content == Some(session.id.into()) && width >= ROOM_FOR_MODES)
        .map(|session| modes(desk, session, cx));
    let column = seat.is_first.then(|| column_button(desk, cx)).flatten();
    // What asks what to show, though there is nothing else, says so below.
    let has_name = content.is_some() || !panes.is_alone();
    let head = head()
        .children(column)
        .child(match has_name {
            true => name(content, state, cx),
            false => div().flex_1(),
        })
        .children(session.and_then(|it| standing(it, width >= ROOM_FOR_WORDS, cx)))
        .children(modes);
    let arrange = |change: fn(&mut Panes<Content>, PaneId)| {
        let desk = desk.clone();
        move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            desk.update(cx, |desk, cx| {
                desk.arrange(|panes, _| change(panes, pane), cx);
            });
        }
    };
    let divide = icon_button("divide", Icon::SplitRight, l.divide()).on_click({
        let desk = desk.clone();
        move |event, _, cx| {
            let edges = match event.modifiers().shift {
                true => [Edge::Bottom, Edge::Right],
                false => [Edge::Right, Edge::Bottom],
            };
            desk.update(cx, |desk, cx| desk.divide(pane, edges, cx));
        }
    });
    let side = || {
        let desk = desk.clone();
        icon_button("side-panel", Icon::SidePane, l.side_panel())
            .selected(state.side().is_some())
            .on_click(move |_, _, cx| desk.update(cx, Desk::toggle_side))
    };
    let buttons = div().h_flex().flex_none().gap(pt(2.));
    let buttons = if panes.is_alone() {
        let side = session.is_some().then(side);
        buttons.children(side).child(divide)
    } else if is_active || is_pointed {
        let (icon, words) = match panes.is_filled() {
            true => (Icon::Shrink, l.back_to_its_place()),
            false => (Icon::Enlarge, l.fill_the_area()),
        };
        let fill = icon_button("fill", icon, words).on_click(arrange(|panes, pane| {
            panes.activate(pane);
            panes.toggle_filled();
        }));
        let close =
            icon_button("close", Icon::Close, l.close_pane()).on_click(arrange(Panes::close));
        let has_side = is_active && session.is_some() && width >= ROOM_FOR_WORDS;
        let side = has_side.then(side);
        buttons
            .children(side)
            .child(divide)
            .child(fill)
            .child(close)
    } else {
        let more = icon_button("more", Icon::More, l.go_to_pane());
        buttons.child(more.on_click(arrange(Panes::activate)))
    };
    let of_window = seat.is_last.then(|| window_buttons(desk));
    head.when(seat.is_last, |head| head.pr_0())
        .child(buttons)
        .children(of_window)
}

fn head() -> Div {
    div()
        .h_flex()
        .flex_none()
        .w_full()
        .h(height::HEADER)
        .gap(pt(8.))
        .pl(pt(12.))
        .pr(pt(8.))
}

/// What the content of a pane is called.
pub fn title_of(content: Option<Content>, desk: &Desk, cx: &App) -> Called {
    let l = cx.language();
    let name = match content {
        Some(Content::Session(session)) => {
            let session = desk.workbench().session(session);
            session.map(|session| Called::session(session, desk.workbench(), l))
        }
        Some(Content::Page(_, page)) => {
            let found = desk.web().read(cx).find(page);
            found.map(|(_, page)| l.page_name(page).into())
        }
        None => None,
    };
    name.unwrap_or_else(|| l.new_pane().into())
}

/// Whose it is, what the content of a pane is called and whom it belongs to.
fn name(content: Option<Content>, desk: &Desk, cx: &App) -> Div {
    let l = cx.language();
    let p = cx.palette();
    let workbench = desk.workbench();
    let session = content.and_then(|content| workbench.session(content.session()));
    let whose = session.map(|session| {
        let whose = match content {
            Some(Content::Page(..)) => l.session(session, workbench),
            _ => whose(session, desk, cx),
        };
        let whose = div().min_w_0().ml(pt(8.)).truncate().child(whose);
        whose.detail().font_weight(PLAIN).text_color(p.faint)
    });
    div()
        .h_flex()
        .flex_1()
        .min_w_0()
        .gap(pt(8.))
        .children(session.map(|session| entries::picture(session, workbench, pt(20.), cx)))
        .child(
            title_of(content, desk, cx)
                .drawn(p.soft)
                .flex_1()
                .pane_title()
                .children(whose),
        )
}

/// The bot, the project and the agent that a session belongs to. The Home of a bot has the bot in
/// its name.
fn whose(session: &Session, desk: &Desk, cx: &App) -> String {
    let l = cx.language();
    let workbench = desk.workbench();
    let agent = &session.agent.agent;
    let profile = desk.agents().read(cx).profile(agent);
    let agent = profile.map_or(&agent.0, |profile| &profile.name).clone();
    let bot = session.bot().and_then(|bot| workbench.bot(bot));
    match session.role {
        SessionRole::Home(space) => {
            let project = workbench.project_name(space.project);
            project.unwrap_or_else(|| l.no_project().into())
        }
        _ => {
            let bot = bot.map(|bot| l.bot(bot));
            let project = workbench.project_name(session.project);
            joined([bot, project, Some(agent)].into_iter().flatten())
        }
    }
}

/// The sign of its state, with the word for it where there is room.
fn standing(session: &Session, has_room: bool, cx: &App) -> Option<Div> {
    let now = Timestamp::now();
    let state = Sign::of(Presence::of(&session.state, now))?;
    let words = cx.language().doing(&session.state, now);
    let p = cx.palette();
    let color = match state {
        Sign::NeedsYou => p.coral.text,
        _ => p.soft,
    };
    let word = has_room.then(|| {
        div()
            .max_w(pt(180.))
            .truncate()
            .detail()
            .text_color(color)
            .child(words)
    });
    Some(
        div()
            .h_flex()
            .flex_none()
            .gap(pt(6.))
            .child(sign(state, pt(13.), cx))
            .children(word),
    )
}

fn modes(desk: &Entity<Desk>, session: &Session, cx: &App) -> impl IntoElement + use<> {
    let l = cx.language();
    let chosen = match session.mode {
        Mode::Chat => 0,
        Mode::Terminal => 1,
    };
    let (id, words) = (
        session.id,
        [Mode::Chat, Mode::Terminal].map(|it| l.mode(it)),
    );
    let choose = {
        let desk = desk.clone();
        move |nth, _: &mut Window, cx: &mut App| {
            let mode = [Mode::Chat, Mode::Terminal][nth];
            desk.update(cx, |desk, cx| desk.switch_mode(id, mode, cx));
        }
    };
    let choice = choice("mode", words, chosen, choose, cx);
    let modes = div().id("switch").flex_none().child(choice);
    let agents = desk.read(cx).agents().read(cx);
    match l.cannot_switch(session, agents.profile(&session.agent.agent)) {
        // It can be pressed all the same, and says then why nothing happens.
        Some(why) => (modes.opacity(0.6))
            .tooltip(move |window, cx| Tooltip::new(why.clone()).build(window, cx)),
        None => modes,
    }
}

/// Asks what a pane should show. Sessions that need the user come first, then those at work.
pub fn chooser(desk: &Entity<Desk>, pane: PaneId, cx: &App) -> impl IntoElement + use<> {
    let l = cx.language();
    let state = desk.read(cx);
    let now = Timestamp::now();
    let sessions = state.workbench().sessions.iter();
    let mut sessions: Vec<_> = sessions
        .filter(|session| state.panes().pane_of(&session.id.into()).is_none())
        .collect();
    sessions.sort_by_key(|session| {
        let needs_user = session.state.needs_user(now);
        let is_running = session.state.is_running();
        (!needs_user, !is_running, Reverse(session.since))
    });
    let rows = sessions.into_iter().take(OFFERED).filter_map(|session| {
        let (desk, session) = (desk.clone(), session.id);
        let show = {
            let desk = desk.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                desk.update(cx, |desk, cx| {
                    desk.arrange(
                        |panes, _| panes.bring(session.into(), Target::Into(pane)),
                        cx,
                    );
                });
            }
        };
        entries::session_that(&desk, session, show, cx)
    });
    let rows: Vec<_> = rows.collect();
    let question = match rows.is_empty() {
        true => l.no_other_session(),
        false => l.what_to_show(),
    };
    let new = {
        let desk = desk.clone();
        button("new", l.new_session_dialog())
            .on_click(move |_, window, cx| new_session::open(&desk, window, cx))
    };
    div()
        .id("chooser")
        .v_flex()
        .size_full()
        .overflow_y_scroll()
        .px(pt(8.))
        .pb(pt(12.))
        .gap(pt(2.))
        .child(
            div()
                .h_flex()
                .flex_none()
                .px(pt(8.))
                .pb(pt(8.))
                .justify_between()
                .child(spoken(question).title())
                .child(new),
        )
        .children(rows.into_iter().map(|row| div().flex_none().child(row)))
}

/// What floats under the pointer while something is dragged.
pub struct Ghost {
    desk: Entity<Desk>,
    content: Option<Content>,
    /// The content as it goes on, if it was seen before.
    view: Option<Seen>,
    /// So far to the left of the pointer the user has taken hold of it.
    grip: Pixels,
}

/// The view of something, and the size it has on screen. It keeps that size while it is dragged,
/// so that no program and no page is laid out anew for it.
#[derive(Clone)]
pub struct Seen {
    pub view: AnyView,
    pub size: Size<Pixels>,
}

impl Ghost {
    pub fn new(
        desk: &Entity<Desk>,
        content: Option<Content>,
        view: Option<Seen>,
        grip: Pixels,
        cx: &mut App,
    ) -> Entity<Self> {
        let desk = desk.clone();
        cx.new(|_| Self {
            desk,
            content,
            view,
            grip,
        })
    }
}

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        const WIDTH: f32 = 320.;
        let state = self.desk.read(cx);
        let session = self.content.map(Content::session);
        let session = session.and_then(|session| state.workbench().session(session));
        let sign = session.and_then(|session| standing(session, false, cx));
        let view = self.view.clone().map(|Seen { view, size }| {
            let view = div().w(size.width).h(size.height).child(view);
            div().h(pt(200.)).overflow_hidden().child(view)
        });
        // It stays under the pointer, however far to the right the user has taken hold of it.
        let shift = (self.grip - cx.pixels(pt(WIDTH - 60.))).max(px(0.));
        div().pl(shift).child(
            div()
                .v_flex()
                .w(pt(WIDTH))
                .floating(cx)
                .overflow_hidden()
                // It lies outside of the window's content, and so gets none of its style.
                .font_family(cx.theme().font_family.clone())
                .font_weight(PLAIN)
                .text_color(cx.palette().ink)
                .list()
                .child(head().child(name(self.content, state, cx)).children(sign))
                .children(view),
        )
    }
}

impl Language {
    /// Why the session cannot go on in its other mode now.
    fn cannot_switch(self, session: &Session, agent: Option<&Profile>) -> Option<SharedString> {
        let is_missing = |agent: &&Profile| agent.capabilities(session.mode.other()).is_none();
        if let Some(agent) = agent.filter(is_missing) {
            return Some(self.only_this_mode(&agent.name).into());
        }
        let why = match session.state {
            SessionState::Unknown | SessionState::Unresponsive => self.no_switch_without_signal(),
            _ if session.state.is_running() => self.no_switch_at_work(),
            _ => return None,
        };
        Some(why.into())
    }
}
