use std::collections::BTreeSet;

use gpui_kit::{
    base,
    component::{
        IndexPath, StyledExt as _,
        checkbox::Checkbox,
        date_picker::{DatePicker, DatePickerState},
        input::InputState,
        select::SelectState,
        time_field::{TimeField, TimeFieldState},
    },
    prelude::*,
    *,
};
use jiff::{SignedDuration, Timestamp, civil::Time, tz::TimeZone};
use mia_domain::{CronError, EventKind, ProjectId, Schedule, Wake, Watch, Weekly};

use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, KeyboardRing as _, Language, Named,
    TextSize as _, choice, height, hint, pt, radius, select, spoken, text_field,
    window::{desk::Desk, words::joined},
};

/// What wakes the bot, as the user is describing it. What was filled in for one kind stays while
/// they try another.
pub struct When {
    desk: Entity<Desk>,
    kind: Kind,
    /// Monday comes first.
    days: [bool; 7],
    /// The time of day, for some days or for one.
    time: Entity<TimeFieldState>,
    date: Entity<DatePickerState>,
    count: Entity<InputState>,
    unit: Unit,
    projects: Projects,
    events: BTreeSet<EventKind>,
    label: Entity<InputState>,
    number: Entity<InputState>,
    cron: Entity<InputState>,
    /// How long a missed run is made up for. `None` is as long as it usually makes sense.
    grace: Option<SignedDuration>,
}

pub type Projects = Entity<SelectState<Vec<Named<ProjectId>>>>;

/// What there is to choose a project from, with this one chosen.
pub fn projects(
    chosen: Option<ProjectId>,
    desk: &Entity<Desk>,
    window: &mut Window,
    cx: &mut App,
) -> Projects {
    let known = &desk.read(cx).workbench().projects;
    let at = known.iter().position(|it| Some(it.id) == chosen);
    let names = known.iter().map(|it| Named(it.id, it.name.clone().into()));
    let names: Vec<_> = names.collect();
    cx.new(|cx| SelectState::new(names, at.map(IndexPath::new), window, cx))
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Days,
    Every,
    Once,
    Event,
    Cron,
}

const KINDS: [Kind; 5] = [Kind::Days, Kind::Every, Kind::Once, Kind::Event, Kind::Cron];

#[derive(Clone, Copy, PartialEq)]
enum Unit {
    Minutes,
    Hours,
}

/// What is missing or wrong in the description.
#[derive(Clone, Debug, PartialEq)]
pub enum Lack {
    Day,
    Count,
    Date,
    /// It is over already.
    Past,
    Cron(CronError),
    Project,
    Event,
    Number,
}

