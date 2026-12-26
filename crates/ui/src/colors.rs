//! mia's colours, all of them. Everything else asks for one by what it means.

use gpui_kit::{Rgba, component::ThemeMode};
use mia_domain::TileColor;

/// The colours of one theme, each with one meaning and one opaque value. Pick by meaning and never
/// by looks.
///
/// Text in ink, soft, faint or in the colour of a tone can be read on every surface.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub is_dark: bool,
    /// The window, and with it the side column.
    pub ground: Rgba,
    /// A row on the ground under the pointer.
    pub ground_hover: Rgba,
    /// The search and the places in the side column.
    pub tile: Rgba,
    /// Panes, the side panel, terminals.
    pub pane: Rgba,
    /// Cards, the field, what is open in the side column, what floats.
    pub card: Rgba,
    /// What lies in a card: a command, a branch.
    pub well: Rgba,
    /// Plain buttons, fields of one line, pills, choices, code within a sentence, what is
    /// selected.
    pub quiet: Rgba,
    /// What is quiet, under the pointer or pressed.
    pub pressed: Rgba,
    /// A row under the pointer.
    pub hover: Rgba,
    /// The chosen one of several that lie in a groove.
    pub thumb: Rgba,
    /// What is still empty of something that fills up.
    pub track: Rgba,
    /// Between rows of settings and of long lists.
    pub line: Rgba,
    /// The edge of a place for something new.
    pub strong_line: Rgba,
    /// Where a pane that is dragged will stand.
    pub place: Rgba,
    /// The bubble with the words of the user, where no bot is spoken to.
    pub said: Rgba,
    pub ink: Rgba,
    /// Secondary text and icons.
    pub soft: Rgba,
    /// Labels, times and hints.
    pub faint: Rgba,
    /// Links, focus, the active pane, what waits for others.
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
    pub plain: Tone,
    /// The one button that a view is for, sending, switches.
    pub main: Filled,
    /// Says on a colour or with a number that something waits for the user.
    pub waits: Filled,
    /// Lies under a line that was added.
    pub added_line: Rgba,
    pub removed_line: Rgba,
    /// What shadows are made of.
    pub shadow: Rgba,
    /// What the edges of layers are made of, thin as a breath.
    pub rim: Rgba,
}

/// A colour that says something.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tone {
    pub text: Rgba,
    /// For signs, icons and bars, which are seen and not read.
    pub sign: Rgba,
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
    let (soft, faint) = (0x4B4F59, 0x646873);
    Palette {
        is_dark: false,
        ground: hex(0xEFF0F3),
        ground_hover: hex(0xE6E8EC),
        tile: hex(0xE6E8ED),
        pane: hex(0xFAFAFB),
        card: hex(0xFFFFFF),
        well: hex(0xF3F4F6),
        quiet: hex(0xEDEEF1),
        pressed: hex(0xE2E4E9),
        hover: hex(0xF0F1F4),
        thumb: hex(0xFFFFFF),
        track: hex(0xE4E6EB),
        line: hex(0xECEDF0),
        strong_line: hex(0xD9DCE2),
        place: hex(0xE3ECFF),
        said: hex(0xECEDF1),
        ink: hex(0x15171C),
        soft: hex(soft),
        faint: hex(faint),
        blue: tone(0x1D5CF0, 0x1D5CF0),
        coral: tone(0xC92B0B, 0xF24E26),
        amber: tone(soft, 0xF09A00),
        green: tone(0x077845, 0x0FA35F),
        red: tone(0xD11A48, 0xD11A48),
        violet: tone(0x6B34E8, 0x7C5CFF),
        teal: tone(0x0A7390, 0x0A9CBD),
        plain: tone(soft, faint),
        main: fill([0x17191E, 0x2A2D34, 0x383C45], 0xFFFFFF),
        waits: fill([0xDB330D, 0xC52D0B, 0xB02809], 0xFFFFFF),
        added_line: hex(0xE9F9F0),
        removed_line: hex(0xFFF0F2),
        shadow: hex(0x141721),
        rim: hex(0x141721),
    }
};

