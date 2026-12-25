//! What is wrong with a value, in both languages.

use gpui_kit::SharedString;
use mia_models::{CallError, Field};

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
    NotANumber,
    /// It has to be more than this.
    NotAbove(f64),
    /// It is no number of tokens.
    NotTokens,
    NotJson {
        line: usize,
        column: usize,
    },
    /// The piece of JSON is not in braces.
    NoObject,
    /// The piece of JSON does not say where the value goes.
    NoPlace,
    /// The path does not begin at the top.
    NoFullPath,
    /// No environment variable can have this name.
    NoVariable,
    /// It is no address that begins with https://.
    NotSecure,
    Call(CallError),
}

/// The whole number that `text` stands for.
pub fn whole(text: &str, min: u32, max: u32) -> Result<u32, Problem> {
    let number = text.parse().ok();
    number
        .filter(|number| (min..=max).contains(number))
        .ok_or(Problem::NotWhole { min, max })
}

/// A number of tokens as people write it, such as 200000, 200K or 1M. Nothing means that it is
/// unknown.
pub fn read_tokens(text: &str) -> Result<Option<u64>, Problem> {
    let plain = text.replace([',', '_', ' '], "").to_lowercase();
    if plain.is_empty() {
        return Ok(None);
    }
    let (number, unit) = match plain.strip_suffix('k') {
        Some(number) => (number, 1e3),
        None => match plain.strip_suffix('m') {
            Some(number) => (number, 1e6),
            None => (&*plain, 1.),
        },
    };
    let tokens = number.parse().map(|number: f64| number * unit);
    let tokens = tokens
        .ok()
        .filter(|it| (1. ..1e15).contains(it) && it.fract() == 0.);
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
            Problem::NotANumber => self.this_must_be_a_number().into(),
            Problem::NotAbove(least) => self.more_than(*least).into(),
            Problem::NotTokens => self.tokens_must_be_a_number().into(),
            Problem::NotJson { line, column } => self.no_json_yet(*line, *column).into(),
            Problem::NoObject => self.json_must_be_an_object().into(),
            Problem::NoPlace => self.json_must_have_the_value().into(),
            Problem::Call(error) => self.call_error(error).into(),
        }
    }

    /// Why a call fails and, where it is not plain from that, what to do.
    pub fn call_error(self, error: &CallError) -> String {
        match error {
            CallError::InvalidAddress => self.address_must_begin().into(),
            CallError::InvalidProxy => self.proxy_must_look_like().into(),
            CallError::InvalidHeader(name) => self.header_cannot_be_sent(name),
            CallError::Exposed(Field::Header(name)) => self.header_would_be_plain(name),
            CallError::Exposed(Field::Proxy) => self.proxy_password_would_be_plain().into(),
            CallError::Exposed(_) => self.password_would_be_plain().into(),
            CallError::Undeliverable(option) => self.option_says_no_place(option),
            CallError::InvalidOption { option, error } => {
                self.option_cannot_have_this(option, &self.wrong(error))
            }
            CallError::MissingVariable(name) => self.variable_is_not_set(name),
            CallError::MissingKey => self.no_key_for_this_address().into(),
            CallError::InvalidKey => self.key_cannot_be_sent().into(),
            CallError::Keyring(reason) => self.keyring_does_not_work(reason),
            CallError::NotEncrypted => self.key_needs_an_encrypted_line().into(),
            CallError::Unreachable { host, reason } => self.cannot_reach(host, reason),
            CallError::ProxyFailed { proxy, reason } => {
                self.proxy_makes_no_connection(proxy, reason)
            }
            CallError::TimedOut { seconds } => self.no_answer_within(*seconds),
            CallError::Broken(reason) => self.connection_broke(reason),
            CallError::Moved(place) => self.server_has_moved(place),
            CallError::WrongAddress { url, message } => self.nothing_answers_at(message, url),
            CallError::WrongProtocol => self.answer_does_not_follow_the_protocol().into(),
            CallError::KeyRefused(message) => self.key_was_refused(message),
            CallError::NoSuchModel(message) => self.provider_has_no_such_model(message),
            CallError::Refused {
                status, message, ..
            } => self.provider_refused(message, &status.to_string()),
            CallError::RateLimited { message, .. } => self.too_many_requests(message),
            CallError::ServerFailed { status, message } => {
                self.provider_has_a_problem(message, &status.to_string())
            }
            CallError::OutputLimit => self.answer_was_cut_off().into(),
            CallError::NoText(reason) => self.model_gave_no_answer(reason),
            CallError::Cancelled => self.call_was_cancelled().into(),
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
            ("", None),
        ] {
            assert_eq!(read_tokens(text), Ok(tokens), "{text}");
        }
        for text in ["0", "-1", "1.5", "many", "k", "inf", "nan"] {
            assert_eq!(read_tokens(text), Err(Problem::NotTokens), "{text}");
        }
    }
}
