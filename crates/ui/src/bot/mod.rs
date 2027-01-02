//! Shared controls for role templates, bot profiles and session agent setup.

mod files;
mod looks;
mod paper;
mod setup;
mod spaces;
mod templates;
mod who;

pub use self::{
    files::{Files, ProjectMemorySaved, show_instructions},
    paper::Paper,
    setup::{
        OnChange, agent_hurdle, agent_menu, as_it_runs, look_again, model_part, models_or_note,
        obstacle_note, setup_lines, setup_of_lead, usual_setup, way_lines,
    },
    spaces::pause_in,
    templates::{
        change_templates, effective_enabled_templates, effective_templates, template_settings,
        template_settings_in,
    },
    who::{Who, one_line},
};
