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
    MONO, Palette, SANS, Zoom,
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

/// How far something is above what it lies on.
#[derive(Clone, Copy)]
enum Depth {
    /// Has an edge and no more: a group of settings, the chosen one of several.
    Flat,
    /// A card, the field for messages.
    Raised,
    /// Menus and dialogs. Twice as deep.
    Floating,
}

/// An edge as thin as a hair, and a neutral shadow below it.
fn shadows(edge: Rgba, depth: Depth, cx: &App) -> Vec<BoxShadow> {
    let deep = |times: f32| {
        let (color, scale) = (cx.palette().shadow, cx.zoom().factor() * times);
        BoxShadow::new(px(0.), px(10. * scale), color.into())
            .blur_radius(px(24. * scale))
            .spread_radius(px(-10. * scale))
    };
    let edge = BoxShadow::new(px(0.), px(0.), edge.into()).spread_radius(HAIR);
    match depth {
        Depth::Flat => vec![edge],
        Depth::Raised => vec![edge, deep(1.)],
        Depth::Floating => vec![edge, deep(1.), deep(2.)],
    }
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
            .shadow(shadows(p.line, Depth::Flat, cx))
    }

    /// Stands for itself in a pane, or invites to write.
    fn card(self, cx: &App) -> Self {
        let p = cx.palette();
        self.bg(p.card)
            .rounded(radius::CARD)
            .shadow(shadows(p.edge, Depth::Raised, cx))
    }

    /// Asks the user for something.
    fn asking_card(self, cx: &App) -> Self {
        let p = cx.palette();
        self.bg(p.card)
            .rounded(radius::CARD)
            .shadow(shadows(p.coral.sign, Depth::Raised, cx))
    }

    /// Holds rows that belong together. Also what is open in the list and the rail.
    fn group_card(self, cx: &App) -> Self {
        let p = cx.palette();
        self.bg(p.card)
            .rounded(radius::CARD)
            .shadow(shadows(p.edge, Depth::Flat, cx))
    }

    /// Lies in a pane and holds what somebody else has written: code, output, a command.
    fn well(self, cx: &App) -> Self {
        let p = cx.palette();
        self.bg(p.well)
            .rounded(radius::WELL)
            .shadow(inner_edge(p.line, HAIR))
    }

    /// Lies over everything: a menu, a dialog.
    fn floating(self, cx: &App) -> Self {
        let p = cx.palette();
        self.bg(p.card)
            .rounded(radius::CARD)
            .shadow(shadows(p.edge, Depth::Floating, cx))
    }

    /// The chosen one of several that lie in a groove.
    fn thumb(self, cx: &App) -> Self {
        let p = cx.palette();
        self.bg(p.thumb).shadow(shadows(p.edge, Depth::Flat, cx))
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
        ("input.border", p.strong_line),
        ("ring", p.blue.text),
        ("caret", p.blue.text),
        ("link", p.blue.text),
        ("selection.background", p.blue.sign.alpha(0.25)),
        ("overlay", p.shadow.alpha(0.45)),
        ("accent.background", p.selected),
        ("accent.foreground", p.ink),
        ("muted.background", p.well),
        ("muted.foreground", p.faint),
        ("primary.background", p.main.ground),
        ("primary.hover.background", p.main.hover),
        ("primary.active.background", p.main.pressed),
        ("primary.foreground", p.main.on),
        // Also the icons of buttons without a frame.
        ("secondary.foreground", p.soft),
        ("secondary.background", p.selected),
        ("secondary.hover.background", p.pressed),
        ("secondary.active.background", p.strong_line),
        ("button.background", p.card),
        ("button.hover.background", p.selected),
        ("button.active.background", p.pressed),
        ("danger.background", p.red.text),
        ("danger.foreground", p.pane),
        ("warning.background", p.soft),
        ("warning.foreground", p.pane),
        ("success.background", p.green.text),
        ("success.foreground", p.pane),
        ("info.background", p.blue.text),
        ("info.foreground", p.pane),
        ("progress.bar.background", p.blue.sign),
        ("switch.background", p.strong_line),
        ("list.hover.background", p.hover),
        ("list.active.background", p.selected),
        ("list.active.border", p.selected),
        ("list.highlight.foreground", p.blue.text),
        ("drag.border", p.blue.sign),
        ("drop_target.background", p.blue.sign.alpha(0.2)),
        ("scrollbar.background", p.pane.alpha(0.)),
        ("scrollbar.thumb.background", p.ink.alpha(0.16)),
        ("scrollbar.thumb.hover.background", p.ink.alpha(0.3)),
        ("tab.foreground", p.soft),
        ("tab.active.foreground", p.ink),
        ("tab_bar.background", p.pane),
        ("tab_bar.segmented.background", p.selected),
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
        "radius": (6. * zoom.factor()).round() as usize,
        "radius.lg": (9. * zoom.factor()).round() as usize,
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

/// Shows where the keyboard is.
pub trait KeyboardRing: InteractiveElement + Sized {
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
        sized(self, 22., 32.).font_weight(HEADING)
    }

    /// The one heading of a page.
    fn heading(self) -> Self {
        sized(self, 18., 28.).font_weight(HEADING)
    }

    /// The name of a place over its list, and of a bot on its panel.
    fn place(self) -> Self {
        sized(self, 15., 24.).font_weight(HEADING)
    }

    /// What somebody asks, and the title of a group of settings.
    fn title(self) -> Self {
        sized(self, 14., 21.).font_weight(STRONG)
    }

    /// What is said. Keep it within 660 points.
    fn reading(self) -> Self {
        sized(self, 13., 21.)
    }

    /// Names, rows and tabs.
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
}
