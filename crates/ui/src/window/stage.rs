//! The open sessions: their tabs, the current one or up to four at once, and how each stands.

use std::collections::HashMap;

use gpui_kit::{
    component::{Selectable as _, StyledExt as _, tooltip::Tooltip},
    prelude::*,
    *,
};
use jiff::Timestamp;
use mia_domain::{Mode, Presence, Profile, Session, SessionId, SessionState};

use super::{desk::Desk, entries, keys::Shortcut, status::Status};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Icon, Language, STRONG, SessionTab, Sign,
    TextSize as _, choice, empty_state, height, icon_button, pt, session_tabs, sign,
    views::{self, SessionView},
};

pub struct Stage {
    desk: Entity<Desk>,
    /// Kept while a session is open, so that it is found as it was left.
    views: HashMap<SessionId, Entity<SessionView>>,
    tabs: ScrollHandle,
    /// The current session, as it is shown.
    current: Option<(SessionId, Mode)>,
    /// That has changed, and the keyboard has yet to follow the user there.
    has_moved: bool,
    status: Entity<Status>,
    /// Where the keyboard goes in the tab row.
    head: FocusHandle,
}

impl Stage {
    /// `head` gets the keyboard for the tab row.
    pub fn new(desk: &Entity<Desk>, head: FocusHandle, cx: &mut Context<Self>) -> Self {
        cx.observe(desk, |stage, desk, cx| {
            let open: Vec<_> = desk.read(cx).tabs().map(|session| session.id).collect();
            stage.views.retain(|session, _| open.contains(session));
            stage.reveal(cx);
            cx.notify();
        })
        .detach();
        let mut stage = Self {
            desk: desk.clone(),
            views: HashMap::new(),
            tabs: ScrollHandle::new(),
            current: None,
            has_moved: false,
            head,
            status: cx.new(|cx| Status::new(desk, cx)),
        };
        stage.reveal(cx);
        stage
    }

    /// Brings the tab of another current session into sight.
    fn reveal(&mut self, cx: &App) {
        let desk = self.desk.read(cx);
        let current = desk.current().map(|session| (session.id, session.mode));
        if current != self.current {
            self.current = current;
            self.has_moved = true;
            let shown = current.map(|(session, _)| session);
            if let Some(nth) = desk.tabs().position(|session| Some(session.id) == shown) {
                self.tabs.scroll_to_item(nth);
            }
        }
    }

    /// Gives the keyboard to the current session. False if there is none.
    pub fn take_focus(&self, cx: &mut App) -> bool {
        let view = (self.current).and_then(|(session, _)| self.views.get(&session));
        if let Some(view) = view {
            view.update(cx, SessionView::take_focus);
        }
        view.is_some()
    }

