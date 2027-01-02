//! How the signs for how things stand look. Each has a shape of its own, so that it is known without
//! its colour.

use std::time::Duration;

use gpui_kit::*;
pub use mia_domain::Sign;

use crate::{ActivePalette as _, Palette};

pub(crate) fn sign_color(sign: Sign, p: &Palette) -> Rgba {
    match sign {
        Sign::AtWork => p.amber,
        Sign::NeedsYou => p.coral,
        Sign::Waiting | Sign::News => p.blue,
        Sign::Done => p.green,
        Sign::Failed => p.red,
        Sign::Planned | Sign::Stopped | Sign::Unknown => p.plain,
    }
    .sign
}

fn drawing(sign: Sign) -> &'static str {
    match sign {
        Sign::AtWork => "signs/at-work.svg",
        Sign::NeedsYou => "signs/needs-you.svg",
        Sign::Waiting => "signs/waiting.svg",
        Sign::Planned => "signs/planned.svg",
        Sign::Done => "signs/done.svg",
        Sign::Failed => "signs/failed.svg",
        Sign::Stopped => "signs/stopped.svg",
        Sign::Unknown => "signs/unknown.svg",
        Sign::News => "signs/news.svg",
    }
}

/// How long the arc of whoever is at work takes to run around once.
const ROUND: Duration = Duration::from_millis(1600);

/// A sign, usually 14 points wide. A word beside it says the same. The window turns that for
/// work by itself, all of them together and without drawing anything anew.
pub fn sign(sign: impl Into<Sign>, size: Rems, cx: &App) -> AnyElement {
    let (sign, p) = (sign.into(), cx.palette());
    let drawn =
        |path: &'static str, color: Rgba| svg().path(path).flex_none().size(size).text_color(color);
    let picture = drawn(drawing(sign), sign_color(sign, p));
    match sign {
        Sign::AtWork => {
            let arc = picture.absolute().with_timed_transformation(
                TimedTransformation::new(ROUND)
                    .to(Transformation::rotate(percentage(1.)))
                    .with_max_fps(60.),
            );
            let ring = drawn("signs/ring.svg", p.track);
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

    use super::{Sign, drawing};
    use crate::Assets;

    #[test]
    fn every_sign_has_its_drawing() {
        for sign in Sign::ALL {
            let drawing = Assets.load(drawing(sign));
            assert!(matches!(drawing, Ok(Some(_))), "{sign:?}");
        }
    }
}
