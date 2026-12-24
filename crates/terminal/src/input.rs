use std::{error::Error, fmt, sync::Arc};

use alacritty_terminal::{grid::Scroll, term::TermMode};
use serde::{Deserialize, Serialize};

use crate::{
    keys::{Key, KeyPress, Modifiers, encode_text},
    pump::Request,
    relay::Act,
    terminal::{Program, Shared, Terminal, lock},
};

/// A cell in view, counted from the top left.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Position {
    pub line: usize,
    pub column: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MouseButton {
    Left,
    Middle,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MouseAction {
    Press(MouseButton),
    Release(MouseButton),
    /// Moved while this button is held.
    Drag(MouseButton),
    /// Moved without a button.
    Move,
    WheelUp,
    WheelDown,
}

/// A moment in the user's typing, to ask later whether more has been typed since.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Typed(u64);

/// The user's side of a program's input.
#[derive(Default)]
pub(crate) struct Input {
    pub typed: Typed,
    /// How much of it was typed when the user last pressed Enter.
    entered: Typed,
    /// What the user has sent since mia began to write.
    held: Option<Vec<u8>>,
    /// Where the mouse was last, because it moves many times within one cell.
    pointer: Option<Position>,
    /// Lines the wheel has turned that do not make a whole notch yet.
    wheel: i32,
}

/// Programs that handle the wheel themselves scroll by several lines for each report.
const LINES_IN_A_NOTCH: i32 = 3;

impl Input {
    /// Turns the wheel by `lines` and returns the whole notches that makes.
    pub fn turn_wheel(&mut self, lines: i32) -> i32 {
        self.wheel += lines;
        let notches = self.wheel / LINES_IN_A_NOTCH;
        self.wheel %= LINES_IN_A_NOTCH;
        notches
    }
}

/// While it exists, the user's input waits, and only its owner writes to the program.
/// What the user has sent meanwhile follows when it is dropped.
pub struct Hold {
    shared: Arc<Shared>,
}

/// The program does not tell pasted text from typed text, so every line would run at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoBracketedPaste;

impl fmt::Display for NoBracketedPaste {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("the program does not accept pasted text as one piece")
    }
}

impl Error for NoBracketedPaste {}

/// What the user does.
impl Terminal {
    /// Presses a key. Returns `false` if nothing was sent, as for every key that types text:
    /// that text is expected through `type_text`, where input methods deliver theirs too.
    pub fn press(&self, press: &KeyPress) -> bool {
        let Some(bytes) = press.encode(self.shared.mode()) else {
            return false;
        };
        self.user_types(|| Act::Press(press.clone()), bytes);
        if press.key == Key::Enter {
            let mut input = lock(&self.shared.input);
            input.entered = input.typed;
        }
        true
    }

    /// Sends text the user typed or composed.
    pub fn type_text(&self, text: &str) {
        let encoded = encode_text(text, self.shared.mode());
        let text = || text.to_owned();
        self.user_types(|| Act::Type(text()), encoded.unwrap_or_else(text));
    }

    /// Pastes text for the user. A program that does not tell pastes from typing gets it as if
    /// it was typed.
    pub fn paste(&self, text: &str) {
        let bracketed = self.shared.mode().contains(TermMode::BRACKETED_PASTE);
        let encoded = encode_paste(text, bracketed);
        self.user_types(|| Act::Paste(text.to_owned()), encoded);
    }

    /// Passes on what the mouse does at a cell. Returns whether the mouse belongs to the program;
    /// if not, the action is free to select text or scroll. Shift always takes the mouse back.
    pub fn mouse(&self, action: MouseAction, at: Position, modifiers: Modifiers) -> bool {
        let mode = self.shared.mode();
        if modifiers.shift || !mode.intersects(TermMode::MOUSE_MODE) {
            return false;
        }
        let wanted = match action {
            MouseAction::Drag(_) => TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION,
            MouseAction::Move => TermMode::MOUSE_MOTION,
            _ => TermMode::MOUSE_MODE,
        };
        let moves = matches!(action, MouseAction::Drag(_) | MouseAction::Move);
        let mut input = lock(&self.shared.input);
        let stayed = moves && input.pointer == Some(at);
        input.pointer = Some(at);
        let is_wanted = mode.intersects(wanted) && !stayed;
        let act = || Act::Mouse(action, at, modifiers);
        if is_wanted && !self.shared.program.is_elsewhere(act) {
            if matches!(action, MouseAction::Press(_)) {
                input.typed.0 += 1;
            }
            self.shared
                .send(&mut input, encode_mouse(action, at, modifiers, mode));
        }
        true
    }

    /// Tells the program whether the user is looking at it, if it wants to know. Where the user
    /// looks at it last decides about its size.
    pub fn focus(&self, focused: bool) {
        if let Program::Elsewhere { act, wanted } = &self.shared.program {
            if let Some(size) = lock(wanted).filter(|_| focused) {
                act(Act::Resize(size));
            }
            act(Act::Focus(focused));
        } else if self.shared.mode().contains(TermMode::FOCUS_IN_OUT) {
            let report = if focused { b"\x1b[I" } else { b"\x1b[O" };
            self.shared
                .send(&mut lock(&self.shared.input), report.to_vec());
        }
    }

