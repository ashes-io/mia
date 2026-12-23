use gpui_kit::{prelude::*, *};
use mia_domain::SessionId;

use crate::{conversation::Conversation, window::desk::Desk};

pub fn open(session: SessionId, desk: &Entity<Desk>, window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| Conversation::new(session, desk, window, cx))
        .into()
}
