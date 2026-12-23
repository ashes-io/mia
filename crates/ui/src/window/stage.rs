//! The open sessions: their tabs, the current one or up to four at once, and how each stands.

use std::collections::HashMap;

use gpui_kit::{
    assets::IconName,
    component::{Icon, Selectable as _, StyledExt as _},
    prelude::*,
    *,
};
use mia_domain::{Mode, OptionValue, Session, SessionId, SessionState};

use super::{desk::Desk, entries, words::joined};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Language, SessionTab, TextSize as _, choice,
    empty_state, icon_button, session_tabs, spoken, views,
};

pub struct Stage {
    desk: Entity<Desk>,
    /// Kept while a session is open, so that it is found as it was left.
    views: HashMap<SessionId, AnyView>,
    tabs: ScrollHandle,
    current: Option<SessionId>,
}

impl Stage {
    pub fn new(desk: &Entity<Desk>, cx: &mut Context<Self>) -> Self {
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
        };
        stage.reveal(cx);
        stage
    }

    /// Brings the tab of another current session into sight.
    fn reveal(&mut self, cx: &App) {
        let desk = self.desk.read(cx);
        let current = desk.current().map(|session| session.id);
        if current != self.current {
            self.current = current;
            if let Some(nth) = desk.tabs().position(|session| Some(session.id) == current) {
                self.tabs.scroll_to_item(nth);
            }
        }
    }

    fn view(&mut self, session: SessionId, window: &mut Window, cx: &mut App) -> AnyView {
        let desk = &self.desk;
        let open = || views::session(session, desk, window, cx);
        self.views.entry(session).or_insert_with(open).clone()
    }

    /// 44 pixels high, like the head of the side panel beside it.
    fn head(&self, current: &Session, cx: &App) -> impl IntoElement + use<> {
        let l = cx.language();
        let p = cx.palette();
        let state = self.desk.read(cx);
        let workbench = state.workbench();
        let ids: Vec<_> = state.tabs().map(|session| session.id).collect();
        let selected = ids.iter().position(|id| state.is_current(*id));
        let tabs = state.tabs().map(|session| SessionTab {
            picture: entries::portrait(session, workbench, px(18.), cx),
            title: l.session(session, workbench),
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
        let desk = self.desk.clone();
        let mode = choice(
            "mode",
            [l.pick("Chat", "聊天"), l.pick("Terminal", "终端")],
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
        div()
            .h_flex()
            .flex_none()
            .h(px(44.))
            .gap(px(8.))
            .px(px(10.))
            .border_b_1()
            .border_color(p.line)
            .child(tabs.flex_1().min_w_0())
            .child(mode)
            .children((ids.len() > 1).then(|| {
                icon_button(
                    "grid",
                    IconName::LayoutGrid,
                    l.pick("Watch up to four at once", "同时看最多四个"),
                )
                .selected(state.is_grid())
                .on_click(act(Desk::toggle_grid))
            }))
            .child(
                icon_button("side", IconName::PanelRight, l.pick("Side panel", "侧栏"))
                    .selected(state.side().is_some())
                    .on_click(act(Desk::toggle_side)),
            )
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
                    .h(px(28.))
                    .px(px(14.))
                    .gap(px(6.))
                    .label()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if current { p.ink } else { p.faint })
                    .when(current, |head| head.bg(p.canvas))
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
                l.pick(
                    "Pick one on the left, or press Ctrl K to search.",
                    "从左边选一个，或者按 Ctrl K 搜索。",
                ),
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
                            tiles = tiles.child(div().w(px(1.)).h_full().bg(p.line));
                        }
                        tiles = tiles.child(self.tile(*session, window, cx));
                    }
                    rows = rows.child(tiles);
                }
                rows.into_any_element()
            }
        };
        let state = self.desk.read(cx);
        let current = state.current();
        let head = current.map(|session| self.head(session, cx));
        let status = current.map(|session| status(session, state, cx));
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

/// Where a session works, with which agent, and what waits for it.
fn status(session: &Session, desk: &Desk, cx: &App) -> impl IntoElement + use<> {
    let l = cx.language();
    let p = cx.palette();
    let workbench = desk.workbench();
    let fact = |icon: IconName, text: SharedString| {
        div()
            .h_flex()
            .flex_none()
            .max_w_full()
            .h(px(33.))
            .gap(px(6.))
            .child(
                Icon::new(icon)
                    .size(px(13.))
                    .flex_none()
                    .text_color(p.faint),
            )
            .child(spoken(text).truncate())
    };
    let project = session.project.and_then(|id| workbench.project(id));
    let mail = workbench.waiting_mail(session);
    div()
        .id("status")
        .h_flex()
        .flex_none()
        .h(px(34.))
        .px(px(14.))
        .gap(px(16.))
        .border_t_1()
        .border_color(p.line)
        .label()
        .text_color(p.soft)
        .child(
            // What has no room wraps out of sight, whole.
            div()
                .flex()
                .flex_wrap()
                .flex_1()
                .min_w_0()
                .h_full()
                .overflow_hidden()
                .gap_x(px(16.))
                .children(project.map(|it| fact(IconName::Folder, it.name.clone().into())))
                .child(fact(IconName::Bot, agent(session)))
                .child(fact(
                    IconName::Hand,
                    l.permission(session.permission).into(),
                )),
        )
        .children((mail > 0).then(|| fact(IconName::Mail, l.waiting_mail(mail, &session.state))))
}

/// The agent and what the user has chosen for it, in the agent's own words.
fn agent(session: &Session) -> SharedString {
    let choice = &session.agent;
    let options = choice.selection.options.values().filter_map(|value| {
        // A switch or a number says nothing without its name.
        match value {
            OptionValue::Text(text) => Some(text),
            _ => None,
        }
    });
    joined(
        std::iter::once(&choice.agent.0)
            .chain(&choice.selection.model)
            .chain(options),
    )
}

impl Language {
    fn waiting_mail(self, count: usize, state: &SessionState) -> SharedString {
        let turn = *state == SessionState::Working;
        match self {
            Self::Chinese if turn => format!("{count} 条消息等这一回合结束"),
            Self::Chinese => format!("{count} 条消息在等"),
            Self::English => {
                let messages = match count {
                    1 => "1 message waits".into(),
                    _ => format!("{count} messages wait"),
                };
                match turn {
                    true => format!("{messages} for this turn to end"),
                    false => messages,
                }
            }
        }
        .into()
    }
}
