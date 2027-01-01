//! How the agent of a session works: its model and what it may do without asking, which the user
//! can change, how full its context is, and where it works.

use std::{
    cell::RefCell,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant},
};

use gpui_kit::{
    component::{
        StyledExt as _,
        button::{Button, ButtonVariants as _},
        menu::{DropdownMenu as _, PopupMenuItem},
        popover::{Popover, PopoverState},
        progress::ProgressCircle,
        tooltip::Tooltip,
    },
    prelude::*,
    *,
};
use mia_domain::{
    AgentChoice, AgentId, Context as Fill, MissionCommand, Mode, ModelSpec, OptionKind,
    OptionValue, PermissionMode, Profile, Refused, Selection, Session, SessionCommand, SessionId,
    SessionState, Who,
};

use crate::{
    ActiveLanguage as _, ActivePalette as _, Closeup, Icon, Language, Measures as _, TextSize as _,
    agent_tile, button, chip,
    closeup::Change,
    height, model_control, pictured_chip, pt, spoken,
    team::People,
    window::{desk::Desk, words::joined},
};

/// From here on it matters how full the agent's context is, because soon it has to sum up what
/// was said.
const FULL: f32 = 0.8;

pub struct Setup {
    desk: Entity<Desk>,
    session: SessionId,
    fill: Option<Fill>,
    /// What the user is choosing. It is sent once they are done.
    choosing: Option<Selection>,
    room: Room,
    checked_out_branch: RefCell<Option<(PathBuf, Instant, Option<SharedString>)>>,
}

/// The agents that could take over the work of a member of a mission that has not finished it.
pub fn successors(desk: &Entity<Desk>, session: &Session, cx: &mut App) -> Vec<Profile> {
    let mission = desk.read(cx).workbench().mission_of(session.id);
    let is_replaceable = mission.is_some_and(|mission| {
        let mut members = mission.members.iter();
        !mission.is_over()
            && mission.member(session.id).is_some()
            && !members.any(|other| other.takes_over == Some(session.id))
    });
    if !is_replaceable || !session.has_open_job() {
        return Vec::new();
    }
    let people = People::of(desk, &[], cx);
    let staff = people.staff();
    let can_work = |profile: &&Profile| {
        let choice = AgentChoice {
            agent: profile.id.clone(),
            selection: Selection::default(),
        };
        profile.id != session.agent.agent && staff.why_not(&Who::Agent(choice)).is_none()
    };
    people.profiles.iter().filter(can_work).cloned().collect()
}

impl Setup {
    pub fn new(
        session: SessionId,
        desk: &Entity<Desk>,
        closeup: &Entity<Closeup>,
        cx: &mut Context<Self>,
    ) -> Self {
        let agents = desk.read(cx).agents().clone();
        cx.observe(&agents, |_, _, cx| cx.notify()).detach();
        // An agent at work has news a hundred times a second, and hardly ever about this.
        cx.subscribe(closeup, |setup, closeup, _: &Change, cx| {
            let fill = &closeup.read(cx).live().context;
            if setup.fill != *fill {
                setup.fill.clone_from(fill);
                cx.notify();
            }
        })
        .detach();
        Self {
            desk: desk.clone(),
            session,
            fill: closeup.read(cx).live().context.clone(),
            choosing: None,
            room: Room::Enough,
            checked_out_branch: RefCell::new(None),
        }
    }

    /// The models of the session's agent, as soon as they are known.
    fn models(
        &self,
        session: &Session,
        cx: &mut Context<Self>,
    ) -> Option<Result<Vec<ModelSpec>, Refused>> {
        let agents = self.desk.read(cx).agents().clone();
        agents.update(cx, |agents, cx| {
            agents.models(&session.agent.agent, cx).cloned()
        })
    }

