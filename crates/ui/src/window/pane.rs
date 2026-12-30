//! What belongs to one pane besides what it shows: its header, the question what to show, and
//! how it looks while it is dragged.

use std::cmp::Reverse;

use gpui_kit::{
    component::{
        ActiveTheme as _, Selectable as _, StyledExt as _, WindowExt as _,
        button::Button,
        input::{Escape, InputState},
        menu::{DropdownMenu as _, PopupMenuItem},
        tooltip::Tooltip,
    },
    prelude::*,
    *,
};
use jiff::Timestamp;
use mia_domain::{
    Mission, MissionCommand, MissionId, Mode, PageId, Presence, Profile, ProjectId,
    Role as SessionRole, Session, SessionCommand, SessionId, SessionState, Workbench,
};
use serde::{Deserialize, Serialize};

use super::{
    desk::{Desk, Page, Panel, Spot, confirm_delete_session},
    entries,
    frame::{column_button, window_buttons},
    panes::{Edge, PaneId, Panes, Target},
    words::joined,
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Called, Icon, Language, Measures as _, PLAIN, Sign,
    Surfaces as _, TextSize as _, button, choice, height, icon_button,
    mission::MissionStands,
    portrait, pt,
    room::{project_sign, role_portrait},
    setup::read_checked_out_branch,
    sign, small_button, spoken, text_field,
};

/// From this width on, in points, there is room for the choice between Chat and Terminal.
const ROOM_FOR_MODES: f32 = 380.;
/// From this width on there is room for words beside the sign, and for the side panel's button.
const ROOM_FOR_WORDS: f32 = 560.;

/// How large the picture before the title is.
const PICTURE: Rems = pt(20.);

/// More than anyone reads through; the search finds the rest.
const OFFERED: usize = 40;

/// What a pane can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Content {
    Session(SessionId),
    /// One of the pages that a session has in the browser.
    Page(SessionId, PageId),
    /// A team at work on one goal. It has a name where it is kept, because its number alone could
    /// be that of a session.
    Mission {
        mission: MissionId,
    },
    /// The unified group-chat Room of a trusted project.
    Room {
        project: ProjectId,
    },
}

impl Content {
    /// The session it is, or belongs to.
    pub fn session(self) -> Option<SessionId> {
        match self {
            Self::Session(session) | Self::Page(session, _) => Some(session),
            Self::Mission { .. } | Self::Room { .. } => None,
        }
    }

    /// Of whatever stands for it.
    pub fn id(self) -> ElementId {
        ElementId::Uuid(match self {
            Self::Session(session) | Self::Page(session, _) => session.into(),
            Self::Mission { mission } => mission.into(),
            Self::Room { project } => project.into(),
        })
    }

    pub fn is_there(self, workbench: &Workbench) -> bool {
        match self {
            Self::Session(session) | Self::Page(session, _) => workbench.session(session).is_some(),
            Self::Mission { mission } => workbench.mission(mission).is_some(),
            Self::Room { project } => workbench.project(project).is_some_and(|proj| proj.trusted),
        }
    }
}

pub fn header_height(content: Option<Content>) -> Rems {
    match content {
        Some(Content::Room { .. }) => height::PAGE,
        _ => height::HEADER,
    }
}

impl From<SessionId> for Content {
    fn from(session: SessionId) -> Self {
        Self::Session(session)
    }
}

