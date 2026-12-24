//! Times and rules in words that nobody has to know cron for.

use jiff::{Timestamp, ZonedDateTime, civil::Weekday, tz::TimeZone};
use mia_domain::{Cron, Outcome, RunResult, Schedule, Setback, Wake, Watch, Weekly};

use crate::Language;

/// Monday comes first.
const WEEK: [Weekday; 7] = [
    Weekday::Monday,
    Weekday::Tuesday,
    Weekday::Wednesday,
    Weekday::Thursday,
    Weekday::Friday,
    Weekday::Saturday,
    Weekday::Sunday,
];

const WORKDAYS: [bool; 7] = [true, true, true, true, true, false, false];

impl Language {
    /// What wakes the bot.
    pub fn wake(self, wake: &Wake, now: Timestamp, zone: &TimeZone) -> String {
        match wake {
            Wake::At { schedule, .. } => self.schedule(schedule, now, zone),
            Wake::On(watch) => self.watch(watch),
        }
    }

    fn schedule(self, schedule: &Schedule, now: Timestamp, zone: &TimeZone) -> String {
        match schedule {
            Schedule::Every { minutes: 60 } => self.every_hour().into(),
            Schedule::Every { minutes } if minutes % 60 == 0 => self.every_hours(minutes / 60),
            Schedule::Every { minutes } => self.every_minutes(*minutes),
            Schedule::Once(at) => self.moment(*at, now, zone),
            Schedule::Cron(cron) => match cron.weekly() {
                Some(weekly) => self.weekly(&weekly),
                None => self.expression(cron),
            },
        }
    }

    fn weekly(self, weekly: &Weekly) -> String {
        let clock = weekly.time.strftime("%H:%M").to_string();
        let days = weekly.days;
        let chosen: Vec<_> = (WEEK.into_iter().zip(days))
            .filter_map(|(day, chosen)| chosen.then_some(day))
            .collect();
        match (self, &chosen[..]) {
            (_, [_, _, _, _, _, _, _]) => self.every_day_at(&clock),
            _ if days == WORKDAYS => self.weekdays_at(&clock),
            (Self::English, [day]) => format!("{}s at {clock}", self.weekday(*day)),
            (Self::English, days) => {
                let days: Vec<_> = days.iter().map(|day| &self.weekday(*day)[..3]).collect();
                format!("{} at {clock}", days.join(", "))
            }
            (Self::Chinese, days) => {
                let days: Vec<_> = days.iter().map(|day| self.short_weekday(*day)).collect();
                format!("每周{} {clock}", days.join("、"))
            }
        }
    }

    fn expression(self, cron: &Cron) -> String {
        format!("Cron {}", cron.text())
    }

    fn watch(self, watch: &Watch) -> String {
        let mut events = Vec::new();
        for event in watch.events.iter().map(|kind| self.event(*kind)) {
            // A comment is a comment, wherever it stands.
            if !events.contains(&event) {
                events.push(event);
            }
        }
        let about = [
            watch.number.map(|number| format!("#{number}")),
            watch.label.clone(),
        ];
        let about: Vec<_> = about.into_iter().flatten().collect();
        let events = events.join(self.between_things());
        let mut letters = events.chars();
        let events: String = letters
            .next()
            .map(|first| first.to_uppercase().chain(letters).collect())
            .unwrap_or_default();
        match (&about[..], self) {
            ([], _) => events,
            (about, Self::English) => format!("{events} ({})", about.join(", ")),
            (about, Self::Chinese) => format!("{events}（{}）", about.join("，")),
        }
    }

