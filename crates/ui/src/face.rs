//! The faces of bots. The head says who it is, the eyes say how it is doing.

use std::{
    hash::{BuildHasher as _, RandomState},
    time::Duration,
};

use gpui_kit::{
    base::motion::{Transition, transition},
    prelude::*,
    *,
};
use mia_domain::{Face, Hue, Outcome, SessionState, Shape};

use crate::{
    ActiveLanguage as _, ActivePalette as _, Language,
    theme::{MOVE, hex},
};

/// The state a face shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Eyes {
    Working,
    Idle,
    NeedsYou,
    Failed,
    /// The user has paused the bot, so nothing runs for it.
    Paused,
    /// The agent has not said what it is doing.
    Unknown,
}

impl Eyes {
    pub const ALL: [Self; 6] = [
        Self::Working,
        Self::Idle,
        Self::NeedsYou,
        Self::Failed,
        Self::Paused,
        Self::Unknown,
    ];

    fn art(self) -> &'static str {
        match self {
            Self::Working => "faces/eyes-working.svg",
            Self::Idle => "faces/eyes-idle.svg",
            Self::NeedsYou => "faces/eyes-needs-you.svg",
            Self::Failed => "faces/eyes-failed.svg",
            Self::Paused => "faces/eyes-paused.svg",
            Self::Unknown => "faces/eyes-unknown.svg",
        }
    }
}

impl From<&SessionState> for Eyes {
    fn from(state: &SessionState) -> Self {
        match state {
            SessionState::Unknown => Self::Unknown,
            SessionState::Working => Self::Working,
            SessionState::Asking(_) => Self::NeedsYou,
            SessionState::Idle(Some(Outcome::Failed { .. })) => Self::Failed,
            SessionState::Idle(_) | SessionState::Stopped { .. } => Self::Idle,
        }
    }
}

impl Language {
    /// The state in a word, for where a face alone would not be heard or understood.
    pub fn eyes(self, eyes: Eyes) -> &'static str {
        match eyes {
            Eyes::Working => self.pick("Working", "进行中"),
            Eyes::Idle => self.pick("Idle", "空闲"),
            Eyes::NeedsYou => self.pick("Needs you", "等你决定"),
            Eyes::Failed => self.pick("Failed", "失败"),
            Eyes::Paused => self.pick("Paused", "已暂停"),
            Eyes::Unknown => self.pick("State unknown", "状态未知"),
        }
    }
}

const EYE: Rgba = hex(0x17201B);

fn head(shape: Shape) -> &'static str {
    match shape {
        Shape::Pointed => "faces/pointed.svg",
        Shape::Round => "faces/round.svg",
        Shape::Tall => "faces/tall.svg",
        Shape::Folded => "faces/folded.svg",
    }
}

fn color(hue: Hue) -> Rgba {
    match hue {
        Hue::Celadon => hex(0x8FC1AC),
        Hue::Amber => hex(0xE0B04E),
        Hue::Periwinkle => hex(0x92A6DC),
        Hue::Lilac => hex(0xC79BC4),
        Hue::Moss => hex(0xA3BC7C),
        Hue::Lagoon => hex(0x7DB9CC),
        Hue::Sand => hex(0xC9A98B),
        Hue::Pebble => hex(0xA8B0AB),
    }
}

/// A bot's face. It blinks now and then while working, and glances up when it comes to need
/// the user. With reduced motion it keeps still.
#[derive(IntoElement)]
pub struct BotFace {
    id: ElementId,
    face: Face,
    eyes: Eyes,
    size: Pixels,
}

impl BotFace {
    pub fn new(id: impl Into<ElementId>, face: Face, eyes: Eyes, size: Pixels) -> Self {
        Self {
            id: id.into(),
            face,
            eyes,
            size,
        }
    }
}

impl RenderOnce for BotFace {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let gaze =
            window.use_keyed_state((self.id.clone(), "gaze"), cx, |_, _| Gaze::new(self.eyes));
        let pose = gaze.update(cx, |gaze, cx| gaze.follow(self.eyes, cx));

