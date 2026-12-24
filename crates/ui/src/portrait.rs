//! The portraits of bots, and what wears the colours of one.

use std::{
    collections::HashMap,
    fmt::Write as _,
    future::Future,
    io,
    rc::Rc,
    sync::{Arc, LazyLock},
};

use gpui_kit::{component::StyledExt as _, prelude::*, *};
use image::{Frame, ImageError, ImageFormat, RgbaImage, imageops::FilterType};
use mia_domain::{Character, Picture, PictureId, Portrait, Presence, Refused};

use crate::{
    ActivePalette as _, Measures as _, Palette, STRONG, Sign, TextSize as _, colors::hex, pt,
    radius, sign,
};

/// The colours of a bot in the theme in use.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tones {
    pub banner: Rgba,
    /// Printed on the banner.
    pub dots: Rgba,
    /// On the banner: names, words and icons.
    pub on_banner: Rgba,
    /// The bubble with what the user says to this bot.
    pub said: Rgba,
    /// How far a plan of the bot is.
    pub bar: Rgba,
}

impl Tones {
    pub fn of(character: Character, p: &Palette) -> Self {
        let [banner, dots, dark_banner, dark_dots, said, bar] =
            TONES[&(character.set(), character.name())];
        match p.is_dark {
            false => Self {
                banner,
                dots,
                on_banner: p.ink,
                said,
                bar,
            },
            true => Self {
                banner: dark_banner,
                dots: dark_dots,
                on_banner: hex(0xFFFFFF),
                said: dark_banner,
                bar: banner,
            },
        }
    }

    /// Of what matters less on a banner.
    pub fn soft_on_banner(&self) -> Rgba {
        self.banner.blend(self.on_banner.alpha(0.86))
    }
}

/// The colours of each character, by its set and its name: banner and dots, both again for the
/// dark, bubble and bar.
static TONES: LazyLock<HashMap<(&str, &str), [Rgba; 6]>> = LazyLock::new(|| {
    let lines = include_str!("../assets/portraits/tones.tsv")
        .lines()
        .skip(1);
    let tones = lines.map(|line| {
        let mut fields = line.split('\t');
        let mut next = || fields.next().expect("each line has eight fields");
        let who = (next(), next());
        let color = |field: &str| {
            let rgb = u32::from_str_radix(field.trim_start_matches('#'), 16);
            hex(rgb.expect("a colour is written in six digits"))
        };
        (who, [(); 6].map(|()| color(next())))
    });
    tones.collect()
});

/// How a character is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Cut {
    Whole,
    /// Closer, so that the face stays readable where it is small.
    Close,
    /// Head and shoulders without a ground.
    Bust,
}

macro_rules! drawings {
    ($($set:literal: $($name:literal),*;)*) => {
        [$($((
            ($set, $name),
            [
                drawings!(@ $set, "portrait", $name),
                drawings!(@ $set, "small", $name),
                drawings!(@ $set, "bust", $name),
            ],
        ),)*)*]
    };
    (@ $set:literal, $cut:literal, $name:literal) => {
        include_bytes!(concat!("../assets/portraits/", $set, "/", $cut, "/", $name, ".webp"))
    };
}

