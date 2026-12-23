use gpui_kit::*;

use super::Missing;
use crate::window::desk::Desk;

/// What the current session has changed, to be reviewed and landed.
pub fn open(_: &Entity<Desk>, _: &mut Window, cx: &mut App) -> AnyView {
    Missing::open(
        |l| l.pick("Changes cannot be shown yet", "还看不到改动"),
        cx,
    )
}
