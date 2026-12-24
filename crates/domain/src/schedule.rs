use std::str::FromStr;

use jiff::{
    SignedDuration, Timestamp,
    civil::{Date, Time},
    tz::TimeZone,
};
use serde::{Deserialize, Serialize};

/// When an automation runs. Daily, weekday and weekly schedules are all cron expressions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Schedule {
    Every { minutes: u32 },
    Cron(Cron),
    Once(Timestamp),
}

/// One time of day, on some days of the week. That is what people mean by daily, on weekdays or
/// weekly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Weekly {
    pub time: Time,
    /// Monday comes first.
    pub days: [bool; 7],
}

/// Whether an automation has to run now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Due {
    /// Nothing to do before this moment, or ever again.
    NotBefore(Option<Timestamp>),
    Run,
    /// The time passed too long ago while nobody was there.
    Missed(Timestamp),
}

/// How late a run may start and still count as on time.
const PUNCTUAL: SignedDuration = SignedDuration::from_mins(1);

impl Schedule {
    /// The first time to run after `after`.
    pub fn next_after(&self, after: Timestamp, zone: &TimeZone) -> Option<Timestamp> {
        match self {
            Self::Every { minutes } => after
                .checked_add(SignedDuration::from_mins(i64::from(*minutes).max(1)))
                .ok(),
            Self::Cron(cron) => cron.next_after(after, zone),
            Self::Once(at) => (*at > after).then_some(*at),
        }
    }

    /// How long it usually still makes sense to make up for a run. A reminder comes only once, so
    /// it is better late than never.
    pub fn usual_grace(&self) -> SignedDuration {
        SignedDuration::from_hours(match self {
            Self::Every { .. } | Self::Cron(_) => 12,
            Self::Once(_) => 7 * 24,
        })
    }

    /// Looks at everything planned after `handled`, the last time this was settled.
    /// However many runs were missed, at most one is made up for.
    pub fn due(
        &self,
        handled: Timestamp,
        now: Timestamp,
        grace: SignedDuration,
        zone: &TimeZone,
    ) -> Due {
        let Some(planned) = self.next_after(handled, zone) else {
            return Due::NotBefore(None);
        };
        if planned > now {
            return Due::NotBefore(Some(planned));
        }
        let oldest_acceptable = Self::acceptable(now, grace);
        let recent = if planned >= oldest_acceptable {
            Some(planned)
        } else {
            self.next_after(oldest_acceptable, zone)
        };
        match recent {
            Some(run) if run <= now => Due::Run,
            _ => Due::Missed(planned),
        }
    }

    /// The longest ago that a run can have been planned and still begin now.
    pub(crate) fn acceptable(now: Timestamp, grace: SignedDuration) -> Timestamp {
        now - grace.max(PUNCTUAL)
    }
}

