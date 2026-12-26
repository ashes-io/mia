//! Where the user writes what somebody is to hear, and adds pictures to it.

use std::{collections::HashSet, path::PathBuf, rc::Rc};

use gpui_kit::{
    component::{
        Sizable as _, StyledExt as _,
        input::{InputEvent, Textarea, TextareaState},
    },
    prelude::*,
    *,
};
use mia_domain::{PictureId, Refused, Words};

use crate::{
    ActiveLanguage as _, ActivePalette as _, Host, Icon,
    album::{Album, Thing, in_words, small_picture},
    main_icon_button, pt,
};

/// How high the pictures are that go with the words.
const PICTURE: Rems = pt(60.);

/// What the user is about to say. Whoever has one draws the card around it, and sends the words.
pub struct WordsField {
    text: Entity<TextareaState>,
    album: Entity<Album>,
    /// What is to be shown with the words.
    pictures: Vec<PictureId>,
    /// Those of them that are still being read or kept.
    coming: HashSet<PictureId>,
    /// Files from this machine that are still being sent to the service.
    coming_files: HashSet<u64>,
    next_file: u64,
    /// It goes once the last picture or file is there. If this is true, at once.
    goes: Option<bool>,
}

/// What happens in a [`WordsField`].
pub enum Wrote {
    /// The user has changed something.
    Change,
    /// All that is in it is to go. `at_once` does not wait for the end of a turn.
    Go { at_once: bool },
    /// This cannot be shown.
    Refused(Refused),
}

impl EventEmitter<Wrote> for WordsField {}

impl WordsField {
    /// It shows so many lines before it scrolls.
    pub fn new(
        lines: usize,
        words: Words,
        album: &Entity<Album>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(album, |_, _, cx| cx.notify()).detach();
        let Words { text, pictures, .. } = words;
        let text = cx.new(|cx| {
            let end = text.len();
            let mut state = TextareaState::new(window, cx)
                .auto_grow(1, lines)
                .submit_on_enter(true)
                .default_value(text);
            state.set_selected_range(end..end, cx);
            state
        });
        cx.subscribe(&text, |this, _, event, cx| match event {
            InputEvent::Change => this.changed(cx),
            InputEvent::PressEnter {
                shift: false,
                secondary,
            } => this.go(*secondary, cx),
            _ => {}
        })
        .detach();
        Self {
            text,
            album: album.clone(),
            pictures,
            coming: HashSet::new(),
            coming_files: HashSet::new(),
            next_file: 0,
            goes: None,
        }
    }

    /// One for words that belong to no session yet. The empty field says what it is for.
    pub fn empty(
        lines: usize,
        invitation: impl Into<SharedString>,
        host: &Rc<dyn Host>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let album = cx.new(|_| Album::new(None, host.clone()));
        let field = Self::new(lines, Words::default(), &album, window, cx);
        field.invite(invitation.into(), window, cx);
        field
    }

    /// Like [`Self::empty`], following changes of the window's language.
    pub fn with_hint(
        lines: usize,
        words: fn(crate::Language) -> &'static str,
        host: &Rc<dyn Host>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let album = cx.new(|_| Album::new(None, host.clone()));
        let field = Self::new(lines, Words::default(), &album, window, cx);
        crate::hint(&field.text, words, window, cx);
        field
    }

    /// What is in it, without the pictures that are not there yet.
    pub fn words(&self, cx: &App) -> Words {
        let is_there = |picture: &PictureId| !self.coming.contains(picture);
        Words {
            text: self.text.read(cx).value().into(),
            pictures: self.pictures.iter().copied().filter(is_there).collect(),
            ..Words::default()
        }
    }

    /// The same, without blanks around the text.
    pub fn said(&self, cx: &App) -> Words {
        let words = self.words(cx);
        let text = words.text.trim().to_owned();
        Words { text, ..words }
    }

    pub fn is_empty(&self, cx: &App) -> bool {
        self.text.read(cx).value().trim().is_empty()
            && self.pictures.is_empty()
            && self.coming_files.is_empty()
    }

