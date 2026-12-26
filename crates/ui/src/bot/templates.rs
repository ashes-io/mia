use gpui_kit::{component::StyledExt as _, prelude::*, *};
use jiff::{Timestamp, civil::Time, tz::TimeZone};
use mia_domain::{Bot, Character, Person, Plan, Portrait, RunIn, Schedule, Wake, Weekly};
use mia_language::Language as Words;

use crate::{
    ActiveLanguage as _, ActivePalette as _, Banner, HEADING, Language, Stands, Surfaces as _,
    TextSize as _, Tones, pt,
};

/// A bot to begin with. Everything about it can be changed.
pub struct Template {
    /// Who it is, unless another bot is that already.
    looks: Person,
    name: Text,
    /// What it is for, in one sentence.
    job: Text,
    identity: Text,
    /// What it could do without being told.
    habit: Option<Habit>,
}

/// Something a bot does at nine o'clock on some days.
pub struct Habit {
    name: Text,
    instructions: Text,
    /// Monday comes first.
    days: [bool; 7],
}

type Text = fn(Words) -> &'static str;

/// What developers need most often, the most useful one first.
pub const TEMPLATES: [Template; 5] = [
    Template {
        looks: Person::Headphones,
        name: Words::builder,
        job: Words::builder_job,
        identity: Words::builder_identity,
        habit: None,
    },
    Template {
        looks: Person::Elder,
        name: Words::reviewer,
        job: Words::reviewer_job,
        identity: Words::reviewer_identity,
        habit: Some(Habit {
            name: Words::reviewer_habit,
            instructions: Words::reviewer_habit_instructions,
            days: WORKDAYS,
        }),
    },
    Template {
        looks: Person::Pencil,
        name: Words::docs_keeper,
        job: Words::docs_keeper_job,
        identity: Words::docs_keeper_identity,
        habit: Some(Habit {
            name: Words::docs_keeper_habit,
            instructions: Words::docs_keeper_habit_instructions,
            days: [true, false, false, false, false, false, false],
        }),
    },
    Template {
        looks: Person::Raincoat,
        name: Words::release_manager,
        job: Words::release_manager_job,
        identity: Words::release_manager_identity,
        habit: None,
    },
    Template {
        looks: Person::StrawHat,
        name: Words::issue_sorter,
        job: Words::issue_sorter_job,
        identity: Words::issue_sorter_identity,
        habit: Some(Habit {
            name: Words::issue_sorter_habit,
            instructions: Words::issue_sorter_habit_instructions,
            days: WORKDAYS,
        }),
    },
];

const WORKDAYS: [bool; 7] = [true, true, true, true, true, false, false];

impl Template {
    pub fn name(&self, l: Language) -> &'static str {
        (self.name)(*l)
    }

    pub fn job(&self, l: Language) -> &'static str {
        (self.job)(*l)
    }

    /// Who the bot is and how it works, in Markdown.
    pub fn identity(&self, l: Language) -> &'static str {
        (self.identity)(*l)
    }

    pub fn habit(&self) -> Option<&Habit> {
        self.habit.as_ref()
    }

    /// When a bot that begins with it starts to work, in a few words.
    fn starts(&self, l: Language, now: Timestamp) -> String {
        match self.habit().and_then(|habit| habit.plan(l)) {
            Some(plan) => l.wake(&plan.wake, now, &TimeZone::system()),
            None => l.when_told_to().into(),
        }
    }

    /// All that its card says.
    pub fn spoken(&self, l: Language, now: Timestamp) -> String {
        let (name, job, starts) = (self.name(l), self.job(l), self.starts(l, now));
        format!("{name}, {job}, {starts}")
    }

    /// Draws it on a card: on the banner of whom it would be, what it is called and when it starts,
    /// and below what it is for.
    pub fn on_card<T: Styled + ParentElement>(
        &self,
        card: T,
        portrait: Portrait,
        now: Timestamp,
        cx: &App,
    ) -> T {
        let l = cx.language();
        let tones = Tones::of(portrait.tones(), cx.palette());
        let starts = div().second().text_color(tones.soft_on_banner());
        let banner = Banner::new(portrait, pt(74.), Stands::Right).tops_card();
        card.v_flex()
            .items_stretch()
            .justify_start()
            .card(cx)
            .child(
                banner.child(
                    div()
                        .v_flex()
                        .min_w_0()
                        .child(div().title().font_weight(HEADING).child(self.name(l)))
                        .child(starts.child(self.starts(l, now))),
                ),
            )
            .child(
                div()
                    .px(pt(14.))
                    .pt(pt(11.))
                    .pb(pt(14.))
                    .detail()
                    .text_color(cx.palette().soft)
                    .child(self.job(l)),
            )
    }
}

impl Habit {
    /// The same as an automation. `None` if there is no day on which it is due.
    pub fn plan(&self, l: Language) -> Option<Plan> {
        let time = Time::constant(9, 0, 0, 0);
        let days = self.days;
        let schedule = Schedule::Cron(Weekly { time, days }.cron()?);
        let grace = schedule.usual_grace();
        Some(Plan {
            name: (self.name)(*l).into(),
            wake: Wake::At { schedule, grace },
            instructions: (self.instructions)(*l).into(),
            run_in: RunIn::Home,
            precheck: None,
        })
    }
}

/// Portraits that none of these bots has, one for each template and at last one for none.
pub fn free_portraits(bots: &[Bot]) -> Vec<Portrait> {
    let mut taken: Vec<_> = bots.iter().map(|bot| bot.portrait).collect();
    let looks = TEMPLATES.iter().map(|it| Some(Character::Person(it.looks)));
    for wanted in looks.chain([None]) {
        taken.push(Portrait::for_new_bot(wanted, &taken));
    }
    taken.split_off(bots.len())
}
