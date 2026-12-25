//! Numbers, dates, times and lists, as they are written where the user lives. The words in them
//! are those of the language, all else follows the region, and both come from CLDR.

use std::{borrow::Borrow, collections::HashSet, env, sync::LazyLock};

use fluent_bundle::{FluentValue, memoizer::MemoizerKind};
use icu_calendar::{Date, Gregorian, week::WeekInformation};
use icu_datetime::{
    DateTimeFormatterPreferences, FixedCalendarDateTimeFormatter as Formatter, NoCalendarFormatter,
    fieldsets::{E, ET, MD, MDE, MDET, T, YMDE, YMDET, enums::DateFieldSet},
    input::{DateTime, Time},
    pattern::{DateTimePattern, FixedCalendarDateTimeNames, WeekdayNameLength},
    preferences::HourCycle,
};
use icu_decimal::{DecimalFormatter, input::Decimal};
use icu_list::{ListFormatter, options::ListFormatterOptions};
use icu_locale_core::Locale;
use intl_memoizer::Memoizable;
use jiff::{
    Timestamp, ZonedDateTime,
    civil::{self, Weekday},
    tz::TimeZone,
};
use unic_langid::{LanguageIdentifier, subtags::Region};
use writeable::TryWriteable as _;

use crate::{Language, spacing};

const KNOWN: &str = "CLDR says something for every locale";

/// Where the user lives. If the system does not say it, that is anywhere in the world.
pub static HERE: LazyLock<Region> = LazyLock::new(|| {
    let is_set = |name| env::var(name).ok().filter(|value| !value.is_empty());
    let locale = ["LC_ALL", "LC_TIME", "LANG"].into_iter().find_map(is_set);
    locale.and_then(|it| region(&it)).unwrap_or_else(world)
});

fn world() -> Region {
    "001".parse().expect("CLDR has a number for the world")
}

/// That of a locale as the system writes it, such as `de_DE.UTF-8`.
fn region(locale: &str) -> Option<Region> {
    let name = locale.split(['.', '@']).next()?;
    name.parse::<LanguageIdentifier>().ok()?.region
}

/// How a language writes such things in a region.
pub struct Formats {
    list: ListFormatter,
    clock: NoCalendarFormatter<T>,
    day_and_clock: Formatter<Gregorian, ET>,
    date_and_clock: Formatter<Gregorian, MDET>,
    full_date_and_clock: Formatter<Gregorian, YMDET>,
    date: Formatter<Gregorian, MD>,
    week: [Day; 7],
}

/// A day of the week, and what it is called.
pub struct Day {
    pub weekday: Weekday,
    pub full: String,
    pub short: String,
    /// What is written above the columns of a calendar: a single letter, if those tell the days
    /// apart.
    pub heading: String,
}

impl Formats {
    pub fn new(language: &LanguageIdentifier) -> Self {
        let locale = locale(language);
        let mut time = DateTimeFormatterPreferences::from(&locale);
        time.hour_cycle = language.region.map(hours);
        Self {
            list: ListFormatter::try_new_and((&locale).into(), ListFormatterOptions::default())
                .expect(KNOWN),
            clock: NoCalendarFormatter::try_new(time, T::hm()).expect(KNOWN),
            day_and_clock: Formatter::try_new(time, E::medium().with_time_hm()).expect(KNOWN),
            date_and_clock: Formatter::try_new(time, MDE::medium().with_time_hm()).expect(KNOWN),
            full_date_and_clock: Formatter::try_new(time, YMDE::medium().with_time_hm())
                .expect(KNOWN),
            date: Formatter::try_new(time, MD::medium()).expect(KNOWN),
            week: week(&locale),
        }
    }

    fn list<'a>(&self, things: impl Iterator<Item = &'a str> + Clone) -> String {
        self.list.format(things).to_string()
    }

    fn clock(&self, time: civil::Time) -> String {
        self.clock.format(&icu_time(time)).to_string()
    }

    fn date_and_clock(&self, at: &ZonedDateTime, with_year: bool) -> String {
        let written = icu_datetime(at);
        match with_year {
            true => self.full_date_and_clock.format(&written).to_string(),
            false => self.date_and_clock.format(&written).to_string(),
        }
    }

    fn soon(&self, at: &ZonedDateTime, days: i32) -> String {
        let written = icu_datetime(at);
        match days {
            0 => self.clock(at.time()),
            1..7 => self.day_and_clock.format(&written).to_string(),
            _ => self.date.format(&written.date).to_string(),
        }
    }
}

fn locale(language: &LanguageIdentifier) -> Locale {
    let locale = language.to_string().parse();
    locale.expect("a language is written the same way everywhere")
}

