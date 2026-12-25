//! The pictures that the user shows an agent.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use gpui_kit::{
    component::{
        StyledExt as _, WindowExt as _,
        button::{Button, ButtonVariants as _},
        dialog::Dialog,
    },
    prelude::*,
    *,
};
use image::{Frame, ImageResult};
use mia_domain::{Command, Picture, PictureId, Refused, SessionId, Words};
use uuid::Uuid;

use crate::{
    ActiveLanguage as _, ActivePalette as _, Host, Icon,
    photograph::{is_image, read_whole, whole},
    pt, radius,
};

/// The pictures of one session, or those that the user is about to show. Each is fetched when it is
/// first looked at.
pub struct Album {
    session: Option<SessionId>,
    host: Rc<dyn Host>,
    pictures: HashMap<PictureId, Shown>,
}

#[derive(Clone)]
enum Shown {
    Coming,
    There {
        whole: Picture,
        small: Arc<RenderImage>,
    },
    Missing(Refused),
}

/// What the user drops, pastes or chooses for an agent, and is no text.
pub enum Thing {
    Image(Vec<u8>),
    File(PathBuf),
}

/// How many pixels wide and high a small picture is at most. It is drawn at half that size, for
/// screens on which a point has two pixels.
const SMALL: u32 = 640;

/// How wide a small picture is at least and at most, for its height. The rest is cut off.
const NARROWEST: f32 = 0.6;
const WIDEST: f32 = 1.8;

/// How high a picture is that the user has shown alone, and beside others.
const ONE_PICTURE: Rems = pt(150.);
const PICTURES: Rems = pt(90.);

/// How much of the window a whole picture covers at most.
const COVERS: f32 = 0.9;

impl Album {
    /// `None` while the user speaks to nobody yet.
    pub fn new(session: Option<SessionId>, host: Rc<dyn Host>) -> Self {
        Self {
            session,
            host,
            pictures: HashMap::new(),
        }
    }

    pub fn is_here(&self) -> bool {
        self.host.is_here()
    }

    pub fn keep_file(
        &self,
        name: String,
        content: Vec<u8>,
        cx: &mut App,
    ) -> Task<Result<PathBuf, Refused>> {
        self.host.keep_file(self.session, name, content, cx)
    }

    /// Keeps a picture for the next words of the user, and can show it as soon as it is read.
    pub fn add(
        &mut self,
        thing: Thing,
        cx: &mut Context<Self>,
    ) -> (PictureId, Task<Result<(), Refused>>) {
        let id = PictureId::from(Uuid::now_v7());
        self.pictures.insert(id, Shown::Coming);
        let read = thing.read(cx);
        let host = self.host.clone();
        let kept = cx.spawn(async move |album, cx| {
            let picture = read.await?;
            let shown = Task::ready(Ok(picture.clone()));
            album.update(cx, |album, cx| album.show(id, shown, cx)).ok();
            let keep = Command::KeepPicture { id, picture };
            cx.update(|cx| host.send(keep, cx)).await
        });
        (id, kept)
    }

    fn see(&mut self, id: PictureId, cx: &mut Context<Self>) -> Shown {
        if let Some(shown) = self.pictures.get(&id) {
            return shown.clone();
        }
        self.pictures.insert(id, Shown::Coming);
        let picture = self.host.picture(self.session, id, cx);
        self.show(id, picture, cx);
        Shown::Coming
    }

    fn show(
        &mut self,
        id: PictureId,
        picture: Task<Result<Picture, Refused>>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |album, cx| {
            let shown = match picture.await {
                Ok(whole) => cx.background_spawn(async move { Shown::of(whole) }).await,
                Err(refused) => Shown::Missing(refused),
            };
            let put = |album: &mut Self, cx: &mut Context<Self>| {
                album.pictures.insert(id, shown);
                cx.notify();
            };
            album.update(cx, put).ok();
        })
        .detach();
    }
}

impl Shown {
    fn of(whole: Picture) -> Self {
        match drawing(&whole, SMALL) {
            Ok(small) => Self::There { whole, small },
            Err(error) => Self::Missing(Refused::Unreadable(error.to_string())),
        }
    }
}

impl Thing {
    /// What is in the clipboard. Nothing, if it is text.
    pub fn pasted(item: &ClipboardItem) -> Vec<Self> {
        let files = item.entries().iter().filter_map(|entry| match entry {
            ClipboardEntry::ExternalPaths(files) => Some(Self::files(files)),
            _ => None,
        });
        let files: Vec<_> = files.flatten().collect();
        if !files.is_empty() || item.text().is_some() {
            return files;
        }
        let images = item.entries().iter().filter_map(|entry| match entry {
            ClipboardEntry::Image(image) => Some(Self::Image(image.bytes.clone())),
            _ => None,
        });
        images.collect()
    }

    pub fn files(files: &ExternalPaths) -> Vec<Self> {
        files.paths().iter().cloned().map(Self::File).collect()
    }

    /// The file, if it is no picture.
    pub fn other_file(&self) -> Option<&Path> {
        match self {
            Self::File(path) if !is_image(path) => Some(path),
            _ => None,
        }
    }

