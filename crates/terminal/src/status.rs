use alacritty_terminal::vte::{Params, Perform};
use base64::{
    Engine as _, alphabet,
    engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig},
};

use crate::input::Typed;

/// What a program says it is doing, declared with the terminal sequence OSC 7501.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub state: State,
    /// A stable name for the program, such as `pi`.
    pub app: Option<String>,
    /// A label for people. Untrusted, and never to be interpreted.
    pub title: Option<String>,
    /// One line for people about the state. Untrusted, and never to be interpreted.
    pub message: Option<String>,
    /// How far the work is, in percent.
    pub progress: Option<u8>,
    /// What the user had typed when the program declared this. With `Terminal::typed_since` it
    /// tells whether there may be a draft or an open menu that came after.
    pub typed: Typed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// At rest until the user gives it something to do, also after an interruption.
    Idle,
    Working,
    /// Unable to go on until the user does something, if it said what.
    Blocked(Option<Need>),
    /// Finished a piece of work.
    Done,
    /// Failed and stopped.
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    Permission,
    /// An answer to a question.
    Question,
    /// A login or credential.
    SignIn,
}

impl Status {
    /// Whether it ends with the program, unlike a result that is still worth seeing.
    pub(crate) fn is_ongoing(&self) -> bool {
        matches!(self.state, State::Working | State::Blocked(_))
    }
}

/// What the emulator does not know about but others want to hear.
#[derive(Debug, PartialEq)]
pub(crate) enum Signal {
    /// The program asks whether its status reports are understood. Ends like the question.
    StatusQuery {
        bell: bool,
    },
    /// `None` withdraws the last report.
    Status(Option<Status>),
    Notification {
        title: Option<String>,
        body: String,
    },
    /// A shell shows its prompt, so whatever ran in it has ended.
    Prompt,
    /// The terminal goes back to how it started.
    Reset,
}

/// Listens to a program's output beside the emulator and collects the signals in it.
/// It is driven by a full escape sequence parser, so it sees them however they are split.
#[derive(Default)]
pub(crate) struct Observer {
    pub signals: Vec<Signal>,
    // What the emulator knows and does not tell.
    /// The first and the last line that scroll, counted from 1, if the program has chosen them.
    /// Without a last one, it is that of the screen.
    pub region: Option<(u16, Option<u16>)>,
    /// Whether the second character set is in use.
    pub is_shifted: bool,
}

impl Observer {
    /// The whole screen scrolls again.
    pub fn forget_region(&mut self) {
        self.region = None;
    }
}

impl Perform for Observer {
    fn execute(&mut self, byte: u8) {
        match byte {
            b'\x0e' => self.is_shifted = true,
            b'\x0f' => self.is_shifted = false,
            _ => {}
        }
    }

    fn csi_dispatch(&mut self, params: &Params, intermediates: &[u8], _: bool, action: char) {
        let mut params = params.iter().map(|param| param[0]);
        let mut next = || params.next().filter(|&param| param != 0);
        match (intermediates, action) {
            ([], 'r') => {
                let (top, bottom) = (next().unwrap_or(1), next());
                if bottom.is_none_or(|bottom| top < bottom) {
                    self.region = Some((top, bottom));
                }
            }
            // Another width clears the screen, too.
            ([b'?'], 'h' | 'l') if params.any(|param| param == 3) => self.forget_region(),
            _ => {}
        }
    }

    fn esc_dispatch(&mut self, intermediates: &[u8], _: bool, byte: u8) {
        if intermediates.is_empty() && byte == b'c' {
            self.signals.push(Signal::Reset);
            self.forget_region();
            self.is_shifted = false;
        }
    }

    fn osc_dispatch(&mut self, params: &[&[u8]], bell: bool) {
        let signal = match params {
            [b"7501", b"?"] => Some(Signal::StatusQuery { bell }),
            [b"7501", body @ ..] => report(&body.join(&b';')).map(Signal::Status),
            // A progress bar, which came to share this number.
            [b"9", b"4", ..] => None,
            [b"9", body @ ..] => Some(Signal::Notification {
                title: None,
                body: text(body),
            }),
            [b"777", b"notify", title, body @ ..] => Some(Signal::Notification {
                title: Some(text(&[title])),
                body: text(body),
            }),
            [b"133", b"A", ..] => Some(Signal::Prompt),
            _ => None,
        };
        self.signals.extend(signal);
    }
}

/// Text split at semicolons, put together again.
fn text(parts: &[&[u8]]) -> String {
    String::from_utf8_lossy(&parts.join(&b';')).replace(char::is_control, "")
}

const LONGEST_REPORT: usize = 4096;
const LONGEST_TITLE: usize = 192;
const LONGEST_MESSAGE: usize = 2048;

/// Reads one status report. `None` if it must be ignored, `Some(None)` if it withdraws the last.
///
/// shortcut: a report about a part of a program (one with an `id`) is ignored, because no agent
/// sends them; keep one status per part when one does.
fn report(body: &[u8]) -> Option<Option<Status>> {
    let body = str::from_utf8(body)
        .ok()
        .filter(|body| body.len() <= LONGEST_REPORT)?;
    let is_valid = |byte: u8| byte.is_ascii_alphanumeric() || b"_.,+/=-".contains(&byte);
    let field = |wanted: &str| {
        // The last one counts if a field is repeated.
        body.split(':').rev().find_map(|pair| {
            let (name, value) = pair.split_once('=')?;
            let value = value.trim();
            (name.trim() == wanted && value.bytes().all(is_valid)).then_some(value)
        })
    };
    // Outer `None`: the text is malformed, and the whole report with it.
    let text = |name, longest| match field(name) {
        Some(encoded) => decode(encoded, longest).map(Some),
        None => Some(None),
    };

    let title = text("title", LONGEST_TITLE)?;
    let message = text("msg", LONGEST_MESSAGE)?;
    if field("id").is_some() {
        return None;
    }
    let state = match field("state")? {
        "clear" => return Some(None),
        "idle" => State::Idle,
        "working" => State::Working,
        "blocked" => State::Blocked(match field("kind") {
            Some("permission") => Some(Need::Permission),
            Some("question") => Some(Need::Question),
            Some("auth") => Some(Need::SignIn),
            _ => None,
        }),
        "done" => State::Done,
        "error" => State::Error,
        _ => return None,
    };
    let mut status = Status {
        state,
        app: field("app")
            .filter(|app| (1..=32).contains(&app.len()))
            .map(str::to_owned),
        title,
        message,
        progress: None,
        typed: Typed::default(),
    };
    if status.is_ongoing() {
        status.progress = field("progress")
            .and_then(|percent| percent.parse().ok())
            .filter(|percent| *percent <= 100);
    }
    Some(Some(status))
}

fn decode(encoded: &str, longest: usize) -> Option<String> {
    const BASE64: GeneralPurpose = GeneralPurpose::new(
        &alphabet::STANDARD,
        GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
    );
    let text = String::from_utf8(BASE64.decode(encoded).ok()?).ok()?;
    (text.len() <= longest && !text.contains(char::is_control)).then_some(text)
}
