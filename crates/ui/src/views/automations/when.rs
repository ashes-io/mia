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
use jiff::{
    SignedDuration, Timestamp,
    civil::{Time, Weekday},
    tz::TimeZone,
};
use mia_domain::{CronError, EventKind, ProjectId, Schedule, Wake, Watch, Weekly};

use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, KeyboardRing as _, Language, Named,
    TextSize as _, choice, height, pt, radius, select, spoken, text_field,
    window::{desk::Desk, words::joined},
};

/// What wakes the bot, as the user is describing it. What was filled in for one kind stays while
/// they try another.
pub struct When {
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
        let mut field = |text: String, hint: &'static str| {
            let field = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(hint)
                    .default_value(text)
            });
            cx.observe(&field, |_, _, cx| cx.notify()).detach();
            field
        };
        let number = watch.and_then(|it| it.number);
        let count = field(count.to_string(), "30");
        let label = field(
            watch.and_then(|it| it.label.clone()).unwrap_or_default(),
            l.pick("Any", "不限"),
        );
        let number = field(
            number.map(|it| it.to_string()).unwrap_or_default(),
            l.pick("Any", "不限"),
        );
        let cron = field(cron.into(), "0 9 1 * *");
        let time = cx.new(|cx| {
            let mut time = TimeFieldState::new(window, cx);
            time.set_time(weekly.time, window, cx);
            time
        });
        let date = cx.new(|cx| {
            let mut picker = DatePickerState::new(window, cx)
                .date_format(l.pick("%a %-d %b %Y", "%Y 年 %-m 月 %-d 日"))
                .first_day_of_week(Weekday::Monday);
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
        .aria_label(l.pick("When", "什么时候"));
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
        let next = next.and_then(|wake| l.what_comes_next(&wake));
        let next = next.map(|next| spoken(next).list().text_color(cx.palette().soft));
        let when = FormLine::new(l.pick("When", "什么时候"), control)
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
        let name = l.pick("If mia is not running then", "如果那时 mia 没有运行");
        let control = choice(
            "missed",
            [
                l.pick("Make up for it", "之后补上"),
                l.pick("Leave it out", "跳过"),
            ],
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
        let days = cx.language().week().into_iter().enumerate();
        let days = days.map(|(nth, (name, short))| {
            let is_chosen = self.days[nth];
            base::Toggle::new(("day", nth))
                .accessibility_label(name)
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
                .child(short)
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
            .aria_label(l.pick("Time", "时间"))
            .test_support()
            .child(TimeField::new(&self.time).h(height::SMALL))
    }

    fn every(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = cx.language();
        let this = cx.weak_entity();
        let units = choice(
            "unit",
            [l.pick("minutes", "分钟"), l.pick("hours", "小时")],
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
        let name = l.pick("Every", "每隔");
        div()
            .h_flex()
            .gap(pt(6.))
            .child(div().list().child(name))
            .child(text_field(&self.count, name, cx).w(pt(52.)))
            .child(units.aria_label(l.pick("Unit", "单位")))
    }

    fn once(&self, cx: &App) -> impl IntoElement + use<> {
        let l = cx.language();
        let day = DatePicker::new(&self.date)
            .accessibility_label(l.pick("Day", "日期"))
            .placeholder(l.pick("Choose a day", "选一天"))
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
        let name = l.pick("Project", "项目");
        let fields = div()
            .flex()
            .flex_wrap()
            .gap(pt(10.))
            .child(field(
                l.pick("Only with the label", "只看有这个标签的"),
                &self.label,
            ))
            .child(field(
                l.pick("Only the number", "只看这个编号"),
                &self.number,
            ));
        let project = select(&self.projects, name, cx)
            .placeholder(l.pick("Choose a project", "选一个项目"))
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
                    .child(group("Pull request", pulls))
                    .child(group("Issue", issues)),
            )
            .child(fields)
    }

    fn expression(&self, cx: &App) -> impl IntoElement + use<> {
        let l = cx.language();
        let hint = l.pick(
            "Minute, hour, day of the month, month, day of the week",
            "分、时、日、月、星期几",
        );
        div()
            .v_flex()
            .gap(pt(4.))
            .child(
                text_field(&self.cron, l.pick("Cron expression", "Cron 表达式"), cx)
                    .code()
                    .max_w(pt(216.)),
            )
            .child(spoken(hint).label().text_color(cx.palette().faint))
    }
}

impl Language {
    fn occasion(self, kind: Kind) -> &'static str {
        match kind {
            Kind::Days => self.pick("Days", "按天"),
            Kind::Every => self.pick("Interval", "每隔"),
            Kind::Once => self.pick("Once", "一次"),
            Kind::Event => self.pick("GitHub", "GitHub 上"),
            Kind::Cron => "Cron",
        }
    }

    /// The next three times, if any, or how it learns of what it waits for.
    fn what_comes_next(self, wake: &Wake) -> Option<SharedString> {
        let schedule = match wake {
            Wake::At { schedule, .. } => schedule,
            Wake::On(_) => {
                let words = self.pick(
                    "mia looks every minute. What happened before now does not count.",
                    "mia 每分钟看一次，之前发生的不算。",
                );
                return Some(words.into());
            }
        };
        let (now, zone) = (Timestamp::now(), TimeZone::system());
        let next = |after: &Timestamp| schedule.next_after(*after, &zone);
        let times = std::iter::successors(next(&now), next).take(3);
        let times: Vec<_> = times.map(|at| self.moment(at, now, &zone)).collect();
        if times.is_empty() {
            return None;
        }
        let times = joined(times);
        Some(match self {
            Self::English => format!("Next: {times}").into(),
            Self::Chinese => format!("接下来：{times}").into(),
        })
    }

    /// An event below the name of what it happens to.
    fn of_its_own(self, kind: EventKind) -> &'static str {
        match kind {
            EventKind::PullRequestOpened | EventKind::IssueOpened => self.pick("Opened", "新建"),
            EventKind::PullRequestReviewed => self.pick("Reviewed", "有审查意见"),
            EventKind::PullRequestCommented | EventKind::IssueCommented => {
                self.pick("Commented", "有新评论")
            }
            EventKind::PullRequestClosed => self.pick("Merged or closed", "合并或关闭"),
            EventKind::ChecksFinished => self.pick("Checks finished", "检查跑完"),
            EventKind::IssueLabeled => self.pick("Labelled", "加了标签"),
            EventKind::IssueAssigned => self.pick("Assigned to you", "分配给你"),
        }
    }

    fn event_in_full(self, kind: EventKind) -> String {
        let what = match kind as usize {
            ..5 => "Pull request",
            _ => "Issue",
        };
        format!("{what}: {}", self.of_its_own(kind))
    }

    pub fn lack(self, lack: &Lack) -> SharedString {
        let words = match lack {
            Lack::Day => self.pick("Choose at least one day", "至少选一天"),
            Lack::Count => self.pick("This has to be a number above zero", "要填一个大于零的数"),
            Lack::Date => self.pick("Choose a day", "选一天"),
            Lack::Past => self.pick("This time is over already", "这个时间已经过去了"),
            Lack::Project => self.pick("Choose a project", "选一个项目"),
            Lack::Event => self.pick("Choose what it waits for", "选一下要等什么"),
            Lack::Number => self.pick("The number has to be like 214", "编号要像 214 这样"),
            Lack::Cron(CronError::FieldCount(count)) => {
                return match self {
                    Self::English => format!("An expression has five parts, and this has {count}"),
                    Self::Chinese => format!("表达式有五段，这里有 {count} 段"),
                }
                .into();
            }
            Lack::Cron(CronError::Field(part, _)) => {
                return match self {
                    Self::English => format!("“{part}” makes no sense here"),
                    Self::Chinese => format!("看不懂“{part}”"),
                }
                .into();
            }
        };
        words.into()
    }
}
