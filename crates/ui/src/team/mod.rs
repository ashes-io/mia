//! Who does which duty: how it is shown, and how the user changes it.

mod duty;
mod entry;
mod of_bot;
mod people;

use gpui_kit::*;
use mia_domain::{CustomDuty, MissionSettings, TeamSettings};

pub use duty::duty_tag;
pub use entry::entries;
pub use of_bot::team_line;
pub use people::People;

use crate::window::desk::Desk;

/// The teams as the user has left them.
pub fn teams(desk: &Entity<Desk>, cx: &App) -> TeamSettings {
    desk.read(cx).part(TeamSettings::NAME)
}

pub fn change_teams(desk: &Entity<Desk>, change: impl FnOnce(&mut TeamSettings), cx: &mut App) {
    let old = teams(desk, cx);
    let mut teams = old.clone();
    change(&mut teams);
    if teams != old {
        let value = serde_json::to_value(teams).expect("it consists of plain values");
        desk.update(cx, |desk, cx| desk.set(TeamSettings::NAME, value, cx));
    }
}

/// The duties that the user has added to those that mia knows.
pub fn own_duties(desk: &Entity<Desk>, cx: &App) -> Vec<CustomDuty> {
    missions(desk, cx).duties
}

pub fn change_own_duties(
    desk: &Entity<Desk>,
    change: impl FnOnce(&mut Vec<CustomDuty>),
    cx: &mut App,
) {
    let old = missions(desk, cx);
    let mut settings = old.clone();
    change(&mut settings.duties);
    if settings != old {
        let value = serde_json::to_value(settings).expect("it consists of plain values");
        desk.update(cx, |desk, cx| desk.set(MissionSettings::NAME, value, cx));
    }
}

fn missions(desk: &Entity<Desk>, cx: &App) -> MissionSettings {
    desk.read(cx).part(MissionSettings::NAME)
}
