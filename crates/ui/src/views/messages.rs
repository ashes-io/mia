use gpui_kit::*;

use super::Missing;
use crate::window::desk::Desk;

/// What bots and workers write to each other, chain by chain.
pub fn open(_: &Entity<Desk>, _: &mut Window, cx: &mut App) -> AnyView {
    Missing::open(
        |l| l.pick("Messages cannot be shown yet", "还看不到消息"),
        cx,
    )
}
