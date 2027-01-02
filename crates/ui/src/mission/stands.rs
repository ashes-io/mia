use gpui_kit::{component::StyledExt as _, prelude::*, *};
use jiff::Timestamp;
use mia_domain::{Ending, ItemState, Leads, Mission, MissionState, SessionState, Workbench};

use super::Everybody;
use crate::{ActivePalette as _, Language, Sign, pt, sign::sign_color, window::words::joined};

/// How a mission stands, in a sign and a few words.
pub struct MissionStands {
    pub sign: Sign,
    pub words: String,
}

impl MissionStands {
    pub fn of(mission: &Mission, workbench: &Workbench, l: Language) -> Self {
        let awaits_landing = mission
            .landing
            .and_then(|id| workbench.session(id))
            .is_some_and(mia_domain::Session::is_undecided);
        let (sign, words) = match mission.state() {
            _ if mission.standstill().is_some() => (Sign::NeedsYou, l.needs_you_now()),
            _ if awaits_landing => (Sign::NeedsYou, l.changes_wait_for_you()),
            MissionState::AtWork => return Self::at_work(mission, workbench, l),
            MissionState::Stopped(_) => (Sign::Stopped, l.mission_is_paused()),
            MissionState::Over(Ending::Reached) => (Sign::Done, l.goal_is_reached()),
            MissionState::Over(Ending::GivenUp) => (Sign::Failed, l.goal_is_given_up()),
            MissionState::Over(Ending::Canceled) => (Sign::Stopped, l.mission_is_canceled()),
        };
        let words = words.into();
        Self { sign, words }
    }

    fn at_work(mission: &Mission, workbench: &Workbench, l: Language) -> Self {
        let everybody = Everybody::of(mission, workbench);
        // Whoever tries again by itself needs nobody.
        let is_stuck = |state: &SessionState| state.needs_user(Timestamp::MIN);
        let (sign, words) = match everybody.running().count() {
            // Of all that goes on, this matters most to the user.
            _ if everybody.present().any(|one| is_stuck(&one.session.state)) => {
                (Sign::NeedsYou, l.needs_you_now().into())
            }
            0 => (Sign::Waiting, l.nobody_works_now().into()),
            count => (Sign::AtWork, l.so_many_work(count)),
        };
        Self { sign, words }
    }
}

/// How many items of a mission are done, and how many somebody has begun with. What was canceled
/// counts for nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    pub done: usize,
    pub begun: usize,
    pub all: usize,
}

impl Progress {
    pub fn of(mission: &Mission, workbench: &Workbench) -> Self {
        if let Some(workflow) = &mission.workflow
            && !workflow.calls.is_empty()
        {
            return Self {
                done: workflow.calls.iter().filter(|call| call.is_over()).count(),
                begun: workflow
                    .calls
                    .iter()
                    .filter(|call| !call.is_over() && call.member.is_some())
                    .count(),
                all: workflow.calls.len(),
            };
        }
        let parts = workbench.parts_of(mission.id).map(|item| item.state());
        let parts = parts.filter(|state| **state != ItemState::Canceled);
        let none = Self {
            done: 0,
            begun: 0,
            all: 0,
        };
        parts.fold(none, |sum, state| Self {
            done: sum.done + usize::from(*state == ItemState::Done),
            begun: sum.begun + usize::from(!matches!(state, ItemState::Done | ItemState::Planned)),
            all: sum.all + 1,
        })
    }

    /// A part for each item, in the colours of the signs.
    pub fn bar(self, cx: &App) -> Div {
        /// With more items than this the gaps would leave nothing of the parts.
        const APART: usize = 30;

        let p = cx.palette();
        let gap = if self.all > APART { 0. } else { 3. };
        let parts = (0..self.all).map(move |nth| {
            let color = match nth {
                nth if nth < self.done => sign_color(Sign::Done, p),
                nth if nth < self.done + self.begun => sign_color(Sign::AtWork, p),
                _ => p.track,
            };
            div()
                .flex_1()
                .h_full()
                .bg(color)
                .when(gap > 0., |it| it.rounded(pt(2.)))
        });
        div()
            .h_flex()
            .flex_1()
            .min_w_0()
            .h(pt(4.))
            .gap(pt(gap))
            .rounded(pt(2.))
            .overflow_hidden()
            .children(parts)
    }
}

impl Language {
    /// How long a mission goes on, or went on before it stopped.
    pub fn time_of_mission(self, mission: &Mission, now: Timestamp) -> String {
        let until = match mission.is_at_work() {
            true => now,
            false => mission.since(),
        };
        self.elapsed(until.duration_since(mission.used().since))
    }

    /// What a mission is called: by its goal.
    pub fn mission(self, mission: &Mission, workbench: &Workbench) -> SharedString {
        let goal = workbench.item(mission.terms.goal);
        goal.map_or_else(|| self.a_mission().into(), |goal| goal.title.clone().into())
    }

    /// Who leads or looks after it, how it is arranged, and in which project it is.
    pub fn about_mission(self, mission: &Mission, workbench: &Workbench) -> String {
        let formation = mission.terms.formation;
        let bot = workbench.bot(mission.space.bot).map(|bot| self.bot(bot));
        let bot = bot.map(|bot| match formation.arrangement().lead {
            Leads::Bot => self.led_by(&bot),
            Leads::Member | Leads::Script => self.looked_after_by(&bot),
        });
        let project = workbench.project_name(mission.space.project);
        joined(
            [bot, Some(self.formation(formation).into()), project]
                .into_iter()
                .flatten(),
        )
    }
}
