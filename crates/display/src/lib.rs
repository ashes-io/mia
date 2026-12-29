//! A private desktop for one program: a small Wayland server whose screen is mia's memory.
//!
//! The program draws on it as on any desktop, and what it draws arrives here as finished
//! pictures. It is told that each of its windows fills the whole screen, so a browser shows
//! nothing but the page. Nothing of the user's real desktop can be reached from here.

#[cfg(unix)]
mod desk;
mod display;
mod screen;

pub use display::{Awake, Change, Display};
pub use screen::{
    Button, MenuKey, Modifiers, Picture, Point, Pointer, Popup, Rect, Screen, Size, WindowId,
};
