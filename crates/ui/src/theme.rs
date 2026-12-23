//! Colours, type and shape: one set for mia's own controls and for the component library's.

use std::{collections::BTreeMap, rc::Rc, time::Duration};

use gpui_kit::{
    App, BoxShadow, FontFeatures, FontWeight, Global, InteractiveElement, Rgba, Styled,
    WindowAppearance,
    base::motion::Spring,
    component::{ActiveTheme as _, Root, Theme, ThemeConfig, ThemeMode},
    px, relative,
};
use serde_json::json;

use crate::{MONO, SANS};

/// How long something takes to move or change.
pub(crate) const MOVE: Duration = Duration::from_millis(160);

/// mia's colours. Each has one meaning, so pick by meaning and never by looks.
///
/// Every text colour can be read on the canvas, panels and raised surfaces. On a tint, use
/// `ink`, `soft` or the colour the tint belongs to.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    /// Behind everything, and under the selected row of a panel.
    pub canvas: Rgba,
    /// The column, the stage and the side panel.
    pub panel: Rgba,
    /// Inputs, buttons, menus and dialogs.
    pub raised: Rgba,
    /// Hairlines.
    pub line: Rgba,
    /// Text, and the fill of the main button.
    pub ink: Rgba,
    /// Secondary text and icons.
    pub soft: Rgba,
    /// Labels, times and hints.
    pub faint: Rgba,
    /// Working, passed, focused, or a link.
    pub jade: Rgba,
    /// Selection and highlights.
    pub jade_tint: Rgba,
    /// Something needs the user. Nothing else is ever this colour.
    pub seal: Rgba,
    /// Behind a decision.
    pub seal_tint: Rgba,
    /// Text on `seal`.
    pub on_seal: Rgba,
    pub added: Rgba,
    pub added_tint: Rgba,
    pub removed: Rgba,
    pub removed_tint: Rgba,
}

static LIGHT: Palette = Palette {
    canvas: hex(0xE9EEEB),
    panel: hex(0xFAFBFA),
    raised: hex(0xFFFFFF),
    line: hex(0xD9E0DB),
    ink: hex(0x17201B),
    soft: hex(0x55625A),
    faint: hex(0x5F6C64),
    jade: hex(0x1D7558),
    jade_tint: hex(0xDCECE4),
    seal: hex(0xC4371F),
    seal_tint: hex(0xFAEAE5),
    on_seal: hex(0xFFFFFF),
    added: hex(0x23794F),
    added_tint: hex(0xE3F2E9),
    removed: hex(0x9C4A5C),
    removed_tint: hex(0xF6E8EB),
};

static DARK: Palette = Palette {
    canvas: hex(0x0E1311),
    panel: hex(0x141A17),
    raised: hex(0x1B2320),
    line: hex(0x26302B),
    ink: hex(0xE3E9E5),
    soft: hex(0x9BA8A0),
    faint: hex(0x7F8D85),
    jade: hex(0x62C19C),
    jade_tint: hex(0x1A2F27),
    seal: hex(0xF1694C),
    seal_tint: hex(0x33201B),
    on_seal: hex(0x1A0D0A),
    added: hex(0x74C79C),
    added_tint: hex(0x18291F),
    removed: hex(0xD68A9B),
    removed_tint: hex(0x2E1E23),
};

pub(crate) const fn hex(rgb: u32) -> Rgba {
    let [_, r, g, b] = rgb.to_be_bytes();
    Rgba {
        r: r as f32 / 255.,
        g: g as f32 / 255.,
        b: b as f32 / 255.,
        a: 1.,
    }
}

impl Palette {
    pub fn of(mode: ThemeMode) -> &'static Self {
        match mode {
            ThemeMode::Light => &LIGHT,
            ThemeMode::Dark => &DARK,
        }
    }

    /// `surface` with the pointer over it.
    pub fn hovered(&self, surface: Rgba) -> Rgba {
        surface.blend(self.ink.alpha(0.05))
    }

    /// `surface` while it is pressed.
    pub fn pressed(&self, surface: Rgba) -> Rgba {
        surface.blend(self.ink.alpha(0.1))
    }
}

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

fn system_changed(system: WindowAppearance, cx: &mut App) {
    let chosen = cx.global::<ChosenAppearance>().0;
    Theme::change(chosen.unwrap_or_else(|| system.into()), None, cx);
}