        let openness = if pose == Pose::Shut { 0.12 } else { 1. };
        let openness = transition(
            (self.id.clone(), "openness"),
            openness,
            Transition::new(LID),
            window,
            cx,
        );
        let height = if pose == Pose::Up { -1.8 } else { 0. };
        let height = transition(
            (self.id.clone(), "height"),
            height,
            Transition::new(MOVE),
            window,
            cx,
        );
        // The eyes sit below the middle of the 32 units of the drawing, and close around
        // their own middle.
        let shift = self.size * ((1.8 * (1. - openness) + height) / 32.);

        div()
            .id(self.id)
            .role(Role::Image)
            .aria_label(cx.language().eyes(self.eyes))
            .test_support()
            .relative()
            .flex_none()
            .size(self.size)
            .child(layer(
                head(self.face.shape),
                self.size,
                color(self.face.hue),
            ))
            .child(layer(self.eyes.art(), self.size, EYE).with_transformation(
                Transformation::scale(size(1., openness)).with_translation(point(px(0.), shift)),
            ))
    }
}

fn layer(art: &'static str, size: Pixels, color: Rgba) -> Svg {
    svg()
        .absolute()
        .top_0()
        .left_0()
        .size(size)
        .path(art)
        .text_color(color)
}

/// How long the lids take to close or open.
const LID: Duration = Duration::from_millis(70);
/// How long the eyes stay up when the bot comes to need the user.
const GLANCE: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, PartialEq)]
enum Pose {
    Rest,
    Shut,
    Up,
}

/// Moves the eyes with timers, so that a window full of faces only repaints when one blinks.
struct Gaze {
    eyes: Eyes,
    pose: Pose,
    movement: Option<Task<()>>,
}

impl Gaze {
    fn new(eyes: Eyes) -> Self {
        Self {
            eyes,
            pose: Pose::Rest,
            movement: None,
        }
    }

    fn follow(&mut self, eyes: Eyes, cx: &mut Context<Self>) -> Pose {
        let changed = self.eyes != eyes;
        if changed || cx.reduce_motion() {
            *self = Self::new(eyes);
        }
        match eyes {
            _ if cx.reduce_motion() => {}
            Eyes::Working if self.movement.is_none() => {
                self.movement = Some(cx.spawn(async |gaze, cx| {
                    loop {
                        cx.background_executor().timer(until_next_blink()).await;
                        hold(Pose::Shut, LID, &gaze, cx).await;
                    }
                }));
            }
            Eyes::NeedsYou if changed => {
                self.movement = Some(cx.spawn(async |gaze, cx| {
                    hold(Pose::Up, GLANCE, &gaze, cx).await;
                }));
            }
            _ => {}
        }
        self.pose
    }

    fn take(&mut self, pose: Pose, cx: &mut Context<Self>) {
        self.pose = pose;
        cx.notify();
    }
}

/// Holds a pose for a while. A face that is gone has nothing to hold it.
async fn hold(pose: Pose, time: Duration, gaze: &WeakEntity<Gaze>, cx: &mut AsyncApp) {
    gaze.update(cx, |gaze, cx| gaze.take(pose, cx)).ok();
    cx.background_executor().timer(time).await;
    gaze.update(cx, |gaze, cx| gaze.take(Pose::Rest, cx)).ok();
}

/// Three to eight seconds, so that faces do not blink in step.
fn until_next_blink() -> Duration {
    let random = RandomState::new().hash_one(());
    Duration::from_millis(3000 + random % 5000)
}

/// A head that belongs to no bot, asleep.
pub(crate) fn sleeper(size: Pixels, cx: &App) -> Div {
    let p = cx.palette();
    div()
        .relative()
        .size(size)
        .child(layer(head(Shape::Pointed), size, p.line))
        .child(layer(Eyes::Idle.art(), size, p.faint))
}

/// mia's own mark: the pointed head, carved into a seal.
pub fn mark(size: Pixels, cx: &App) -> Div {
    let p = cx.palette();
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(size)
        .rounded(size * 0.27)
        .bg(p.seal)
        .child(
            svg()
                .path(head(Shape::Pointed))
                .size(size * 0.68)
                .text_color(p.on_seal),
        )
}