    /// Whether a picture or file is still being read or kept.
    pub fn is_waiting(&self) -> bool {
        !self.coming.is_empty() || !self.coming_files.is_empty()
    }

    /// The user wants it to go, which it does as soon as the last picture is there.
    pub fn go(&mut self, at_once: bool, cx: &mut Context<Self>) {
        if self.is_empty(cx) {
        } else if self.is_waiting() {
            self.goes = Some(at_once);
        } else {
            cx.emit(Wrote::Go { at_once });
        }
    }

    /// Replaces all that is in it.
    pub fn write(&mut self, words: Words, window: &mut Window, cx: &mut Context<Self>) {
        self.pictures = words.pictures;
        self.coming.clear();
        self.coming_files.clear();
        self.goes = None;
        self.set_text(words.text, window, cx);
        cx.notify();
    }

    /// Puts something that was sent into the field again, before what is there by now.
    pub fn put_back(&mut self, words: Words, window: &mut Window, cx: &mut Context<Self>) {
        let Words {
            mut text, pictures, ..
        } = words;
        let now = self.text.read(cx).value();
        if !now.trim().is_empty() {
            if !text.is_empty() {
                text.push('\n');
            }
            text += &now;
        }
        self.pictures.splice(0..0, pictures);
        self.rewrite(text, window, cx);
    }

    /// Puts what somebody has said below the user's own words, for an answer to it.
    pub fn quote(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let quoted = text.trim().lines().map(|line| format!("> {line}\n"));
        let quoted: String = quoted.collect();
        let now = self.text.read(cx).value();
        let text = match now.trim_end() {
            "" => format!("{quoted}\n"),
            now => format!("{now}\n\n{quoted}\n"),
        };
        self.rewrite(text, window, cx);
    }

    /// Lets the user go on from this text.
    fn rewrite(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.set_text(text, window, cx);
        self.text.update(cx, |text, cx| text.focus(window, cx));
        self.changed(cx);
    }

    fn set_text(&self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        let end = text.len();
        self.text.update(cx, |state, cx| {
            state.set_value(text, window, cx);
            state.set_selected_range(end..end, cx);
        });
    }

    /// Says in the empty field what it is for.
    pub fn invite(&self, words: SharedString, window: &mut Window, cx: &mut App) {
        self.text
            .update(cx, |text, cx| text.set_placeholder(words, window, cx));
    }

    /// Adds pictures to what is written, and the paths of other files. An agent can read them
    /// there; when the service runs on another computer, their content goes over first.
    pub fn add(&mut self, things: Vec<Thing>, window: &mut Window, cx: &mut Context<Self>) {
        let is_here = self.album.read(cx).is_here();
        let mut names = String::new();
        let mut remote_files = Vec::new();
        for thing in things {
            match thing.other_file() {
                Some(file) if is_here => names += &in_words(file),
                Some(file) => remote_files.push(file.to_path_buf()),
                None => self.show(thing, cx),
            }
        }
        self.insert_names(names, window, cx);
        for file in remote_files {
            self.upload_file(file, window, cx);
        }
    }

    fn insert_names(&self, mut names: String, window: &mut Window, cx: &mut Context<Self>) {
        self.text.update(cx, |text, cx| {
            text.focus(window, cx);
            if names.is_empty() {
                return;
            }
            let value = text.value();
            if value[..text.cursor()].ends_with(|char: char| !char.is_whitespace()) {
                names.insert(0, ' ');
            }
            text.replace(names, window, cx);
        });
    }

    fn upload_file(&mut self, file: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.next_file;
        self.next_file += 1;
        self.coming_files.insert(id);
        let staged = self.album.read(cx).stage_file(file, cx);
        self.changed(cx);
        cx.spawn_in(window, async move |this, cx| {
            let outcome = staged.await;
            this.update_in(cx, |this, window, cx| {
                this.file_came(id, outcome, window, cx);
            })
            .ok();
        })
        .detach();
    }

