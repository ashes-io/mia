//! Where the user writes what somebody is to hear, and adds pictures to it.

use std::{cell::Cell, collections::HashSet, path::PathBuf, rc::Rc};

use gpui_kit::{
    component::{
        Sizable as _, StyledExt as _,
        input::{
            Enter, Escape, IndentInline, InputEvent, MoveDown, MoveUp, Textarea, TextareaState,
        },
    },
    prelude::*,
    *,
};
use mia_domain::{AgentCommand, BuiltIn, Capabilities, PictureId, Prefix, Refused, Words};

use crate::{
    ActiveLanguage as _, ActivePalette as _, Host, Icon, Measures as _, Surfaces as _,
    album::{Album, Thing, in_words, small_picture},
    completion::{
        Begun, MentionCandidate, Offer, Sources, is_behind, matching, matching_files,
        rank_of_command, rank_of_somebody, with_folders,
    },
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
    commands: Vec<AgentCommand>,
    marks_files: bool,
    runs_commands: bool,
    sources: Sources,
    /// The files of the project, for as long as one is being named.
    files: Vec<String>,
    /// Where that began. The task gets the files.
    names_file: Option<(usize, Task<()>)>,
    /// Which line of what is offered the keys are at.
    selected: usize,
    /// What the user does not want completed, however they go on with it.
    closed: Option<Begun>,
    /// That of what is offered.
    scroll: ScrollHandle,
    field_bounds: Rc<Cell<Bounds<Pixels>>>,
}

