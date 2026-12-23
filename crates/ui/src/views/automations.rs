use gpui_kit::*;

use super::Missing;
use crate::window::desk::Desk;

/// The rules that wake bots, and what came of them.
pub fn open(_: &Entity<Desk>, _: &mut Window, cx: &mut App) -> AnyView {
    Missing::open(
        |l| l.pick("Automations cannot be shown yet", "还看不到自动化"),
        cx,
    )
}