    fn file_came(
        &mut self,
        id: u64,
        outcome: Result<PathBuf, Refused>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.coming_files.remove(&id) {
            return;
        }
        match outcome {
            Ok(remote_path) => {
                self.insert_names(in_words(&remote_path), window, cx);
                self.changed(cx);
                if !self.is_waiting()
                    && let Some(at_once) = self.goes.take()
                {
                    self.go(at_once, cx);
                }
            }
            Err(refused) => {
                self.goes = None;
                self.changed(cx);
                cx.emit(Wrote::Refused(refused));
            }
        }
    }

    /// Lets the user choose files to add.
    pub fn add_files(&self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: true,
            multiple: true,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(files))) = chosen.await {
                let files = files.into_iter().map(Thing::File).collect();
                this.update_in(cx, |this, window, cx| this.add(files, window, cx))
                    .ok();
            }
        })
        .detach();
    }

    fn show(&mut self, picture: Thing, cx: &mut Context<Self>) {
        let (id, kept) = self.album.update(cx, |album, cx| album.add(picture, cx));
        self.pictures.push(id);
        self.coming.insert(id);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let kept = kept.await;
            this.update(cx, |this, cx| this.has_come(id, kept, cx)).ok();
        })
        .detach();
    }

    /// The picture is kept, or cannot be.
    fn has_come(&mut self, id: PictureId, kept: Result<(), Refused>, cx: &mut Context<Self>) {
        // The user may have taken it back meanwhile.
        if !self.coming.remove(&id) {
            return;
        }
        if let Err(refused) = kept {
            self.take_back(id, cx);
            cx.emit(Wrote::Refused(refused));
            return;
        }
        self.changed(cx);
        if !self.is_waiting()
            && let Some(at_once) = self.goes.take()
        {
            self.go(at_once, cx);
        }
    }

    fn take_back(&mut self, picture: PictureId, cx: &mut Context<Self>) {
        self.pictures.retain(|it| *it != picture);
        self.coming.remove(&picture);
        self.goes = None;
        self.changed(cx);
    }

    fn changed(&self, cx: &mut Context<Self>) {
        cx.emit(Wrote::Change);
        cx.notify();
    }

    /// Where the user writes. It also takes a paste that is no text.
    pub fn text(this: &Entity<Self>, cx: &App) -> Textarea {
        let field = this.downgrade();
        Textarea::new(&this.read(cx).text).on_paste(move |item, window, cx| {
            let things = Thing::pasted(item);
            let has_things = !things.is_empty();
            if has_things {
                let add = |field: &mut Self, cx: &mut Context<Self>| field.add(things, window, cx);
                field.update(cx, add).ok();
            }
            has_things
        })
    }

    /// The pictures, each with a way to take it back.
    pub fn pictures(this: &Entity<Self>, cx: &mut App) -> Option<Div> {
        let field = this.read(cx);
        let (album, ids) = (field.album.clone(), field.pictures.clone());
        if ids.is_empty() {
            return None;
        }
        let l = cx.language();
        let mut pictures = Vec::new();
        for (nth, id) in (1..).zip(ids) {
            let size = pt(16.);
            let field = this.clone();
            let take_back = l.take_picture_back(nth);
            let take_back = main_icon_button("take back", Icon::Close.regular(), take_back);
            let take_back = Styled::rounded(take_back.xsmall().size(size), size / 2.).on_click(
                move |_, window, cx| {
                    field.update(cx, |field, cx| {
                        field.take_back(id, cx);
                        field.text.update(cx, |text, cx| text.focus(window, cx));
                    });
                },
            );
            let picture = small_picture(&album, id, nth, PICTURE, cx);
            // The ring sets it apart from a picture of its own colour.
            let corner = div().absolute().top(pt(2.)).right(pt(2.));
            let corner = corner.p(pt(1.5)).rounded_full().bg(cx.palette().card);
            let picture = div()
                .id(ElementId::Uuid(id.into()))
                .relative()
                .flex_none()
                .child(picture)
                // A click there is none on the picture.
                .child(corner.occlude().child(take_back));
            pictures.push(picture);
        }
        let pictures = div().h_flex().flex_wrap().gap(pt(8.)).children(pictures);
        Some(pictures)
    }
}

impl Focusable for WordsField {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.text.focus_handle(cx)
    }
}
