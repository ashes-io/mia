//! Colours, type and shape: one set for mia's own controls and for the component library's.

use std::{collections::BTreeMap, rc::Rc, time::Duration};

use gpui_kit::{
    App, BoxShadow, FontFeatures, FontWeight, Global, InteractiveElement, Pixels, Rgba, Styled,
    WindowAppearance,
    base::motion::Spring,
    component::{ActiveTheme as _, Root, Theme, ThemeConfig, ThemeMode},
    px,
};
use serde_json::json;

use crate::{
    MONO, Measures as _, Palette, SANS, Zoom,
    measure::{HAIR, pt, radius},
};

/// How long something takes to move or change.
pub(crate) const MOVE: Duration = Duration::from_millis(160);

/// What is said, rows, and what else has no reason to stand out.
pub const PLAIN: FontWeight = FontWeight(400.);
/// Names, titles, buttons and what is selected.
pub const STRONG: FontWeight = FontWeight(500.);
/// The headings of places and pages. Nothing is heavier.
pub const HEADING: FontWeight = FontWeight(600.);

/// How far something is above the ground. Whatever lies higher throws a deeper, softer shadow.
#[derive(Clone, Copy)]
enum Layer {
    Pane,
    Card,
    /// The card in which the user writes.
    Field,
    /// Menus, dialogs, what is dragged.
    Floating,
}

/// How far down a shadow falls, how soft it is, how far it is drawn in, all in points, and how
/// strong it is.
type Shadow = [f32; 4];

impl Layer {
    /// How strong its edge is, and its shadows, the closest first.
    fn depth(self, is_dark: bool) -> (f32, &'static [Shadow]) {
        match (self, is_dark) {
            (Self::Pane, false) => (0.03, &[[1., 2., 0., 0.03], [14., 34., 16., 0.16]]),
            (Self::Card, false) => (0.045, &[[1., 1., 0., 0.03], [4., 10., 4., 0.1]]),
            (Self::Field, false) => (0.05, &[[2., 4., 1., 0.05], [18., 40., 14., 0.22]]),
            (Self::Floating, false) => (0.06, &[[8., 16., 4., 0.1], [36., 72., 16., 0.36]]),
            (Self::Pane, true) => (0.045, &[[16., 40., 16., 0.9]]),
            (Self::Card, true) => (0.05, &[[1., 2., 0., 0.3], [6., 14., 6., 0.6]]),
            (Self::Field, true) => (0.075, &[[2., 6., 0., 0.35], [20., 44., 14., 0.95]]),
            (Self::Floating, true) => (0.1, &[[10., 20., 4., 0.6], [40., 80., 16., 1.]]),
        }
    }

    /// An edge as thin as a breath, and what falls from it.
    fn shadows(self, cx: &App) -> Vec<BoxShadow> {
        let p = cx.palette();
        let (edge, shadows) = self.depth(p.is_dark);
        let edge = BoxShadow::new(px(0.), px(0.), p.rim.alpha(edge).into()).spread_radius(HAIR);
        let shadows = shadows.iter().map(|shadow| falling(*shadow, cx));
        std::iter::once(edge).chain(shadows).collect()
    }
}

fn falling([down, soft, drawn_in, strength]: Shadow, cx: &App) -> BoxShadow {
    let color = cx.palette().shadow.alpha(strength);
    BoxShadow::new(px(0.), cx.pixels(pt(down)), color.into())
        .blur_radius(cx.pixels(pt(soft)))
        .spread_radius(cx.pixels(pt(-drawn_in)))
}

/// An edge that lies inside, so that nothing can cut it off.
fn inner_edge(color: Rgba, width: Pixels) -> Vec<BoxShadow> {
    let edge = BoxShadow::new(px(0.), px(0.), color.into()).spread_radius(width);
    vec![edge.inset()]
}

