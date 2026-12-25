//! The controls every screen is made of.
//!
//! Where the component library has the control, a function here returns it in mia's measures,
//! and the caller goes on with the library's own methods. The rest is mia's own.

mod button;
mod decision;
mod diff;
mod effort;
mod empty;
mod field;
mod find;
mod form;
mod model;
mod options;
mod reply;
mod row;
mod tabs;
mod tag;
mod text;
mod tiles;

pub use button::{
    button, chip, circle, icon_button, main_button, main_icon_button, picture_button,
    pictured_chip, small_button,
};
pub use decision::DecisionCard;
pub use diff::{changed_lines, count_lines, diff, line_counts};
pub use effort::Effort;
pub use empty::empty_state;
pub use field::{Named, hint, select, text_field};
pub use find::{Find, FindBar};
pub(crate) use find::{Needle, hit_colors};
pub use form::{FormLine, LiveLines, LiveText, form, form_name, problem_note, rows, switch};
pub use model::{model_choice, model_control, tall_model_control, under};
pub use options::{long_choice, option_control};
pub use reply::{Replied, Reply};
pub use row::{Row, section_label};
pub use tabs::{choice, panel_tabs};
pub use tag::{count_badge, pill, tag, work_tag};
pub use text::{heading, note, small_heading, spoken};
pub use tiles::{Tile, choice_card, tiles};
