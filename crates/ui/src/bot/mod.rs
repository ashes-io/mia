//! What the page of a new bot and the profile of one have in common.

mod face_picker;
mod files;
mod paper;
mod portrait;
mod setup;
mod templates;
mod who;

pub use self::{
    face_picker::face_picker,
    files::Files,
    paper::Paper,
    portrait::portrait,
    setup::{Setup, below_agent, look_again, model_part, obstacle_note, setup_lines, way_lines},
    templates::TEMPLATES,
    who::Who,
};
