//! What the page of a new bot and the profile of one have in common.

mod files;
mod looks;
mod paper;
mod setup;
mod templates;
mod who;

pub use self::{
    files::Files,
    paper::Paper,
    setup::{Setup, below_agent, look_again, model_part, obstacle_note, setup_lines, way_lines},
    templates::{TEMPLATES, free_portraits},
    who::Who,
};