impl From<MissionId> for Content {
    fn from(mission: MissionId) -> Self {
        Self::Mission { mission }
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
    let workbench = state.workbench();
    let session = content.and_then(Content::session);
    let session = session.and_then(|session| workbench.session(session));
    let modes = session
        .filter(|session| {
            content == Some(session.id.into())
                && (width >= ROOM_FOR_MODES || is_active || is_pointed)
        })
        .map(|session| modes(desk, session, width < ROOM_FOR_MODES, cx));
    let column = seat.is_first.then(|| column_button(desk, cx)).flatten();
    // What asks what to show, though there is nothing else, says so below.
    let has_name = content.is_some() || !panes.is_alone();
    let head = head_with(header_height(content))
        .children(column)
        .child(match has_name {
            true => name(content, state, cx),
            false => div().flex_1(),
        })
        .children(standing(
            content,
            workbench,
            state.now(),
            width >= ROOM_FOR_WORDS,
            cx,
        ))
        .children(room_actions(
            content,
            desk,
            state,
            width >= ROOM_FOR_MODES,
            cx,
        ))
        .children(modes);
    let arrange = |change: fn(&mut Panes<Content>, PaneId)| {
        let desk = desk.clone();
        move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            desk.update(cx, |desk, cx| {
                desk.arrange(|panes, _| change(panes, pane), cx);
            });
        }
    };
    let divide = super::frame::shortcut_icon_button(
        "divide",
        Icon::SplitRight,
        l.divide(),
        super::keys::Shortcut::DivideRight,
        state,
        cx,
    )
    .on_click({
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
        super::frame::shortcut_icon_button(
            "side-panel",
            Icon::SidePane,
            l.side_panel(),
            super::keys::Shortcut::SidePanel,
            state,
            cx,
        )
        .selected(state.side().is_some())
        .on_click(move |_, _, cx| desk.update(cx, Desk::toggle_side))
    };
    // Where there is no room for both, the session of a member or lead has taken the place of its
    // mission.
    let led_from = session.and_then(|session| {
        workbench
            .mission_of(session.id)
            .or_else(|| workbench.mission_of_session(session.id))
    });
    let led_from = led_from.map(|mission| Content::from(mission.id));
    let led_from = led_from.filter(|mission| panes.pane_of(mission).is_none());
    let back = led_from.map(|mission| {
        let desk = desk.clone();
        icon_button("mission", Icon::Team, l.show_the_mission())
            .on_click(move |_, _, cx| desk.update(cx, |desk, cx| desk.open(mission, cx)))
    });
    let stop_member = session
        .filter(|session| {
            content == Some(session.id.into())
                && workbench
                    .mission_of(session.id)
                    .is_some_and(|mission| !mission.is_over())
                && session.state.has_program()
        })
        .map(|session| {
            let (desk, id) = (desk.clone(), session.id);
            icon_button("stop-member", Icon::Stop, l.stop_the_member()).on_click(move |_, _, cx| {
                desk.update(cx, |desk, cx| desk.send(SessionCommand::Stop(id), cx));
            })
        });
    let steer = match content {
        Some(Content::Mission { mission }) => workbench.mission(mission),
        _ => None,
    };
    let project_for_room = steer
        .and_then(|mission| mission.space.project)
        .filter(|project| {
            workbench.project(*project).is_some_and(|p| p.trusted)
                && panes
                    .pane_of(&Content::Room { project: *project })
                    .is_none()
        });
    let project_room = || {
        project_for_room.map(|project| {
            let desk = desk.clone();
            let room = Content::Room { project };
            icon_button("project-room", Icon::Messages, l.show_project_room()).on_click(
                move |event, _, cx| {
                    desk.update(cx, |desk, cx| match event.modifiers().secondary(cx) {
                        true => desk.open_beside(room, cx),
                        false => desk.open(room, cx),
                    });
                },
            )
        })
    };
    let steer = steer.and_then(|mission| pause(desk, mission, l));
    let session_actions = session
        .filter(|session| {
            content == Some(session.id.into())
                && (workbench.is_session_manageable(session.id) || session.space().is_some())
        })
        .map(|session| {
            let (desk, id, archived) = (desk.clone(), session.id, session.archived);
            let can_manage = workbench.is_session_manageable(id);
            let bot_space = session
                .space()
                .filter(|space| workbench.bot(space.bot).is_some());
            icon_button("session-actions", Icon::More, l.session_actions())
                .dropdown_menu_with_anchor(
                    Anchor::TopRight,
                    crate::live_menu(move |mut menu, l, _, cx| {
                        if let Some(space) = bot_space
                            && let Some(bot) = desk.read(cx).workbench().bot(space.bot)
                        {
                            let bot_name = l.bot(bot);
                            let desk_new = desk.clone();
                            menu = menu.item(
                                PopupMenuItem::new(l.new_session_with(&bot_name)).on_click(
                                    move |_, _, cx| {
                                        desk_new.update(cx, |desk, cx| {
                                            desk.start_bot_session(space, false, cx);
                                        });
                                    },
                                ),
                            );
                        }
                        if can_manage {
                            let desk_archive = desk.clone();
                            let desk_delete = desk.clone();
                            let label = match archived {
                                true => l.unarchive_session(),
                                false => l.archive_session(),
                            };
                            menu = menu
                                .item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                                    desk_archive.update(cx, |desk, cx| {
                                        desk.archive_session(id, !archived, cx);
                                    });
                                }))
                                .item(PopupMenuItem::new(l.delete_session()).on_click(
                                    move |_, window, cx| {
                                        confirm_delete_session(&desk_delete, id, window, cx);
                                    },
                                ));
                        }
                        menu
                    }),
                )
        });
    let has_panels = !state.offered_panels().is_empty();
    let buttons = div().h_flex().flex_none().gap(pt(2.)).occlude();
    let buttons = if panes.is_alone() {
        let side = has_panels.then(side);
        buttons
            .children(back)
            .children(stop_member)
            .children(project_room())
            .children(steer)
            .children(session_actions)
            .children(side)
            .child(divide)
    } else if is_active || is_pointed || content.is_none() {
        let (icon, words) = match panes.is_filled() {
            true => (Icon::Shrink, l.back_to_its_place()),
            false => (Icon::Enlarge, l.fill_the_area()),
        };
        let fill = super::frame::shortcut_icon_button(
            "fill",
            icon,
            words,
            super::keys::Shortcut::FillArea,
            state,
            cx,
        )
        .on_click(arrange(|panes, pane| {
            panes.activate(pane);
            panes.toggle_filled();
        }));
        let close = super::frame::shortcut_icon_button(
            "close",
            Icon::Close,
            l.close_pane(),
            super::keys::Shortcut::ClosePane,
            state,
            cx,
        )
        .on_click(arrange(Panes::close));
        let has_side = is_active && has_panels && width >= ROOM_FOR_WORDS;
        let side = has_side.then(side);
        buttons
            .children(back)
            .children(stop_member)
            .children(project_room())
            .children(steer)
            .children(session_actions)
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

/// Interrupts a mission that is at work. How one that has stopped goes on is asked below.
fn pause(desk: &Entity<Desk>, mission: &Mission, l: Language) -> Option<Button> {
    let (desk, id) = (desk.clone(), mission.id);
    let pause = icon_button("pause", Icon::Pause, l.pause_the_mission());
    mission.is_at_work().then(|| {
        pause.on_click(move |_, _, cx| {
            desk.update(cx, |desk, cx| desk.send(MissionCommand::Stop(id), cx));
        })
    })
}

fn head() -> Div {
    head_with(height::HEADER)
}

fn head_with(h: Rems) -> Div {
    div()
        .h_flex()
        .flex_none()
        .w_full()
        .h(h)
        .gap(pt(8.))
        .pl(pt(12.))
        .pr(pt(8.))
}

fn room_actions(
    content: Option<Content>,
    desk: &Entity<Desk>,
    state: &Desk,
    has_room: bool,
    cx: &App,
) -> Option<Div> {
    let Some(Content::Room { project }) = content else {
        return None;
    };
    if !has_room {
        return None;
    }
    let l = cx.language();
    let templates = {
        let desk = desk.clone();
        use gpui_kit::component::button::ButtonVariants as _;
        small_button("room-templates", l.bot_templates())
            .ghost()
            .icon(Icon::Team.regular())
            .on_click(move |_, _, cx| {
                desk.update(cx, |desk, cx| desk.open_settings(Spot::Templates, cx));
            })
    };
    let changes = state.workbench().changes_session_in(project).map(|_| {
        let desk = desk.clone();
        use gpui_kit::component::button::ButtonVariants as _;
        small_button("room-changes", l.changes())
            .ghost()
            .icon(Icon::Changes.regular())
            .selected(state.side() == Some(Panel::Changes))
            .on_click(move |_, _, cx| {
                desk.update(cx, |desk, cx| match desk.side() == Some(Panel::Changes) {
                    true => desk.toggle_side(cx),
                    false => desk.open_side(Panel::Changes, cx),
                });
            })
    });
    Some(
        div()
            .h_flex()
            .flex_none()
            .gap(pt(4.))
            .occlude()
            .children(changes)
            .child(templates),
    )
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
        Some(Content::Mission { mission }) => {
            let mission = desk.workbench().mission(mission);
            mission.map(|mission| l.mission(mission, desk.workbench()).into())
        }
        Some(Content::Room { project }) => desk
            .workbench()
            .project(project)
            .map(|proj| proj.name.clone().into()),
        None => None,
    };
    name.unwrap_or_else(|| l.new_pane().into())
}

