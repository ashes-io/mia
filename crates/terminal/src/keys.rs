use std::fmt::Write as _;

use alacritty_terminal::term::TermMode;
use serde::{Deserialize, Serialize};

/// A key on the keyboard, without what the modifiers make of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Key {
    /// The character the key types without modifiers.
    Char(char),
    Enter,
    Tab,
    Backspace,
    Escape,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    Delete,
    /// F1 to F12.
    Function(u8),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Modifiers {
    pub shift: bool,
    pub alt: bool,
    pub control: bool,
    /// The Windows or Command key.
    pub platform: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeyAction {
    Press,
    /// The key is held down.
    Repeat,
    Release,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyPress {
    pub key: Key,
    pub modifiers: Modifiers,
    /// What the key types with these modifiers, if anything.
    pub text: Option<String>,
    pub action: KeyAction,
}

impl From<Key> for KeyPress {
    fn from(key: Key) -> Self {
        Self {
            key,
            modifiers: Modifiers::default(),
            text: None,
            action: KeyAction::Press,
        }
    }
}

impl Modifiers {
    fn bits(self) -> u8 {
        u8::from(self.shift)
            + 2 * u8::from(self.alt)
            + 4 * u8::from(self.control)
            + 8 * u8::from(self.platform)
    }
}

impl KeyPress {
    /// The bytes a program that set `mode` expects for this key.
    /// `None` if there is nothing to send, or the key types text that is sent as text.
    pub(crate) fn encode(&self, mode: TermMode) -> Option<String> {
        if mode.intersects(TermMode::KITTY_KEYBOARD_PROTOCOL) {
            self.encode_kitty(mode)
        } else {
            self.encode_xterm(mode)
        }
    }

    /// Whether the key is a character typed as such, so without a shortcut's modifiers.
    fn is_text(&self) -> bool {
        let Modifiers {
            alt,
            control,
            platform,
            ..
        } = self.modifiers;
        matches!(self.key, Key::Char(_)) && !(alt || control || platform)
    }

    /// The number and the last character of a key that is encoded as a control sequence.
    fn function_code(&self) -> Option<(u32, char)> {
        Some(match self.key {
            Key::Up => (1, 'A'),
            Key::Down => (1, 'B'),
            Key::Right => (1, 'C'),
            Key::Left => (1, 'D'),
            Key::End => (1, 'F'),
            Key::Home => (1, 'H'),
            Key::Function(number @ 1..=4) => (1, char::from(b'O' + number)),
            Key::Function(number @ 5..=12) => {
                let codes = [15, 17, 18, 19, 20, 21, 23, 24];
                (codes[usize::from(number - 5)], '~')
            }
            Key::Insert => (2, '~'),
            Key::Delete => (3, '~'),
            Key::PageUp => (5, '~'),
            Key::PageDown => (6, '~'),
            _ => return None,
        })
    }

    fn encode_xterm(&self, mode: TermMode) -> Option<String> {
        if self.action == KeyAction::Release || self.is_text() {
            return None;
        }
        let modifiers = self.modifiers;
        if let Some((code, end)) = self.function_code() {
            let alone = modifiers.bits() == 0;
            let application =
                mode.contains(TermMode::APP_CURSOR) || matches!(self.key, Key::Function(_));
            return Some(match (code, alone) {
                (1, true) if application => format!("\x1bO{end}"),
                (1, true) => format!("\x1b[{end}"),
                (_, true) => format!("\x1b[{code}{end}"),
                (_, false) => format!("\x1b[{code};{}{end}", 1 + modifiers.bits()),
            });
        }
        let typed = match self.key {
            Key::Enter => "\r".into(),
            Key::Tab if modifiers.shift => "\x1b[Z".into(),
            Key::Tab => "\t".into(),
            Key::Backspace if modifiers.control => "\x08".into(),
            Key::Backspace => "\x7f".into(),
            Key::Escape => "\x1b".into(),
            Key::Char(character) if modifiers.control => control(character)?.to_string(),
            Key::Char(character) if modifiers.alt => {
                self.text.clone().unwrap_or_else(|| character.to_string())
            }
            _ => return None,
        };
        Some(if modifiers.alt {
            format!("\x1b{typed}")
        } else {
            typed
        })
    }

    /// <https://sw.kovidgoyal.net/kitty/keyboard-protocol/>
    fn encode_kitty(&self, mode: TermMode) -> Option<String> {
        let every_key = mode.contains(TermMode::REPORT_ALL_KEYS_AS_ESC);
        let released = self.action == KeyAction::Release;
        if released && !mode.contains(TermMode::REPORT_EVENT_TYPES) {
            return None;
        }
        let modifiers = self.modifiers.bits();
        if !every_key {
            if self.is_text() && !released {
                return None;
            }
            // A shell stays usable after a program that forgot to leave the mode.
            let plain = match self.key {
                Key::Enter => Some("\r"),
                Key::Tab => Some("\t"),
                Key::Backspace => Some("\x7f"),
                _ => None,
            };
            if plain.is_some() && (released || modifiers == 0) {
                return plain.filter(|_| !released).map(str::to_owned);
            }
        }

        let (code, end) = match self.key {
            Key::Char(character) => (character.to_lowercase().next()?.into(), 'u'),
            Key::Enter => (13, 'u'),
            Key::Tab => (9, 'u'),
            Key::Backspace => (127, 'u'),
            Key::Escape => (27, 'u'),
            // Its usual form would look like a report of the cursor's position.
            Key::Function(3) => (13, '~'),
            _ => self.function_code()?,
        };
        let mut shifted = None;
        if let (Key::Char(character), true) = (self.key, self.modifiers.shift)
            && mode.contains(TermMode::REPORT_ALTERNATE_KEYS)
        {
            let typed = self.text.as_ref().and_then(|text| text.chars().next());
            shifted = typed
                .or_else(|| character.to_uppercase().next())
                .map(u32::from);
        }
        let event = match self.action {
            _ if !mode.contains(TermMode::REPORT_EVENT_TYPES) => None,
            KeyAction::Press => None,
            KeyAction::Repeat => Some(2),
            KeyAction::Release => Some(3),
        };
        let text = self.text.as_deref().filter(|_| {
            self.is_text() && !released && mode.contains(TermMode::REPORT_ASSOCIATED_TEXT)
        });
        Some(kitty_sequence(code, shifted, modifiers, event, text, end))
    }
}

/// Text that no key typed, for a program that wants to be told about every key.
pub(crate) fn encode_text(text: &str, mode: TermMode) -> Option<String> {
    mode.contains(TermMode::REPORT_ALL_KEYS_AS_ESC | TermMode::REPORT_ASSOCIATED_TEXT)
        .then(|| kitty_sequence(0, None, 0, None, Some(text), 'u'))
}

/// `CSI code:shifted ; modifiers:event ; text end`, without the parts that say nothing.
fn kitty_sequence(
    code: u32,
    shifted: Option<u32>,
    modifiers: u8,
    event: Option<u8>,
    text: Option<&str>,
    end: char,
) -> String {
    let mut sequence = String::from("\x1b[");
    let has_modifiers = modifiers > 0 || event.is_some();
    if code != 1 || has_modifiers {
        let _ = write!(sequence, "{code}");
    }
    if let Some(shifted) = shifted {
        let _ = write!(sequence, ":{shifted}");
    }
    if has_modifiers {
        let _ = write!(sequence, ";{}", modifiers + 1);
    } else if text.is_some() {
        sequence.push(';');
    }
    if let Some(event) = event {
        let _ = write!(sequence, ":{event}");
    }
    if let Some(text) = text {
        let codes: Vec<_> = text
            .chars()
            .map(|character| u32::from(character).to_string())
            .collect();
        let _ = write!(sequence, ";{}", codes.join(":"));
    }
    sequence.push(end);
    sequence
}

/// The control character that Ctrl makes of another one.
fn control(character: char) -> Option<char> {
    let code = match character.to_ascii_lowercase() {
        letter @ 'a'..='z' => letter as u8 - b'a' + 1,
        ' ' | '@' | '2' => 0,
        '[' | '3' => 27,
        '\\' | '4' => 28,
        ']' | '5' => 29,
        '^' | '6' => 30,
        '_' | '/' | '7' => 31,
        '?' | '8' => 127,
        _ => return None,
    };
    Some(char::from(code))
}