/// Whether a region counts to 12 or to 24. That is a matter of the region and not of the language,
/// so it is asked in the one most people speak there.
fn hours(region: Region) -> HourCycle {
    // Most of the world counts to 24, though CLDR writes its English as in the United States.
    if region == world() {
        return HourCycle::H23;
    }
    let mut language = LanguageIdentifier::from_parts(Default::default(), None, Some(region), &[]);
    language.maximize();
    let usual = DateTimeFormatterPreferences::from(&locale(&language));
    let mut to_24 = usual;
    to_24.hour_cycle = Some(HourCycle::H23);
    let [usual, to_24] = [usual, to_24].map(|it| {
        let clock = NoCalendarFormatter::try_new(it, T::hm()).expect(KNOWN);
        clock.format(&Time::noon()).pattern()
    });
    match usual == to_24 {
        true => HourCycle::H23,
        false => HourCycle::H12,
    }
}

/// The days of the week, from the one on which it begins.
fn week(locale: &Locale) -> [Day; 7] {
    let first = WeekInformation::try_new(locale.into()).expect(KNOWN);
    // Both count from Monday as 1.
    let first = Weekday::from_monday_one_offset(first.first_weekday as i8);
    let first = first.expect("a week has seven days");
    let days: [_; 7] = std::array::from_fn(|nth| first.wrapping_add(nth as i64));
    let dates = days.map(|weekday| {
        // The 1st of January 2024 was a Monday.
        let date = Date::try_new_gregorian(2024, 1, weekday.to_monday_one_offset() as u8);
        date.expect("January has more than seven days")
    });
    let [full, short] = [E::long(), E::medium()]
        .map(|length| Formatter::<Gregorian, _>::try_new(locale.into(), length).expect(KNOWN));
    let mut headings = headings(locale, &dates).into_iter();
    std::array::from_fn(|nth| Day {
        weekday: days[nth],
        full: full.format(&dates[nth]).to_string(),
        short: short.format(&dates[nth]).to_string(),
        heading: headings.next().expect("each day has one"),
    })
}

fn headings(locale: &Locale, days: &[Date<Gregorian>; 7]) -> [String; 7] {
    let written = |length, pattern| {
        let mut names =
            FixedCalendarDateTimeNames::<Gregorian, DateFieldSet>::new_without_number_formatting(
                locale.into(),
            );
        names.include_weekday_names(length).expect(KNOWN);
        let pattern = DateTimePattern::try_from_pattern_str(pattern).expect("this is a pattern");
        let names = names.with_pattern_unchecked(&pattern);
        let name = |day| {
            names
                .format(day)
                .try_write_to_string()
                .expect(KNOWN)
                .into_owned()
        };
        days.each_ref().map(name)
    };
    let letters = written(WeekdayNameLength::StandaloneNarrow, "ccccc");
    match letters.iter().collect::<HashSet<_>>().len() {
        7 => letters,
        _ => written(WeekdayNameLength::StandaloneShort, "cccccc"),
    }
}

/// For [`fluent_bundle::FluentBundle::set_formatter`]: writes the numbers in the texts.
pub fn numbers<M: MemoizerKind>(value: &FluentValue, known: &M) -> Option<String> {
    let FluentValue::Number(number) = value else {
        return None;
    };
    let number: Decimal = number.as_string().parse().ok()?;
    let write = |numbers: &Numbers| numbers.0.format(&number).to_string();
    known.with_try_get_threadsafe((), write).ok()
}

struct Numbers(DecimalFormatter);

impl Memoizable for Numbers {
    type Args = ();
    type Error = icu_provider::DataError;

    fn construct(language: LanguageIdentifier, (): ()) -> Result<Self, Self::Error> {
        let numbers = DecimalFormatter::try_new((&locale(&language)).into(), Default::default());
        numbers.map(Self)
    }
}

impl Language {
    /// "A, B and C"
    pub fn list(self, things: &[impl Borrow<str>]) -> String {
        let [begin, end] = spacing::MARKS;
        let things = things
            .iter()
            .map(|it| format!("{begin}{}{end}", it.borrow()));
        let things: Vec<_> = things.collect();
        self.put_together(&self.formats().list(things.iter().map(String::as_str)))
    }

    /// `09:00`
    pub fn clock(self, time: civil::Time) -> String {
        self.spaced(&self.formats().clock(time))
    }

    /// A time as people say it, with as much of the date as it takes.
    pub fn moment(self, at: Timestamp, now: Timestamp, zone: &TimeZone) -> String {
        let (at, now) = (
            at.to_zoned_datetime(zone.clone()),
            now.to_zoned_datetime(zone.clone()),
        );
        let clock = self.clock(at.time());
        match days_between(&now, &at) {
            -1 => self.yesterday_at(&clock),
            0 => self.today_at(&clock),
            1 => self.tomorrow_at(&clock),
            _ => self.spaced(&self.formats().date_and_clock(&at, at.year() != now.year())),
        }
    }

    /// When something was said: the time of day, with the day if that was not today.
    pub fn said_at(self, at: Timestamp, now: Timestamp, zone: &TimeZone) -> String {
        let [day, today] = [at, now].map(|it| it.to_zoned_datetime(zone.clone()));
        match day.date() == today.date() {
            true => self.clock(day.time()),
            false => self.moment(at, now, zone),
        }
    }