impl When {
    pub fn new(
        wake: Option<&Wake>,
        desk: &Entity<Desk>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let l = cx.language();
        // On weekdays in the morning, unless the user wants something else.
        let mut kind = Kind::Days;
        let mut weekly = Weekly {
            time: Time::constant(9, 0, 0, 0),
            days: [true, true, true, true, true, false, false],
        };
        let (mut date, mut minutes, mut cron) = (None, 30, "");
        let (mut watch, mut wanted_grace) = (None, None);
        match wake {
            None => {}
            Some(Wake::On(it)) => (kind, watch) = (Kind::Event, Some(it)),
            Some(Wake::At { schedule, grace }) => {
                wanted_grace = Some(*grace).filter(|it| *it != schedule.usual_grace());
                match schedule {
                    Schedule::Every { minutes: every } => (kind, minutes) = (Kind::Every, *every),
                    Schedule::Once(at) => {
                        let at = at.to_zoned_datetime(TimeZone::system());
                        weekly.time = at.time();
                        (kind, date) = (Kind::Once, Some(at.date()));
                    }
                    Schedule::Cron(expression) => {
                        cron = expression.text();
                        match expression.weekly() {
                            Some(known) => weekly = known,
                            None => kind = Kind::Cron,
                        }
                    }
                }
            }
        }
        let (count, unit) = match minutes % 60 {
            0 => (minutes / 60, Unit::Hours),
            _ => (minutes, Unit::Minutes),
        };
        let mut field = |text: String, example: fn(Language) -> &'static str| {
            let field = cx.new(|cx| InputState::new(window, cx).default_value(text));
            hint(&field, example, window, cx);
            cx.observe(&field, |_, _, cx| cx.notify()).detach();
            field
        };
        let number = watch.and_then(|it| it.number);
        let count = field(count.to_string(), |_| "30");
        let label = field(
            watch.and_then(|it| it.label.clone()).unwrap_or_default(),
            |l| l.any(),
        );
        let number = field(number.map(|it| it.to_string()).unwrap_or_default(), |l| {
            l.any()
        });
        let cron = field(cron.into(), |_| "0 9 1 * *");
        let time = cx.new(|cx| {
            let mut time = TimeFieldState::new(window, cx);
            time.set_time(weekly.time, window, cx);
            time
        });
        let date = cx.new(|cx| {
            let mut picker = DatePickerState::new(window, cx)
                .date_format(l.format_of_a_day())
                .first_day_of_week(l.week()[0].weekday);
            if let Some(date) = date {
                picker.set_date(date, window, cx);
            }
            picker
        });
        cx.observe(&time, |_, _, cx| cx.notify()).detach();
        cx.observe(&date, |_, _, cx| cx.notify()).detach();
        // With one project there is nothing to choose.
        let known = &desk.read(cx).workbench().projects;
        let only = (known.len() == 1).then(|| known[0].id);
        let projects = projects(watch.map(|it| it.project).or(only), desk, window, cx);
        cx.observe(&projects, |_, _, cx| cx.notify()).detach();
        Self {
            desk: desk.clone(),
            kind,
            days: weekly.days,
            time,
            date,
            count,
            unit,
            projects,
            events: watch.map(|it| it.events.clone()).unwrap_or_default(),
            label,
            number,
            cron,
            grace: wanted_grace,
        }
    }

    /// What has been described, or what is still missing.
    pub fn wake(&self, cx: &App) -> Result<Wake, Lack> {
        let schedule = match self.kind {
            Kind::Event => return self.watch(cx).map(Wake::On),
            Kind::Days => {
                let weekly = Weekly {
                    time: self.time.read(cx).time(),
                    days: self.days,
                };
                Schedule::Cron(weekly.cron().ok_or(Lack::Day)?)
            }
            Kind::Every => {
                let count: Option<u32> = self.count.read(cx).value().trim().parse().ok();
                let unit = match self.unit {
                    Unit::Minutes => 1,
                    Unit::Hours => 60,
                };
                let minutes = count.and_then(|count| count.checked_mul(unit));
                Schedule::Every {
                    minutes: minutes.filter(|it| *it > 0).ok_or(Lack::Count)?,
                }
            }
            Kind::Once => {
                let date = self.date.read(cx).date().start().ok_or(Lack::Date)?;
                let at = date.to_datetime(self.time.read(cx).time());
                let at = at
                    .to_zoned_datetime(TimeZone::system())
                    .map_err(|_| Lack::Date)?;
                Schedule::Once(at.timestamp())
            }
            Kind::Cron => {
                let cron = self.cron.read(cx).value();
                Schedule::Cron(cron.trim().parse().map_err(Lack::Cron)?)
            }
        };
        let grace = self.grace.unwrap_or_else(|| schedule.usual_grace());
        Ok(Wake::At { schedule, grace })
    }

    fn watch(&self, cx: &App) -> Result<Watch, Lack> {
        let project = self.projects.read(cx).selected_value().copied();
        let label = self.label.read(cx).value().trim().to_owned();
        let number = self.number.read(cx).value();
        let number = number.trim().trim_start_matches('#');
        if self.events.is_empty() {
            return Err(Lack::Event);
        }
        Ok(Watch {
            project: project.ok_or(Lack::Project)?,
            events: self.events.clone(),
            label: Some(label).filter(|label| !label.is_empty()),
            number: match number {
                "" => None,
                number => Some(number.parse().map_err(|_| Lack::Number)?),
            },
        })
    }

    /// The lines of a [`form`](crate::form) in which the user describes it, with what is wrong
    /// with it if they are to know. The next times are said unless it `is_planned` like this
    /// already, for then the page shows them.
    pub fn lines(
        &self,
        lack: Option<&Lack>,
        is_planned: bool,
        cx: &mut Context<Self>,
    ) -> Vec<FormLine> {
        let l = cx.language();
        let wake = self.wake(cx);
        let kinds = KINDS.map(|kind| l.occasion(kind));
        let chosen = KINDS.iter().position(|kind| *kind == self.kind);
        let this = cx.weak_entity();
        let kinds = choice(
            "kind",
            kinds,
            chosen.unwrap_or_default(),
            move |nth, _, cx| {
                this.update(cx, |this, cx| {
                    this.kind = KINDS[nth];
                    cx.notify();
                })
                .ok();
            },
            cx,
        )
        .aria_label(l.when_it_runs());
        // It is as wide as its words, and scrolls in a window that is narrower.
        let kinds = div().id("kinds").flex().overflow_x_scroll().child(kinds);
        let control = div().v_flex().w_full().gap(pt(8.)).child(kinds);
        let control = control.child(match self.kind {
            Kind::Days => self.on_days(cx).into_any_element(),
            Kind::Every => self.every(cx).into_any_element(),
            Kind::Once => self.once(cx).into_any_element(),
            Kind::Event => self.on_event(cx).into_any_element(),
            Kind::Cron => self.expression(cx).into_any_element(),
        });
        let says = |wake: &Wake| !is_planned || matches!(wake, Wake::On(_));
        let next = wake.ok().filter(says);
        let now = self.desk.read(cx).now();
        let next = next.and_then(|wake| l.what_comes_next(&wake, now));
        let next = next.map(|next| spoken(next).list().text_color(cx.palette().soft));
        let when = FormLine::new(l.when_it_runs(), control)
            .note(next)
            .problem(lack.map(|lack| l.lack(lack)));
        let missed = (self.kind != Kind::Event).then(|| self.missed(cx));
        std::iter::once(when).chain(missed).collect()
    }

    /// What becomes of a run while mia is not running.
    fn missed(&self, cx: &mut Context<Self>) -> FormLine {
        let l = cx.language();
        let this = cx.weak_entity();
        let is_skipped = self.grace == Some(SignedDuration::ZERO);
        let name = l.if_mia_is_not_running();
        let control = choice(
            "missed",
            [l.make_up_for_it(), l.leave_it_out()],
            usize::from(is_skipped),
            move |nth, _, cx| {
                this.update(cx, |this, cx| {
                    this.grace = (nth == 1).then_some(SignedDuration::ZERO);
                    cx.notify();
                })
                .ok();
            },
            cx,
        );
        FormLine::new(name, control.aria_label(name))
    }

    fn on_days(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = cx.palette();
        let days = cx.language().week().iter().map(|day| {
            // They are kept from Monday on.
            let nth = day.weekday.to_monday_zero_offset() as usize;
            let is_chosen = self.days[nth];
            base::Toggle::new(("day", nth))
                .accessibility_label(&*day.full)
                .pressed(is_chosen)
                .on_change({
                    let this = cx.weak_entity();
                    move |chosen, _, _, cx| {
                        this.update(cx, |this, cx| {
                            this.days[nth] = chosen;
                            cx.notify();
                        })
                        .ok();
                    }
                })
                .keyboard_ring(cx)
                .flex()
                .items_center()
                .justify_center()
                .size(pt(22.))
                .rounded(radius::CONTROL)
                .border_1()
                .cursor_pointer()
                .list()
                .map(|it| match is_chosen {
                    true => it.bg(p.quiet).border_color(p.blue.sign),
                    false => it.bg(p.card).border_color(p.strong_line).text_color(p.soft),
                })
                .child(&*day.heading)
        });
        let days: Vec<_> = days.collect();
        div()
            .h_flex()
            .flex_wrap()
            .gap(pt(8.))
            .child(div().h_flex().gap(pt(4.)).children(days))
            .child(self.clock(cx))
    }

    fn clock(&self, cx: &App) -> impl IntoElement + use<> {
        let l = cx.language();
        div()
            .id("time")
            .role(Role::Group)
            .aria_label(l.time_of_day())
            .test_support()
            .child(TimeField::new(&self.time).h(height::SMALL))
    }

    fn every(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = cx.language();
        let this = cx.weak_entity();
        let units = choice(
            "unit",
            [l.in_minutes(), l.in_hours()],
            usize::from(self.unit == Unit::Hours),
            move |nth, _, cx| {
                this.update(cx, |this, cx| {
                    this.unit = [Unit::Minutes, Unit::Hours][nth];
                    cx.notify();
                })
                .ok();
            },
            cx,
        );
        let name = l.every();
        div()
            .h_flex()
            .gap(pt(6.))
            .child(div().list().child(name))
            .child(text_field(&self.count, name, cx).w(pt(52.)))
            .child(units.aria_label(l.unit()))
    }

    fn once(&self, cx: &App) -> impl IntoElement + use<> {
        let l = cx.language();
        let day = DatePicker::new(&self.date)
            .accessibility_label(l.day())
            .placeholder(l.choose_a_day())
            .h(height::SMALL)
            .w(pt(156.));
        div()
            .h_flex()
            .flex_wrap()
            .gap(pt(6.))
            .child(day)
            .child(self.clock(cx))
    }

    fn on_event(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = cx.language();
        let p = cx.palette();
        let boxes = |kinds: &'static [EventKind], cx: &mut Context<Self>| {
            let boxes = kinds.iter().map(|kind| {
                let kind = *kind;
                Checkbox::new(("event", kind as usize))
                    .label(l.of_its_own(kind))
                    .accessibility_label(l.event_in_full(kind))
                    .checked(self.events.contains(&kind))
                    .on_change(cx.listener(move |this, checked, _, cx| {
                        match checked {
                            true => this.events.insert(kind),
                            false => this.events.remove(&kind),
                        };
                        cx.notify();
                    }))
            });
            boxes.collect::<Vec<_>>()
        };
        let group = |name: &'static str, boxes: Vec<Checkbox>| {
            div()
                .v_flex()
                .flex_1()
                .min_w(pt(124.))
                .gap(pt(6.))
                .child(div().label().text_color(p.soft).child(name))
                .children(boxes)
        };
        let field = |name: &'static str, field: &Entity<InputState>| {
            div()
                .v_flex()
                .flex_1()
                .min_w(pt(100.))
                .gap(pt(4.))
                .child(div().label().text_color(p.soft).child(name))
                .child(text_field(field, name, cx).w_full())
        };
        let name = l.project();
        let fields = div()
            .flex()
            .flex_wrap()
            .gap(pt(10.))
            .child(field(l.only_with_the_label(), &self.label))
            .child(field(l.only_the_number(), &self.number));
        let project = select(&self.projects, name, cx)
            .placeholder(l.choose_a_project())
            .w_full();
        let pulls = boxes(&EventKind::ALL[..5], cx);
        let issues = boxes(&EventKind::ALL[5..], cx);
        div()
            .v_flex()
            .gap(pt(10.))
            .child(project)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(pt(10.))
                    .child(group(l.pull_request(), pulls))
                    .child(group(l.issue(), issues)),
            )
            .child(fields)
    }

    fn expression(&self, cx: &App) -> impl IntoElement + use<> {
        let l = cx.language();
        let hint = l.fields_of_cron();
        div()
            .v_flex()
            .gap(pt(4.))
            .child(
                text_field(&self.cron, l.cron_expression(), cx)
                    .code()
                    .max_w(pt(216.)),
            )
            .child(spoken(hint).label().text_color(cx.palette().faint))
    }
}

