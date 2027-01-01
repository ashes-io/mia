//! How a session stands at this moment, in one line: what its agent is doing and for how long, or
//! why it does nothing, with the way on if there has to be one.

use gpui_kit::{
    component::{
        StyledExt as _,
        menu::{DropdownMenu as _, PopupMenuItem},
    },
    prelude::*,
    *,
};
use jiff::{SignedDuration, Timestamp, tz::TimeZone};
use mia_domain::{
    Activity, AgentChoice, Command, Dialog, MissionCommand, Mode, Obstacle, Outcome,
    ProjectCommand, Retry, Selection, Session, SessionCommand, SessionState, ToolKind,
};

use crate::{
    ActiveLanguage as _, ActivePalette as _, Closeup, Language, Sign, TextSize as _, height, pt,
    setup::successors,
    sign, small_button, spoken,
    views::settings::unblock,
    window::{desk::Desk, words::joined},
};

/// Everything there is to say about it.
struct Standing {
    sign: Sign,
    words: SharedString,
    /// Why, if that is known.
    reason: Option<SharedString>,
    /// How long it has lasted, or when it goes on.
    time: Option<SharedString>,
    /// What the user can do about it, best the first thing.
    ways: Vec<(&'static str, Command)>,
}

impl Standing {
    fn new(sign: Sign, words: impl Into<SharedString>) -> Self {
        Self {
            sign,
            words: words.into(),
            reason: None,
            time: None,
            ways: Vec::new(),
        }
    }

    fn time(mut self, time: Option<impl Into<SharedString>>) -> Self {
        self.time = time.map(Into::into);
        self
    }

    fn reason(mut self, reason: impl Into<SharedString>) -> Self {
        self.reason = Some(reason.into());
        self
    }

    fn way(mut self, label: &'static str, command: impl Into<Command>) -> Self {
        self.ways.push((label, command.into()));
        self
    }

