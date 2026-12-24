//! mia's colours, all of them. Everything else asks for one by what it means.

use gpui_kit::{Rgba, component::ThemeMode};
use mia_domain::{Hue, TileColor};

/// The colours of one theme, each with one meaning and one opaque value. Pick by meaning and never
/// by looks.
///
/// Text in ink, soft, faint or in the colour of a tone can be read on every surface.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub is_dark: bool,
    /// The window, and with it the rail, the list and the top bar.
    pub ground: Rgba,
    /// Lies on the ground without being a card: the search, the card for use.
    pub on_ground: Rgba,
    /// Panes and the side panel.
    pub pane: Rgba,
    /// Cards, fields, menus, dialogs, plain buttons, the bot and the place that are open.
    pub card: Rgba,
    /// What lies in a pane: code, changes, commands, terminals, pills.
    pub well: Rgba,
    /// The bubble with the words of the user.
    pub said: Rgba,
    /// The chosen one of several that lie in a groove.
    pub thumb: Rgba,
    /// What is still empty of something that fills up.
    pub track: Rgba,
    /// The edge of panes and wells, and between rows.
    pub line: Rgba,
    /// The edge of plain buttons and fields, and of a place for something new.
    pub strong_line: Rgba,
    /// The edge of what is raised.
    pub edge: Rgba,
    /// A row or tab under the pointer.
    pub hover: Rgba,
    pub selected: Rgba,
    pub pressed: Rgba,
    pub ink: Rgba,
    /// Secondary text and icons.
    pub soft: Rgba,
    /// Labels, times and hints.
    pub faint: Rgba,
    /// mia's own colour: links, focus, what is switched on. Also what waits for others, and what
    /// has been read.
    pub blue: Tone,
    /// Something waits for the user. Nothing else is ever this colour.
    pub coral: Tone,
    /// At work, changing something. There is no text in it.
    pub amber: Tone,
    /// Done, running a command, added.
    pub green: Tone,
    /// Failed, removed.
    pub red: Tone,
    /// Searching, automations, branches.
    pub violet: Tone,
    /// Handing over, agents.
    pub teal: Tone,
    /// What has no colour of its own among things that have one: planned, stopped, unknown.
    pub quiet: Tone,
    /// The one button that a view is for, sending, switches.
    pub main: Filled,
    /// The answer that is meant to be given.
    pub answer: Filled,
    /// Lies under a line that was added.
    pub added_line: Rgba,
    pub removed_line: Rgba,
    /// What the shadow of a card is made of.
    pub shadow: Rgba,
}

/// A colour that says something.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tone {
    pub text: Rgba,
    /// For signs, icons and bars, which are seen and not read.
    pub sign: Rgba,
    /// Under a white icon.
    pub tile: Rgba,
}

/// What a button is filled with, and the colour of the words on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Filled {
    pub ground: Rgba,
    pub hover: Rgba,
    pub pressed: Rgba,
    pub on: Rgba,
}

static LIGHT: Palette = {
    let (soft, faint) = (0x4A4F5A, 0x626875);
    Palette {
        is_dark: false,
        ground: hex(0xF1F2F5),
        on_ground: hex(0xFFFFFF),
        pane: hex(0xFFFFFF),
        card: hex(0xFFFFFF),
        well: hex(0xF6F7F9),
        said: hex(0xE5EEFF),
        thumb: hex(0xFFFFFF),
        track: hex(0xE3E6EB),
        line: hex(0xE6E8EC),
        strong_line: hex(0xD9DCE2),
        edge: hex(0xE3E5EA),
        hover: hex(0xF3F4F7),
        selected: hex(0xECEEF2),
        pressed: hex(0xE3E6EB),
        ink: hex(0x16181D),
        soft: hex(soft),
        faint: hex(faint),
        blue: tone(0x1D5CF0, 0x1D5CF0, 0x2F7BFF),
        coral: tone(0xC92B0B, 0xF24E26, 0xFF5630),
        amber: tone(soft, 0xF09A00, 0xFFA800),
        green: tone(0x077845, 0x0FA35F, 0x12B76A),
        red: tone(0xD11A48, 0xD11A48, 0xE8457A),
        violet: tone(0x7038F0, 0x8B5CF6, 0x8B5CF6),
        teal: tone(0x0A7390, 0x0A9CBD, 0x06AED4),
        quiet: tone(soft, faint, 0x7C899F),
        main: fill([0x1D63F5, 0x1A59DD, 0x174FC6], 0xFFFFFF),
        answer: fill([0xDB330D, 0xC52D0B, 0xB02809], 0xFFFFFF),
        added_line: hex(0xE5F8EE),
        removed_line: hex(0xFFEBEF),
        shadow: thin(hex(0x10141E), 0.14),
    }
};