/// What things lie on, with its radius, its edge and its shadow.
pub trait Surfaces: Styled + Sized {
    /// Lies on the ground: a pane, a page, the side panel.
    fn pane(self, cx: &App) -> Self {
        let p = cx.palette();
        self.bg(p.pane)
            .rounded(radius::PANE)
            .shadow(Layer::Pane.shadows(cx))
    }

    /// What is alive in a pane: what an agent did, a change, a question, a group of settings.
    /// Also what is open in the side column. A card never lies in a card.
    fn card(self, cx: &App) -> Self {
        let p = cx.palette();
        self.bg(p.card)
            .rounded(radius::CARD)
            .shadow(Layer::Card.shadows(cx))
    }

    /// The card in which the user writes to somebody.
    fn field_card(self, cx: &App) -> Self {
        let p = cx.palette();
        self.bg(p.card)
            .rounded(radius::PANE)
            .shadow(Layer::Field.shadows(cx))
    }

    /// What needs a place of its own in a card: a command, a branch, output.
    fn well(self, cx: &App) -> Self {
        self.bg(cx.palette().well).rounded(radius::CONTROL)
    }

    /// Lies over everything: a menu, a dialog, what is dragged.
    fn floating(self, cx: &App) -> Self {
        let p = cx.palette();
        self.bg(p.card)
            .rounded(radius::PANE)
            .shadow(Layer::Floating.shadows(cx))
    }

    /// The chosen one of several that lie in a groove.
    fn thumb(self, cx: &App) -> Self {
        let p = cx.palette();
        let thumb = self.bg(p.thumb);
        match p.is_dark {
            true => thumb,
            false => thumb.shadow(vec![falling([1., 2., 0., 0.12], cx)]),
        }
    }
}

impl<T: Styled> Surfaces for T {}

/// Reads the colours in use.
pub trait ActivePalette {
    fn palette(&self) -> &'static Palette;
}

impl ActivePalette for App {
    fn palette(&self) -> &'static Palette {
        Palette::of(self.theme().mode)
    }
}

/// What the user chose; `None` follows the system.
#[derive(Default)]
struct ChosenAppearance(Option<ThemeMode>);

impl Global for ChosenAppearance {}

/// Uses light or dark from now on, or whatever the system uses when it is `None`.
pub fn choose_appearance(mode: Option<ThemeMode>, cx: &mut App) {
    cx.set_global(ChosenAppearance(mode));
    cx.set_window_appearance(mode.map(|mode| match mode {
        ThemeMode::Light => WindowAppearance::Light,
        ThemeMode::Dark => WindowAppearance::Dark,
    }));
    system_changed(cx.window_appearance(), cx);
}

/// How large mia is now.
pub trait ActiveZoom {
    fn zoom(&self) -> Zoom;
}

#[derive(Default)]
struct ChosenZoom(Zoom);

impl Global for ChosenZoom {}

impl ActiveZoom for App {
    fn zoom(&self) -> Zoom {
        self.global::<ChosenZoom>().0
    }
}

/// Makes everything as large as this from now on.
pub fn choose_zoom(zoom: Zoom, cx: &mut App) {
    cx.set_global(ChosenZoom(zoom));
    Theme::update(cx, |theme| {
        theme.light_theme = Rc::new(component_theme(ThemeMode::Light, zoom));
        theme.dark_theme = Rc::new(component_theme(ThemeMode::Dark, zoom));
    });
    let mode = cx.theme().mode;
    Theme::change(mode, None, cx);
}

fn system_changed(system: WindowAppearance, cx: &mut App) {
    let chosen = cx.global::<ChosenAppearance>().0;
    Theme::change(chosen.unwrap_or_else(|| system.into()), None, cx);
}