    /// The picture in it. This takes a moment.
    pub fn read(self, cx: &App) -> Task<Result<Picture, Refused>> {
        let l = cx.language();
        cx.background_spawn(async move {
            let picture = match self {
                Self::Image(bytes) => whole(bytes),
                Self::File(path) => read_whole(&path),
            };
            picture.map_err(|problem| Refused::Unreadable(l.no_picture(&problem).into()))
        })
    }
}

/// A path as it stands among other words.
pub fn in_words(path: &Path) -> String {
    match path.display().to_string() {
        path if path.contains(char::is_whitespace) => format!("\"{path}\" "),
        path => format!("{path} "),
    }
}

/// What is said to somebody who takes only text: it names the files of the pictures, which belong to
/// the session then.
pub async fn in_text(
    words: Words,
    session: SessionId,
    host: &Rc<dyn Host>,
    cx: &mut AsyncApp,
) -> Result<String, Refused> {
    let mut text = words.text;
    for id in words.pictures {
        let picture = cx.update(|cx| host.picture(None, id, cx)).await?;
        let kept = cx.update(|cx| host.keep_picture(session, id, picture, cx));
        if !text.is_empty() {
            text.push('\n');
        }
        text += &kept.await?.display().to_string();
    }
    Ok(text)
}

/// The pictures that the user has shown with some words. One alone is larger than several.
pub fn shown_pictures(album: &Entity<Album>, words: &Words, cx: &mut App) -> Option<Div> {
    let height = match words.pictures.len() {
        0 => return None,
        1 => ONE_PICTURE,
        _ => PICTURES,
    };
    let l = cx.language();
    let mut pictures = Vec::new();
    for (nth, id) in (1..).zip(words.pictures.iter().copied()) {
        pictures.push(small_picture(album, id, l.picture_number(nth), height, cx));
    }
    let row = div().h_flex().flex_wrap().gap(pt(6.)).py(pt(4.));
    Some(row.children(pictures))
}

/// A small picture of this height. A click shows the whole of it.
pub fn small_picture(
    album: &Entity<Album>,
    id: PictureId,
    name: String,
    height: Rems,
    cx: &mut App,
) -> Button {
    let shown = album.update(cx, |album, cx| album.see(id, cx));
    let tile = |width| {
        let tile = Button::new(ElementId::Uuid(id.into())).ghost();
        let tile = tile.flex_none().p_0().w(width).h(height);
        let p = cx.palette();
        // Without the line a white picture has no edge on a white card.
        let tile = tile.bg(p.quiet).border_1().border_color(p.line);
        Styled::rounded(tile, radius::CONTROL)
    };
    match shown {
        Shown::Coming => tile(height).accessibility_label(name),
        Shown::Missing(refused) => {
            let why = cx.language().refused(&refused);
            tile(height)
                .accessibility_label(format!("{name}: {why}"))
                .tooltip(why)
                .child(Icon::Image.regular().text_color(cx.palette().faint))
        }
        Shown::There { whole, small } => {
            let size = small.size(0);
            let ratio = size.width.0 as f32 / size.height.0 as f32;
            let small = img(small)
                .size_full()
                .rounded(radius::CONTROL)
                .object_fit(ObjectFit::Cover);
            tile(height * ratio.clamp(NARROWEST, WIDEST))
                .accessibility_label(name.clone())
                .child(small)
                .on_click(move |_, window, cx| open(whole.clone(), name.clone(), window, cx))
        }
    }
}

/// Shows a picture over the window, as large as it is or as there is room.
fn open(picture: Picture, name: String, window: &mut Window, cx: &mut App) {
    let drawn = cx.background_spawn(async move { drawing(&picture, u32::MAX) });
    let show = async move |cx: &mut AsyncWindowContext| {
        // It has been drawn small, so this goes well.
        let Ok(drawing) = drawn.await else { return };
        let dialog = move |dialog: Dialog, window: &mut Window, _: &mut App| {
            let size = drawing
                .size(0)
                .map(|side| side.0 as f32 / window.scale_factor());
            let room = window.viewport_size().map(|side| f32::from(side) * COVERS);
            let fits = (room.width / size.width)
                .min(room.height / size.height)
                .min(1.);
            let size = size.map(|side| px(side * fits));
            let whole = div()
                .id("whole picture")
                .role(Role::Image)
                .aria_label(name.clone())
                .test_support()
                .w(size.width)
                .h(size.height)
                .on_click(|_, window, cx| window.close_dialog(cx))
                .child(img(drawing.clone()).size_full().rounded(radius::PANE));
            dialog
                .close_button(false)
                .centered()
                .w(size.width)
                .p_0()
                .child(whole)
        };
        cx.update(|window, cx| window.open_dialog(cx, dialog)).ok();
    };
    window.spawn(cx, show).detach();
}

/// Decodes a picture, so that it is at most so many pixels wide and high. This takes a moment.
fn drawing(picture: &Picture, side: u32) -> ImageResult<Arc<RenderImage>> {
    let image = image::load_from_memory(picture.content())?;
    let image = match image.width().max(image.height()) > side {
        true => image.thumbnail(side, side),
        false => image,
    };
    let mut pixels = image.into_rgba8();
    // Blue comes first here.
    pixels.pixels_mut().for_each(|pixel| pixel.0.swap(0, 2));
    Ok(Arc::new(RenderImage::new(vec![Frame::new(pixels)])))
}