static DARK: Palette = {
    let (soft, faint) = (0xB9BCC4, 0x9498A2);
    Palette {
        is_dark: true,
        ground: hex(0x101113),
        on_ground: hex(0x1B1C1F),
        pane: hex(0x191A1D),
        card: hex(0x232529),
        well: hex(0x121315),
        said: hex(0x1F3A78),
        thumb: hex(0x3E4148),
        track: hex(0x3A3D44),
        line: hex(0x2A2C31),
        strong_line: hex(0x363940),
        edge: hex(0x303238),
        hover: hex(0x1F2024),
        selected: hex(0x2A2C31),
        pressed: hex(0x33363C),
        ink: hex(0xF4F5F7),
        soft: hex(soft),
        faint: hex(faint),
        blue: tone(0x7AA5FF, 0x7AA5FF, 0x2F7BFF),
        coral: tone(0xFF8563, 0xFF6B45, 0xFF5630),
        amber: tone(soft, 0xFFC53D, 0xFFA800),
        green: tone(0x4ADE95, 0x2BD07F, 0x12B76A),
        red: tone(0xFF7D9A, 0xFF7D9A, 0xE8457A),
        violet: tone(0xB79CFF, 0x9B7BFF, 0x8B5CF6),
        teal: tone(0x5AD1EE, 0x22C3E6, 0x06AED4),
        quiet: tone(soft, faint, 0x7C899F),
        main: fill([0x2F6BFF, 0x2962EE, 0x2358D9], 0xFFFFFF),
        answer: fill([0xFF6B45, 0xF9643E, 0xF05C37], 0x240800),
        added_line: hex(0x12301F),
        removed_line: hex(0x3A1620),
        shadow: thin(hex(0x000000), 0.6),
    }
};

impl Palette {
    pub fn of(mode: ThemeMode) -> &'static Self {
        match mode {
            ThemeMode::Light => &LIGHT,
            ThemeMode::Dark => &DARK,
        }
    }
}

/// Of the head of a bot.
pub(crate) const fn hue_color(hue: Hue) -> Rgba {
    hex(match hue {
        Hue::Celadon => 0x8FC1AC,
        Hue::Amber => 0xE0B04E,
        Hue::Periwinkle => 0x92A6DC,
        Hue::Lilac => 0xC79BC4,
        Hue::Moss => 0xA3BC7C,
        Hue::Lagoon => 0x7DB9CC,
        Hue::Sand => 0xC9A98B,
        Hue::Pebble => 0xA8B0AB,
    })
}

pub(crate) const EYES: Rgba = hex(0x17201B);

/// What a tile with letters runs between.
pub(crate) type Pair = [Rgba; 2];

/// Of mia's own mark. It alone wears a colour near the one that means that the user is needed.
pub(crate) const MARK: Pair = [hex(0xFF7A50), hex(0xF5402A)];
pub(crate) const USER: Pair = [hex(0x6B7280), hex(0x4B5563)];
pub(crate) const PROJECT: Pair = [hex(0x4C8DFF), hex(0x2563FF)];

pub(crate) const fn tile_colors(color: TileColor) -> Pair {
    match color {
        TileColor::Orange => [hex(0xF08A5D), hex(0xE06B3C)],
        TileColor::Graphite => [hex(0x4B515C), hex(0x2C3038)],
        TileColor::Violet => [hex(0x8E7BFF), hex(0x6F55F5)],
        TileColor::Sky => [hex(0x3FBBFF), hex(0x1E88FF)],
    }
}

const fn tone(text: u32, sign: u32, tile: u32) -> Tone {
    Tone {
        text: hex(text),
        sign: hex(sign),
        tile: hex(tile),
    }
}

