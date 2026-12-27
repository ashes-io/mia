//! What the page of a new bot, the profile of one and the side column have in common.

mod files;
mod looks;
mod paper;
mod roster;
mod setup;
mod spaces;
mod templates;
mod who;

pub use self::{
    files::{Files, show_instructions},
    paper::Paper,
    roster::{create_default_team, draft_random_bot, next_seed},
    setup::{Setup, look_again, model_part, models_or_note, obstacle_note, setup_lines, way_lines},
    spaces::{join, pause_in, spaces},
    templates::{STARTER_TEMPLATES, TEMPLATES, free_portraits},
    who::{Who, one_line},
};