/// Whose it is, what the content of a pane is called and whom it belongs to.
fn name(content: Option<Content>, desk: &Desk, cx: &App) -> Div {
    let l = cx.language();
    let p = cx.palette();
    let workbench = desk.workbench();
    if let Some(Content::Room { project }) = content
        && let Some(proj) = workbench.project(project)
    {
        let branch = desk
            .host()
            .is_here()
            .then(|| read_checked_out_branch(&proj.path))
            .flatten();
        let has_branch = branch.is_some();
        let active = workbench.active_project_roles(project, desk.now());
        let status = match active.len() {
            0 => l.roles_on_demand().to_owned(),
            count => l.roles_collaborating(count),
        };
        let meta = div()
            .h_flex()
            .min_w_0()
            .ml(pt(8.))
            .gap(pt(6.))
            .detail()
            .font_weight(PLAIN)
            .text_color(p.faint)
            .children(branch.map(|b| spoken(b).flex_none()))
            .when(has_branch, |el| el.child("·"))
            .child(spoken(status).min_w_0().truncate());
        return div()
            .h_flex()
            .flex_1()
            .min_w_0()
            .gap(pt(8.))
            .child(Icon::Projects.regular().text_color(p.soft))
            .child(
                title_of(content, desk, cx)
                    .drawn(p.soft)
                    .flex_1()
                    .pane_title()
                    .child(meta),
            );
    }
    let (picture, whose) = match content {
        Some(Content::Session(id)) => workbench.session(id).map(|session| {
            let picture = entries::picture(session, workbench, PICTURE, cx);
            (Some(picture), whose(session, desk, cx))
        }),
        Some(Content::Page(id, _)) => workbench.session(id).map(|session| {
            let picture = entries::picture(session, workbench, PICTURE, cx);
            (Some(picture), l.session(session, workbench))
        }),
        Some(Content::Mission { mission }) => workbench.mission(mission).map(|mission| {
            let bot = workbench.bot(mission.space.bot);
            let picture = bot.map(|bot| portrait(bot.portrait, PICTURE).into_any_element());
            (picture, l.about_mission(mission, workbench))
        }),
        Some(Content::Room { .. }) | None => None,
    }
    .unzip();
    let whose = whose.map(|whose| {
        let whose = div().min_w_0().ml(pt(8.)).truncate().child(whose);
        whose.detail().font_weight(PLAIN).text_color(p.faint)
    });
    div()
        .h_flex()
        .flex_1()
        .min_w_0()
        .gap(pt(8.))
        .children(picture.flatten())
        .child(
            title_of(content, desk, cx)
                .drawn(p.soft)
                .flex_1()
                .pane_title()
                .children(whose),
        )
}

