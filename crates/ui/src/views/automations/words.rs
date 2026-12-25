//! Times and rules in words that nobody has to know cron for.

use jiff::{Timestamp, tz::TimeZone};
use mia_domain::{Outcome, RunResult, Schedule, Setback, Wake, Watch, Weekly};
use mia_language::Day;

use crate::Language;

/// Monday comes first.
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
                None => self.expression(cron.text()),
            },
        }
    }

    fn weekly(self, weekly: &Weekly) -> String {
        let clock = self.clock(weekly.time);
        let is_chosen = |day: &&Day| weekly.days[day.weekday.to_monday_zero_offset() as usize];
        let days: Vec<_> = self.week().iter().filter(is_chosen).collect();
        match &days[..] {
            [_, _, _, _, _, _, _] => self.every_day_at(&clock),
            _ if weekly.days == WORKDAYS => self.weekdays_at(&clock),
            days => {
                let days: Vec<_> = days.iter().map(|day| &*day.short).collect();
                self.days_at(&clock, &self.list(&days))
            }
        }
    }

    fn watch(self, watch: &Watch) -> String {
        let mut events = Vec::new();
        for event in watch.events.iter().map(|kind| self.event(*kind)) {
            // A comment is a comment, wherever it stands.
            if !events.contains(&event) {
                events.push(event);
            }
        }
        let events = self.row(&events);
        let mut letters = events.chars();
        let first = letters.next().map(char::to_uppercase);
        let events: String = first.into_iter().flatten().chain(letters).collect();
        let about = [
            watch.number.map(|number| format!("#{number}")),
            watch.label.clone(),
        ];
        let about: Vec<_> = about.into_iter().flatten().collect();
        match &about[..] {
            [] => events,
            about => self.events_about(&self.row(about), &events),
        }
    }

    /// How often it has failed, and when mia tries again.
    pub fn tried(self, setback: &Setback, now: Timestamp, zone: &TimeZone) -> String {
        let again = self.moment(setback.retry_at.max(now), now, zone);
        self.failed_and_tries_again(&again, setback.times)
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
            (cron("0 9 * * 1"), "Every Mon at 09:00", "每周一 09:00"),
            (
                cron("0 9 * * 1,3,0"),
                "Every Mon, Wed and Sun at 09:00",
                "每周一、周三和周日 09:00",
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
        assert_eq!(Language::Chinese.watch(&watch), "新的 PR、检查完成");
        watch.events = [EventKind::PullRequestCommented, EventKind::IssueCommented].into();
        (watch.number, watch.label) = (Some(7), Some("bug".into()));
        assert_eq!(Language::English.watch(&watch), "New comment (#7, bug)");
        assert_eq!(Language::Chinese.watch(&watch), "新评论（#7、bug）");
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
                "Thu, 00:00",
                "周四 00:00",
            ),
            (
                "2026-12-22T01:00:00Z",
                "Yesterday, 09:00",
                "昨天 09:00",
                "22 Dec",
                "12 月 22 日",
            ),
            (
                "2026-12-28T01:00:00Z",
                "Mon, 28 Dec, 09:00",
                "12 月 28 日周一 09:00",
                "Mon, 09:00",
                "周一 09:00",
            ),
            (
                "2027-01-04T01:00:00Z",
                "Mon, 4 Jan 2027, 09:00",
                "2027 年 1 月 4 日周一 09:00",
                "4 Jan",
                "1 月 4 日",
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