    fn view(
        &mut self,
        session: SessionId,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<SessionView> {
        let desk = &self.desk;
        let open = || views::session(session, desk, window, cx);
        self.views.entry(session).or_insert_with(open).clone()
    }

    /// 36 points high, like the head of the side panel beside it.
    fn head(&self, current: &Session, cx: &App) -> impl IntoElement + use<> {
        let l = cx.language();
        let p = cx.palette();
        let state = self.desk.read(cx);
        let workbench = state.workbench();
        let ids: Vec<_> = state.tabs().map(|session| session.id).collect();
        let selected = ids.iter().position(|id| state.is_current(*id));
        let tabs = state.tabs().map(|session| SessionTab {
            picture: match Sign::of(Presence::of(&session.state, Timestamp::now())) {
                Some(state) => sign(state, pt(14.), cx),
                None => entries::picture(session, workbench, pt(17.), cx),
            },
            title: l.session(session, workbench).into(),
        });
        let (select, close) = {
            let (desk, ids) = (self.desk.clone(), ids.clone());
            let on = move |act: fn(&mut Desk, SessionId, &mut Context<Desk>)| {
                let (desk, ids) = (desk.clone(), ids.clone());
                move |nth: usize, _: &mut Window, cx: &mut App| {
                    desk.update(cx, |desk, cx| act(desk, ids[nth], cx));
                }
            };
            (on(Desk::open), on(Desk::close))
        };
        let tabs = session_tabs(
            "sessions",
            tabs,
            selected.unwrap_or(usize::MAX),
            select,
            close,
            &self.tabs,
            cx,
        );
        let act = |act: fn(&mut Desk, &mut Context<Desk>)| {
            let desk = self.desk.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| desk.update(cx, act)
        };
        let fades = self.fades(cx);
        let tabs = div()
            .relative()
            .flex()
            .flex_1()
            .min_w_0()
            .child(tabs.flex_1().min_w_0())
            .children(fades);
        let desk = self.desk.clone();
        let mode = choice(
            "mode",
            [l.mode(Mode::Chat), l.mode(Mode::Terminal)],
            match current.mode {
                Mode::Chat => 0,
                Mode::Terminal => 1,
            },
            move |nth, _, cx| {
                let mode = [Mode::Chat, Mode::Terminal][nth];
                desk.update(cx, |desk, cx| desk.switch_mode(mode, cx));
            },
            cx,
        );
        let agents = state.agents().read(cx);
        let obstacle = l.cannot_switch(current, agents.profile(&current.agent.agent));
        let mode = div().id("switch").flex_none().child(mode);
        let mode = match obstacle {
            // It can be pressed all the same, and says then why nothing happens.
            Some(why) => (mode.opacity(0.6))
                .tooltip(move |window, cx| Tooltip::new(why.clone()).build(window, cx)),
            None => mode,
        };
        div()
            .track_focus(&self.head)
            .h_flex()
            .flex_none()
            .h(height::HEADER)
            .gap(pt(6.))
            .px(pt(8.))
            .border_b_1()
            .border_color(p.line)
            .child(tabs)
            .child(mode)
            .children((ids.len() > 1).then(|| {
                icon_button(
                    "grid",
                    Icon::Overview,
                    l.pick("Watch up to four at once", "同时看最多四个"),
                )
                .selected(state.is_grid())
                .on_click(act(Desk::toggle_grid))
            }))
            .child(
                icon_button("side", Icon::SidePane, l.pick("Side panel", "侧栏"))
                    .selected(state.side().is_some())
                    .on_click(act(Desk::toggle_side)),
            )
    }

    /// Show that the tab row goes on where it is cut off.
    fn fades(&self, cx: &App) -> impl Iterator<Item = Div> + use<> {
        let pane = cx.palette().pane;
        let hidden_before = -self.tabs.offset().x;
        let hidden_after = self.tabs.max_offset().x - hidden_before;
        let fade = |angle| {
            let from = linear_color_stop(pane.alpha(0.), 0.);
            let gradient = linear_gradient(angle, from, linear_color_stop(pane, 1.));
            div().absolute().top_0().bottom_0().w(pt(22.)).bg(gradient)
        };
        [
            (hidden_before > px(1.)).then(|| fade(270.).left_0()),
            (hidden_after > px(1.)).then(|| fade(90.).right_0()),
        ]
        .into_iter()
        .flatten()
    }

    /// One of several sessions in the grid. A press anywhere in it makes it the current one.
    fn tile(
        &mut self,
        session: SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let l = cx.language();
        let p = cx.palette();
        let view = self.view(session, window, cx);
        let state = self.desk.read(cx);
        let current = state.is_current(session);
        let title = state
            .workbench()
            .session(session)
            .map(|session| l.session(session, state.workbench()));
        let desk = self.desk.clone();
        div()
            .id(ElementId::Uuid(session.into()))
            .role(Role::Group)
            .aria_label(title.clone().unwrap_or_default())
            .test_support()
            .v_flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .capture_any_mouse_down(move |_, _, cx| {
                desk.update(cx, |desk, cx| {
                    if !desk.is_current(session) {
                        desk.open(session, cx);
                    }
                });
            })
            .child(
                div()
                    .h_flex()
                    .flex_none()
                    .h(height::SMALL)
                    .px(pt(12.))
                    .gap(pt(6.))
                    .label()
                    .font_weight(STRONG)
                    .text_color(if current { p.ink } else { p.faint })
                    .when(current, |head| head.bg(p.hover))
                    .child(div().truncate().children(title)),
            )
            .child(div().flex_1().min_h_0().child(view))
    }
}

impl Render for Stage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let p = cx.palette();
        let watched: Vec<_> = (self.desk.read(cx).watched().iter())
            .map(|session| session.id)
            .collect();
        let content = match watched[..] {
            [] => empty_state(
                l.pick("No session open", "没有打开的会话"),
                match self.desk.read(cx).keys(Shortcut::Search).first() {
                    Some(keys) => l.pick_or_search(&keys.to_string()).into(),
                    None => SharedString::from(l.pick_session()),
                },
                cx,
            )
            .size_full()
            .into_any_element(),
            [session] => self.view(session, window, cx).into_any_element(),
            _ => {
                let mut rows = div().v_flex().size_full();
                for (nth, row) in watched.chunks(2).enumerate() {
                    let mut tiles = div().flex().flex_1().min_h_0();
                    if nth > 0 {
                        tiles = tiles.border_t_1().border_color(p.line);
                    }
                    for (nth, session) in row.iter().enumerate() {
                        if nth > 0 {
                            tiles = tiles.child(div().w(pt(1.)).h_full().bg(p.line));
                        }
                        tiles = tiles.child(self.tile(*session, window, cx));
                    }
                    rows = rows.child(tiles);
                }
                rows.into_any_element()
            }
        };
        // Whoever walks along the tabs with the keyboard stays there.
        let walks = window.last_input_was_keyboard() && self.head.contains_focused(window, cx);
        if std::mem::take(&mut self.has_moved) && !walks {
            self.take_focus(cx);
        }
        let state = self.desk.read(cx);
        let current = state.current();
        let head = current.map(|session| self.head(session, cx));
        let status = current.is_some().then(|| self.status.clone());
        div()
            .id("stage")
            .role(Role::Region)
            .aria_label(l.pick("Open sessions", "打开的会话"))
            .test_support()
            .v_flex()
            .size_full()
            .children(head)
            .child(div().flex_1().min_h_0().child(content))
            .children(status)
    }
}

impl Language {
    /// Why the session cannot go on in its other mode now.
    fn cannot_switch(self, session: &Session, agent: Option<&Profile>) -> Option<SharedString> {
        let is_missing = |agent: &&Profile| agent.capabilities(session.mode.other()).is_none();
        if let Some(agent) = agent.filter(is_missing) {
            let name = &agent.name;
            return Some(match self {
                Self::English => format!("{name} has only this mode").into(),
                Self::Chinese => format!("{name} 只有这一种模式").into(),
            });
        }
        let why = match session.state {
            SessionState::Unknown | SessionState::Unresponsive => self.pick(
                "The agent gives no signal, and may be at work. End it to switch",
                "agent 没有报告状态，可能正在工作。结束它之后才能切换",
            ),
            _ if session.state.is_running() => self.pick(
                "The agent is at work. You can switch when it is done",
                "agent 正在工作，做完之后才能切换",
            ),
            _ => return None,
        };
        Some(why.into())
    }
}
