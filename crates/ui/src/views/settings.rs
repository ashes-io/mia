use gpui_kit::*;

use super::Missing;
use crate::window::desk::Desk;

/// What the user can set.
pub fn open(_: &Entity<Desk>, _: &mut Window, cx: &mut App) -> AnyView {
    Missing::open(
        |l| l.pick("Settings cannot be changed yet", "还不能修改设置"),
        cx,
    )
}