    /// A moment in the few letters that fit at the end of a line.
    pub fn soon(self, at: Timestamp, now: Timestamp, zone: &TimeZone) -> String {
        let (at, now) = (
            at.to_zoned_datetime(zone.clone()),
            now.to_zoned_datetime(zone.clone()),
        );
        self.spaced(&self.formats().soon(&at, days_between(&now, &at)))
    }

    /// The days of the week, from the one on which it begins where the user lives.
    pub fn week(self) -> &'static [Day; 7] {
        &self.formats().week
    }
}

fn days_between(one: &ZonedDateTime, other: &ZonedDateTime) -> i32 {
    let between = one.date().until(other.date());
    between.map_or(i32::MAX, |it| it.get_days())
}

fn icu_time(time: civil::Time) -> Time {
    let (hour, minute) = (time.hour() as u8, time.minute() as u8);
    Time::try_new(hour, minute, 0, 0).expect("both have the same hours")
}

fn icu_datetime(at: &ZonedDateTime) -> DateTime<Gregorian> {
    let (year, month, day) = (at.year().into(), at.month() as u8, at.day() as u8);
    DateTime {
        date: Date::try_new_gregorian(year, month, day).expect("both have the same calendar"),
        time: icu_time(at.time()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn formats(language: &str) -> Formats {
        Formats::new(&language.parse().unwrap())
    }

    /// With usual spaces in place of the narrow ones that CLDR sets before "AM".
    fn plain(written: String) -> String {
        written.replace('\u{202F}', " ")
    }

    #[test]
    fn the_region_is_that_of_the_system() {
        for (locale, known) in [
            ("de_DE.UTF-8", Some("DE")),
            ("zh_Hant_HK", Some("HK")),
            ("ca_ES@valencia", Some("ES")),
            ("C.UTF-8", None),
            ("POSIX", None),
        ] {
            let region = region(locale);
            assert_eq!(region.as_ref().map(Region::as_str), known, "{locale}");
        }
    }

    #[test]
    fn the_region_decides_on_the_clock_and_the_language_on_the_words() {
        let at = civil::date(2026, 12, 28).at(13, 5, 0, 0);
        let at = at.to_zoned_datetime(TimeZone::UTC).unwrap();
        for (language, clock, soon, date) in [
            ("en-US", "1:05 PM", "Mon, 1:05 PM", "Mon, Dec 28, 1:05 PM"),
            ("en-001", "13:05", "Mon, 13:05", "Mon, 28 Dec, 13:05"),
            ("en-GB", "13:05", "Mon, 13:05", "Mon 28 Dec, 13:05"),
            ("en-DE", "13:05", "Mon, 13:05", "Mon, 28 Dec, 13:05"),
            ("en-CN", "13:05", "Mon, 13:05", "Mon, Dec 28, 13:05"),
            ("zh-Hans-CN", "13:05", "周一 13:05", "12月28日周一 13:05"),
            (
                "zh-Hans-US",
                "下午1:05",
                "周一 下午1:05",
                "12月28日周一 下午1:05",
            ),
        ] {
            let formats = formats(language);
            assert_eq!(plain(formats.clock(at.time())), clock, "{language}");
            assert_eq!(plain(formats.soon(&at, 3)), soon, "{language}");
            assert_eq!(
                plain(formats.date_and_clock(&at, false)),
                date,
                "{language}"
            );
        }
    }

    #[test]
    fn a_week_begins_where_the_region_begins_it() {
        for (language, first, headings) in [
            ("en-US", "Sunday", "SuMoTuWeThFrSa"),
            ("en-DE", "Monday", "MoTuWeThFrSaSu"),
            ("en-001", "Monday", "MoTuWeThFrSaSu"),
            ("zh-Hans-CN", "星期一", "一二三四五六日"),
        ] {
            let week = formats(language).week;
            assert_eq!(week[0].full, first);
            assert_eq!(week.map(|day| day.heading).concat(), headings);
        }
    }

    #[test]
    fn what_was_said_today_needs_no_date() {
        let [yesterday, today] = ["2026-12-22T13:05:00Z", "2026-12-23T13:05:00Z"];
        let [yesterday, today] = [yesterday, today].map(|at| at.parse().unwrap());
        let said = |at| Language::Chinese.said_at(at, today, &TimeZone::UTC);
        assert_eq!(
            said(today),
            Language::Chinese.clock(civil::time(13, 5, 0, 0))
        );
        assert!(said(yesterday).starts_with("昨天"));
    }

    #[test]
    fn the_last_of_a_list_is_set_apart() {
        for (language, list) in [
            ("en-US", "a, b, and c"),
            ("en-GB", "a, b and c"),
            ("zh-Hans-CN", "a、b和c"),
        ] {
            assert_eq!(formats(language).list(["a", "b", "c"].into_iter()), list);
        }
    }
}
