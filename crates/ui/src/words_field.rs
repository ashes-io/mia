//! Where the user writes what somebody is to hear, and adds pictures to it.

use std::{cell::Cell, collections::HashSet, path::PathBuf, rc::Rc};

use gpui_kit::{
    base,
    component::{
        Sizable as _, StyledExt as _,
        input::{
            Enter, Escape, IndentInline, InputEvent, MoveDown, MoveUp, Textarea, TextareaState,
        },
    },
    prelude::*,
    *,
};
use mia_domain::{PictureId, Portrait, Refused, Words};

use crate::{
    ActiveLanguage as _, ActivePalette as _, Host, Icon, Measures as _, STRONG, Surfaces as _,
    TextSize as _,
    album::{Album, Thing, in_words, small_picture},
    conversation::protected_ranges,
    main_icon_button, portrait, pt, radius,
};

/// How high the pictures are that go with the words.
const PICTURE: Rems = pt(60.);

/// One name that `@` can complete in a [`WordsField`].
#[derive(Clone, Debug, PartialEq)]
pub struct MentionCandidate {
    /// Text inserted after `@`.
    pub handle: String,
    /// Primary label shown in the completion list.
    pub label: String,
    /// Optional position, duty, or owner shown beside the label.
    pub detail: Option<String>,
    /// Optional portrait shown before the label.
    pub portrait: Option<Portrait>,
}

type MentionSource = Rc<dyn Fn(&App) -> Vec<MentionCandidate>>;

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
    mentions: Option<MentionSource>,
    selected_mention: usize,
    dismissed_mention_at: Option<usize>,
    field_bounds: Rc<Cell<Bounds<Pixels>>>,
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
            InputEvent::Change => this.on_text_changed(cx),
            InputEvent::Blur => {
                this.selected_mention = 0;
                cx.notify();
            }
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
            mentions: None,
            selected_mention: 0,
            dismissed_mention_at: None,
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

    /// Supplies `@`-mention candidates whenever the user types `@` in this field.
    pub fn set_mentions(&mut self, mentions: impl Fn(&App) -> Vec<MentionCandidate> + 'static) {
        self.mentions = Some(Rc::new(mentions));
    }

    /// Whether the `@`-mention completion list is currently open for this field.
    pub fn has_mentions_open(&self, window: &Window, cx: &App) -> bool {
        self.text.focus_handle(cx).is_focused(window) && self.matching_mentions(cx).is_some()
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
        self.selected_mention = 0;
        self.dismissed_mention_at = None;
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
        self.selected_mention = 0;
        if let Some(dismissed) = self.dismissed_mention_at {
            let state = self.text.read(cx);
            let value = state.value();
            let cursor = state.cursor();
            let still_same_at = cursor > dismissed
                && value.as_bytes().get(dismissed) == Some(&b'@')
                && !value[dismissed..cursor.min(value.len())].contains('\n');
            if !still_same_at {
                self.dismissed_mention_at = None;
            }
        }
        self.changed(cx);
    }

    fn changed(&self, cx: &mut Context<Self>) {
        cx.emit(Wrote::Change);
        cx.notify();
    }

    fn active_mention_query(&self, cx: &App) -> Option<(usize, usize, String)> {
        self.mentions.as_ref()?;
        let state = self.text.read(cx);
        if !state.is_editable() || state.is_composing() || !state.selected_range().is_empty() {
            return None;
        }
        let value = state.value();
        let text = value.as_str();
        let cursor = state.cursor();
        if cursor > text.len() || !text.is_char_boundary(cursor) {
            return None;
        }
        let protected = protected_ranges(text);
        if protected
            .iter()
            .any(|range| range.start < cursor && cursor <= range.end)
        {
            return None;
        }
        let line_start = text[..cursor].rfind('\n').map_or(0, |idx| idx + 1);
        let in_unclosed_fence = text[..line_start]
            .lines()
            .filter(|line| {
                let trimmed = line.trim_start();
                trimmed.starts_with("```") || trimmed.starts_with("~~~")
            })
            .count()
            % 2
            == 1;
        if in_unclosed_fence {
            return None;
        }
        let at = line_start + text[line_start..cursor].rfind('@')?;
        if protected.iter().any(|range| range.contains(&at)) {
            return None;
        }
        if text[line_start..at].chars().filter(|&ch| ch == '`').count() % 2 == 1 {
            return None;
        }
        let prev = text[..at].chars().next_back();
        if prev.is_some_and(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '@') {
            return None;
        }
        if self.dismissed_mention_at == Some(at) {
            return None;
        }
        let prefix = &text[at + 1..cursor];
        if prefix.starts_with(char::is_whitespace) || prefix.contains(['\n', '\r', '\t']) {
            return None;
        }
        Some((at, cursor, prefix.to_owned()))
    }

    fn matching_mentions(&self, cx: &App) -> Option<(usize, usize, Vec<MentionCandidate>)> {
        let (at, cursor, prefix) = self.active_mention_query(cx)?;
        let source = self.mentions.as_ref()?;
        let candidates = source(cx);
        let matched = filter_mentions(candidates, &prefix);
        (!matched.is_empty()).then_some((at, cursor, matched))
    }

    fn step_mention(&mut self, delta: isize, cx: &mut Context<Self>) -> bool {
        let Some((_, _, candidates)) = self.matching_mentions(cx) else {
            return false;
        };
        let len = candidates.len() as isize;
        let current = (self.selected_mention.min(candidates.len() - 1)) as isize;
        self.selected_mention = (current + delta).rem_euclid(len) as usize;
        cx.notify();
        true
    }

    fn dismiss_mentions(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((at, _, _)) = self.matching_mentions(cx) else {
            return false;
        };
        self.dismissed_mention_at = Some(at);
        self.selected_mention = 0;
        cx.notify();
        true
    }

    fn accept_mention(
        &mut self,
        index: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((at, cursor, candidates)) = self.matching_mentions(cx) else {
            return false;
        };
        let chosen = index
            .unwrap_or(self.selected_mention)
            .min(candidates.len() - 1);
        let handle = candidates[chosen].handle.clone();
        self.dismissed_mention_at = None;
        self.selected_mention = 0;
        self.text.update(cx, |state, cx| {
            let value = state.value();
            let needs_space = !value[cursor..].starts_with(char::is_whitespace);
            let replacement = match needs_space {
                true => format!("@{handle} "),
                false => format!("@{handle}"),
            };
            state.set_selected_range(at..cursor, cx);
            state.replace(replacement, window, cx);
            if !needs_space {
                let next = state.cursor() + 1;
                if next <= state.value().len() && state.value().is_char_boundary(next) {
                    state.set_selected_range(next..next, cx);
                }
            }
            state.focus(window, cx);
        });
        cx.notify();
        true
    }

    /// Where the user writes. It also takes a paste that is no text, and offers `@` completions
    /// when candidates have been set on the field.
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