    /// Types `text` after whatever goes on, or has it done where the program is.
    fn user_types(&self, act: impl FnOnce() -> Act, text: String) {
        {
            let mut term = self.shared.term.lock();
            term.scroll_display(Scroll::Bottom);
            term.selection = None;
        }
        if !self.shared.program.is_elsewhere(act) {
            let mut input = lock(&self.shared.input);
            input.typed.0 += 1;
            self.shared.send(&mut input, text.into_bytes());
        }
    }

    /// The present moment in the user's typing. Keys, text, pastes and clicks count;
    /// looking around with the mouse does not.
    pub fn typed(&self) -> Typed {
        lock(&self.shared.input).typed
    }

    /// The moment at which the user last pressed Enter, or began to type if they never did.
    pub fn entered(&self) -> Typed {
        lock(&self.shared.input).entered
    }

    /// Whether the user has typed anything after `moment`, even if it is still held back.
    pub fn typed_since(&self, moment: Typed) -> bool {
        self.typed() != moment
    }

    /// Holds back the user's input, for mia to write something of its own without the two
    /// getting mixed up. `None` while someone else does so.
    pub fn hold_input(&self) -> Option<Hold> {
        let mut input = lock(&self.shared.input);
        if input.held.is_some() {
            return None;
        }
        input.held = Some(Vec::new());
        Some(Hold {
            shared: self.shared.clone(),
        })
    }
}

impl Hold {
    /// Pastes text as one piece that the program does not act on until Enter is pressed.
    pub fn paste(&self, text: &str) -> Result<(), NoBracketedPaste> {
        if !self.shared.mode().contains(TermMode::BRACKETED_PASTE) {
            return Err(NoBracketedPaste);
        }
        self.write(encode_paste(text, true));
        Ok(())
    }

    /// Presses a key without modifiers.
    pub fn press(&self, key: Key) {
        if let Some(bytes) = KeyPress::from(key).encode(self.shared.mode()) {
            self.write(bytes);
        }
    }

    fn write(&self, text: String) {
        self.shared.program.ask(Request::Write(text.into_bytes()));
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        let mut input = lock(&self.shared.input);
        let held = input.held.take().unwrap_or_default();
        self.shared.send(&mut input, held);
    }
}

impl Shared {
    /// What the program has asked of its terminal. Nothing holds once it has ended.
    pub fn mode(&self) -> TermMode {
        if self.exit.get().is_some() {
            TermMode::NONE
        } else {
            *self.term.lock().mode()
        }
    }

    /// Sends something of the user's, now or when mia has finished writing.
    fn send(&self, input: &mut Input, bytes: Vec<u8>) {
        match &mut input.held {
            Some(held) => held.extend(bytes),
            None if bytes.is_empty() => {}
            None => self.program.ask(Request::Write(bytes)),
        }
    }
}

fn encode_paste(text: &str, bracketed: bool) -> String {
    // Control characters could end the paste early, or act as keys such as Ctrl+C.
    let text = text.replace(
        |character: char| character.is_control() && !"\t\r\n".contains(character),
        "",
    );
    if bracketed {
        format!("\x1b[200~{text}\x1b[201~")
    } else {
        text.replace("\r\n", "\r").replace('\n', "\r")
    }
}

fn encode_mouse(
    action: MouseAction,
    at: Position,
    modifiers: Modifiers,
    mode: TermMode,
) -> Vec<u8> {
    let button = |button| match button {
        MouseButton::Left => 0,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
    };
    let code = match action {
        MouseAction::Press(pressed) => button(pressed),
        MouseAction::Release(released) => button(released),
        MouseAction::Drag(held) => 32 + button(held),
        MouseAction::Move => 32 + 3,
        MouseAction::WheelUp => 64,
        MouseAction::WheelDown => 65,
    };
    let held = 8 * u8::from(modifiers.alt) + 16 * u8::from(modifiers.control);
    let released = matches!(action, MouseAction::Release(_));
    let (column, line) = (at.column + 1, at.line + 1);

    if mode.contains(TermMode::SGR_MOUSE) {
        let end = if released { 'm' } else { 'M' };
        return format!("\x1b[<{};{column};{line}{end}", code + held).into_bytes();
    }
    let code = if released { 3 } else { code };
    // A single byte ends at 223, and the variant with UTF-8 at 2015.
    let (utf8, last) = (mode.contains(TermMode::UTF8_MOUSE), 0xff - 32);
    let last = if utf8 { 0x7ff - 32 } else { last };
    if column > last || line > last {
        return Vec::new();
    }
    let mut report = vec![0x1b, b'[', b'M', 32 + code + held];
    for place in [column, line] {
        let place = 32 + place as u32;
        if utf8 {
            report.extend(
                char::from_u32(place)
                    .into_iter()
                    .collect::<String>()
                    .bytes(),
            );
        } else {
            report.push(place as u8);
        }
    }
    report
}