    /// The agent and what the user has chosen for it, in the agent's own words. Where there is
    /// little `room` its tile has to stand for its name.
    pub fn model(
        &self,
        session: &Session,
        room: Room,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let choice = &session.agent;
        let agents = self.desk.read(cx).agents().read(cx);
        let profile = agents.profile(&choice.agent);
        let profile = profile.cloned();
        let models = self.models(session, cx).and_then(Result::ok);
        let in_use = self.fill.as_ref().map(|fill| &fill.model);
        let chosen = words_of(&choice.selection, in_use, &models.unwrap_or_default());
        let trigger = agent_chip(&choice.agent, profile.as_ref(), &chosen, room, cx);
        let setup = cx.entity();
        let session = session.clone();
        let content = {
            let (setup, session) = (setup.clone(), session.clone());
            move |popover: &mut PopoverState,
                  window: &mut Window,
                  cx: &mut Context<PopoverState>| {
                let popover_entity = cx.entity();
                let _ = popover;
                setup.update(cx, |setup, cx| {
                    setup.choice(&session, popover_entity, window, cx)
                })
            }
        };
        Popover::new("model")
            .open(self.choosing.is_some())
            .anchor(Anchor::BottomRight)
            .trigger(trigger)
            .on_open_change(move |open, _, cx| {
                setup.update(cx, |setup, cx| match open {
                    true => setup.begin_choosing(&session, cx),
                    false => setup.end_choosing(&session, cx),
                });
            })
            .content(content)
    }

    /// Lets the user choose the model and its options.
    pub fn choose_model(&mut self, cx: &mut Context<Self>) {
        let session = self.desk.read(cx).workbench().session(self.session);
        if let Some(session) = session.cloned() {
            self.begin_choosing(&session, cx);
        }
    }

    fn begin_choosing(&mut self, session: &Session, cx: &mut Context<Self>) {
        self.choosing = Some(session.agent.selection.clone());
        cx.notify();
    }

    fn end_choosing(&mut self, session: &Session, cx: &mut Context<Self>) {
        let chosen = self.choosing.take();
        if let Some(selection) = chosen.filter(|it| *it != session.agent.selection) {
            self.change(session, selection, session.permission, cx);
        }
        cx.notify();
    }

    fn change(
        &self,
        session: &Session,
        selection: Selection,
        permission: PermissionMode,
        cx: &mut Context<Self>,
    ) {
        let change = SessionCommand::Change {
            session: session.id,
            selection,
            permission,
        };
        self.desk.update(cx, |desk, cx| desk.send(change, cx));
    }

    /// What there is to choose from, as soon as the agent has said that.
    fn choice(
        &mut self,
        session: &Session,
        popover: Entity<PopoverState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let l = cx.language();
        let p = cx.palette();
        let quiet = |words: SharedString| spoken(words).list().text_color(p.soft);
        let content = match (self.models(session, cx), &self.choosing) {
            (Some(Ok(models)), Some(chosen)) => {
                let on_change = cx.listener(|setup, chosen: &Selection, _, cx| {
                    setup.choosing = Some(chosen.clone());
                    cx.notify();
                });
                let on_change = move |chosen, window: &mut Window, cx: &mut App| {
                    on_change(&chosen, window, cx);
                };
                model_control("model", &models, chosen, on_change, window, cx).into_any_element()
            }
            (Some(Err(refused)), _) => {
                let agents = self.desk.read(cx).agents().clone();
                let again = button("again", l.try_again()).on_click(move |_, _, cx| {
                    agents.update(cx, |agents, cx| agents.look_again(cx))
                });
                div()
                    .v_flex()
                    .items_start()
                    .gap(pt(6.))
                    .child(quiet(l.no_models(&refused).into()))
                    .child(again)
                    .into_any_element()
            }
            _ => {
                let agent = &session.agent.agent;
                let profile = self.desk.read(cx).agents().read(cx).profile(agent);
                let name = profile.map_or(&agent.0, |profile| &profile.name);
                quiet(l.asking_for_models(name).into()).into_any_element()
            }
        };
        let restarts = (session.mode == Mode::Terminal && session.state.has_program())
            .then(|| quiet(l.starts_again_with_this().into()).label());
        let hand_over = self.hand_over(session, popover, cx);
        div()
            .v_flex()
            .w(pt(264.))
            .gap(pt(8.))
            .child(content)
            .children(restarts)
            .children(hand_over)
    }