const fn fill([ground, hover, pressed]: [u32; 3], on: u32) -> Filled {
    Filled {
        ground: hex(ground),
        hover: hex(hover),
        pressed: hex(pressed),
        on: hex(on),
    }
}

pub(crate) const fn hex(rgb: u32) -> Rgba {
    let [_, r, g, b] = rgb.to_be_bytes();
    Rgba {
        r: r as f32 / 255.,
        g: g as f32 / 255.,
        b: b as f32 / 255.,
        a: 1.,
    }
}

pub(crate) const fn thin(color: Rgba, a: f32) -> Rgba {
    Rgba { a, ..color }
}

/// The brightness of a channel, which is not what its number says.
#[cfg(test)]
fn linear(channel: f32) -> f32 {
    match channel {
        ..0.040_45 => channel / 12.92,
        _ => ((channel + 0.055) / 1.055).powf(2.4),
    }
}

/// The contrast ratio of the Web Content Accessibility Guidelines.
#[cfg(test)]
pub(crate) fn contrast(a: Rgba, b: Rgba) -> f32 {
    let luminance = |color: Rgba| {
        0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
    };
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[cfg(test)]
mod tests {
    use gpui_kit::component::ThemeMode;

    use super::{Palette, contrast};

    #[test]
    fn text_is_readable_on_every_surface_it_may_appear_on() {
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            let p = Palette::of(mode);
            let mut pairs = Vec::new();
            for (name, fill) in [("main", p.main), ("answer", p.answer)] {
                for ground in [fill.ground, fill.hover, fill.pressed] {
                    pairs.push((name.to_owned(), fill.on, ground));
                }
            }
            let tones = [
                ("blue", p.blue),
                ("coral", p.coral),
                ("amber", p.amber),
                ("green", p.green),
                ("red", p.red),
                ("violet", p.violet),
                ("teal", p.teal),
                ("quiet", p.quiet),
            ];
            let words = [("ink", p.ink), ("soft", p.soft), ("faint", p.faint)];
            let words = (words
                .into_iter()
                .map(|(name, color)| (name.to_owned(), color)))
            .chain(tones.map(|(name, tone)| (name.to_owned(), tone.text)));
            let surfaces = [
                ("ground", p.ground),
                ("on ground", p.on_ground),
                ("sheet", p.pane),
                ("raised", p.card),
                ("well", p.well),
                ("hover", p.hover),
                ("selected", p.selected),
            ];
            for (name, color) in words {
                for (surface, ground) in surfaces {
                    pairs.push((format!("{name} on {surface}"), color, ground));
                }
            }
            for (surface, ground) in [
                ("what is pressed", p.pressed),
                ("a thumb", p.thumb),
                ("what was said", p.said),
                ("an added line", p.added_line),
                ("a removed line", p.removed_line),
            ] {
                pairs.push((format!("ink on {surface}"), p.ink, ground));
                pairs.push((format!("soft on {surface}"), p.soft, ground));
            }
            for (name, tone) in [("blue", p.blue), ("violet", p.violet), ("teal", p.teal)] {
                pairs.push((format!("{name} on an added line"), tone.text, p.added_line));
                pairs.push((
                    format!("{name} on a removed line"),
                    tone.text,
                    p.removed_line,
                ));
            }
            pairs.push(("green on an added line".into(), p.green.text, p.added_line));
            pairs.push(("red on a removed line".into(), p.red.text, p.removed_line));
            let unreadable: Vec<_> = pairs
                .into_iter()
                .map(|(pair, text, surface)| {
                    (pair, (contrast(text, surface) * 100.).round() / 100.)
                })
                .filter(|(_, ratio)| *ratio < 4.5)
                .collect();
            assert!(unreadable.is_empty(), "{mode:?}: {unreadable:#?}");
        }
    }

    #[test]
    fn a_sign_stands_out_from_every_surface() {
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            let p = Palette::of(mode);
            let tones = [p.blue, p.coral, p.green, p.red, p.violet, p.teal, p.quiet];
            for tone in tones {
                for surface in [p.pane, p.card, p.well] {
                    let ratio = contrast(tone.sign, surface);
                    assert!(ratio >= 2.8, "{mode:?}, {tone:?}: {ratio}");
                }
            }
        }
    }
}
