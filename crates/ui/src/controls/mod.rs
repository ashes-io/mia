//! The controls every screen is made of.
//!
//! Where the component library has the control, a function here returns it in mia's measures,
//! and the caller goes on with the library's own methods. The rest is mia's own.

mod button;
mod decision;
mod empty;
mod field;
mod form;
mod options;
mod row;
mod tabs;
mod text;

pub use button::{button, chip, icon_button, main_button};
pub use decision::DecisionCard;
pub use empty::empty_state;
pub use field::{select, text_field};
pub use form::{FormLine, LiveText, form, form_name, problem_note, switch};
pub use options::option_control;
pub use row::{Row, section_label};
pub use tabs::{SessionTab, choice, panel_tabs, session_tabs};
pub use text::{heading, spoken};