static DARK: Palette = {
    let (soft, faint) = (0xB2B5BD, 0x8F939D);
    Palette {
        is_dark: true,
        ground: hex(0x09090B),
        ground_hover: hex(0x1B1C1F),
        tile: hex(0x151619),
        pane: hex(0x131416),
        card: hex(0x1E1F22),
        well: hex(0x191A1D),
        quiet: hex(0x26272B),
        pressed: hex(0x303238),
        hover: hex(0x1B1C1F),
        thumb: hex(0x3A3C42),
        track: hex(0x303238),
        line: hex(0x222327),
        strong_line: hex(0x363940),
        place: hex(0x1D2A48),
        said: hex(0x26282C),
        ink: hex(0xF4F4F6),
        soft: hex(soft),
        faint: hex(faint),
        blue: tone(0x7AA5FF, 0x7AA5FF),
        coral: tone(0xFF8563, 0xFF6B45),
        amber: tone(soft, 0xFFC53D),
        green: tone(0x4ADE95, 0x2BD07F),
        red: tone(0xFF7D9A, 0xFF7D9A),
        violet: tone(0xB79CFF, 0x9B87FF),
        teal: tone(0x5AD1EE, 0x22C3E6),
        plain: tone(soft, faint),
        main: fill([0xF2F3F5, 0xDEE0E4, 0xCDD0D6], 0x17191E),
        waits: fill([0xFF6B45, 0xF9643E, 0xF05C37], 0x240800),
        added_line: hex(0x14281D),
        removed_line: hex(0x341920),
        shadow: hex(0x000000),
        rim: hex(0xFFFFFF),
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

/// Under the white letter of an agent.
pub(crate) const fn agent_color(color: TileColor) -> Rgba {
    match color {
        TileColor::Orange => hex(0xE8703A),
        TileColor::Graphite => hex(0x3B4152),
        TileColor::Violet => hex(0x7C5CFF),
        TileColor::Sky => hex(0x2F6BFF),
        TileColor::Teal => hex(0x0A7D8C),
    }
}

/// For a bar of an agent's share, where Graphite would sink into a dark track.
pub(crate) const fn agent_bar(color: TileColor, is_dark: bool) -> Rgba {
    match (color, is_dark) {
        (TileColor::Graphite, true) => hex(0x64748B),
        _ => agent_color(color),
    }
}

const fn tone(text: u32, sign: u32) -> Tone {
    Tone {
        text: hex(text),
        sign: hex(sign),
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
            for (name, fill) in [("main", p.main), ("waits", p.waits)] {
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
                ("plain", p.plain),
            ];
            let words = [("ink", p.ink), ("soft", p.soft), ("faint", p.faint)];
            let words = (words
                .into_iter()
                .map(|(name, color)| (name.to_owned(), color)))
            .chain(tones.map(|(name, tone)| (name.to_owned(), tone.text)));
            let surfaces = [
                ("ground", p.ground),
                ("pane", p.pane),
                ("card", p.card),
                ("well", p.well),
                ("quiet", p.quiet),
                ("hover", p.hover),
            ];
            for (name, color) in words {
                for (surface, ground) in surfaces {
                    pairs.push((format!("{name} on {surface}"), color, ground));
                }
            }
            for (surface, ground) in [("a tile", p.tile), ("the ground's hover", p.ground_hover)] {
                pairs.push((format!("faint on {surface}"), p.faint, ground));
            }
            for (surface, ground) in [
                ("a tile", p.tile),
                ("the ground's hover", p.ground_hover),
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
            pairs.push(("blue on a place for a pane".into(), p.blue.text, p.place));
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
            let tones = [p.blue, p.coral, p.green, p.red, p.violet, p.teal, p.plain];
            for tone in tones {
                for surface in [p.pane, p.card, p.well] {
                    let ratio = contrast(tone.sign, surface);
                    assert!(ratio >= 2.8, "{mode:?}, {tone:?}: {ratio}");
                }
            }
        }
    }

    #[test]
    fn an_agents_bar_stands_out_from_its_track() {
        use mia_domain::TileColor::*;
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            let p = Palette::of(mode);
            for color in [Orange, Graphite, Violet, Sky, Teal] {
                let ratio = contrast(super::agent_bar(color, p.is_dark), p.track);
                assert!(ratio >= 2.4, "{mode:?}, {color:?}: {ratio}");
            }
        }
    }

    #[test]
    fn a_white_letter_is_readable_on_an_agents_tile() {
        let white = super::hex(0xFFFFFF);
        let ratio = contrast(white, super::agent_color(mia_domain::TileColor::Teal));
        assert!(ratio >= 4.5, "{ratio}");
    }
}