    /// `None` if there is nothing to say beyond what was said.
    fn of(
        session: &Session,
        closeup: &Closeup,
        now: Timestamp,
        l: Language,
        cx: &App,
    ) -> Option<Self> {
        let id = session.id;
        let live = closeup.live();
        if let Some(retry) = &live.retrying {
            let left = closeup.retries_in(cx.background_executor().now());
            let left = left.map(|left| left.as_secs_f32().ceil() as u64);
            let left = left.map(|seconds| l.in_seconds(seconds));
            let words = l.cannot_reach_model(&retry.reason);
            let retry = Self::new(Sign::Waiting, words).reason(l.attempt_at(retry));
            return Some(retry.time(left));
        }
        let go_on = SessionCommand::Say {
            session: id,
            words: l.go_on().into(),
            steer: false,
        };
        if let Some(until) = session.state.waits_until(now) {
            if !session.is_at_limit(now) {
                return Some(Self::new(Sign::Waiting, l.tries_again_soon()).way(l.go_on(), go_on));
            }
            let left = l.left(until.duration_since(now));
            let words = l.limit_lasts_until(&l.soon(until, now, &TimeZone::system()), &left);
            return Some(Self::new(Sign::Waiting, words));
        }
        let lasts = now.duration_since(session.since);
        let time = l.lasted(lasts);
        Some(match &session.state {
            SessionState::Working => {
                let activity = live.activity();
                let words = activity.map_or_else(|| l.working().into(), |it| l.activity(&it));
                Self::new(Sign::AtWork, words).time(time)
            }
            SessionState::Starting => {
                let starts = Self::new(Sign::AtWork, l.starting()).time(time);
                match lasts < SignedDuration::from_mins(1) {
                    true => starts,
                    false => starts.way(l.stop_agent(), SessionCommand::Stop(id)),
                }
            }
            SessionState::Unresponsive => {
                Self::new(Sign::NeedsYou, l.agent_does_not_respond()).reason(l.it_may_be_asking())
            }
            SessionState::Unknown => Self::new(Sign::Unknown, l.the_agent_gives_no_signal()),
            // What it asks is told below this line, unless the agent does not say what that is.
            SessionState::Asking(_) if !live.inquiries.is_empty() => return None,
            SessionState::Asking(dialog) => {
                let words = match dialog {
                    Dialog::Approval => l.waits_for_your_approval(),
                    Dialog::Question => l.waits_for_your_answer(),
                };
                Self::new(Sign::NeedsYou, words)
            }
            SessionState::Idle(Some(Outcome::Failed { .. })) => {
                Self::new(Sign::Failed, l.turn_has_failed()).way(l.go_on(), go_on)
            }
            SessionState::CannotStart(obstacle) => {
                let standing = Self::new(Sign::Failed, l.cannot_start());
                let standing = standing.reason(l.obstacle(obstacle));
                let again = SessionCommand::Resume(id);
                let anew = SessionCommand::BeginAnew(id);
                match (obstacle, session.project) {
                    (Obstacle::NotTrusted, Some(project)) => {
                        let trusted = true;
                        let trust = ProjectCommand::Trust { project, trusted };
                        standing.way(l.trust_project(), trust)
                    }
                    (Obstacle::Blocked, _) => standing,
                    (Obstacle::ConversationLost, _) => standing.way(l.begin_anew(), anew),
                    // It may be the old conversation that the agent cannot bear.
                    (Obstacle::Crashed(_), _) if session.native_id.is_some() => {
                        standing.way(l.try_again(), again).way(l.begin_anew(), anew)
                    }
                    _ => standing.way(l.try_again(), again),
                }
            }
            SessionState::Stopped { interrupted: true } => {
                Self::new(Sign::Stopped, l.was_cut_off())
                    .way(l.let_it_go_on(), SessionCommand::Resume(id))
            }
            // In Chat mode it starts as soon as the user says something.
            SessionState::Stopped { .. } if session.mode == Mode::Terminal => {
                Self::new(Sign::Stopped, l.does_not_run())
                    .way(l.start_agent(), SessionCommand::Resume(id))
            }
            SessionState::Idle(_) | SessionState::Stopped { .. } => return None,
        })
    }
}

/// Nothing, if there is nothing to say beyond what was said.
pub fn standing(
    desk: &Entity<Desk>,
    session: &Session,
    closeup: &Entity<Closeup>,
    cx: &mut App,
) -> Option<impl IntoElement + use<>> {
    let now = desk.read(cx).now();
    let standing = Standing::of(session, closeup.read(cx), now, cx.language(), cx)?;
    let Standing {
        sign: state,
        words,
        reason,
        time,
        ways,
    } = standing;
    // What one agent fails at again and again, another one may be able to do.
    let others = match state {
        Sign::Failed => successors(desk, session, cx),
        _ => Vec::new(),
    };
    let p = cx.palette();
    // Nobody wants to hear another name every second, so it does without the time.
    let name = joined([Some(&words), reason.as_ref()].into_iter().flatten());
    let blocked = SessionState::CannotStart(Obstacle::Blocked);
    let unblock = (session.state == blocked).then(|| {
        let (desk, agent, id) = (desk.clone(), session.agent.agent.clone(), session.id);
        small_button("unblock", cx.language().unblock()).on_click(move |_, _, cx| {
            unblock(&desk, &agent, cx);
            desk.update(cx, |desk, cx| desk.send(SessionCommand::Resume(id), cx));
        })
    });
    let has_ways = !ways.is_empty() || unblock.is_some();
    let hand_over = (!others.is_empty()).then(|| {
        let (desk, member) = (desk.clone(), session.id);
        let label = cx.language().hand_over_work();
        small_button("hand-over", label).dropdown_menu(move |menu, _, _| {
            others.iter().fold(menu, |menu, profile| {
                let (desk, agent) = (desk.clone(), profile.id.clone());
                let item = PopupMenuItem::new(profile.name.clone());
                menu.item(item.on_click(move |_, _, cx| {
                    let runs = AgentChoice {
                        agent: agent.clone(),
                        selection: Selection::default(),
                    };
                    let reassign = MissionCommand::Reassign { member, runs };
                    desk.update(cx, |desk, cx| desk.send(reassign, cx));
                }))
            })
        })
    });
    let ways = ways.into_iter().map(|(label, command)| {
        let desk = desk.clone();
        small_button(label, label)
            .flex_none()
            .on_click(move |_, _, cx| {
                desk.update(cx, |desk, cx| desk.send(command.clone(), cx));
            })
    });
    let words = div()
        .id("standing")
        .role(Role::Status)
        .aria_label(name)
        .test_support()
        .h_flex()
        .min_w_0()
        .gap(pt(8.))
        .child(sign(state, pt(14.), cx))
        .child(div().min_w_0().truncate().child(words))
        .children(time.map(|time| spoken(time).flex_none().text_color(p.faint)));
    // Where there is no room for the buttons beside the words, they stand below them.
    let line = div()
        .h_flex()
        .flex_wrap()
        .min_h(height::SMALL)
        .gap_x(pt(10.))
        .gap_y(pt(4.))
        .child(words)
        .when(has_ways, |line| {
            let ways = div().h_flex().gap(pt(10.)).children(unblock).children(ways);
            line.child(ways.children(hand_over))
        });
    let reason = reason.map(|reason| div().pl(pt(22.)).text_color(p.faint).child(reason));
    Some(
        div()
            .v_flex()
            .detail()
            .text_color(p.soft)
            .child(line)
            .children(reason),
    )
}

impl Language {
    /// What an agent is doing right now, in few words.
    pub fn activity(self, activity: &Activity) -> SharedString {
        match activity {
            Activity::Thinking => self.thinking().into(),
            Activity::Writing => self.is_writing().into(),
            Activity::Using(call) => {
                let title = call.title.trim().lines().next().unwrap_or_default();
                self.doing_with(call.kind, title).into()
            }
        }
    }

    /// What a tool does.
    pub fn doing_with(self, kind: ToolKind, title: &str) -> String {
        match kind {
            ToolKind::Read => self.reading(title),
            ToolKind::Edit => self.changing(title),
            ToolKind::Search => self.searching_for(title),
            ToolKind::Run => self.running(title),
            ToolKind::Fetch => self.opening(title),
            ToolKind::Mia | ToolKind::Other => self.using(title),
        }
    }

    fn attempt_at(self, retry: &Retry) -> String {
        match retry.last {
            Some(last) => self.attempt_of(retry.attempt, last),
            None => self.attempt(retry.attempt),
        }
    }
}
