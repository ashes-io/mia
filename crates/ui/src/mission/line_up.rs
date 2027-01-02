use std::rc::Rc;

use gpui_kit::{component::StyledExt as _, prelude::*, *};
use mia_domain::{
    AgentChoice, Bot, Chosen, CustomDuty, Duty, Formation, Leads, Manner, PassedOver, Team,
    TeamEntry, TeamRow, WhyNot,
};

use crate::{
    ActiveLanguage as _, ActivePalette as _, Language, Sign, TextSize as _, height, portrait, pt,
    rows, sign, spoken,
    team::{People, duty_tag, sign_of, whoever_does_it},
    window::desk::Desk,
};

/// Who does what in a mission, if it began now.
pub struct LineUp<'a> {
    /// Begins the mission.
    pub bot: &'a Bot,
    pub formation: Formation,
    /// Without one, everybody runs as the bot.
    pub team: Option<&'a Team>,
    /// The duties that the user has added.
    pub own: &'a [CustomDuty],
    /// Those that have to judge something besides whoever always does in this formation.
    pub also_judge: &'a [Duty],
}

type OnChange = Rc<dyn Fn(TeamRow, &mut Window, &mut App)>;

impl LineUp<'_> {
    /// A row for each duty with whoever does it now, and why, if that is not the first choice.
    /// `on_change` gets a row as the user wants it.
    pub fn table(
        &self,
        desk: &Entity<Desk>,
        people: &Rc<People>,
        on_change: impl Fn(TeamRow, &mut Window, &mut App) + 'static,
        cx: &App,
    ) -> Div {
        let on_change: OnChange = Rc::new(on_change);
        let work = self.who(&Duty::Build, None, people).1.ok();
        let work = work.map(|chosen| chosen.runs);
        let lines = self.duties().into_iter().map(|duty| {
            if duty == Duty::Lead && self.formation.arrangement().lead == Leads::Bot {
                return self.bot_leads(cx).into_any_element();
            }
            let judges = duty.manner(self.own) == Manner::Judges;
            let judged = work.as_ref().filter(|_| judges);
            let (row, chosen) = self.who(&duty, judged, people);
            let why = cx.language().why_this_one(&row, &chosen, judged, people);
            let (nth, runs) = match &chosen {
                Ok(chosen) => (chosen.entry, Some(&chosen.runs)),
                Err(_) => (0, None),
            };
            let on_change = on_change.clone();
            let entries = row.entries.clone();
            let set = move |entries: Vec<TeamEntry>, window: &mut Window, cx: &mut App| {
                // Somebody else in a place is whom the user wants. Whoever is taken out is just gone.
                let mut places = entries.iter().zip(&row.entries);
                let wanted = places.position(|(now, was)| now.who != was.who);
                let wanted = wanted.filter(|_| entries.len() == row.entries.len());
                let row = TeamRow {
                    entries,
                    ..row.clone()
                };
                let row = match wanted {
                    Some(entry) => row.led_by(entry),
                    None => row,
                };
                on_change(row, window, cx);
            };
            let who = whoever_does_it(desk, people, &entries, (nth, runs), set, cx);
            self.row(&duty, who, why, cx).into_any_element()
        });
        rows(lines, cx)
    }

    /// Those that a mission of this formation has work for.
    fn duties(&self) -> Vec<Duty> {
        let rules = self.formation.arrangement();
        let judges = rules.judges();
        let has_work = |duty: &Duty| match duty {
            Duty::Lead => rules.lead != Leads::Script,
            duty if duty.manner(self.own) == Manner::Judges => {
                judges.is_empty() || judges.contains(duty) || self.also_judge.contains(duty)
            }
            _ => true,
        };
        let known = Duty::OWN.into_iter().filter(has_work);
        let own = self.own.iter().map(|duty| Duty::Custom(duty.id));
        known.chain(own).collect()
    }

    fn who(
        &self,
        duty: &Duty,
        judged: Option<&AgentChoice>,
        people: &People,
    ) -> (TeamRow, Result<Chosen, Vec<PassedOver>>) {
        let staff = people.staff();
        let judges = duty.manner(self.own) == Manner::Judges;
        let row = staff.duty_row(self.bot, duty.clone(), judges, self.team);
        let chosen = staff.choose(self.bot, &row, judged);
        (row, chosen)
    }

    /// Its own session goes on, so there is nothing to choose.
    fn bot_leads(&self, cx: &App) -> impl IntoElement + use<> {
        let (l, p) = (cx.language(), cx.palette());
        let who = div()
            .h_flex()
            .h(height::CONTROL)
            .gap(pt(7.))
            .second()
            .child(portrait(self.bot.portrait, pt(15.)))
            .child(spoken(l.bot(self.bot)))
            .child(spoken(l.home_session()).text_color(p.faint));
        self.row(&Duty::Lead, who, None, cx)
    }

    fn row<E: IntoElement>(
        &self,
        duty: &Duty,
        who: E,
        why: Option<(Option<Sign>, String)>,
        cx: &App,
    ) -> impl IntoElement + use<E> {
        let (l, p) = (cx.language(), cx.palette());
        let name = SharedString::from(l.duty(duty, self.own));
        let why = why.map(|(what, words)| {
            div()
                .h_flex()
                .min_w_0()
                .gap(pt(5.))
                .children(what.map(|what| sign(what, pt(12.), cx)))
                .child(spoken(words).min_w_0().second().text_color(p.soft))
        });
        div()
            .id(ElementId::Name(name.clone()))
            .role(Role::Group)
            .aria_label(name)
            .test_support()
            .flex()
            .flex_wrap()
            .items_center()
            .min_h(pt(42.))
            .gap_x(pt(10.))
            .gap_y(pt(4.))
            .px(pt(12.))
            .py(pt(6.))
            .child(div().w(pt(80.)).flex().child(duty_tag(duty, self.own, cx)))
            .child(who)
            .children(why)
    }
}

impl Language {
    /// In a few words why somebody does a duty who is not the first choice, or who was chosen for
    /// being different from the work that they judge.
    fn why_this_one(
        self,
        row: &TeamRow,
        chosen: &Result<Chosen, Vec<PassedOver>>,
        judged: Option<&AgentChoice>,
        people: &People,
    ) -> Option<(Option<Sign>, String)> {
        let chosen = match chosen {
            Ok(chosen) => chosen,
            Err(_) => return Some((Some(Sign::Failed), self.nobody_can_do_it().into())),
        };
        if let Some(until) = chosen.waits_until {
            let why = WhyNot::Limited(until);
            return Some((Some(sign_of(&why)), self.why_not(&why, people.now).into()));
        }
        let cannot = |it: &&PassedOver| !matches!(it.why, WhyNot::Shares(_));
        if let Some(PassedOver { entry, why }) = chosen.passed_over.iter().find(cannot) {
            let who = &row.entries[*entry].who;
            return Some((Some(sign_of(why)), self.instead_of(who, why, people)));
        }
        judged?;
        let words = match chosen.shares {
            Some(_) => self.shares_with_the_builder(),
            None => self.runs_elsewhere(),
        };
        Some((None, words.into()))
    }
}
