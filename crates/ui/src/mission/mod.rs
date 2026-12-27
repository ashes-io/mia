//! Missions: how one is arranged, who takes part in it, how far it may go, and how it stands.

mod begun;
mod brief;
mod card;
mod everybody;
mod formation;
mod limits;
mod line_up;
mod report;
mod stands;
mod wanted;
mod wish;

use gpui_kit::*;
use mia_domain::MissionSettings;

pub use begun::begun;
pub use card::ProposalCard;
pub use everybody::{Everybody, One};
pub use limits::MissionBounds;
pub use line_up::LineUp;
pub use report::report;
pub use stands::{MissionStands, Progress};
pub use wanted::Wanted;
pub use wish::task_mode_choice;

use self::{
    brief::BriefForm,
    formation::{formation_choice, formation_mark},
};

use crate::window::desk::Desk;

/// What the user has set for missions.
pub fn missions(desk: &Entity<Desk>, cx: &App) -> MissionSettings {
    desk.read(cx).part(MissionSettings::NAME)
}

pub fn change_missions(
    desk: &Entity<Desk>,
    change: impl FnOnce(&mut MissionSettings),
    cx: &mut App,
) {
    let old = missions(desk, cx);
    let mut settings = old.clone();
    change(&mut settings);
    if settings != old {
        let value = serde_json::to_value(settings).expect("it consists of plain values");
        desk.update(cx, |desk, cx| desk.set(MissionSettings::NAME, value, cx));
    }
}
