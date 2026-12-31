//! The signs for how things stand. Each has a shape of its own, so that it is known without its
//! colour. This is the one place that says which state has which sign.

use std::time::Duration;

use gpui_kit::*;
use mia_domain::{ItemState, Presence, ToolEnd};

use crate::{ActivePalette as _, Language, Palette};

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
    /// It has come to an end, and the user has not looked since.
    News,
}

impl Sign {
    pub const ALL: [Self; 9] = [
        Self::AtWork,
        Self::NeedsYou,
        Self::Waiting,
        Self::Planned,
        Self::Done,
        Self::Failed,
        Self::Stopped,
        Self::Unknown,
        Self::News,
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
            Self::Waiting | Self::News => p.blue,
            Self::Done => p.green,
            Self::Failed => p.red,
            Self::Planned | Self::Stopped | Self::Unknown => p.plain,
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
            Self::News => "signs/news.svg",
        }
    }
}

impl Language {
    /// What somebody is doing, in a word, for where a sign alone would not be heard or
    /// understood.
    pub fn presence(self, presence: Presence) -> &'static str {
        match presence {
            Presence::Working => self.working(),
            Presence::Idle => self.idle(),
            Presence::Waiting => self.waiting(),
            Presence::NeedsYou => self.needs_you_now(),
            Presence::Failed => self.failed(),
            Presence::Paused => self.paused(),
            Presence::Unknown => self.state_unknown(),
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
    let (sign, p) = (sign.into(), cx.palette());
    let drawing =
        |path: &'static str, color: Rgba| svg().path(path).flex_none().size(size).text_color(color);
    let picture = drawing(sign.drawing(), sign.color(p));
    match sign {
        Sign::AtWork => {
            let arc = picture.absolute().with_timed_transformation(
                TimedTransformation::new(ROUND)
                    .to(Transformation::rotate(percentage(1.)))
                    .with_max_fps(60.),
            );
            let ring = drawing("signs/ring.svg", p.track);
            div()
                .relative()
                .flex_none()
                .size(size)
                .child(ring.absolute())
                .child(arc)
                .into_any_element()
        }
        _ => picture.into_any_element(),
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::AssetSource as _;

    use super::Sign;
    use crate::Assets;

    #[test]
    fn every_sign_has_its_drawing() {
        for sign in Sign::ALL {
            let drawing = Assets.load(sign.drawing());
            assert!(matches!(drawing, Ok(Some(_))), "{sign:?}");
        }
    }
}