    pub fn weekday(self, day: Weekday) -> &'static str {
        match day {
            Weekday::Monday => self.monday(),
            Weekday::Tuesday => self.tuesday(),
            Weekday::Wednesday => self.wednesday(),
            Weekday::Thursday => self.thursday(),
            Weekday::Friday => self.friday(),
            Weekday::Saturday => self.saturday(),
            Weekday::Sunday => self.sunday(),
        }
    }

    fn short_weekday(self, day: Weekday) -> &'static str {
        match day {
            Weekday::Monday => self.mo(),
            Weekday::Tuesday => self.tu(),
            Weekday::Wednesday => self.we(),
            Weekday::Thursday => self.th(),
            Weekday::Friday => self.fr(),
            Weekday::Saturday => self.sa(),
            Weekday::Sunday => self.su(),
        }
    }

    /// The days of the week, Monday first, in full and in a letter or two.
    pub fn week(self) -> [(&'static str, &'static str); 7] {
        WEEK.map(|day| (self.weekday(day), self.short_weekday(day)))
    }

    /// A time as people say it, with as much of the date as it takes.
    pub fn moment(self, at: Timestamp, now: Timestamp, zone: &TimeZone) -> String {
        let (at, now) = (
            at.to_zoned_datetime(zone.clone()),
            now.to_zoned_datetime(zone.clone()),
        );
        let clock = at.strftime("%H:%M");
        match (self.nearby(&at, &now), self) {
            (Some(day), Self::English) => format!("{day}, {clock}"),
            (Some(day), Self::Chinese) => format!("{day} {clock}"),
            (None, _) => format!("{} {clock}", self.date(&at, &now)),
        }
    }

    /// The same in the few letters that fit at the end of a line.
    pub fn soon(self, at: Timestamp, now: Timestamp, zone: &TimeZone) -> String {
        let (at, now) = (
            at.to_zoned_datetime(zone.clone()),
            now.to_zoned_datetime(zone.clone()),
        );
        let clock = at.strftime("%H:%M");
        let days = now
            .date()
            .until(at.date())
            .map_or(i32::MAX, |it| it.get_days());
        match (days, self) {
            (0, _) => clock.to_string(),
            (1..7, Self::English) => format!("{} {clock}", &self.weekday(at.weekday())[..3]),
            (1..7, Self::Chinese) => format!("{} {clock}", self.weekday(at.weekday())),
            (_, Self::English) => at.strftime("%-d %b").to_string(),
            (_, Self::Chinese) => format!("{}月{}日", at.month(), at.day()),
        }
    }

    /// How often it has failed, and when mia tries again.
    pub fn tried(self, setback: &Setback, now: Timestamp, zone: &TimeZone) -> String {
        let again = self.moment(setback.retry_at.max(now), now, zone);
        self.failed_and_tries_again(&again, setback.times)
    }

    fn nearby(self, at: &ZonedDateTime, now: &ZonedDateTime) -> Option<&'static str> {
        match now.date().until(at.date()).ok()?.get_days() {
            -1 => Some(self.yesterday()),
            0 => Some(self.today()),
            1 => Some(self.tomorrow()),
            _ => None,
        }
    }

    fn date(self, at: &ZonedDateTime, now: &ZonedDateTime) -> String {
        let year = (at.year() != now.year()).then(|| at.year());
        let weekday = self.weekday(at.weekday());
        match self {
            Self::English => {
                let year = year.map_or(String::new(), |year| format!(" {year}"));
                format!("{} {}{year},", &weekday[..3], at.strftime("%-d %b"))
            }
            Self::Chinese => {
                let year = year.map_or(String::new(), |year| format!("{year} 年 "));
                format!("{year}{} 月 {} 日{weekday}", at.month(), at.day())
            }
        }
    }

    /// What has come of a run.
    pub fn result(self, result: &RunResult) -> String {
        match result {
            RunResult::Checking => self.the_precheck_is_running().into(),
            RunResult::Waiting(_) => self.waits_until_the_bot_is_free().into(),
            RunResult::Started(_) => self.is_at_work().into(),
            RunResult::Ended { outcome, .. } => match outcome {
                Outcome::Completed => self.items_done().into(),
                Outcome::Interrupted => self.interrupted().into(),
                Outcome::Failed { reason, .. } => self.failed_because(reason),
            },
            RunResult::Missed => self.was_missed().into(),
            RunResult::Skipped => self.was_not_needed().into(),
            RunResult::Failed(failure) => self.failure(failure),
        }
    }
}

#[cfg(test)]
mod tests {
    use jiff::SignedDuration;
    use mia_domain::EventKind;
    use uuid::Uuid;