/// A cron expression with five fields: minute, hour, day of month, month, day of week.
///
/// As in cron itself, a day matches either day field when both are restricted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Cron {
    text: String,
    /// One bit for each value that matches.
    minutes: u64,
    hours: u64,
    days: u64,
    months: u64,
    weekdays: u64,
    any_day: bool,
    any_weekday: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CronError {
    #[error("a cron expression has five fields, not {0}")]
    FieldCount(usize),
    #[error("`{0}` is not a valid {1}")]
    Field(String, &'static str),
}

impl Weekly {
    /// The same as an expression, unless there is no day at all.
    pub fn cron(&self) -> Option<Cron> {
        let days: Vec<_> = (1..=7).filter(|day| self.days[day - 1]).collect();
        let days = match &days[..] {
            [] => return None,
            [_, _, _, _, _, _, _] => "*".into(),
            [1, 2, 3, 4, 5] => "1-5".into(),
            days => {
                let days: Vec<_> = days.iter().map(|day| (day % 7).to_string()).collect();
                days.join(",")
            }
        };
        let text = format!("{} {} * * {days}", self.time.minute(), self.time.hour());
        text.parse().ok()
    }
}

impl Cron {
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The same in plainer terms, if it can be said so.
    pub fn weekly(&self) -> Option<Weekly> {
        let only = |bits: u64| {
            let mut values = values(bits);
            values.next().filter(|_| values.next().is_none())
        };
        let every_month = values(self.months).count() == 12;
        if !self.any_day || !every_month {
            return None;
        }
        Some(Weekly {
            time: Time::new(only(self.hours)?, only(self.minutes)?, 0, 0).ok()?,
            days: std::array::from_fn(|day| self.weekdays & (1 << ((day + 1) % 7)) != 0),
        })
    }

    fn next_after(&self, after: Timestamp, zone: &TimeZone) -> Option<Timestamp> {
        // February 29 can be eight years away.
        const DAYS_AHEAD: usize = 9 * 366;
        let today = after.to_zoned_datetime(zone.clone()).date();
        today
            .series(jiff::Span::new().days(1))
            .take(DAYS_AHEAD)
            .filter(|&date| self.matches_day(date))
            .flat_map(|date| {
                values(self.hours).flat_map(move |hour| {
                    values(self.minutes).map(move |minute| date.at(hour, minute, 0, 0))
                })
            })
            // A time the clock skips moves forward; a time it repeats means the first one.
            .filter_map(|time| zone.to_ambiguous_timestamp(time).compatible().ok())
            .find(|&run| run > after)
    }

    fn matches_day(&self, date: Date) -> bool {
        let day = self.days & (1 << date.day()) != 0;
        let weekday = self.weekdays & (1 << date.weekday().to_sunday_zero_offset()) != 0;
        let month = self.months & (1 << date.month()) != 0;
        month
            && if self.any_day || self.any_weekday {
                day && weekday
            } else {
                day || weekday
            }
    }
}

/// The values whose bit is set, in ascending order.
fn values(bits: u64) -> impl Iterator<Item = i8> {
    (0..64).filter(move |value| bits & (1 << value) != 0)
}

impl From<Cron> for String {
    fn from(cron: Cron) -> Self {
        cron.text
    }
}

impl TryFrom<String> for Cron {
    type Error = CronError;

    fn try_from(text: String) -> Result<Self, CronError> {
        text.parse()
    }
}

impl FromStr for Cron {
    type Err = CronError;

    fn from_str(text: &str) -> Result<Self, CronError> {
        let fields: Vec<&str> = text.split_whitespace().collect();
        let &[minutes, hours, days, months, weekdays] = fields.as_slice() else {
            return Err(CronError::FieldCount(fields.len()));
        };
        let with_both_sundays = field(weekdays, 0, 7, "day of week")?;
        Ok(Self {
            text: text.into(),
            minutes: field(minutes, 0, 59, "minute")?,
            hours: field(hours, 0, 23, "hour")?,
            days: field(days, 1, 31, "day of month")?,
            months: field(months, 1, 12, "month")?,
            weekdays: with_both_sundays | with_both_sundays >> 7 & 1,
            any_day: days == "*",
            any_weekday: weekdays == "*",
        })
    }
}

/// Reads a list such as `1,5-10,*/15` into one bit for each value.
fn field(text: &str, min: u32, max: u32, name: &'static str) -> Result<u64, CronError> {
    let number = |text: &str| {
        let digits = text.bytes().all(|byte| byte.is_ascii_digit());
        text.parse()
            .ok()
            .filter(|number| digits && (min..=max).contains(number))
    };
    let part = |part: &str| -> Option<u64> {
        let (range, step) = match part.split_once('/') {
            Some((range, step)) => (range, step.parse().ok().filter(|&step| step > 0)?),
            None => (part, 1),
        };
        let (first, last) = match range.split_once('-') {
            _ if range == "*" => (min, max),
            Some((first, last)) => (number(first)?, number(last)?),
            None if step > 1 => (number(range)?, max),
            None => (number(range)?, number(range)?),
        };
        (first <= last).then(|| {
            (first..=last)
                .step_by(step)
                .fold(0, |bits, value| bits | 1 << value)
        })
    };
    text.split(',')
        .try_fold(0, |bits, piece| Some(bits | part(piece)?))
        .ok_or_else(|| CronError::Field(text.into(), name))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: SignedDuration = SignedDuration::from_hours(1);

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    fn cron(text: &str) -> Schedule {
        Schedule::Cron(text.parse().unwrap())
    }

    fn zone(name: &str) -> TimeZone {
        TimeZone::get(name).unwrap()
    }

    #[test]
    fn a_time_on_some_days_of_the_week_is_a_cron_expression_and_back() {
        let cases = [
            ("0 9 * * *", [true; 7]),
            ("30 8 * * 1-5", [true, true, true, true, true, false, false]),
            (
                "5 0 * * 0",
                [false, false, false, false, false, false, true],
            ),
            (
                "0 18 * * 1,3,0",
                [true, false, true, false, false, false, true],
            ),
        ];
        for (text, days) in cases {
            let cron: Cron = text.parse().unwrap();
            let weekly = cron.weekly().unwrap();
            assert_eq!(weekly.days, days, "{text}");
            assert_eq!(weekly.cron().unwrap().text(), text);
        }
        let sundays: Cron = "0 9 * * 7".parse().unwrap();
        assert_eq!(
            sundays.weekly().unwrap().cron().unwrap().text(),
            "0 9 * * 0"
        );

        let never = Weekly {
            time: Time::midnight(),
            days: [false; 7],
        };
        assert_eq!(never.cron(), None);
        for other in ["*/5 * * * *", "0 9,18 * * *", "0 9 1 * *", "0 9 * 6 *"] {
            let cron: Cron = other.parse().unwrap();
            assert_eq!(cron.weekly(), None, "{other}");
        }
    }

    /// The next `n` runs in local time.
    fn runs(schedule: &Schedule, after: &str, zone: &TimeZone, n: usize) -> Vec<String> {
        std::iter::successors(schedule.next_after(at(after), zone), |&last| {
            schedule.next_after(last, zone)
        })
        .take(n)
        .map(|run| {
            run.to_zoned_datetime(zone.clone())
                .strftime("%a %Y-%m-%d %H:%M %z")
                .to_string()
        })
        .collect()
    }

    #[test]
    fn everyday_schedules_follow_the_local_clock() {
        let shanghai = zone("Asia/Shanghai");
        // 2026-12-23 is a Wednesday.
        let after = "2026-12-23T01:00:00Z"; // 09:00 in Shanghai
        let cases = [
            (
                "30 9 * * *",
                ["Wed 2026-12-23 09:30 +0800", "Thu 2026-12-24 09:30 +0800"],
            ),
            (
                "0 9 * * *",
                ["Thu 2026-12-24 09:00 +0800", "Fri 2026-12-25 09:00 +0800"],
            ),
            (
                "0 8 * * 1-5",
                ["Thu 2026-12-24 08:00 +0800", "Fri 2026-12-25 08:00 +0800"],
            ),
            (
                "0 8 * * 0",
                ["Sun 2026-12-27 08:00 +0800", "Sun 2027-01-03 08:00 +0800"],
            ),
            (
                "0 8 * * 7",
                ["Sun 2026-12-27 08:00 +0800", "Sun 2027-01-03 08:00 +0800"],
            ),
            (
                "*/20 9 * * *",
                ["Wed 2026-12-23 09:20 +0800", "Wed 2026-12-23 09:40 +0800"],
            ),
            (
                "0 0 29 2 *",
                ["Tue 2028-02-29 00:00 +0800", "Sun 2032-02-29 00:00 +0800"],
            ),
            (
                "0 0 1,15 * *",
                ["Fri 2027-01-01 00:00 +0800", "Fri 2027-01-15 00:00 +0800"],
            ),
        ];
        for (text, expected) in cases {
            assert_eq!(runs(&cron(text), after, &shanghai, 2), expected, "{text}");
        }
    }

    #[test]
    fn restricted_day_and_weekday_match_either() {
        // The 25th, or any Monday.
        assert_eq!(
            runs(
                &cron("0 0 25 * 1"),
                "2026-12-23T00:00:00Z",
                &TimeZone::UTC,
                3
            ),
            [
                "Fri 2026-12-25 00:00 +0000",
                "Mon 2026-12-28 00:00 +0000",
                "Mon 2027-01-04 00:00 +0000"
            ]
        );
    }

    #[test]
    fn a_time_skipped_by_the_clock_change_still_runs_once() {
        // Berlin skips from 02:00 to 03:00 on 2027-03-28.
        assert_eq!(
            runs(
                &cron("30 2 * * *"),
                "2027-03-27T12:00:00Z",
                &zone("Europe/Berlin"),
                2
            ),
            ["Sun 2027-03-28 03:30 +0200", "Mon 2027-03-29 02:30 +0200"]
        );
    }

    #[test]
    fn a_time_repeated_by_the_clock_change_runs_once() {
        // Berlin repeats 02:00 to 03:00 on 2027-10-31.
        assert_eq!(
            runs(
                &cron("30 2 * * *"),
                "2027-10-30T12:00:00Z",
                &zone("Europe/Berlin"),
                2
            ),
            ["Sun 2027-10-31 02:30 +0200", "Mon 2027-11-01 02:30 +0100"]
        );
    }

    #[test]
    fn a_date_that_never_comes_has_no_next_run() {
        assert_eq!(
            cron("0 0 30 2 *").next_after(at("2026-12-23T00:00:00Z"), &TimeZone::UTC),
            None
        );
    }

    #[test]
    fn intervals_and_single_runs() {
        let every = Schedule::Every { minutes: 90 };
        assert_eq!(
            every.next_after(at("2026-12-23T00:00:00Z"), &TimeZone::UTC),
            Some(at("2026-12-23T01:30:00Z"))
        );
        let once = Schedule::Once(at("2026-12-24T00:00:00Z"));
        assert_eq!(
            once.next_after(at("2026-12-23T00:00:00Z"), &TimeZone::UTC),
            Some(at("2026-12-24T00:00:00Z"))
        );
        assert_eq!(
            once.next_after(at("2026-12-24T00:00:00Z"), &TimeZone::UTC),
            None
        );
    }

    #[test]
    fn mistakes_are_named() {
        let field = |text: &str, name| CronError::Field(text.into(), name);
        let cases = [
            ("* * * *", CronError::FieldCount(4)),
            ("60 * * * *", field("60", "minute")),
            ("* 24 * * *", field("24", "hour")),
            ("* * 0 * *", field("0", "day of month")),
            ("* * * 13 *", field("13", "month")),
            ("* * * * 8", field("8", "day of week")),
            ("5-1 * * * *", field("5-1", "minute")),
            ("*/0 * * * *", field("*/0", "minute")),
            ("a * * * *", field("a", "minute")),
            ("1,,2 * * * *", field("1,,2", "minute")),
            ("+5 * * * *", field("+5", "minute")),
        ];
        for (text, expected) in cases {
            assert_eq!(text.parse::<Cron>(), Err(expected), "{text}");
        }
    }

    #[test]
    fn a_cron_expression_is_saved_as_it_was_written() {
        let schedule = cron("*/15 8-18 * * 1-5");
        let json = serde_json::to_string(&schedule).unwrap();
        assert_eq!(json, r#"{"Cron":"*/15 8-18 * * 1-5"}"#);
        assert_eq!(serde_json::from_str::<Schedule>(&json).unwrap(), schedule);
        assert!(serde_json::from_str::<Schedule>(r#"{"Cron":"nonsense"}"#).is_err());
    }

    #[test]
    fn a_run_is_due_from_its_time_on() {
        let daily = cron("0 9 * * *");
        let due = |now| {
            daily.due(
                at("2026-12-23T10:00:00Z"),
                at(now),
                12 * HOUR,
                &TimeZone::UTC,
            )
        };
        let planned = at("2026-12-24T09:00:00Z");
        assert_eq!(due("2026-12-24T08:59:59Z"), Due::NotBefore(Some(planned)));
        assert_eq!(due("2026-12-24T09:00:00Z"), Due::Run);
    }

    #[test]
    fn runs_missed_while_nobody_was_there_are_made_up_for_once_within_the_grace_time() {
        let daily = cron("0 9 * * *");
        let handled = at("2026-12-20T10:00:00Z");
        let due = |now, grace| daily.due(handled, at(now), grace, &TimeZone::UTC);
        // Three mornings were missed; the last one is five hours ago.
        assert_eq!(due("2026-12-23T14:00:00Z", 12 * HOUR), Due::Run);
        assert_eq!(
            due("2026-12-23T14:00:00Z", HOUR),
            Due::Missed(at("2026-12-21T09:00:00Z"))
        );
        // Without any grace a run still starts when it is only seconds late.
        assert_eq!(due("2026-12-23T09:00:20Z", SignedDuration::ZERO), Due::Run);
    }

    #[test]
    fn a_reminder_whose_time_has_been_settled_never_comes_back() {
        let once = Schedule::Once(at("2026-12-24T00:00:00Z"));
        let settled = at("2026-12-24T00:00:05Z");
        assert_eq!(
            once.due(
                settled,
                at("2026-12-25T00:00:00Z"),
                48 * HOUR,
                &TimeZone::UTC
            ),
            Due::NotBefore(None)
        );
    }
}