/// The bot, the project and the agent that a session belongs to, or what a member of a mission is
/// there for. The Home of a bot has the bot in its name.
fn whose(session: &Session, desk: &Desk, cx: &App) -> String {
    let l = cx.language();
    let workbench = desk.workbench();
    let agent = &session.agent.agent;
    let profile = desk.agents().read(cx).profile(agent);
    let agent = profile.map_or(&agent.0, |profile| &profile.name).clone();
    if let Some(mission) = workbench.mission_of(session.id)
        && let Some(member) = mission.member(session.id)
    {
        let duty = l.duty(&member.duty, &mission.terms.duties);
        let mission = l.mission(mission, workbench);
        return joined([duty, mission, agent.into()]);
    }
    let bot = session.bot().and_then(|bot| workbench.bot(bot));
    match session.role {
        SessionRole::Home(space) => {
            let project = workbench
                .project_name(space.project)
                .unwrap_or_else(|| l.no_project().into());
            let bot_meta = bot
                .filter(|b| l.home_task_title(session, b).is_some())
                .map(|b| {
                    Called::home_bot(b, session.template.as_deref(), l)
                        .spoken()
                        .to_string()
                });
            joined(bot_meta.into_iter().chain([project]))
        }
        _ => {
            let bot = bot.map(|bot| l.bot(bot));
            let project = workbench.project_name(session.project);
            joined([bot, project, Some(agent)].into_iter().flatten())
        }
    }
}

