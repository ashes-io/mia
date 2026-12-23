use gpui_kit::*;

use super::Missing;
use crate::window::desk::Desk;

/// Who the bot of the current session is.
pub fn open(_: &Entity<Desk>, _: &mut Window, cx: &mut App) -> AnyView {
    Missing::open(
        |l| l.pick("Profiles cannot be shown yet", "还看不到档案"),
        cx,
    )
}