/// A character by its set and its name, and its drawings: whole, close and as a bust.
type Drawn = ((&'static str, &'static str), [&'static [u8]; 3]);

static DRAWINGS: [Drawn; 48] = drawings![
    "people": "headphones", "star", "pencil", "elder", "raincoat", "beanie", "straw-hat", "suit",
        "goggles", "curls", "headscarf", "chef", "hairband", "red-beard", "witch", "astronaut",
        "captain", "twin-tails", "detective", "turban", "flower", "pearls", "mohawk", "doctor";
    "animals": "cat", "fox", "owl", "rabbit", "bear", "panda", "shiba", "tiger", "red-panda",
        "deer", "penguin", "frog", "lion", "koala", "wolf", "monkey", "raccoon", "chick",
        "hedgehog", "sheep", "dragon", "axolotl", "hamster", "elephant";
];

/// The one place that knows how the drawings are kept.
fn drawing(character: Character, cut: Cut) -> std::result::Result<RgbaImage, ImageError> {
    let wanted = (character.set(), character.name());
    let mut drawings = DRAWINGS.iter();
    let found = drawings.find(|(name, _)| *name == wanted);
    let [whole, close, bust] = found.map_or([&[][..]; 3], |(_, drawings)| *drawings);
    let drawing = match cut {
        Cut::Whole => whole,
        Cut::Close => close,
        Cut::Bust => bust,
    };
    Ok(image::load_from_memory_with_format(drawing, ImageFormat::WebP)?.into_rgba8())
}

/// Brings a drawing to another size. What cannot be seen in it gives nothing to the pixels beside
/// it, or else a bust would have a dark edge.
fn scaled(mut drawing: RgbaImage, side: u32) -> RgbaImage {
    for pixel in drawing.pixels_mut() {
        let [parts @ .., alpha] = &mut pixel.0;
        for part in parts {
            *part = (u16::from(*part) * u16::from(*alpha) / 255) as u8;
        }
    }
    let mut scaled = image::imageops::resize(&drawing, side, side, FilterType::Lanczos3);
    for pixel in scaled.pixels_mut() {
        let [parts @ .., alpha] = &mut pixel.0;
        for part in parts {
            let whole = u16::from(*part) * 255 / u16::from(*alpha).max(1);
            *part = whole.min(255) as u8;
        }
    }
    scaled
}

type Found = Task<std::result::Result<Picture, Refused>>;

/// Gets a picture of the user's own. It may be gone.
type Find = Rc<dyn Fn(PictureId, &mut App) -> Found>;

#[derive(Clone)]
struct Pictures(Find);

impl Global for Pictures {}

/// From now on, pictures of the user's own can be drawn.
pub fn find_pictures(find: impl Fn(PictureId, &mut App) -> Found + 'static, cx: &mut App) {
    cx.set_global(Pictures(Rc::new(find)));
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Shown {
    Character(Character, Cut),
    Own(PictureId),
}

/// Somebody so many pixels of the screen wide and high. Each size is made once and kept, and is
/// drawn as it is: the graphics card would skip pixels of a picture that is much too large.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Painted {
    shown: Shown,
    side: u32,
}

impl Painted {
    async fn paint(
        self,
        own: Option<Found>,
    ) -> std::result::Result<Arc<RenderImage>, ImageCacheError> {
        let own = match own {
            Some(found) => found.await.ok(),
            None => None,
        };
        let drawing = match (self.shown, own) {
            (Shown::Character(character, cut), _) => drawing(character, cut),
            (Shown::Own(_), Some(own)) => {
                image::load_from_memory(own.content()).map(|it| it.into_rgba8())
            }
            (Shown::Own(_), None) => Err(io::Error::from(io::ErrorKind::NotFound).into()),
        };
        let drawing = drawing.map_err(|error| ImageCacheError::Image(Arc::new(error)))?;
        let mut painted = scaled(drawing, self.side);
        // The graphics card wants blue first.
        for pixel in painted.pixels_mut() {
            pixel.0.swap(0, 2);
        }
        Ok(Arc::new(RenderImage::new(vec![Frame::new(painted)])))
    }
}

impl Asset for Painted {
    type Source = Self;
    type Output = std::result::Result<Arc<RenderImage>, ImageCacheError>;

    fn load(source: Self, cx: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        let own = match source.shown {
            Shown::Own(id) => {
                let pictures = cx.try_global::<Pictures>().cloned();
                pictures.map(|Pictures(find)| find(id, cx))
            }
            Shown::Character(..) => None,
        };
        source.paint(own)
    }
}

fn painted(shown: Shown, size: Rems) -> Img {
    let picture = move |window: &mut Window, cx: &mut App| {
        let side = f32::from(cx.pixels(size)) * window.scale_factor();
        let side = side.round().max(1.) as u32;
        window.use_asset::<Painted>(&Painted { shown, side }, cx)
    };
    img(picture).flex_none().size(size)
}

/// From this size on a portrait is seen as a whole.
const WHOLE: Rems = pt(33.);

/// The picture by which the user knows a bot. A name beside it says whose it is.
pub fn portrait(portrait: Portrait, size: Rems) -> Img {
    let cut = match size.0 >= WHOLE.0 {
        true => Cut::Whole,
        false => Cut::Close,
    };
    let round = size * 0.24;
    let drawn = move |character| painted(Shown::Character(character, cut), size).rounded(round);
    match portrait {
        Portrait::Drawn(character) => drawn(character),
        Portrait::Own { picture, tones } => painted(Shown::Own(picture), size)
            .rounded(round)
            .with_fallback(move || drawn(tones).into_any_element()),
    }
}

/// A picture of the user's own.
pub fn own_picture(id: PictureId, size: Rems) -> Img {
    painted(Shown::Own(id), size)
}

/// Head and shoulders of a character, without a ground, for where they look over an edge. The
/// drawings are not made for more than 200 points.
pub fn bust(character: Character, size: Rems) -> Img {
    painted(Shown::Character(character, Cut::Bust), size)
}

/// Where whoever is on a banner stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stands {
    Left,
    /// What can be done with it stands in the upper right corner, beside its head.
    Middle,
    Right,
}

/// A surface in the colours of a bot, whose bust is as high as it. A picture of the user's own lies
/// on it as a whole. What is said about the bot stands beside it.
#[derive(IntoElement)]
pub struct Banner {
    portrait: Portrait,
    height: Rems,
    stands: Stands,
    tops_card: bool,
    children: Vec<AnyElement>,
}

impl Banner {
    pub fn new(portrait: Portrait, height: Rems, stands: Stands) -> Self {
        Self {
            portrait,
            height,
            stands,
            tops_card: false,
            children: Vec::new(),
        }
    }

    /// It is the upper part of a card, so that its lower corners are not round.
    pub fn tops_card(mut self) -> Self {
        self.tops_card = true;
        self
    }
}

impl ParentElement for Banner {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Banner {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        /// How far the bust is from its side.
        const ASIDE: Rems = pt(7.);

        let tones = Tones::of(self.portrait.tones(), cx.palette());
        let (size, somebody) = match self.portrait {
            Portrait::Drawn(character) => (self.height, bust(character, self.height).bottom_0()),
            own => {
                let size = self.height * 0.76;
                (size, portrait(own, size).top(self.height * 0.12))
            }
        };
        let somebody = somebody.absolute();
        let beside = ASIDE + size + pt(4.);
        let words = div().relative().flex_1().min_w_0().h_flex().gap(pt(8.));
        let (somebody, words) = match self.stands {
            Stands::Left => (somebody.left(ASIDE), words.pl(beside).pr(pt(12.))),
            Stands::Middle => (
                somebody.left(relative(0.5)).ml(size * -0.5),
                words.self_stretch().items_start().justify_end().p(pt(10.)),
            ),
            Stands::Right => (somebody.right(ASIDE), words.pl(pt(14.)).pr(beside)),
        };
        let dots = svg()
            .absolute()
            .top_0()
            .right_0()
            .path(dots_path(self.height, self.tops_card))
            .w(pt(DOTTED))
            .h(self.height)
            .text_color(tones.dots);
        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .w_full()
            .h(self.height)
            .rounded_t(radius::CARD)
            .when(!self.tops_card, |it| it.rounded_b(radius::CARD))
            .bg(tones.banner)
            .text_color(tones.on_banner)
            .child(dots)
            .child(somebody)
            .child(words.children(self.children))
    }
}

/// Says on a banner how things stand.
pub fn banner_pill(presence: Presence, words: impl Into<SharedString>, cx: &App) -> Div {
    let p = cx.palette();
    let needs_you = presence == Presence::NeedsYou;
    let (ground, on) = match (needs_you, p.is_dark) {
        (true, _) => (p.waits.ground, p.waits.on),
        (false, false) => (p.card, p.ink),
        (false, true) => (p.pane, p.ink),
    };
    let sign = Sign::of(presence).filter(|_| !needs_you);
    div()
        .h_flex()
        .flex_none()
        .h(pt(22.))
        .gap(pt(5.))
        .pl(if sign.is_some() { pt(5.) } else { pt(9.) })
        .pr(pt(9.))
        .rounded(pt(11.))
        .bg(ground)
        .text_color(on)
        .second()
        .font_weight(STRONG)
        .children(sign.map(|it| self::sign(it, pt(13.), cx)))
        .child(words.into())
}

/// So wide is the part of a banner that has dots, in points.
const DOTTED: f32 = 150.;

const DOTS: &str = "dots/";

fn dots_path(height: Rems, tops_card: bool) -> SharedString {
    let corner = if tops_card { "top" } else { "both" };
    format!("{DOTS}{}/{corner}.svg", height.0 * 16.).into()
}

/// The printed dots at the right end of a banner, which grow towards its upper corner. `path`
/// says how high the banner is and which of its corners are round.
pub(crate) fn dots(path: &str) -> Option<String> {
    /// From one dot to the next.
    const STEP: f32 = 6.;

    let (height, corner) = path.strip_prefix(DOTS)?.split_once('/')?;
    let height: f32 = height.parse().ok()?;
    let round = radius::CARD.0 * 16.;
    let below = if corner == "top.svg" { 0. } else { round };
    let (right, low) = (DOTTED - round, height - below);
    let mut svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {DOTTED} {height}"><clipPath id="edge"><path d="M0 0H{right}A{round} {round} 0 0 1 {DOTTED} {round}V{low}A{below} {below} 0 0 1 {} {height}H0Z"/></clipPath><g fill="#fff" clip-path="url(#edge)">"##,
        DOTTED - below,
    );
    for row in 0..=(height / STEP) as u32 {
        let y = row as f32 * STEP + 1.;
        // Every other row stands in the gaps of the one before.
        let shift = if row % 2 == 1 { STEP / 2. } else { 0. };
        for column in 0..=(DOTTED / STEP) as u32 {
            let from_right = column as f32 * STEP + shift;
            let size = 1.9 * (1. - from_right / DOTTED) * (1. - 0.35 * y / height);
            if size > 0.3 {
                let x = DOTTED - from_right;
                let _ = write!(svg, r#"<circle cx="{x}" cy="{y}" r="{size:.2}"/>"#);
            }
        }
    }
    svg.push_str("</g></svg>");
    Some(svg)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui_kit::{SvgRenderer, component::ThemeMode};
    use image::{Rgba, RgbaImage};
    use mia_domain::Character;

    use super::{Cut, Tones, dots, dots_path, drawing, scaled};
    use crate::{Palette, colors::contrast, pt};

    #[test]
    fn every_character_has_its_drawings() {
        for character in Character::all() {
            for (cut, side) in [(Cut::Whole, 288), (Cut::Close, 128), (Cut::Bust, 288)] {
                let drawing = drawing(character, cut).expect("a drawing");
                assert_eq!(drawing.dimensions(), (side, side), "{character:?} {cut:?}");
            }
        }
    }

    #[test]
    fn a_bust_has_no_dark_edge_in_any_size() {
        // White on nothing, which is black where nobody sees it.
        let half = RgbaImage::from_fn(288, 288, |x, _| match x < 144 {
            true => Rgba([255; 4]),
            false => Rgba([0; 4]),
        });
        for side in [17, 74, 200] {
            let small = scaled(half.clone(), side);
            let edge = small.pixels().filter(|it| it.0[3] > 8);
            let darkest = edge.map(|it| it.0[0]).min();
            assert!(darkest > Some(225), "{side}: {darkest:?}");
        }
    }

    #[test]
    fn text_is_readable_on_the_colours_of_every_character() {
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            let p = Palette::of(mode);
            for character in Character::all() {
                let tones = Tones::of(character, p);
                for (what, text, ground) in [
                    ("a banner", tones.on_banner, tones.banner),
                    ("a banner, softly", tones.soft_on_banner(), tones.banner),
                    ("the dots of a banner", tones.on_banner, tones.dots),
                    ("a bubble", p.ink, tones.said),
                ] {
                    let ratio = contrast(text, ground);
                    assert!(ratio >= 4.5, "{character:?} in {mode:?}, {what}: {ratio}");
                }
            }
        }
    }

    #[test]
    fn dots_are_drawn_for_a_banner_of_any_height() {
        let renderer = SvgRenderer::new(Arc::new(()));
        for tops_card in [true, false] {
            let drawing = dots(&dots_path(pt(82.), tops_card)).expect("it is a path of dots");
            assert!(renderer.parse_svg(drawing.as_bytes()).is_ok(), "{drawing}");
        }
        assert_eq!(dots("icons/add_16_regular.svg"), None);
    }
}
