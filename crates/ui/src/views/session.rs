use gpui_kit::*;
use mia_domain::SessionId;

use super::Missing;
use crate::window::desk::Desk;

/// One conversation with an agent, in Chat or Terminal mode.
pub fn open(_: SessionId, _: &Entity<Desk>, _: &mut Window, cx: &mut App) -> AnyView {
    Missing::open(
        |l| l.pick("Conversations cannot be shown yet", "还看不到对话"),
        cx,
    )
}
