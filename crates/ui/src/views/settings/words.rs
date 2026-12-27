//! What is wrong with a value, in every language.

use gpui_kit::SharedString;

use crate::Language;

/// Why a value has no effect.
#[derive(Clone, Debug, PartialEq)]
pub enum Problem {
    Missing,
    /// It is no whole number between these two.
    NotWhole {
        min: u32,
        max: u32,
    },
    /// Something else has this name.
    Taken,
    /// It is no number of tokens.
    NotTokens,
    /// The path does not begin at the top.
    NoFullPath,
    /// No environment variable can have this name.
    NoVariable,
    /// It is no address that begins with https://.
    NotSecure,
}

/// The whole number that `text` stands for.
pub fn whole(text: &str, min: u32, max: u32) -> Result<u32, Problem> {
    let number = text.parse().ok();
    number
        .filter(|number| (min..=max).contains(number))
        .ok_or(Problem::NotWhole { min, max })
}

/// A number of tokens as people write it, such as 200000, 200K, 500M or 1B. Nothing means that it
/// is unlimited.
pub fn read_tokens(text: &str) -> Result<Option<u64>, Problem> {
    let plain = text.replace([',', '_', ' '], "").to_lowercase();
    if plain.is_empty() {
        return Ok(None);
    }
    let (number, unit) = match plain.strip_suffix('k') {
        Some(number) => (number, 1e3),
        None => match plain.strip_suffix('m') {
            Some(number) => (number, 1e6),
            None => match plain.strip_suffix('b') {
                Some(number) => (number, 1e9),
                None => (&*plain, 1.),
            },
        },
    };
    let tokens = number.parse().map(|number: f64| number * unit);
    let tokens = tokens
        .ok()
        .filter(|it| (1. ..1e18).contains(it) && it.fract() == 0.);
    tokens.map(|it| Some(it as u64)).ok_or(Problem::NotTokens)
}

impl Language {
    pub fn complaint(self, problem: &Problem) -> SharedString {
        match problem {
            Problem::Missing => self.fill_this_in().into(),
            Problem::NotWhole { min, max } => self.whole_number_between(*min, *max).into(),
            Problem::Taken => self.something_else_has_this_name().into(),
            Problem::NoFullPath => self.path_must_be_whole().into(),
            Problem::NoVariable => self.how_variables_are_named().into(),
            Problem::NotSecure => self.write_an_address_that_begins().into(),
            Problem::NotTokens => self.tokens_must_be_a_number().into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_read_as_people_write_them() {
        for (text, tokens) in [
            ("200000", Some(200_000)),
            ("200,000", Some(200_000)),
            ("200K", Some(200_000)),
            ("1.5 m", Some(1_500_000)),
            ("2B", Some(2_000_000_000)),
            ("", None),
        ] {
            assert_eq!(read_tokens(text), Ok(tokens), "{text}");
        }
        for text in ["0", "-1", "1.5", "many", "k", "inf", "nan"] {
            assert_eq!(read_tokens(text), Err(Problem::NotTokens), "{text}");
        }
    }
}
