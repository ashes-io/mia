use gpui_kit::*;

use super::Missing;
use crate::window::desk::Desk;

/// The built-in browser.
pub fn open(_: &Entity<Desk>, _: &mut Window, cx: &mut App) -> AnyView {
    Missing::open(|l| l.pick("There is no browser yet", "还没有浏览器"), cx)
}