pub(crate) fn init(cx: &mut App) {
    Theme::update(cx, |theme| {
        theme.motion.spring_move = Spring::new(MOVE).with_epsilon(0.1);
    });
    choose_zoom(Zoom::default(), cx);
    choose_appearance(None, cx);
    // The system's appearance is only reported to windows.
    cx.observe_new::<Root>(|_, window, cx| {
        let Some(window) = window else { return };
        system_changed(window.appearance(), cx);
        cx.observe_window_appearance(window, |_, window, cx| {
            system_changed(window.appearance(), cx)
        })
        .detach();
    })
    .detach();
}

/// mia's look in the component library's terms. It derives what is not named here.
fn component_theme(mode: ThemeMode, zoom: Zoom) -> ThemeConfig {
    let p = Palette::of(mode);
    let colors = css_by_name(&[
        ("background", p.card),
        ("foreground", p.ink),
        ("border", p.line),
        ("input.border", p.quiet),
        ("ring", p.blue.text),
        ("caret", p.blue.text),
        ("link", p.blue.text),
        ("selection.background", p.blue.sign.alpha(0.25)),
        (
            "overlay",
            p.shadow.alpha(if p.is_dark { 0.42 } else { 0.1 }),
        ),
        ("accent.background", p.quiet),
        ("accent.foreground", p.ink),
        ("muted.background", p.well),
        ("muted.foreground", p.faint),
        ("primary.background", p.main.ground),
        ("primary.hover.background", p.main.hover),
        ("primary.active.background", p.main.pressed),
        ("primary.foreground", p.main.on),
        // Also the icons of buttons without a frame.
        ("secondary.foreground", p.soft),
        ("secondary.background", p.quiet),
        ("secondary.hover.background", p.pressed),
        ("secondary.active.background", p.strong_line),
        ("button.secondary.foreground", p.ink),
        ("button.secondary.active.background", p.pressed),
        ("button.background", p.quiet),
        ("button.hover.background", p.pressed),
        ("button.active.background", p.pressed),
        ("danger.background", p.red.text),
        ("danger.foreground", p.pane),
        ("warning.background", p.soft),
        ("warning.foreground", p.pane),
        ("success.background", p.green.text),
        ("success.foreground", p.pane),
        ("info.background", p.blue.text),
        ("info.foreground", p.pane),
        ("progress.bar.background", p.main.ground),
        ("switch.background", p.pressed),
        ("list.hover.background", p.hover),
        ("list.active.background", p.quiet),
        ("list.active.border", p.quiet),
        ("list.highlight.foreground", p.blue.text),
        ("drag.border", p.blue.sign),
        ("drop_target.background", p.blue.sign.alpha(0.2)),
        ("scrollbar.background", p.pane.alpha(0.)),
        ("scrollbar.thumb.background", p.ink.alpha(0.16)),
        ("scrollbar.thumb.hover.background", p.ink.alpha(0.3)),
        ("tab.foreground", p.soft),
        ("tab.active.foreground", p.ink),
        ("tab_bar.background", p.pane),
        ("tab_bar.segmented.background", p.quiet),
        ("title_bar.background", p.ground),
        ("title_bar.border", p.ground),
        ("base.red", p.red.text),
        ("base.green", p.green.text),
        ("base.blue", p.blue.text),
        ("base.cyan", p.teal.text),
        ("base.magenta", p.violet.text),
        ("base.yellow", p.amber.sign),
    ]);
    let mut code = json!(css_by_name(&[
        ("editor.foreground", p.ink),
        ("editor.background", p.card),
        ("editor.active_line.background", p.well),
        ("editor.line_number", p.faint),
        ("editor.active_line_number", p.ink),
        ("error", p.red.text),
        ("warning", p.soft),
        ("info", p.blue.text),
        ("success", p.green.text),
        ("hint", p.faint),
        ("created", p.green.text),
        ("created.background", p.added_line),
        ("deleted", p.red.text),
        ("deleted.background", p.removed_line),
        ("modified", p.soft),
    ]));
    let tint = |color: Rgba| json!({ "color": css(color) });
    code["syntax"] = json!({
        "comment": tint(p.faint),
        "comment.doc": tint(p.faint),
        "keyword": tint(p.violet.text),
        "function": tint(p.blue.text),
        "type": tint(p.teal.text),
        "string": tint(p.green.text),
        "number": tint(p.teal.text),
        "boolean": tint(p.teal.text),
        "constant": tint(p.teal.text),
        "emphasis": { "font_style": "italic" },
        "emphasis.strong": { "font_weight": 700 },
    });
    let config = json!({
        "name": "mia",
        "mode": mode,
        "font.family": SANS,
        "mono_font.family": MONO,
        "font.size": zoom.rem(),
        "mono_font.size": 11.5 * zoom.factor(),
        "radius": (7. * zoom.factor()).round() as usize,
        "radius.lg": (10. * zoom.factor()).round() as usize,
        "colors": colors,
        "highlight": code,
    });
    serde_json::from_value(config).expect("the names and values are the component library's")
}

