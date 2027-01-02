use gpui_kit::{App, Entity};
use mia_domain::{SessionId, review_notes::Notes};

use crate::window::desk::Desk;

pub fn keep(notes: &Notes, worker: SessionId, desk: &Entity<Desk>, cx: &mut App) {
    desk.update(cx, |desk, cx| {
        let part = notes.kept_in(desk.setting(Notes::NAME), worker, desk.workbench());
        desk.set(Notes::NAME, part, cx);
    });
}
