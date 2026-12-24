//! Sizes. All of them go through one factor, so that the whole of mia can be larger or smaller.

use gpui_kit::{App, Pixels, Rems, component::ActiveTheme as _, px, rems};

/// So many points are a rem. A point is a pixel while mia has its usual size.
const REM: f32 = 16.;

/// A length in points. Everything on screen is measured in them.
pub const fn pt(points: f32) -> Rems {
    rems(points / REM)
}

/// How large mia is, in percent of its usual size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(from = "u16")]
pub struct Zoom(u16);

impl Zoom {
    /// Those that the keys go through.
    pub const STEPS: [Self; 9] = [
        Self(80),
        Self(90),
        Self(100),
        Self(110),
        Self(125),
        Self(140),
        Self(160),
        Self(180),
        Self(200),
    ];

    pub fn percent(self) -> u16 {
        self.0
    }

    pub fn larger(self) -> Self {
        let mut steps = Self::STEPS.into_iter();
        steps.find(|step| step.0 > self.0).unwrap_or(self)
    }

    pub fn smaller(self) -> Self {
        let mut steps = Self::STEPS.into_iter().rev();
        steps.find(|step| step.0 < self.0).unwrap_or(self)
    }

    pub(crate) fn factor(self) -> f32 {
        f32::from(self.0) / 100.
    }

    pub(crate) fn rem(self) -> f32 {
        REM * self.factor()
    }
}

impl Default for Zoom {
    fn default() -> Self {
        Self(100)
    }
}

impl From<u16> for Zoom {
    fn from(percent: u16) -> Self {
        Self(percent.clamp(80, 200))
    }
}

/// Turns points into pixels and back, for what the layout does not do by itself.
pub trait Measures {
    fn pixels(&self, length: Rems) -> Pixels;
    fn points(&self, length: Pixels) -> f32;
}

impl Measures for App {
    fn pixels(&self, length: Rems) -> Pixels {
        length.to_pixels(self.theme().font_size)
    }

    fn points(&self, length: Pixels) -> f32 {
        length / self.theme().font_size * REM
    }
}

/// As thin as a line can be. It alone does not grow with the rest.
pub(crate) const HAIR: Pixels = px(1.);

/// How round the corners of things are.
pub mod radius {
    use gpui_kit::Rems;

    use super::pt;

    /// Rows, tabs, buttons, fields of one line and tiles of icons.
    pub const CONTROL: Rems = pt(7.);
    pub const CARD: Rems = pt(8.);
    /// Panes, the field for messages, bubbles and what floats.
    pub const PANE: Rems = pt(10.);
}

/// How high things are.
pub mod height {
    use gpui_kit::Rems;

    use super::pt;

    /// Small buttons, choices, and buttons with only an icon.
    pub const SMALL: Rems = pt(26.);
    /// Buttons, and fields of one line.
    pub const CONTROL: Rems = pt(28.);
    /// A row of one line, such as a session in the side column.
    pub const ROW: Rems = pt(27.);
    /// A row of two lines, such as a bot in the side column.
    pub const DOUBLE: Rems = pt(44.);
    /// The bar at the top of the window.
    pub const BAR: Rems = pt(38.);
    /// The header of a pane or of the side panel.
    pub const HEADER: Rems = pt(44.);
    /// The name of a page, and how things stand there.
    pub const PAGE: Rems = pt(52.);
    /// The least height of a line of settings.
    pub const SETTING: Rems = pt(52.);
}

#[cfg(test)]
mod tests {
    use gpui_kit::{TestAppContext, px};

    use super::{Measures as _, Zoom, pt};
    use crate::theme::choose_zoom;

    #[test]
    fn the_keys_go_from_the_smallest_size_to_the_largest_and_no_further() {
        let mut zoom = Zoom::from(80);
        let mut passed = vec![zoom.percent()];
        for _ in 0..12 {
            zoom = zoom.larger();
            passed.push(zoom.percent());
        }
        passed.dedup();
        assert_eq!(passed, [80, 90, 100, 110, 125, 140, 160, 180, 200]);
        assert_eq!(Zoom::from(200).smaller(), Zoom::from(180));
        assert_eq!(Zoom::from(80).smaller(), Zoom::from(80));
        // One that lies between two steps goes on from there.
        assert_eq!(Zoom::from(115).larger(), Zoom::from(125));
        assert_eq!(Zoom::from(115).smaller(), Zoom::from(110));
    }

    #[test]
    fn a_size_that_nobody_could_use_is_not_taken() {
        let kept = |percent: &str| serde_json::from_str::<Zoom>(percent).unwrap().percent();
        assert_eq!([kept("5"), kept("130"), kept("900")], [80, 130, 200]);
    }

    #[gpui_kit::test]
    async fn points_become_more_pixels_when_mia_is_larger(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::init(cx);
            assert_eq!(cx.pixels(pt(24.)), px(24.));
            choose_zoom(Zoom::from(150), cx);
            assert_eq!(cx.pixels(pt(24.)), px(36.));
            assert_eq!(cx.points(px(36.)), 24.);
        });
    }
}
