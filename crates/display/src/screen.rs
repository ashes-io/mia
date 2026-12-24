use std::sync::Arc;

use serde::{Deserialize, Serialize};

/// Names a window for as long as the display exists. Numbers are not used again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowId(pub(crate) u32);

/// How much room a window has, and how many pixels of its pictures make up one of its own.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Size {
    pub width: u32,
    pub height: u32,
    pub scale: f64,
}

/// A place in a window, in the window's own pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

/// A part of a window, in the window's own pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub at: Point,
    pub width: f64,
    pub height: f64,
}

/// Rows of pixels from the top, each as blue, green, red and opacity. Colours are not
/// multiplied by the opacity.
#[derive(Clone, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// A list or menu that lies over a window. It may have a shadow, so it is larger than it looks.
#[derive(Clone)]
pub struct Popup {
    pub at: Point,
    pub picture: Arc<Picture>,
}

/// What a window shows.
#[derive(Clone)]
pub struct Screen {
    /// `None` until the program has drawn for the first time.
    pub picture: Option<Arc<Picture>>,
    /// The later ones lie over the earlier ones.
    pub popups: Vec<Popup>,
    /// The mouse cursor, by its name in CSS.
    pub cursor: &'static str,
    /// Where the text cursor is, if the user can type somewhere.
    pub caret: Option<Rect>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Button {
    Left,
    Middle,
    Right,
}

/// What the mouse does.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Pointer {
    Move,
    Press(Button),
    Release(Button),
    /// Turns the wheel by this many notches, down and to the right.
    Wheel {
        right: f64,
        down: f64,
    },
}

/// The keys that change what others do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Modifiers {
    pub alt: bool,
    pub control: bool,
    /// The Windows or Command key.
    pub meta: bool,
    pub shift: bool,
}

/// The keys that lists and menus know.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuKey {
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Enter,
    Escape,
}

impl Default for Screen {
    fn default() -> Self {
        Self {
            picture: None,
            popups: Vec::new(),
            cursor: "default",
            caret: None,
        }
    }
}

impl Rect {
    pub fn contains(&self, point: Point) -> bool {
        let inside = |at: f64, start: f64, length: f64| (start..start + length).contains(&at);
        inside(point.x, self.at.x, self.width) && inside(point.y, self.at.y, self.height)
    }
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picture({}×{})", self.width, self.height)
    }
}