    use super::*;

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    fn shanghai() -> TimeZone {
        TimeZone::get("Asia/Shanghai").unwrap()
    }

    #[test]
    fn schedules_are_told_without_cron_as_far_as_possible() {
        let cron = |text: &str| Schedule::Cron(text.parse().unwrap());
        for (schedule, english, chinese) in [
            (cron("0 9 * * *"), "Every day at 09:00", "每天 09:00"),
            (cron("30 8 * * 1-5"), "Weekdays at 08:30", "工作日 08:30"),
            (cron("0 9 * * 1"), "Mondays at 09:00", "每周一 09:00"),
            (
                cron("0 9 * * 1,3,0"),
                "Mon, Wed, Sun at 09:00",
                "每周一、三、日 09:00",
            ),
            (cron("0 9 1 * *"), "Cron 0 9 1 * *", "Cron 0 9 1 * *"),
            (
                Schedule::Every { minutes: 45 },
                "Every 45 minutes",
                "每 45 分钟",
            ),
            (Schedule::Every { minutes: 60 }, "Every hour", "每小时"),
            (
                Schedule::Every { minutes: 180 },
                "Every 3 hours",
                "每 3 小时",
            ),
            (
                Schedule::Once(at("2026-12-24T01:00:00Z")),
                "Tomorrow, 09:00",
                "明天 09:00",
            ),
        ] {
            let grace = SignedDuration::ZERO;
            let wake = Wake::At { schedule, grace };
            let now = at("2026-12-23T04:00:00Z");
            assert_eq!(Language::English.wake(&wake, now, &shanghai()), english);
            assert_eq!(Language::Chinese.wake(&wake, now, &shanghai()), chinese);
        }
    }

    #[test]
    fn a_watch_says_what_it_waits_for() {
        let mut watch = Watch {
            project: Uuid::from_u128(1).into(),
            events: [EventKind::PullRequestOpened, EventKind::ChecksFinished].into(),
            label: None,
            number: None,
        };
        assert_eq!(
            Language::English.watch(&watch),
            "Pull request opened, checks finished"
        );
        assert_eq!(
            Language::Chinese.watch(&watch),
            "新的 pull request、检查完成"
        );
        watch.events = [EventKind::PullRequestCommented, EventKind::IssueCommented].into();
        (watch.number, watch.label) = (Some(7), Some("bug".into()));
        assert_eq!(Language::English.watch(&watch), "New comment (#7, bug)");
        assert_eq!(Language::Chinese.watch(&watch), "新评论（#7，bug）");
    }

    #[test]
    fn a_moment_has_as_much_of_the_date_as_it_takes() {
        // Noon in Shanghai, on a Wednesday.
        let now = at("2026-12-23T04:00:00Z");
        for (time, english, chinese, soon_english, soon_chinese) in [
            (
                "2026-12-23T06:30:00Z",
                "Today, 14:30",
                "今天 14:30",
                "14:30",
                "14:30",
            ),
            (
                "2026-12-23T16:00:00Z",
                "Tomorrow, 00:00",
                "明天 00:00",
                "Thu 00:00",
                "周四 00:00",
            ),
            (
                "2026-12-22T01:00:00Z",
                "Yesterday, 09:00",
                "昨天 09:00",
                "22 Dec",
                "12月22日",
            ),
            (
                "2026-12-28T01:00:00Z",
                "Mon 28 Dec, 09:00",
                "12 月 28 日周一 09:00",
                "Mon 09:00",
                "周一 09:00",
            ),
            (
                "2027-01-04T01:00:00Z",
                "Mon 4 Jan 2027, 09:00",
                "2027 年 1 月 4 日周一 09:00",
                "4 Jan",
                "1月4日",
            ),
        ] {
            let (time, zone) = (at(time), shanghai());
            assert_eq!(Language::English.moment(time, now, &zone), english);
            assert_eq!(Language::Chinese.moment(time, now, &zone), chinese);
            assert_eq!(Language::English.soon(time, now, &zone), soon_english);
            assert_eq!(Language::Chinese.soon(time, now, &zone), soon_chinese);
        }
    }
}