    fn hand_over(
        &self,
        session: &Session,
        popover: Entity<PopoverState>,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let others = successors(&self.desk, session, cx);
        if others.is_empty() {
            return None;
        }
        let (l, p) = (cx.language(), cx.palette());
        let member = session.id;
        let buttons = others.into_iter().map(|profile| {
            let (desk, popover) = (self.desk.clone(), popover.clone());
            let label = l.hand_over_to(&profile.name);
            let agent = profile.id.clone();
            button(
                ElementId::Name(format!("hand-over-{}", agent.0).into()),
                label.clone(),
            )
            .accessibility_label(label)
            .w_full()
            .justify_start()
            .child(agent_tile(profile.tile, pt(13.)))
            .on_click(move |_, window, cx| {
                popover.update(cx, |popover, cx| popover.dismiss(window, cx));
                let runs = AgentChoice {
                    agent: agent.clone(),
                    selection: Selection::default(),
                };
                desk.update(cx, |desk, cx| {
                    desk.send(MissionCommand::Reassign { member, runs }, cx);
                });
            })
        });
        Some(
            div()
                .v_flex()
                .gap(pt(6.))
                .pt(pt(8.))
                .border_t_1()
                .border_color(p.line)
                .child(spoken(l.hand_over_work()).label().text_color(p.faint))
                .children(buttons),
        )
    }

    /// What the agent may do without asking.
    pub fn permission(
        &self,
        session: &Session,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let chosen = session.permission;
        let agents = self.desk.read(cx).agents().read(cx);
        let known = agents.profile(&session.agent.agent);
        let offered = known.and_then(|agent| agent.capabilities(session.mode));
        let offered = offered.map_or(vec![chosen], |it| it.permissions.clone());
        let setup = cx.entity();
        let session = session.clone();
        let change = move |permission, cx: &mut App| {
            setup.update(cx, |setup, cx| {
                let selection = session.agent.selection.clone();
                setup.change(&session, selection, permission, cx);
            });
        };
        permission_choice(chosen, offered, None, change, cx)
    }

    /// How much room is left in the agent's context: a small ring, and words once it gets tight.
    pub fn fill(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let l = cx.language();
        let p = cx.palette();
        let Fill {
            model,
            used,
            window,
        } = self.fill.clone()?;
        let window = window.filter(|window| *window > 0)?;
        let share = (used as f32 / window as f32).min(1.);
        let is_tight = share >= FULL;
        let words = l.context_is_full((share * 100.).round());
        let details = SharedString::from(joined([
            words.clone(),
            format!("{} / {}", l.tokens(used), l.tokens(window)),
            model,
        ]));
        let color = if is_tight { p.ink } else { p.faint };
        let ring = ProgressCircle::new("ring").value(share * 100.).color(color);
        Some(
            div()
                .id("fill")
                .role(Role::Meter)
                .aria_label(details.clone())
                .test_support()
                .h_flex()
                .flex_none()
                .gap(pt(6.))
                .px(pt(4.))
                .label()
                .tooltip(move |window, cx| Tooltip::new(details.clone()).build(window, cx))
                .children(is_tight.then(|| div().text_color(p.ink).child(words)))
                .child(ring.size(pt(13.))),
        )
    }

    /// The project and the branch the agent works in, and what waits to be said to it.
    pub fn place(&self, session: &Session, cx: &App) -> Option<impl IntoElement + use<>> {
        let p = cx.palette();
        let workbench = self.desk.read(cx).workbench();
        let part = |icon: Icon, text: SharedString| {
            div()
                .h_flex()
                .min_w_0()
                .gap(pt(5.))
                .child(icon.regular().flex_none())
                .child(spoken(text).truncate())
        };
        let project_ref = session.project.and_then(|id| workbench.project(id));
        let project = project_ref.map(|it| part(Icon::Projects, it.name.clone().into()));
        let branch = match session.worktree.as_ref() {
            Some(worktree) => Some(SharedString::from(worktree.branch.clone())),
            None => project_ref
                .filter(|_| self.desk.read(cx).host().is_here())
                .and_then(|proj| self.branch_of(&proj.path)),
        };
        let branch = branch.map(|branch| part(Icon::Branch, branch));
        let mail = workbench.waiting_mail(session);
        let mail = (mail > 0).then(|| {
            let words = cx.language().waiting_mail(mail, &session.state);
            part(Icon::Mail, words.into())
        });
        let mut parts = [project, branch, mail].into_iter().flatten().peekable();
        parts.peek()?;
        Some(
            div()
                .h_flex()
                .min_w_0()
                .gap(pt(14.))
                .second()
                .text_color(p.faint)
                .children(parts),
        )
    }

