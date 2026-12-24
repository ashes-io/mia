//! The signs for how things stand. Each has a shape of its own, so that it is known without its
//! colour. This is the one place that says which state has which sign.

use std::time::Duration;

use gpui_kit::*;
use mia_domain::{ItemState, Presence, ToolEnd};

use crate::{ActivePalette as _, Palette};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sign {
    AtWork,
    /// Waits for the user.
    NeedsYou,
    /// Waits for others, or for a time.
    Waiting,
    Planned,
    Done,
    Failed,
    Stopped,
    Unknown,
}

impl Sign {
    pub const ALL: [Self; 8] = [
        Self::AtWork,
        Self::NeedsYou,
        Self::Waiting,
        Self::Planned,
        Self::Done,
        Self::Failed,
        Self::Stopped,
        Self::Unknown,
    ];

    /// Whoever rests has none.
    pub fn of(presence: Presence) -> Option<Self> {
        Some(match presence {
            Presence::Idle => return None,
            Presence::Paused => Self::Stopped,
            Presence::Waiting => Self::Waiting,
            Presence::Unknown => Self::Unknown,
            Presence::Working => Self::AtWork,
            Presence::Failed => Self::Failed,
            Presence::NeedsYou => Self::NeedsYou,
        })
    }

    pub fn color(self, p: &Palette) -> Rgba {
        match self {
            Self::AtWork => p.amber,
            Self::NeedsYou => p.coral,
            Self::Waiting => p.blue,
            Self::Done => p.green,
            Self::Failed => p.red,
            Self::Planned | Self::Stopped | Self::Unknown => p.quiet,
        }
        .sign
    }

    fn drawing(self) -> &'static str {
        match self {
            Self::AtWork => "signs/at-work.svg",
            Self::NeedsYou => "signs/needs-you.svg",
            Self::Waiting => "signs/waiting.svg",
            Self::Planned => "signs/planned.svg",
            Self::Done => "signs/done.svg",
            Self::Failed => "signs/failed.svg",
            Self::Stopped => "signs/stopped.svg",
            Self::Unknown => "signs/unknown.svg",
        }
    }
}

impl From<&ItemState> for Sign {
    fn from(state: &ItemState) -> Self {
        match state {
            ItemState::Planned => Self::Planned,
            ItemState::InProgress => Self::AtWork,
            ItemState::Waiting { .. } => Self::Waiting,
            ItemState::NeedsYou(_) => Self::NeedsYou,
            ItemState::Done => Self::Done,
            ItemState::Canceled => Self::Stopped,
        }
    }
}

/// How a step stands, which has no end while it runs.
impl From<Option<ToolEnd>> for Sign {
    fn from(end: Option<ToolEnd>) -> Self {
        match end {
            None => Self::AtWork,
            Some(ToolEnd::Succeeded) => Self::Done,
            Some(ToolEnd::Failed) => Self::Failed,
            Some(ToolEnd::Denied | ToolEnd::Canceled) => Self::Stopped,
        }
    }
}

/// How long the arc of whoever is at work takes to run around once.
const ROUND: Duration = Duration::from_millis(1600);

/// A sign, usually 14 points wide. A word beside it says the same. The window turns that for
/// work by itself, all of them together and without drawing anything anew.
pub fn sign(sign: impl Into<Sign>, size: Rems, cx: &App) -> AnyElement {
    let sign = sign.into();
    let drawing = svg()
        .path(sign.drawing())
        .flex_none()
        .size(size)
        .text_color(sign.color(cx.palette()));
    match sign {
        Sign::AtWork => drawing
            .with_timed_transformation(
                TimedTransformation::new(ROUND)
                    .to(Transformation::rotate(percentage(1.)))
                    .with_max_fps(60.),
            )
            .into_any_element(),
        _ => drawing.into_any_element(),
    }
}
