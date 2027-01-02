//! The icons for kinds of work. This is the one place that says which kind has which icon and
//! colour.

use gpui_kit::{component::Icon as Drawing, *};
use mia_domain::WorkKind;

use crate::{ActivePalette as _, Icon, Palette, Tone};

fn icon(work: WorkKind) -> Icon {
    match work {
        WorkKind::Reading => Icon::Read,
        WorkKind::Searching => Icon::Search,
        WorkKind::Changing => Icon::Edit,
        WorkKind::Running => Icon::Terminal,
        WorkKind::Browsing => Icon::Browser,
        WorkKind::Other => Icon::Tool,
        WorkKind::Thinking => Icon::Thought,
        WorkKind::Item => Icon::Plan,
        WorkKind::HandingOver => Icon::People,
        WorkKind::Automation => Icon::Automations,
        WorkKind::Asking => Icon::Question,
    }
}

fn tone(work: WorkKind, p: &Palette) -> Tone {
    match work {
        WorkKind::Reading | WorkKind::Browsing => p.blue,
        WorkKind::Searching | WorkKind::Automation => p.violet,
        WorkKind::Changing | WorkKind::Item => p.amber,
        WorkKind::Running => p.green,
        WorkKind::HandingOver => p.teal,
        WorkKind::Asking => p.coral,
        WorkKind::Other | WorkKind::Thinking => p.plain,
    }
}

/// Says beside a line what kind of work it is about.
pub fn work_icon(work: impl Into<WorkKind>, cx: &App) -> Drawing {
    let work = work.into();
    let color = tone(work, cx.palette()).sign;
    icon(work).filled().text_color(color)
}