impl Language {
    fn occasion(self, kind: Kind) -> &'static str {
        match kind {
            Kind::Days => self.on_days(),
            Kind::Every => self.at_an_interval(),
            Kind::Once => self.once(),
            Kind::Event => self.on_github(),
            Kind::Cron => "Cron",
        }
    }

    /// The next three times, if any, or how it learns of what it waits for.
    fn what_comes_next(self, wake: &Wake, now: Timestamp) -> Option<SharedString> {
        let schedule = match wake {
            Wake::At { schedule, .. } => schedule,
            Wake::On(_) => {
                let words = self.how_mia_looks_for_events();
                return Some(words.into());
            }
        };
        let zone = TimeZone::system();
        let next = |after: &Timestamp| schedule.next_after(*after, &zone);
        let times = std::iter::successors(next(&now), next).take(3);
        // A line ends between two of them, and not within one.
        let times = times.map(|at| self.moment(at, now, &zone).replace(' ', "\u{a0}"));
        let times: Vec<_> = times.collect();
        if times.is_empty() {
            return None;
        }
        Some(self.next_times(&joined(times)).into())
    }

    /// An event below the name of what it happens to.
    fn of_its_own(self, kind: EventKind) -> &'static str {
        match kind {
            EventKind::PullRequestOpened | EventKind::IssueOpened => self.is_opened(),
            EventKind::PullRequestReviewed => self.is_reviewed(),
            EventKind::PullRequestCommented | EventKind::IssueCommented => self.is_commented(),
            EventKind::PullRequestClosed => self.is_closed(),
            EventKind::ChecksFinished => self.checks_are_finished(),
            EventKind::IssueLabeled => self.is_labelled(),
            EventKind::IssueAssigned => self.is_assigned(),
        }
    }

    fn event_in_full(self, kind: EventKind) -> String {
        let what = match kind as usize {
            ..5 => self.pull_request(),
            _ => self.issue(),
        };
        self.event_of(self.of_its_own(kind), what)
    }

    pub fn lack(self, lack: &Lack) -> SharedString {
        let words = match lack {
            Lack::Day => self.choose_at_least_one_day(),
            Lack::Count => self.has_to_be_above_zero(),
            Lack::Date => self.choose_a_day(),
            Lack::Past => self.this_time_is_over(),
            Lack::Project => self.choose_a_project(),
            Lack::Event => self.choose_what_it_waits_for(),
            Lack::Number => self.a_number_is_like(),
            Lack::Cron(CronError::FieldCount(count)) => {
                return self.parts_of_an_expression(*count).into();
            }
            Lack::Cron(CronError::Field(part, _)) => {
                return self.makes_no_sense(part).into();
            }
        };
        words.into()
    }
}