/// The sign of how it stands, with the word for it where there is room.
fn standing(
    content: Option<Content>,
    workbench: &Workbench,
    now: Timestamp,
    has_room: bool,
    cx: &App,
) -> Option<Div> {
    let l = cx.language();
    if let Some(Content::Room { project }) = content {
        let active = workbench.active_project_roles(project, now);
        let portraits: Vec<_> = active
            .iter()
            .filter_map(|s| role_portrait(s, workbench))
            .take(4)
            .map(|pic| portrait(pic, pt(18.)))
            .collect();
        let sign_el = project_sign(project, workbench, now, l).map(|st| sign(st, pt(13.), cx));
        if portraits.is_empty() && sign_el.is_none() {
            return None;
        }
        return Some(
            div()
                .h_flex()
                .flex_none()
                .gap(pt(4.))
                .children(portraits)
                .children(sign_el),
        );
    }
    let (state, words) = match content? {
        Content::Session(session) | Content::Page(session, _) => {
            let session = workbench.session(session)?;
            let state = Sign::of(Presence::of(&session.state, now))?;
            (state, l.doing(&session.state, now))
        }
        Content::Mission { mission } => {
            let stands = MissionStands::of(workbench.mission(mission)?, workbench, l);
            (stands.sign, stands.words)
        }
        Content::Room { .. } => unreachable!(),
    };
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
            .child(spoken(words))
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

fn modes(
    desk: &Entity<Desk>,
    session: &Session,
    compact: bool,
    cx: &App,
) -> impl IntoElement + use<> {
    let l = cx.language();
    let chosen = match session.mode {
        Mode::Chat => 0,
        Mode::Terminal => 1,
    };
    let (id, words) = (
        session.id,
        [Mode::Chat, Mode::Terminal].map(|it| l.mode(it)),
    );
    let control = match compact {
        false => {
            let desk = desk.clone();
            let choose = move |nth, _: &mut Window, cx: &mut App| {
                let mode = [Mode::Chat, Mode::Terminal][nth];
                desk.update(cx, |desk, cx| desk.switch_mode(id, mode, cx));
            };
            choice("mode", words, chosen, choose, cx).into_any_element()
        }
        true => {
            let other = session.mode.other();
            let icon = match other {
                Mode::Terminal => Icon::Terminal,
                Mode::Chat => Icon::Messages,
            };
            let label: SharedString = l.switch_to(l.mode(other)).into();
            let desk = desk.clone();
            icon_button("mode", icon, label.clone())
                .accessibility_label(label)
                .on_click(move |_, _, cx| {
                    desk.update(cx, |desk, cx| desk.switch_mode(id, other, cx));
                })
                .into_any_element()
        }
    };
    let modes = div().id("switch").flex_none().occlude().child(control);
    let state = desk.read(cx);
    let agents = state.agents().read(cx);
    match l.cannot_switch(session, agents.profile(&session.agent.agent)) {
        // It can be pressed all the same, and says then why nothing happens.
        Some(why) => (modes.opacity(0.6))
            .tooltip(move |window, cx| Tooltip::new(why.clone()).build(window, cx)),
        None if session.mode == Mode::Terminal && !state.takes_keys() => {
            use super::keys::Shortcut;
            let key = |shortcut| {
                state
                    .keys(shortcut)
                    .anywhere
                    .map_or_else(String::new, |it| it.to_string())
            };
            let tip: SharedString = l
                .terminal_shortcuts(
                    &key(Shortcut::SideColumn),
                    &key(Shortcut::NextPart),
                    &key(Shortcut::SidePanel),
                    &key(Shortcut::Search),
                )
                .into();
            modes.tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
        }
        None => modes,
    }
}

/// Asks what a pane should show. Missions come first, then sessions that need the user, then those
/// at work.
pub fn chooser(
    desk: &Entity<Desk>,
    pane: PaneId,
    filter: &Entity<InputState>,
    cx: &App,
) -> impl IntoElement + use<> {
    const FILTER_THRESHOLD: usize = 6;

    let l = cx.language();
    let state = desk.read(cx);
    let workbench = state.workbench();
    let now = state.now();
    let mut sessions: Vec<_> = workbench
        .sessions
        .iter()
        .filter(|session| !session.archived && state.panes().pane_of(&session.id.into()).is_none())
        .collect();
    sessions.sort_by_key(|session| {
        let needs_user = session.state.needs_user(now);
        let is_running = session.state.is_running();
        (!needs_user, !is_running, Reverse(session.since))
    });
    let missions: Vec<_> = workbench
        .missions
        .iter()
        .filter(|mission| !mission.is_over() && state.panes().pane_of(&mission.id.into()).is_none())
        .collect();
    let total_offered = missions.len() + sessions.len();
    let has_filter = total_offered >= FILTER_THRESHOLD;
    let query = filter.read(cx).value();
    let trimmed = query.trim();

    let show = |content: Content| {
        let desk = desk.clone();
        move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            desk.update(cx, |desk, cx| {
                desk.arrange(|panes, _| panes.bring(content, Target::Into(pane)), cx);
            });
        }
    };
    let missions: Vec<_> = missions
        .into_iter()
        .filter(|mission| {
            !has_filter
                || trimmed.is_empty()
                || super::search::fit(
                    trimmed,
                    &l.mission(mission, workbench),
                    &l.about_mission(mission, workbench),
                )
                .is_some()
        })
        .collect();
    let sessions: Vec<_> = sessions
        .into_iter()
        .filter(|session| {
            if !has_filter || trimmed.is_empty() {
                return true;
            }
            let title = Called::session(session, workbench, l).spoken();
            let bot = session
                .bot()
                .and_then(|bot| workbench.bot(bot))
                .map(|bot| l.bot(bot));
            let project = workbench.project_name(session.project);
            let about = joined([bot, project].into_iter().flatten());
            super::search::fit(trimmed, &title, &about).is_some()
        })
        .take(OFFERED)
        .collect();
    let first_content = missions
        .first()
        .map(|mission| Content::from(mission.id))
        .or_else(|| sessions.first().map(|session| Content::from(session.id)));
    let mission_rows = missions
        .into_iter()
        .map(|mission| entries::mission_that(desk, mission, show(mission.id.into()), cx));
    let session_rows = sessions.into_iter().filter_map(|session| {
        let row = entries::session_that(desk, session.id, show(session.id.into()), cx)?;
        let is_projectless_home =
            matches!(session.role, SessionRole::Home(space) if space.project.is_none());
        Some(match is_projectless_home {
            true => row.detail(joined([l.no_project(), &l.progress(session, now)])),
            false => row,
        })
    });
    let rows: Vec<_> = mission_rows.chain(session_rows).collect();
    let question = match total_offered == 0 {
        true => l.no_other_session(),
        false => l.what_to_show(),
    };
    let new = {
        let desk = desk.clone();
        button("new", l.new_session_dialog())
            .on_click(move |_, _, cx| desk.update(cx, |desk, cx| desk.go(Page::Start, cx)))
    };
    let filter_bar = has_filter.then(|| {
        let desk = desk.clone();
        div()
            .flex_none()
            .px(pt(8.))
            .pb(pt(6.))
            .capture_key_down(move |event, _, cx| {
                if event.keystroke.key == "enter"
                    && !event.keystroke.modifiers.modified()
                    && let Some(content) = first_content
                {
                    cx.stop_propagation();
                    desk.update(cx, |desk, cx| {
                        desk.arrange(|panes, _| panes.bring(content, Target::Into(pane)), cx);
                    });
                }
            })
            .child(text_field(filter, l.filter_sessions(), cx))
    });
    let cancel_or_clear = {
        let (desk, filter) = (desk.clone(), filter.clone());
        move |window: &mut Window, cx: &mut App| -> bool {
            if window.has_active_dialog(cx) {
                return false;
            }
            if !filter.read(cx).value().is_empty() {
                filter.update(cx, |input, cx| input.set_value("", window, cx));
            } else {
                desk.update(cx, |desk, cx| {
                    desk.arrange(|panes, _| panes.close(pane), cx);
                });
            }
            true
        }
    };
    let on_input_escape = cancel_or_clear.clone();
    div()
        .id("chooser")
        .v_flex()
        .size_full()
        .overflow_y_scroll()
        .px(pt(8.))
        .pb(pt(12.))
        .gap(pt(2.))
        .on_action(move |_: &Escape, window, cx| {
            if on_input_escape(window, cx) {
                cx.stop_propagation();
            }
        })
        .on_key_down(move |event, window, cx| {
            if event.keystroke.key == "escape" && cancel_or_clear(window, cx) {
                cx.stop_propagation();
            }
        })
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
        .children(filter_bar)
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
        let sign = standing(self.content, state.workbench(), state.now(), false, cx);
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