    fn branch_of(&self, path: &Path) -> Option<SharedString> {
        let now = Instant::now();
        if let Some((cached_path, checked_at, cached)) = &*self.checked_out_branch.borrow()
            && cached_path == path
            && now.duration_since(*checked_at) < Duration::from_secs(2)
        {
            return cached.clone();
        }
        let branch = read_checked_out_branch(path).map(SharedString::from);
        *self.checked_out_branch.borrow_mut() = Some((path.to_path_buf(), now, branch.clone()));
        branch
    }

    fn mind_the_room(
        &self,
        cx: &Context<Self>,
    ) -> impl Fn(Vec<Bounds<Pixels>>, &mut Window, &mut App) + 'static + use<> {
        let (setup, known) = (cx.weak_entity(), self.room);
        move |parts, window, cx| {
            let width = parts.first().map(|part| cx.points(part.size.width));
            let room = width.map_or(known, Room::of);
            if room == known {
                return;
            }
            let setup = setup.clone();
            window.defer(cx, move |_, cx| {
                setup
                    .update(cx, |setup, cx| {
                        setup.room = room;
                        cx.notify();
                    })
                    .ok();
            });
        }
    }
}

pub(crate) fn read_checked_out_branch(folder: &Path) -> Option<String> {
    for ancestor in folder.ancestors() {
        let dot_git = ancestor.join(".git");
        let head_path = if dot_git.is_dir() {
            dot_git.join("HEAD")
        } else if dot_git.is_file() {
            let content = fs::read_to_string(&dot_git).ok()?;
            let git_dir = content.trim().strip_prefix("gitdir:")?.trim();
            let resolved = Path::new(git_dir);
            match resolved.is_absolute() {
                true => resolved.join("HEAD"),
                false => ancestor.join(resolved).join("HEAD"),
            }
        } else {
            continue;
        };
        let head = fs::read_to_string(head_path).ok()?;
        let branch = head.trim().strip_prefix("ref: refs/heads/")?.trim();
        return (!branch.is_empty()).then(|| branch.to_owned());
    }
    None
}

/// How much room there is beside each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Room {
    Little,
    Enough,
}

impl Room {
    /// Below this the agent is known by its tile alone.
    const ENOUGH: f32 = 460.;

    pub fn of(points: f32) -> Self {
        match points >= Self::ENOUGH {
            true => Self::Enough,
            false => Self::Little,
        }
    }
}

/// The line below the agent's own interface, where the user has no field of mia's.
impl Render for Setup {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(session) = self.desk.read(cx).workbench().session(self.session) else {
            return div().into_any_element();
        };
        let session = session.clone();
        let room = self.room;
        let place = self.place(&session, cx);
        let line = div()
            .id("setup")
            .h_flex()
            .h(height::HEADER)
            .pl(pt(16.))
            .pr(pt(9.))
            .gap(pt(4.))
            .child(div().flex_1().min_w_0().children(place))
            .child(self.permission(&session, cx))
            .child(div().min_w_0().child(self.model(&session, room, cx)))
            .children(self.fill(cx));
        // Its width as a whole does not depend on how much stands in it.
        div()
            .flex_none()
            .on_children_prepainted(self.mind_the_room(cx))
            .child(line)
            .into_any_element()
    }
}

/// Shows an agent and what is `chosen` for it, to be opened. Where there is little `room` its tile
/// has to stand for its name.
pub(crate) fn agent_chip(
    agent: &AgentId,
    profile: Option<&Profile>,
    chosen: &[String],
    room: Room,
    cx: &App,
) -> Button {
    let name = profile.map_or(&agent.0, |it| &it.name);
    let all = joined(std::iter::once(name).chain(chosen));
    let shown = match room {
        Room::Little if profile.is_some() && !chosen.is_empty() => joined(chosen),
        _ => all.clone(),
    };
    let tile = profile.map(|it| agent_tile(it.tile, pt(14.)));
    let chip = pictured_chip("agent", tile, shown, cx)
        .accessibility_label(cx.language().model_is(&all))
        .child(Icon::Down.regular().size(pt(12.)).flex_none())
        .max_w_full();
    match room {
        Room::Little => chip.tooltip(all),
        Room::Enough => chip,
    }
}