pub(crate) fn init(cx: &mut App) {
    Theme::update(cx, |theme| {
        theme.light_theme = Rc::new(component_theme(ThemeMode::Light));
        theme.dark_theme = Rc::new(component_theme(ThemeMode::Dark));
        theme.motion.spring_move = Spring::new(MOVE).with_epsilon(0.1);
    });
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
fn component_theme(mode: ThemeMode) -> ThemeConfig {
    let p = Palette::of(mode);
    let colors = [
        ("background", p.raised),
        ("foreground", p.ink),
        ("border", p.line),
        ("input.border", p.line),
        ("ring", p.jade),
        ("caret", p.jade),
        ("link", p.jade),
        ("selection.background", p.jade.alpha(0.25)),
        ("overlay", DARK.canvas.alpha(0.4)),
        ("accent.background", p.hovered(p.raised)),
        ("accent.foreground", p.ink),
        ("muted.background", p.canvas),
        ("muted.foreground", p.faint),
        ("primary.background", p.ink),
        ("primary.hover.background", p.ink.blend(p.panel.alpha(0.12))),
        ("primary.active.background", p.ink.blend(p.panel.alpha(0.2))),
        ("primary.foreground", p.panel),
        // Also the icons of buttons without a frame.
        ("secondary.foreground", p.soft),
        ("secondary.background", p.canvas),
        ("secondary.hover.background", p.hovered(p.canvas)),
        ("secondary.active.background", p.pressed(p.canvas)),
        ("button.background", p.raised),
        ("button.hover.background", p.hovered(p.raised)),
        ("button.active.background", p.pressed(p.raised)),
        ("danger.background", p.removed),
        ("danger.foreground", p.panel),
        ("warning.background", p.soft),
        ("warning.foreground", p.panel),
        ("success.background", p.jade),
        ("success.foreground", p.panel),
        ("info.background", p.jade),
        ("info.foreground", p.panel),
        ("progress.bar.background", p.jade),
        ("switch.background", p.line.blend(p.ink.alpha(0.2))),
        ("list.hover.background", p.hovered(p.raised)),
        ("list.active.background", p.jade.alpha(0.12)),
        ("list.active.border", p.jade),
        ("list.highlight.foreground", p.jade),
        ("drag.border", p.jade),
        ("drop_target.background", p.jade.alpha(0.2)),
        ("scrollbar.background", p.panel.alpha(0.)),
        ("scrollbar.thumb.background", p.ink.alpha(0.2)),
        ("scrollbar.thumb.hover.background", p.ink.alpha(0.35)),
        ("tab.foreground", p.soft),
        ("tab.active.foreground", p.ink),
        ("tab_bar.background", p.panel),
        ("tab_bar.segmented.background", p.canvas),
        ("title_bar.background", p.canvas),
        ("title_bar.border", p.canvas),
        ("base.red", p.removed),
        ("base.green", p.added),
        ("base.blue", p.jade),
        ("base.cyan", p.jade),
        ("base.magenta", p.removed),
        ("base.yellow", p.soft),
    ];
    let editor = [
        ("editor.foreground", p.ink),
        ("editor.background", p.raised),
        ("editor.active_line.background", p.canvas),
        ("editor.line_number", p.faint),
        ("editor.active_line_number", p.ink),
        ("error", p.removed),
        ("warning", p.soft),
        ("info", p.jade),
        ("success", p.jade),
        ("hint", p.faint),
        ("created", p.added),
        ("created.background", p.added_tint),
        ("deleted", p.removed),
        ("deleted.background", p.removed_tint),
        ("modified", p.soft),
    ];
    let quiet = json!({ "color": css(p.faint) });
    let literal = json!({ "color": css(p.jade) });
    let mut code = json!(css_by_name(&editor));
    code["syntax"] = json!({
        "comment": quiet,
        "comment.doc": quiet,
        "string": literal,
        "number": literal,
        "boolean": literal,
        "constant": literal,
        "emphasis": { "font_style": "italic" },
        "emphasis.strong": { "font_weight": 700 },
        "keyword": { "font_weight": 700 },
    });
    let config = json!({
        "name": "mia",
        "mode": mode,
        "font.family": SANS,
        "mono_font.family": MONO,
        "mono_font.size": 13,
        "radius": 6,
        "radius.lg": 10,
        "window.radius": 12,
        "colors": css_by_name(&colors),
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

/// Shows where the keyboard is.
pub trait KeyboardRing: InteractiveElement + Sized {
    /// Draws a jade ring just inside the element's edge, where no scrolling parent can cut it
    /// off, while the element has focus and the user is on the keyboard.
    fn keyboard_ring(self, cx: &App) -> Self {
        let ring = BoxShadow::new(px(0.), px(0.), cx.palette().jade.into())
            .spread_radius(px(2.))
            .inset();
        self.focus_visible(|style| style.shadow(vec![ring]))
    }
}

impl<T: InteractiveElement> KeyboardRing for T {}

/// mia's text sizes. They set size, line height and weight, never a colour.
pub trait TextSize: Styled + Sized {
    /// The one heading of a view.
    fn heading(self) -> Self {
        self.text_size(px(20.))
            .line_height(px(28.))
            .font_weight(FontWeight::SEMIBOLD)
    }

    /// Text to be read at length. Keep it within 740 pixels.
    fn reading(self) -> Self {
        self.text_size(px(15.)).line_height(relative(1.65))
    }

    /// Names and controls.
    fn name(self) -> Self {
        self.text_size(px(14.)).line_height(px(20.))
    }

    /// Lists.
    fn list(self) -> Self {
        self.text_size(px(13.)).line_height(px(20.))
    }

    /// Code and commands, letter by letter: nothing is drawn joined.
    fn code(self) -> Self {
        self.font_family(MONO)
            .font_features(FontFeatures::disable_ligatures())
            .list()
    }

    /// Labels, times and hints. Nothing is smaller.
    fn label(self) -> Self {
        self.text_size(px(12.)).line_height(px(16.))
    }
}

impl<T: Styled> TextSize for T {}

#[cfg(test)]
mod tests {
    use gpui_kit::{Hsla, TestAppContext, component::ThemeColor};

    use super::*;

    /// The contrast ratio of the Web Content Accessibility Guidelines.
    fn contrast(a: Rgba, b: Rgba) -> f32 {
        let luminance = |color: Rgba| {
            let linear = |channel: f32| {
                if channel <= 0.04045 {
                    channel / 12.92
                } else {
                    ((channel + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
        };
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn text_is_readable_on_every_surface_it_may_appear_on() {
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            let p = Palette::of(mode);
            let mut pairs = vec![
                ("on seal, seal", p.on_seal, p.seal),
                ("on seal, hovered seal", p.on_seal, p.hovered(p.seal)),
                ("on seal, pressed seal", p.on_seal, p.pressed(p.seal)),
                ("panel, ink", p.panel, p.ink),
                ("jade, jade tint", p.jade, p.jade_tint),
                ("seal, seal tint", p.seal, p.seal_tint),
                ("added, added tint", p.added, p.added_tint),
                ("removed, removed tint", p.removed, p.removed_tint),
            ];
            for tint in [p.jade_tint, p.seal_tint, p.added_tint, p.removed_tint] {
                pairs.push(("ink, tint", p.ink, tint));
                pairs.push(("soft, tint", p.soft, tint));
            }
            for surface in [p.canvas, p.panel, p.raised] {
                pairs.push(("ink, hovered", p.ink, p.hovered(surface)));
                pairs.push(("ink, pressed", p.ink, p.pressed(surface)));
                pairs.push(("ink, surface", p.ink, surface));
                pairs.push(("soft, surface", p.soft, surface));
                pairs.push(("faint, surface", p.faint, surface));
                pairs.push(("jade, surface", p.jade, surface));
                pairs.push(("seal, surface", p.seal, surface));
                pairs.push(("added, surface", p.added, surface));
                pairs.push(("removed, surface", p.removed, surface));
            }
            let unreadable: Vec<_> = pairs
                .into_iter()
                .map(|(pair, text, surface)| (pair, surface, contrast(text, surface)))
                .filter(|(.., ratio)| *ratio < 4.5)
                .collect();
            assert!(unreadable.is_empty(), "{mode:?}: {unreadable:?}");
        }
    }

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
                    (theme.background, p.raised),
                    (theme.popover, p.raised),
                    (theme.foreground, p.ink),
                    (theme.border, p.line),
                    (theme.ring, p.jade),
                    (theme.primary, p.ink),
                    (theme.muted_foreground, p.faint),
                    (theme.title_bar, p.canvas),
                ] {
                    assert_eq!(css(theirs.into()), css(ours), "{mode:?}");
                }
                assert_eq!(theme.font_family, "Instrument Sans");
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
                let seal = Hsla::from(cx.palette().seal);
                let colors: serde_json::Map<String, serde_json::Value> =
                    match serde_json::to_value::<ThemeColor>(cx.theme().colors).unwrap() {
                        serde_json::Value::Object(colors) => colors,
                        other => panic!("not an object: {other}"),
                    };
                for (name, color) in colors {
                    let color: Hsla = serde_json::from_value(color).unwrap();
                    let near = (color.h - seal.h).abs() < 0.03 && color.s > 0.4 && color.a > 0.;
                    assert!(!near, "{mode:?}: {name} looks like seal: {color:?}");
                }
            });
        }
    }
}