/// What happens in a [`WordsField`].
pub enum Wrote {
    /// The user has changed something.
    Change,
    /// All that is in it is to go. `at_once` does not wait for the end of a turn.
    Go { at_once: bool },
    /// It holds a command that is no matter for the agent, but for mia.
    Wants(BuiltIn),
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
            InputEvent::Change => this.on_text_changed(cx),
            InputEvent::Blur => {
                this.selected = 0;
                cx.notify();
            }
            InputEvent::PressEnter {
                shift: false,
                secondary,
            } => this.go(*secondary, cx),
            _ => {}
        })
        .detach();
        // The user has written that some other day.
        let closed = Begun::in_field(text.read(cx));
        Self {
            text,
            album: album.clone(),
            pictures,
            coming: HashSet::new(),
            coming_files: HashSet::new(),
            next_file: 0,
            goes: None,
            commands: Vec::new(),
            marks_files: false,
            runs_commands: false,
            sources: Sources::default(),
            files: Vec::new(),
            names_file: None,
            selected: 0,
            closed,
            scroll: ScrollHandle::new(),
            field_bounds: Rc::default(),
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

    /// Offers these names after `@`.
    pub fn set_mentions(&mut self, mentions: impl Fn(&App) -> Vec<MentionCandidate> + 'static) {
        self.sources.mentions = Some(Rc::new(mentions));
    }

    /// Offers these files after `@`, below the names.
    pub fn set_files(&mut self, files: impl Fn(&mut App) -> Task<Vec<String>> + 'static) {
        self.sources.files = Some(Rc::new(files));
    }

    /// Has the user write as in the own interface of the agent that gets the words: it offers
    /// these commands, and no others.
    pub fn write_to(&mut self, commands: Vec<AgentCommand>, agent: Option<&Capabilities>) {
        self.commands = commands;
        self.marks_files = agent.is_some_and(|it| it.marks_files);
        self.runs_commands = agent.is_some_and(|it| it.runs_commands);
    }

    /// Whether the user is offered something for the word at the cursor.
    pub fn is_offering(&self, window: &Window, cx: &App) -> bool {
        self.text.focus_handle(cx).is_focused(window) && self.offers(cx).is_some()
    }

    /// What is in it, without the pictures that are not there yet.
    pub fn words(&self, cx: &App) -> Words {
        let is_there = |picture: &PictureId| !self.coming.contains(picture);
        Words {
            text: self.text.read(cx).value().into(),
            pictures: self.pictures.iter().copied().filter(is_there).collect(),
            for_shell: self.is_for_shell(cx),
            ..Words::default()
        }
    }

    fn is_for_shell(&self, cx: &App) -> bool {
        let text = self.text.read(cx).value();
        self.runs_commands && self.pictures.is_empty() && text.starts_with('!')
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
        if let Some(built_in) = self.wanted(cx) {
            cx.emit(Wrote::Wants(built_in));
        } else if self.is_empty(cx) {
        } else if self.is_waiting() {
            self.goes = Some(at_once);
        } else {
            cx.emit(Wrote::Go { at_once });
        }
    }

    /// What mia is to do by the command in it, if that is one of mia's.
    fn wanted(&self, cx: &App) -> Option<BuiltIn> {
        let text = self.text.read(cx).value();
        let (name, _) = AgentCommand::read(&text)?;
        let command = self.commands.iter().find(|it| it.name == name)?;
        command.built_in.filter(|built_in| built_in.is_mias())
    }

    /// Replaces all that is in it.
    pub fn write(&mut self, words: Words, window: &mut Window, cx: &mut Context<Self>) {
        self.pictures = words.pictures;
        self.coming.clear();
        self.coming_files.clear();
        self.goes = None;
        self.selected = 0;
        self.closed = None;
        self.set_text(words.text, window, cx);
        cx.notify();
    }

    /// Removes specific staged pictures if they are still present.
    pub fn remove_pictures(&mut self, ids: &HashSet<PictureId>, cx: &mut Context<Self>) {
        let before = self.pictures.len();
        self.pictures.retain(|id| !ids.contains(id));
        for id in ids {
            self.coming.remove(id);
        }
        if self.pictures.len() != before {
            self.goes = None;
            self.changed(cx);
        }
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

    fn on_text_changed(&mut self, cx: &mut Context<Self>) {
        self.selected = 0;
        let begun = Begun::in_field(self.text.read(cx));
        self.closed
            .take_if(|closed| !begun.as_ref().is_some_and(|it| it.goes_on_from(closed)));
        self.look_for_files(begun.filter(|begun| begun.prefix == Prefix::At), cx);
        self.changed(cx);
    }

    /// Has the files there when the user names one. Each time they are asked for again, because an
    /// agent makes new ones.
    fn look_for_files(&mut self, named: Option<Begun>, cx: &mut Context<Self>) {
        let start = named.map(|begun| begun.range.start);
        if start == self.names_file.as_ref().map(|(start, _)| *start) {
            return;
        }
        self.files.clear();
        self.names_file = None;
        let (Some(start), Some(files)) = (start, self.sources.files.clone()) else {
            return;
        };
        let files = files(cx);
        let task = cx.spawn(async move |field, cx| {
            let files = files.await;
            let show = |field: &mut Self, cx: &mut Context<Self>| {
                field.files = with_folders(files);
                cx.notify();
            };
            field.update(cx, show).ok();
        });
        self.names_file = Some((start, task));
    }

    fn changed(&self, cx: &mut Context<Self>) {
        cx.emit(Wrote::Change);
        cx.notify();
    }

    /// What can complete the word at the cursor, if there is anything.
    fn offers(&self, cx: &App) -> Option<(Begun, Vec<Offer>)> {
        let begun = Begun::in_field(self.text.read(cx))?;
        if self.closed.is_some() || self.is_for_shell(cx) {
            return None;
        }
        let word = &begun.word;
        let commands = self
            .commands
            .iter()
            .filter(|it| is_behind(it, begun.prefix));
        let commands = matching(commands, word, |it, word| rank_of_command(it, word));
        let l = cx.language();
        let commands = commands.into_iter().cloned().map(|mut command| {
            if let Some(built_in) = command.built_in {
                command.description = l.built_in(built_in).into();
            }
            Offer::Command(command)
        });
        let offers: Vec<_> = match begun.prefix {
            Prefix::Slash | Prefix::Dollar => commands.collect(),
            Prefix::At => {
                let mentions = self.sources.mentions.as_ref().map(|mentions| mentions(cx));
                let mentions = matching(mentions.unwrap_or_default(), word, rank_of_somebody);
                let mentions = mentions.into_iter().map(Offer::Somebody);
                let files = matching_files(&self.files, word).into_iter();
                mentions
                    .chain(commands)
                    .chain(files.map(Offer::File))
                    .collect()
            }
        };
        (!offers.is_empty()).then_some((begun, offers))
    }

    /// Whether what the keys are at stands there already.
    fn is_complete(&self, cx: &App) -> bool {
        self.offers(cx).is_some_and(|(begun, offers)| {
            let offer = &offers[self.selected.min(offers.len() - 1)];
            let written = offer.written(self.marks_files);
            self.text.read(cx).value()[begun.range] == *written.trim_end()
        })
    }

    fn step(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some((_, offers)) = self.offers(cx) else {
            return;
        };
        let count = offers.len();
        let now = self.selected.min(count - 1);
        self.selected = (now + count).saturating_add_signed(delta) % count;
        self.scroll.scroll_to_item(self.selected);
        cx.notify();
    }

    fn close_offers(&mut self, cx: &mut Context<Self>) {
        if let Some((begun, _)) = self.offers(cx) {
            self.closed = Some(begun);
            self.selected = 0;
            cx.notify();
        }
    }

    /// Writes the offer with this number, or else the one that the keys are at.
    fn accept(&mut self, nth: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let Some((begun, offers)) = self.offers(cx) else {
            return;
        };
        let nth = nth.unwrap_or(self.selected).min(offers.len() - 1);
        let written = offers[nth].written(self.marks_files);
        self.closed = None;
        self.selected = 0;
        self.text.update(cx, |state, cx| {
            let cursor = begun.range.end;
            let blank = state.value()[cursor..].chars().next();
            let blank = blank.filter(|char| char.is_whitespace());
            state.set_selected_range(begun.range, cx);
            // The blank that is there already will do.
            let word = match blank {
                Some(_) => written.trim_end(),
                None => &written,
            };
            state.replace(word.to_owned(), window, cx);
            if let Some(blank) = blank {
                let next = state.cursor() + blank.len_utf8();
                state.set_selected_range(next..next, cx);
            }
            state.focus(window, cx);
        });
        if self.wanted(cx).is_some() {
            self.go(false, cx);
        }
        cx.notify();
    }

    /// Where the user writes. It also takes a paste that is no text, and offers what can
    /// complete the word at the cursor.
    pub fn text(this: &Entity<Self>, cx: &App) -> WordsText {
        let weak = this.downgrade();
        let textarea = Textarea::new(&this.read(cx).text).on_paste(move |item, window, cx| {
            let things = Thing::pasted(item);
            let has_things = !things.is_empty();
            if has_things {
                let add = |field: &mut Self, cx: &mut Context<Self>| field.add(things, window, cx);
                weak.update(cx, add).ok();
            }
            has_things
        });
        WordsText {
            field: this.clone(),
            textarea,
            disabled: false,
        }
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

/// The editable text element of a [`WordsField`], with what is offered for the word at the cursor.
#[derive(IntoElement)]
pub struct WordsText {
    field: Entity<WordsField>,
    textarea: Textarea,
    disabled: bool,
}

impl WordsText {
    pub fn appearance(mut self, appearance: bool) -> Self {
        self.textarea = self.textarea.appearance(appearance);
        self
    }

    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.textarea = self.textarea.aria_label(label);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self.textarea = self.textarea.disabled(disabled);
        self
    }
}

impl Styled for WordsText {
    fn style(&mut self) -> &mut StyleRefinement {
        self.textarea.style()
    }
}

impl RenderOnce for WordsText {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            field,
            textarea,
            disabled,
        } = self;
        let is_focused = !disabled && field.focus_handle(cx).is_focused(window);
        let offers = is_focused.then(|| field.read(cx).offers(cx)).flatten();

        let popup = offers.map(|(begun, offers)| {
            let l = cx.language();
            let state = field.read(cx);
            let start = begun.range.start;
            let anchor_bounds = state
                .text
                .read(cx)
                .range_to_bounds(&(start..start))
                .filter(|bounds| bounds.size.height > px(0.))
                .unwrap_or_else(|| state.field_bounds.get());
            // A line that is cut in half says that there are more.
            let height = pt((offers.len() as f32 * 30. + 6.).min(228.));
            let room = cx.pixels(height);
            let y = if anchor_bounds.top() >= room + px(12.) {
                anchor_bounds.top() - room - px(4.)
            } else {
                anchor_bounds.bottom() + px(4.)
            };
            let origin = point(anchor_bounds.left(), y);
            let name = match begun.prefix {
                Prefix::At => l.mention_someone(),
                Prefix::Slash | Prefix::Dollar => l.commands_of_the_agent(),
            };
            let has_commands = offers.iter().any(|it| matches!(it, Offer::Command(_)));
            let width = if has_commands { 520. } else { 340. };

            let selected = state.selected.min(offers.len() - 1);
            let lines = offers.iter().enumerate().map(|(nth, offer)| {
                let field = field.clone();
                let accept = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    field.update(cx, |field, cx| field.accept(Some(nth), window, cx));
                };
                offer.line(nth, nth == selected, cx).on_click(accept)
            });

            let field_for_outside = field.clone();
            let menu = div()
                .id("completions")
                .role(Role::ListBox)
                .aria_label(name)
                .test_support()
                .occlude()
                .v_flex()
                .min_w(pt(200.))
                .max_w(pt(width))
                .max_h(height)
                .overflow_y_scroll()
                .track_scroll(&state.scroll)
                .p(pt(4.))
                .gap(pt(2.))
                .floating(cx)
                .capture_any_mouse_down(|_, window, _| window.prevent_default())
                .on_mouse_down_out(move |event: &MouseDownEvent, _, cx| {
                    field_for_outside.update(cx, |field, cx| {
                        if !field.field_bounds.get().contains(&event.position) {
                            field.close_offers(cx);
                        }
                    });
                })
                .children(lines);

            deferred(anchored().position(origin).snap_to_window().child(menu)).with_priority(2)
        });

        let bounds_cell = field.read(cx).field_bounds.clone();
        div()
            .w_full()
            .on_children_prepainted(move |parts, _, _| {
                if let Some(&bounds) = parts.first() {
                    bounds_cell.set(bounds);
                }
            })
            .capture_action({
                let field = field.clone();
                move |_: &MoveDown, window: &mut Window, cx: &mut App| {
                    if !disabled && field.read(cx).is_offering(window, cx) {
                        field.update(cx, |field, cx| {
                            field.step(1, cx);
                        });
                        cx.stop_propagation();
                    }
                }
            })
            .capture_action({
                let field = field.clone();
                move |_: &MoveUp, window: &mut Window, cx: &mut App| {
                    if !disabled && field.read(cx).is_offering(window, cx) {
                        field.update(cx, |field, cx| {
                            field.step(-1, cx);
                        });
                        cx.stop_propagation();
                    }
                }
            })
            .capture_action({
                let field = field.clone();
                move |_: &Escape, window: &mut Window, cx: &mut App| {
                    if !disabled && field.read(cx).is_offering(window, cx) {
                        field.update(cx, |field, cx| {
                            field.close_offers(cx);
                        });
                        cx.stop_propagation();
                    }
                }
            })
            .capture_action({
                let field = field.clone();
                move |enter: &Enter, window: &mut Window, cx: &mut App| {
                    if !disabled
                        && !enter.shift
                        && !enter.secondary
                        && field.read(cx).is_offering(window, cx)
                        && !field.read(cx).is_complete(cx)
                    {
                        field.update(cx, |field, cx| {
                            field.accept(None, window, cx);
                        });
                        cx.stop_propagation();
                    }
                }
            })
            .capture_action({
                let field = field.clone();
                move |_: &IndentInline, window: &mut Window, cx: &mut App| {
                    if !disabled && field.read(cx).is_offering(window, cx) {
                        field.update(cx, |field, cx| {
                            field.accept(None, window, cx);
                        });
                        cx.stop_propagation();
                    }
                }
            })
            .capture_key_down({
                let field = field;
                move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                    if disabled || !field.read(cx).is_offering(window, cx) {
                        return;
                    }
                    let mods = event.keystroke.modifiers;
                    if mods.control || mods.alt || mods.platform || mods.shift {
                        return;
                    }
                    match event.keystroke.key.as_str() {
                        "escape" => {
                            field.update(cx, |field, cx| {
                                field.close_offers(cx);
                            });
                            cx.stop_propagation();
                        }
                        "tab" => {
                            field.update(cx, |field, cx| {
                                field.accept(None, window, cx);
                            });
                            cx.stop_propagation();
                        }
                        _ => {}
                    }
                }
            })
            .child(textarea)
            .children(popup)
    }
}

impl Focusable for WordsField {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.text.focus_handle(cx)
    }
}