/// What whoever works for a mission can be allowed at once. They change files in copies of their
/// own, so they never ask about that.
const FOR_MEMBERS: [PermissionMode; 2] = [PermissionMode::AcceptEdits, PermissionMode::FullAccess];

/// Chooses once what all members of a mission may do without asking.
pub(crate) fn permission_of_members(
    chosen: PermissionMode,
    on_change: impl Fn(PermissionMode, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let whose = cx.language().all_members_of_the_mission();
    permission_choice(chosen, FOR_MEMBERS.into(), Some(whose), on_change, cx)
}

/// Chooses among what is `offered` for an agent to do without asking. The menu says `whose` choice
/// it is where that is not clear. Full access stands out, because nothing holds the agent back
/// then.
pub(crate) fn permission_choice(
    chosen: PermissionMode,
    offered: Vec<PermissionMode>,
    whose: Option<&'static str>,
    on_change: impl Fn(PermissionMode, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let l = cx.language();
    let trigger = chip("permission", l.permission(chosen), cx)
        .icon(Icon::Permission.regular())
        .accessibility_label(l.permission_is(l.permission(chosen)))
        .child(Icon::Down.regular().size(pt(12.)).flex_none());
    let trigger: Button = match chosen {
        // Seen at a glance.
        PermissionMode::FullAccess => trigger.primary().text_color(cx.palette().main.on),
        _ => trigger,
    };
    let on_change = Rc::new(on_change);
    let choice = trigger.dropdown_menu_with_anchor(
        Anchor::BottomLeft,
        crate::live_menu(move |menu, l, _, _| {
            let menu = match whose {
                Some(whose) => menu.label(whose),
                None => menu,
            };
            offered.iter().fold(menu, |menu, &permission| {
                let on_change = on_change.clone();
                let item = PopupMenuItem::element(move |_, cx| {
                    let l = cx.language();
                    div()
                        .v_flex()
                        .py(pt(4.))
                        .child(l.permission(permission))
                        .child(
                            div()
                                .label()
                                .text_color(cx.palette().faint)
                                .child(l.what_it_allows(permission)),
                        )
                });
                menu.item(
                    item.accessibility_label(l.permission(permission))
                        .checked(permission == chosen)
                        .on_click(move |_, _, cx| {
                            if permission != chosen {
                                on_change(permission, cx);
                            }
                        }),
                )
            })
        }),
    );
    choice.into_any_element()
}

/// What is chosen, by the names that the agent gives it where they are known. Where the choice is
/// left to the agent, the model `in_use` is what it has chosen.
pub(crate) fn words_of(
    selection: &Selection,
    in_use: Option<&String>,
    models: &[ModelSpec],
) -> Vec<String> {
    let id = selection.model.as_ref().or(in_use);
    let model = models.iter().find(|model| Some(&model.id) == id);
    let name = model.map_or(id, |model| Some(&model.name));
    let specs = model.and_then(|model| model.options.as_deref());
    let specs = specs.unwrap_or_default();
    let options = selection.options.iter().filter_map(|(id, value)| {
        let spec = specs.iter().find(|spec| spec.id == *id);
        match (value, spec.map(|spec| (&spec.label, &spec.kind))) {
            (OptionValue::Text(value), Some((_, OptionKind::Choice(choices)))) => {
                let choice = choices.iter().find(|choice| choice.value == *value);
                Some(choice.map_or(value, |choice| &choice.label))
            }
            (OptionValue::Text(value), _) => Some(value),
            (OptionValue::Switch(true), Some((label, _))) => Some(label),
            // The rest says nothing without its name, and is seldom changed.
            _ => None,
        }
    });
    name.into_iter().chain(options).cloned().collect()
}

impl Language {
    fn waiting_mail(self, count: usize, state: &SessionState) -> String {
        match state {
            SessionState::Working => self.messages_wait_for_the_turn(count),
            _ => self.messages_wait(count),
        }
    }
}
