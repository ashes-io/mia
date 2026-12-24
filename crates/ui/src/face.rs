//! The faces of bots, and the pictures of everybody and everything else that is known by one.

use gpui_kit::{prelude::*, *};
use mia_domain::{AgentTile, Face, Presence, Shape};

use crate::{
    ActiveLanguage as _, ActivePalette as _, HEADING, Language, Sign,
    colors::{EYES, MARK, PROJECT, Pair, USER, hue_color, tile_colors},
    pt, sign,
};

/// How round the corners of a tile are, as a part of its size.
const CORNER: f32 = 0.28;

impl Language {
    /// What somebody is doing, in a word, for where a face alone would not be heard or
    /// understood.
    pub fn presence(self, presence: Presence) -> &'static str {
        match presence {
            Presence::Working => self.pick("Working", "进行中"),
            Presence::Idle => self.pick("Idle", "空闲"),
            Presence::Waiting => self.pick("Waiting", "等待中"),
            Presence::NeedsYou => self.pick("Needs you", "等你决定"),
            Presence::Failed => self.pick("Failed", "失败"),
            Presence::Paused => self.pick("Paused", "已暂停"),
            Presence::Unknown => self.pick("State unknown", "状态未知"),
        }
    }
}

fn head(shape: Shape) -> &'static str {
    match shape {
        Shape::Pointed => "faces/pointed.svg",
        Shape::Round => "faces/round.svg",
        Shape::Tall => "faces/tall.svg",
        Shape::Folded => "faces/folded.svg",
    }
}

/// The face of a bot, with a sign at its lower right corner for how the bot is getting on. It
/// keeps its `size` in a layout; the sign reaches 3 points beyond.
#[derive(IntoElement)]
pub struct BotFace {
    id: ElementId,
    face: Face,
    presence: Presence,
    size: Rems,
    surface: Option<Rgba>,
}

impl BotFace {
    pub fn new(id: impl Into<ElementId>, face: Face, presence: Presence, size: Rems) -> Self {
        Self {
            id: id.into(),
            face,
            presence,
            size,
            surface: None,
        }
    }

    /// The colour it lies on, unless that is a pane. The gap around the sign has it.
    pub fn on(mut self, surface: Rgba) -> Self {
        self.surface = Some(surface);
        self
    }
}

impl RenderOnce for BotFace {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let surface = self.surface.unwrap_or(cx.palette().pane);
        let badge = Sign::of(self.presence).map(|sign| badge(sign, self.size, surface, cx));
        div()
            .id(self.id)
            .role(Role::Image)
            .aria_label(cx.language().presence(self.presence))
            .test_support()
            .relative()
            .flex_none()
            .size(self.size)
            .child(layer(
                head(self.face.shape),
                self.size,
                hue_color(self.face.hue),
            ))
            .child(layer("faces/eyes.svg", self.size, EYES))
            .children(badge)
    }
}

/// A sign cut out of the lower right corner of a picture with a gap.
fn badge(what: Sign, picture: Rems, surface: Rgba, cx: &App) -> Div {
    let size = Rems((picture.0 * 0.38).clamp(pt(12.).0, pt(14.).0));
    let whole = size + pt(3.);
    div()
        .absolute()
        .right(pt(-3.))
        .bottom(pt(-3.))
        .flex()
        .items_center()
        .justify_center()
        .size(whole)
        .rounded(whole / 2.)
        .bg(surface)
        .child(sign(what, size, cx))
}

/// mia's own mark.
pub fn mark(size: Rems) -> Div {
    div()
        .flex_none()
        .relative()
        .size(size)
        .rounded(size * CORNER)
        .bg(diagonal(MARK))
        .child(layer("mark.svg", size, white()))
}

/// The letter of an agent on its colour.
pub fn agent_tile(tile: AgentTile, size: Rems) -> Div {
    let letter = tile.letter.to_string();
    letters(letter, size * 0.56, size, tile_colors(tile.color))
}

/// The first letters of a project's name.
pub fn project_tile(name: &str, size: Rems) -> Div {
    letters(initials(name), size * 0.475, size, PROJECT)
}

fn letters(letters: String, height: Rems, size: Rems, colors: Pair) -> Div {
    div()
        .flex_none()
        .size(size)
        .rounded(size * CORNER)
        .bg(diagonal(colors))
        .child(centered(letters).text_size(height).font_weight(HEADING))
}

/// The user, by the first letter of the name they have chosen.
pub fn user_picture(name: &str, size: Rems) -> Div {
    let initial: String = name
        .trim()
        .chars()
        .take(1)
        .flat_map(char::to_uppercase)
        .collect();
    div()
        .flex_none()
        .size(size)
        .rounded(size / 2.)
        .bg(diagonal(USER))
        .child(
            centered(initial)
                .text_size(size * 0.42)
                .font_weight(HEADING),
        )
}

/// Two at most: of the first two words, or of the only one.
fn initials(name: &str) -> String {
    let mut words = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty());
    let (first, second) = (words.next().unwrap_or_default(), words.next());
    let letters: String = match second {
        Some(second) => first
            .chars()
            .take(1)
            .chain(second.chars().take(1))
            .collect(),
        // A Chinese word is as wide as two letters.
        None if first.starts_with(|c: char| !c.is_ascii()) => first.chars().take(1).collect(),
        None => first.chars().take(2).collect(),
    };
    letters.to_uppercase()
}

fn centered(content: impl IntoElement) -> Div {
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .line_height(relative(1.))
        .text_color(white())
        .child(content)
}

fn diagonal([from, to]: Pair) -> Background {
    linear_gradient(150., linear_color_stop(from, 0.), linear_color_stop(to, 1.))
}

fn layer(drawing: &'static str, size: Rems, color: impl Into<Hsla>) -> Svg {
    svg()
        .absolute()
        .top_0()
        .left_0()
        .size(size)
        .path(drawing)
        .text_color(color)
}

#[cfg(test)]
mod tests {
    use super::initials;

    #[test]
    fn a_project_is_known_by_two_letters_of_its_name() {
        for (name, letters) in [
            ("shop-web", "SW"),
            ("mia", "MI"),
            ("Old Tools 2", "OT"),
            ("商店", "商"),
            ("_", ""),
        ] {
            assert_eq!(initials(name), letters, "{name}");
        }
    }
}