fn css_by_name(colors: &[(&'static str, Rgba)]) -> BTreeMap<&'static str, String> {
    colors
        .iter()
        .map(|(name, color)| (*name, css(*color)))
        .collect()
}

fn css(color: Rgba) -> String {
    let [r, g, b, a] = [color.r, color.g, color.b, color.a].map(|c| (c * 255.).round() as u8);
    format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
}

/// Shows that something has the keyboard which cannot tell that by itself.
pub(crate) fn focus_ring(cx: &App) -> Vec<BoxShadow> {
    inner_edge(cx.palette().blue.sign, px(1.5))
}

/// Shows where the keyboard is, and lets it move.
pub trait KeyboardRing: InteractiveElement + Sized {
    /// Lets the arrow keys go from one thing in a list to the next.
    fn walked_by_arrows(self) -> Self {
        self.on_key_down(|event, window, cx| match event.keystroke.key.as_str() {
            _ if event.keystroke.modifiers.modified() => {}
            "down" => window.focus_next(cx),
            "up" => window.focus_prev(cx),
            _ => {}
        })
    }

    /// Draws a blue ring just inside the element's edge, where no scrolling parent can cut it
    /// off, while the element has focus and the user is on the keyboard.
    fn keyboard_ring(self, cx: &App) -> Self {
        let ring = focus_ring(cx);
        self.focus_visible(|style| style.shadow(ring))
    }
}

impl<T: InteractiveElement> KeyboardRing for T {}

/// mia's text sizes. They set size, line height and, where it is part of what the text is, the
/// weight, and never a colour.
pub trait TextSize: Styled + Sized {
    /// What the start says.
    fn greeting(self) -> Self {
        sized(self, 26., 34.).font_weight(HEADING)
    }

    /// The one heading of a page.
    fn heading(self) -> Self {
        sized(self, 18., 24.).font_weight(HEADING)
    }

    /// What somebody asks, and the name of a bot on its panel.
    fn title(self) -> Self {
        sized(self, 14., 21.).font_weight(HEADING)
    }

    /// What a pane shows.
    fn pane_title(self) -> Self {
        sized(self, 13.5, 20.).font_weight(HEADING)
    }

    /// What is said.
    fn reading(self) -> Self {
        sized(self, 13., 22.)
    }

    /// Names, rows, and the titles of groups.
    fn list(self) -> Self {
        sized(self, 12.5, 18.)
    }

    /// Buttons, and details beside what matters more.
    fn detail(self) -> Self {
        sized(self, 12., 17.)
    }

    /// The second line of a row.
    fn second(self) -> Self {
        sized(self, 11.5, 16.)
    }

    /// Labels, times and hints. Nothing is smaller but a number in a badge.
    fn label(self) -> Self {
        sized(self, 11., 16.)
    }

    /// Code and commands, letter by letter: nothing is drawn joined.
    fn code(self) -> Self {
        sized(self, 11.5, 18.)
            .font_family(MONO)
            .font_features(FontFeatures::disable_ligatures())
            .font_weight(PLAIN)
    }

    /// Numbers that stand above each other or change while one looks: every digit has the same
    /// width, so nothing beside them shifts.
    fn tabular(self) -> Self {
        static TABULAR: std::sync::LazyLock<FontFeatures> = std::sync::LazyLock::new(|| {
            serde_json::from_value(json!({ "tnum": 1 })).expect("tnum is an OpenType feature")
        });
        self.font_features(TABULAR.clone())
    }
}

fn sized<T: Styled>(text: T, size: f32, line: f32) -> T {
    text.text_size(pt(size)).line_height(pt(line))
}

impl<T: Styled> TextSize for T {}

#[cfg(test)]
mod tests {
    use gpui_kit::{Hsla, TestAppContext, component::ThemeColor};

    use super::*;

    #[gpui_kit::test]
    async fn colours_follow_the_system_unless_the_user_chose(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::init(cx);
            assert_eq!(cx.theme().mode, ThemeMode::Light);
            system_changed(WindowAppearance::Dark, cx);
            assert_eq!(cx.theme().mode, ThemeMode::Dark);

            choose_appearance(Some(ThemeMode::Light), cx);
            assert_eq!(cx.theme().mode, ThemeMode::Light);
            system_changed(WindowAppearance::Dark, cx);
            assert_eq!(cx.theme().mode, ThemeMode::Light);

            choose_appearance(None, cx);
            system_changed(WindowAppearance::Dark, cx);
            assert_eq!(cx.theme().mode, ThemeMode::Dark);
        });
    }

    #[gpui_kit::test]
    async fn the_component_library_wears_the_same_colours(cx: &mut TestAppContext) {
        cx.update(crate::init);
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            cx.update(|cx| choose_appearance(Some(mode), cx));
            cx.read(|cx| {
                let (theme, p) = (cx.theme(), cx.palette());
                for (theirs, ours) in [
                    (theme.background, p.card),
                    (theme.popover, p.card),
                    (theme.foreground, p.ink),
                    (theme.border, p.line),
                    (theme.ring, p.blue.text),
                    (theme.primary, p.main.ground),
                    (theme.button_secondary_foreground, p.ink),
                    (theme.button_secondary_active, p.pressed),
                    (theme.muted_foreground, p.faint),
                    (theme.title_bar, p.ground),
                ] {
                    assert_eq!(css(theirs.into()), css(ours), "{mode:?}");
                }
                assert_eq!(theme.font_family, "Figtree");
                assert_eq!(theme.mono_font_family, "JetBrains Mono");
            });
        }
    }

    #[gpui_kit::test]
    async fn no_component_uses_the_colour_that_means_needs_you(cx: &mut TestAppContext) {
        cx.update(crate::init);
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            cx.update(|cx| choose_appearance(Some(mode), cx));
            cx.read(|cx| {
                let coral = Hsla::from(cx.palette().coral.text);
                let colors: serde_json::Map<String, serde_json::Value> =
                    match serde_json::to_value::<ThemeColor>(cx.theme().colors).unwrap() {
                        serde_json::Value::Object(colors) => colors,
                        other => panic!("not an object: {other}"),
                    };
                for (name, color) in colors {
                    let color: Hsla = serde_json::from_value(color).unwrap();
                    let near = (color.h - coral.h).abs() < 0.03 && color.s > 0.4 && color.a > 0.;
                    assert!(!near, "{mode:?}: {name} looks like coral: {color:?}");
                }
            });
        }
    }

    #[test]
    fn tabular_figures_enable_the_opentype_tnum_feature() {
        let mut cell = gpui_kit::div().label().tabular();
        let features = cell
            .style()
            .text
            .font_features
            .as_ref()
            .expect("tabular sets font features");
        let tags: Vec<_> = features
            .tag_value_list()
            .iter()
            .map(|(tag, val)| (tag.as_ref(), *val))
            .collect();
        assert_eq!(tags, [("tnum", 1)]);
    }
}
