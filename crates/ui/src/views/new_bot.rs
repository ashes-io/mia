use gpui_kit::*;

use super::Missing;
use crate::window::desk::Desk;

/// Where the user creates a bot.
pub fn open(_: &Entity<Desk>, _: &mut Window, cx: &mut App) -> AnyView {
    Missing::open(
        |l| l.pick("Bots cannot be created yet", "还不能新建 bot"),
        cx,
    )
}