/// The editable text element of a [`WordsField`], carrying its `@`-mention completion popover.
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
        let open_mentions = is_focused
            .then(|| field.read(cx).matching_mentions(cx))
            .flatten();

        let popup = open_mentions.map(|(at, _, candidates)| {
            let p = cx.palette();
            let l = cx.language();
            let state = field.read(cx);
            let selected = state.selected_mention.min(candidates.len() - 1);
            let anchor_bounds = state
                .text
                .read(cx)
                .range_to_bounds(&(at..at))
                .filter(|bounds| bounds.size.height > px(0.))
                .unwrap_or_else(|| state.field_bounds.get());
            let visible_rows = candidates.len().min(7) as f32;
            let estimated_h = cx.pixels(pt(visible_rows * 28.
                + (visible_rows - 1.).max(0.) * 2.
                + 8.));
            let y = if anchor_bounds.top() >= estimated_h + px(12.) {
                anchor_bounds.top() - estimated_h - px(4.)
            } else {
                anchor_bounds.bottom() + px(4.)
            };
            let origin = point(anchor_bounds.left(), y);

            let rows = candidates.into_iter().enumerate().map(|(idx, candidate)| {
                let is_selected = idx == selected;
                let spoken = match &candidate.detail {
                    Some(detail) => format!("{} ({detail})", candidate.label),
                    None => candidate.label.clone(),
                };
                let picture = match candidate.portrait {
                    Some(whose) => portrait(whose, pt(18.)).into_any_element(),
                    None => div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(pt(18.))
                        .rounded(pt(18.) * 0.24)
                        .bg(p.quiet)
                        .child(Icon::People.regular().size(pt(12.)).text_color(p.soft))
                        .into_any_element(),
                };
                let field = field.clone();
                base::Button::new(("mention-option", idx))
                    .role(Role::ListBoxOption)
                    .accessibility_label(spoken)
                    .aria_selected(is_selected)
                    .on_click(move |_, window, cx| {
                        field.update(cx, |field, cx| {
                            field.accept_mention(Some(idx), window, cx);
                        });
                    })
                    .w_full()
                    .justify_start()
                    .h(pt(28.))
                    .px(pt(8.))
                    .gap(pt(8.))
                    .rounded(radius::CONTROL)
                    .when(is_selected, |row| row.bg(p.hover))
                    .hover(|row| row.bg(p.hover))
                    .child(picture)
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .list()
                            .font_weight(STRONG)
                            .text_color(p.ink)
                            .child(candidate.label),
                    )
                    .children(candidate.detail.map(|detail| {
                        div()
                            .ml_auto()
                            .min_w_0()
                            .max_w(pt(120.))
                            .truncate()
                            .second()
                            .text_color(p.faint)
                            .child(detail)
                    }))
            });

            let field_for_outside = field.clone();
            let menu = div()
                .id("mentions")
                .role(Role::ListBox)
                .aria_label(l.mention_someone())
                .test_support()
                .occlude()
                .v_flex()
                .min_w(pt(200.))
                .max_w(pt(300.))
                .max_h(pt(228.))
                .overflow_y_scroll()
                .p(pt(4.))
                .gap(pt(2.))
                .floating(cx)
                .capture_any_mouse_down(|_, window, _| window.prevent_default())
                .on_mouse_down_out(move |event: &MouseDownEvent, _, cx| {
                    field_for_outside.update(cx, |field, cx| {
                        if !field.field_bounds.get().contains(&event.position) {
                            field.dismiss_mentions(cx);
                        }
                    });
                })
                .children(rows);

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
                    if !disabled && field.read(cx).has_mentions_open(window, cx) {
                        field.update(cx, |field, cx| {
                            field.step_mention(1, cx);
                        });
                        cx.stop_propagation();
                    }
                }
            })
            .capture_action({
                let field = field.clone();
                move |_: &MoveUp, window: &mut Window, cx: &mut App| {
                    if !disabled && field.read(cx).has_mentions_open(window, cx) {
                        field.update(cx, |field, cx| {
                            field.step_mention(-1, cx);
                        });
                        cx.stop_propagation();
                    }
                }
            })
            .capture_action({
                let field = field.clone();
                move |_: &Escape, window: &mut Window, cx: &mut App| {
                    if !disabled && field.read(cx).has_mentions_open(window, cx) {
                        field.update(cx, |field, cx| {
                            field.dismiss_mentions(cx);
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
                        && field.read(cx).has_mentions_open(window, cx)
                    {
                        field.update(cx, |field, cx| {
                            field.accept_mention(None, window, cx);
                        });
                        cx.stop_propagation();
                    }
                }
            })
            .capture_action({
                let field = field.clone();
                move |_: &IndentInline, window: &mut Window, cx: &mut App| {
                    if !disabled && field.read(cx).has_mentions_open(window, cx) {
                        field.update(cx, |field, cx| {
                            field.accept_mention(None, window, cx);
                        });
                        cx.stop_propagation();
                    }
                }
            })
            .capture_key_down({
                let field = field;
                move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                    if disabled || !field.read(cx).has_mentions_open(window, cx) {
                        return;
                    }
                    let mods = event.keystroke.modifiers;
                    if mods.control || mods.alt || mods.platform || mods.shift {
                        return;
                    }
                    match event.keystroke.key.as_str() {
                        "escape" => {
                            field.update(cx, |field, cx| {
                                field.dismiss_mentions(cx);
                            });
                            cx.stop_propagation();
                        }
                        "tab" => {
                            field.update(cx, |field, cx| {
                                field.accept_mention(None, window, cx);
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

fn filter_mentions(candidates: Vec<MentionCandidate>, prefix: &str) -> Vec<MentionCandidate> {
    if prefix.is_empty() {
        return candidates;
    }
    let needle = prefix.to_lowercase();
    let has_space = needle.contains(char::is_whitespace);
    let mut ranked: Vec<(u8, usize, MentionCandidate)> = candidates
        .into_iter()
        .enumerate()
        .filter_map(|(order, candidate)| {
            let handle = candidate.handle.to_lowercase();
            let label = candidate.label.to_lowercase();
            let rank = if handle.starts_with(&needle) || label.starts_with(&needle) {
                0
            } else if handle.contains(&needle) || label.contains(&needle) {
                1
            } else if !has_space
                && candidate
                    .detail
                    .as_ref()
                    .is_some_and(|detail| detail.to_lowercase().contains(&needle))
            {
                2
            } else {
                return None;
            };
            Some((rank, order, candidate))
        })
        .collect();
    ranked.sort_by_key(|(rank, order, _)| (*rank, *order));
    ranked
        .into_iter()
        .map(|(_, _, candidate)| candidate)
        .collect()
}

impl Focusable for WordsField {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.text.focus_handle(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::{MentionCandidate, filter_mentions};

    fn candidate(handle: &str, detail: Option<&str>) -> MentionCandidate {
        MentionCandidate {
            handle: handle.into(),
            label: handle.into(),
            detail: detail.map(str::to_owned),
            portrait: None,
        }
    }

    #[test]
    fn mention_filtering_prefers_prefix_matches_and_drops_unrelated_prose() {
        let all = vec![
            candidate("Celia", Some("Engineer")),
            candidate("Rowan", Some("Reviewer")),
            candidate("Fix the stream decoder", Some("Celia")),
        ];
        let matched = filter_mentions(all.clone(), "ro");
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].handle, "Rowan");

        let with_spaces = filter_mentions(all.clone(), "Fix the");
        assert_eq!(with_spaces.len(), 1);
        assert_eq!(with_spaces[0].handle, "Fix the stream decoder");

        assert!(filter_mentions(all, "Celia please check").is_empty());
    }
}
