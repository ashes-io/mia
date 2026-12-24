//! The icons for kinds of work. This is the one place that says which kind has which icon and
//! colour.

use gpui_kit::{component::Icon as Drawing, *};
use mia_domain::ToolKind;

use crate::{ActivePalette as _, Icon, Palette, Tone, pt};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Work {
    Reading,
    Searching,
    Changing,
    Running,
    /// Opens a page.
    Browsing,
    /// Uses a tool of which nothing more is known.
    Other,
    /// Considers what to do.
    Thinking,
    /// Begins an item, or notes one down.
    Item,
    /// Gives a task to somebody.
    HandingOver,
    Automation,
    /// Asks the user.
    Asking,
}

impl Work {
    pub const ALL: [Self; 11] = [
        Self::Reading,
        Self::Searching,
        Self::Changing,
        Self::Running,
        Self::Browsing,
        Self::Other,
        Self::Thinking,
        Self::Item,
        Self::HandingOver,
        Self::Automation,
        Self::Asking,
    ];

    pub fn icon(self) -> Icon {
        match self {
            Self::Reading => Icon::Read,
            Self::Searching => Icon::Search,
            Self::Changing => Icon::Edit,
            Self::Running => Icon::Terminal,
            Self::Browsing => Icon::Browser,
            Self::Other => Icon::Tool,
            Self::Thinking => Icon::Thought,
            Self::Item => Icon::Plan,
            Self::HandingOver => Icon::Agent,
            Self::Automation => Icon::Automations,
            Self::Asking => Icon::Question,
        }
    }

    pub fn tone(self, p: &Palette) -> Tone {
        match self {
            Self::Reading | Self::Browsing => p.blue,
            Self::Searching | Self::Automation => p.violet,
            Self::Changing | Self::Item => p.amber,
            Self::Running => p.green,
            Self::HandingOver => p.teal,
            Self::Asking => p.coral,
            Self::Other | Self::Thinking => p.quiet,
        }
    }
}

impl From<ToolKind> for Work {
    fn from(kind: ToolKind) -> Self {
        match kind {
            ToolKind::Read => Self::Reading,
            ToolKind::Edit => Self::Changing,
            ToolKind::Search => Self::Searching,
            ToolKind::Run => Self::Running,
            ToolKind::Fetch => Self::Browsing,
            ToolKind::Other => Self::Other,
        }
    }
}

/// Says beside a line what kind of work it is about.
pub fn work_icon(work: impl Into<Work>, cx: &App) -> Drawing {
    let work = work.into();
    let color = work.tone(cx.palette()).sign;
    work.icon().filled().text_color(color)
}

/// A white icon on a tile in a full colour: 18 points in the settings, 32 on the start and on
/// templates.
pub fn icon_tile(icon: Icon, tone: Tone, size: Rems) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(size)
        .rounded(size * 0.31)
        .bg(tone.tile)
        .child(
            icon.filled()
                .size(Rems((size.0 * 0.7).min(pt(16.).0)))
                .text_color(white()),
        )
}
