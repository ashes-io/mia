//! The open file line by line: what is folded, where the user is in it, and what they look for.

use std::ops::Range;

use gpui_kit::{
    component::{
        Selectable as _, StyledExt as _,
        diff::{
            Diff, DiffEvent, DiffFile, DiffHunkSeparator, DiffLinePosition, DiffLineRange,
            DiffMode, DiffSide, DiffSpanHighlight, DiffState,
        },
    },
    prelude::*,
    *,
};
use mia_domain::{ChangeKind, ChangedFile, Content, FileKind, Hurdle, Refused};

use super::review::{Review, name};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Find, FindBar, Icon, Language, MONO, Measures as _,
    STRONG, TextSize as _,
    controls::{Needle, hit_colors},
    icon_button, line_counts, pt, small_button, spoken,
    window::keys::Shortcut,
};

/// From this width in points on both sides of a change can stand beside each other.
const ROOM_FOR_TWO: f32 = 680.;
/// Unchanged lines in sight around a change.
const CONTEXT: usize = 3;
/// Lines longer than this are not broken, but scrolled sideways.
const LONG: usize = 2_000;

pub struct Lines {
    diff: Entity<DiffState>,
    file: Option<ChangedFile>,
    state: State,
    _reading: Task<()>,
    text: Text,
    /// The group of changed lines the user was led to, until they go elsewhere.
    at: Option<usize>,
    /// The user goes from change to change and comes into the file from above (1) or below (-1).
    enters: Option<isize>,
    /// All lines are in sight, and not only those around a change.
    is_whole: bool,
    /// The user does not want both sides beside each other.
    is_joined: bool,
    has_room_for_two: bool,
    finding: Option<Finding>,
}

enum State {
    Reading,
    Read,
    Failed(Refused),
}

/// What there is to know about the lines of a file.
#[derive(Default)]
struct Text {
    /// The whole file as a single hunk of a unified diff.
    hunk: String,
    files: Vec<DiffFile>,
    changes: Vec<Change>,
    has_long_lines: bool,
}

/// Changed lines without an unchanged one between them.
struct Change {
    lines: DiffLineRange,
    /// The line of the new file it is at.
    at: usize,
}

struct Finding {
    bar: Entity<FindBar>,
    needle: Needle,
    hits: Vec<(DiffLinePosition, Range<usize>)>,
    current: Option<usize>,
    _wishes: Subscription,
}

impl Lines {
    pub fn new(cx: &mut Context<Review>) -> Self {
        let diff = cx.new(|cx| DiffState::new([], cx).with_context_lines(Some(CONTEXT)));
        cx.observe(&diff, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&diff, |this: &mut Review, _, event, _| {
            if let DiffEvent::Scrolled = event {
                this.lines.at = None;
            }
        })
        .detach();
        Self {
            diff,
            file: None,
            state: State::Read,
            _reading: Task::ready(()),
            text: Text::default(),
            at: None,
            enters: None,
            is_whole: false,
            is_joined: false,
            has_room_for_two: false,
            finding: None,
        }
    }

    pub fn file(&self) -> Option<&ChangedFile> {
        self.file.as_ref()
    }

    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.diff.focus_handle(cx)
    }

    pub fn close(&mut self, cx: &mut App) {
        self.file = None;
        self.state = State::Read;
        self._reading = Task::ready(());
        self.show(Text::default(), cx);
    }

    fn show(&mut self, text: Text, cx: &mut App) {
        let files = text.files.clone();
        self.text = text;
        self.at = None;
        self.diff.update(cx, |diff, cx| diff.set_files(files, cx));
    }

    pub fn arrange(&mut self, width: Pixels, cx: &mut App) {
        self.has_room_for_two = cx.points(width) >= ROOM_FOR_TWO;
        self.set_mode(cx);
    }

    fn set_mode(&self, cx: &mut App) {
        let mode = match self.is_split() {
            true => DiffMode::Split,
            false => DiffMode::Unified,
        };
        self.diff.update(cx, |diff, cx| diff.set_mode(mode, cx));
    }

    /// A file that is all new or all gone has only one side.
    pub fn has_two_sides(&self) -> bool {
        !self.text.files.is_empty()
            && self
                .text
                .files
                .iter()
                .all(|file| file.original_path().is_some() && file.modified_path().is_some())
    }

    pub fn is_split(&self) -> bool {
        self.has_room_for_two && !self.is_joined && self.has_two_sides()
    }

    pub fn is_ready(&self) -> bool {
        matches!(self.state, State::Read) && !self.text.changes.is_empty()
    }

    fn set_whole(&mut self, is_whole: bool, cx: &mut App) {
        self.is_whole = is_whole;
        let context = (!is_whole).then_some(CONTEXT);
        self.diff
            .update(cx, |diff, cx| diff.set_context_lines(context, cx));
    }

    /// The next file is entered from above (1) or from below (-1).
    pub fn enter_from(&mut self, steps: isize) {
        self.enters = Some(steps);
    }

    /// Goes to another group of changed lines, and says whether there was one.
    pub fn step(&mut self, steps: isize, cx: &mut App) -> bool {
        let next = match self.at {
            Some(at) => at.checked_add_signed(steps),
            None => self.nearest(steps, cx),
        };
        let is_there = next.is_some_and(|nth| nth < self.text.changes.len());
        if let Some(nth) = next.filter(|_| is_there) {
            self.go_to_change(nth, cx);
        }
        is_there
    }

    fn go_to_change(&mut self, nth: usize, cx: &mut App) {
        let lines = self.text.changes[nth].lines.clone();
        self.at = Some(nth);
        let first = DiffLinePosition::new(lines.path().clone(), lines.side(), lines.start());
        self.reveal(&first, cx);
        self.diff
            .update(cx, |diff, cx| diff.set_selected_lines(Some(lines), cx));
    }

    /// The first change from the upper edge on, or the last one above it.
    fn nearest(&self, steps: isize, cx: &App) -> Option<usize> {
        let top = self.diff.read(cx).top_visible_line(DiffSide::Modified);
        let top = top.map_or(0, |line| line.line());
        let below = self.text.changes.partition_point(|it| it.at < top);
        match steps > 0 {
            true => Some(below),
            false => below.checked_sub(1),
        }
    }

    /// Brings a line on the screen, with some before it.
    fn reveal(&self, line: &DiffLinePosition, cx: &mut App) {
        let before = line.line().saturating_sub(CONTEXT - 1).max(1);
        let before = DiffLinePosition::new(line.path().clone(), line.side(), before);
        self.diff.update(cx, |diff, cx| {
            diff.scroll_to_line(line.clone(), cx);
            diff.scroll_to_line(before, cx);
        });
    }

    /// Brings an annotated line on the screen, with room below it for the comment field.
    pub fn reveal_annotation(&self, line: &DiffLinePosition, cx: &mut App) {
        let mut after = line.clone();
        for offset in 1..=CONTEXT {
            let candidate =
                DiffLinePosition::new(line.path().clone(), line.side(), line.line() + offset);
            if self.diff.read(cx).has_line(&candidate) {
                after = candidate;
            }
        }
        self.diff.update(cx, |diff, cx| {
            diff.scroll_to_line(after, cx);
            diff.scroll_to_line(line.clone(), cx);
        });
    }
}

impl Lines {
    /// The lines that are selected.
    pub fn selected(&self, cx: &App) -> Option<DiffLineRange> {
        self.diff.read(cx).selected_lines()
    }

    /// The selected lines, or else the current or nearest change in sight.
    pub fn selected_or_current(&self, cx: &App) -> Option<DiffLineRange> {
        if let Some(selected) = self.selected(cx) {
            return Some(selected);
        }
        if let Some(change) = self.at.and_then(|nth| self.text.changes.get(nth)) {
            return Some(change.lines.clone());
        }
        if !self.text.changes.is_empty() {
            let nth = self
                .nearest(1, cx)
                .filter(|&nth| nth < self.text.changes.len())
                .unwrap_or(self.text.changes.len() - 1);
            return Some(self.text.changes[nth].lines.clone());
        }
        let (place, _) = self.text.files.first()?.source_lines().next()?;
        Some(DiffLineRange::new(
            place.path().clone(),
            place.side(),
            place.line(),
            place.line(),
        ))
    }

    /// What stands in these lines.
    pub fn text_of(&self, lines: &DiffLineRange) -> String {
        let first = (lines.side(), lines.start());
        let last = (lines.end_side(), lines.end());
        let mut text = String::new();
        let mut is_in = false;
        let (mut old, mut new) = (1, 1);
        for line in self.text.hunk.lines().skip(1) {
            let sign = line.chars().next().unwrap_or(' ');
            if sign == '\\' {
                continue;
            }
            let (is_old, is_new) = (sign != '+', sign != '-');
            let is = |place| {
                is_old && place == (DiffSide::Original, old)
                    || is_new && place == (DiffSide::Modified, new)
            };
            is_in |= is(first);
            if is_in {
                text.push_str(line.get(1..).unwrap_or_default());
                text.push('\n');
            }
            if is_in && is(last) {
                break;
            }
            old += usize::from(is_old);
            new += usize::from(is_new);
        }
        text
    }

    /// A line of the open file, or its last one if it has become shorter.
    pub fn nearest_line(
        &self,
        place: impl FnOnce(&SharedString) -> DiffLinePosition,
        cx: &App,
    ) -> Option<DiffLinePosition> {
        let file = self.text.files.first()?;
        let place = place(file.path());
        if self.diff.read(cx).has_line(&place) {
            return Some(place);
        }
        Some(file.source_lines().last()?.0)
    }
}

impl Text {
    fn of(file: &ChangedFile, hunk: String) -> Result<Self, Refused> {
        // The name only tells the language, and could hold anything.
        let is_plain = |char: &char| char.is_alphanumeric() || "._-".contains(*char);
        let name = name(file).chars().filter(is_plain).collect::<String>();
        let side = |side: char, is_missing| match is_missing {
            true => "/dev/null".into(),
            false => format!("{side}/{name}"),
        };
        let patch = format!(
            "--- {}\n+++ {}\n{hunk}",
            side('a', file.kind == ChangeKind::Created),
            side('b', file.kind == ChangeKind::Deleted),
        );
        let files = DiffFile::parse(&patch);
        let files = files.map_err(|error| Hurdle::Failed(error.to_string()))?;
        let path = files.first().map(|file| file.path().clone());
        Ok(Self {
            files,
            changes: changes(&path.unwrap_or_default(), &hunk),
            has_long_lines: hunk.lines().any(|line| line.len() > LONG),
            hunk,
        })
    }
}

fn changes(path: &SharedString, hunk: &str) -> Vec<Change> {
    let mut changes: Vec<Change> = Vec::new();
    let (mut old, mut new) = (1, 1);
    let mut is_open = false;
    for line in hunk.lines().skip(1) {
        let (side, line) = match line.as_bytes().first() {
            Some(b'-') => (DiffSide::Original, &mut old),
            Some(b'+') => (DiffSide::Modified, &mut new),
            // It says that the line end is missing.
            Some(b'\\') => continue,
            _ => {
                (old, new, is_open) = (old + 1, new + 1, false);
                continue;
            }
        };
        let here = *line;
        *line += 1;
        match changes.last_mut().filter(|_| is_open) {
            Some(change) => {
                let (first, start) = (change.lines.side(), change.lines.start());
                let lines = DiffLineRange::new(path.clone(), first, start, here);
                change.lines = lines.with_end_side(side);
            }
            None => changes.push(Change {
                lines: DiffLineRange::new(path.clone(), side, here, here),
                at: if side == DiffSide::Modified {
                    here
                } else {
                    new
                },
            }),
        }
        is_open = true;
    }
    changes
}

impl Review {
    /// Opens a file. If it is open already and has only changed, the user stays where they are.
    pub(super) fn read(&mut self, file: ChangedFile, cx: &mut Context<Self>) {
        let open = self.lines.file.as_ref();
        if open == Some(&file) {
            return;
        }
        let place = if open.is_some_and(|open| open.path == file.path) {
            self.lines
                .diff
                .read(cx)
                .top_visible_line(DiffSide::Modified)
        } else {
            self.lines.close(cx);
            None
        };
        self.lines.file = Some(file.clone());
        if !matches!(file.content, Content::Text { added, removed } if added + removed > 0) {
            self.have_read(Ok(Text::default()), None, cx);
            return;
        }
        self.lines.state = State::Reading;
        let host = self.desk.read(cx).host().clone();
        let hunk = host.compare(self.session, &file, cx);
        self.lines._reading = cx.spawn(async move |this, cx| {
            let text = match hunk.await {
                Ok(hunk) => {
                    let text = cx.background_executor();
                    text.spawn(async move { Text::of(&file, hunk) }).await
                }
                Err(refused) => Err(refused),
            };
            this.update(cx, |this, cx| this.have_read(text, place, cx))
                .ok();
        });
    }

    fn have_read(
        &mut self,
        text: Result<Text, Refused>,
        place: Option<DiffLinePosition>,
        cx: &mut Context<Self>,
    ) {
        let lines = &mut self.lines;
        let (text, state) = match text {
            Ok(text) => (text, State::Read),
            Err(refused) => (Text::default(), State::Failed(refused)),
        };
        lines.show(text, cx);
        lines.state = state;
        lines.set_mode(cx);
        let last = lines.text.changes.len().checked_sub(1);
        match (lines.enters.take(), last) {
            (_, None) => {}
            (Some(1..), Some(_)) => lines.go_to_change(0, cx),
            (Some(_), Some(last)) => lines.go_to_change(last, cx),
            (None, Some(_)) => {
                let first = &lines.text.changes[0].lines;
                let first =
                    DiffLinePosition::new(first.path().clone(), first.side(), first.start());
                if let Some(place) = place {
                    let diff = lines.diff.clone();
                    diff.update(cx, |diff, cx| diff.scroll_to_line(place, cx));
                } else if lines.is_whole {
                    lines.reveal(&first, cx);
                }
            }
        }
        self.search(cx);
        cx.notify();
    }

    // Finding text

    pub(super) fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let finding = self.lines.finding.get_or_insert_with(|| {
            let bar = cx.new(|cx| FindBar::new(window, cx).downwards());
            let wishes = cx.subscribe_in(&bar, window, |this, _, wish: &Find, window, cx| {
                match wish {
                    Find::Text(text) => {
                        if let Some(finding) = &mut this.lines.finding {
                            finding.needle = Needle::new(text);
                        }
                        this.search(cx);
                        this.find_next(0, cx);
                    }
                    Find::Earlier => this.find_next(-1, cx),
                    Find::Later => this.find_next(1, cx),
                    Find::Close => {
                        this.lines.finding = None;
                        window.focus(&this.lines.focus_handle(cx), cx);
                    }
                }
                cx.notify();
            });
            Finding {
                bar,
                needle: Needle::default(),
                hits: Vec::new(),
                current: None,
                _wishes: wishes,
            }
        });
        let bar = finding.bar.clone();
        bar.update(cx, |bar, cx| bar.focus(window, cx));
        cx.notify();
    }

    /// Looks for the text in all lines of the file, also in those that are folded.
    fn search(&mut self, cx: &mut Context<Self>) {
        let Some(finding) = &mut self.lines.finding else {
            return;
        };
        let lines = self
            .lines
            .text
            .files
            .iter()
            .flat_map(DiffFile::source_lines);
        let hits = lines.flat_map(|(place, line)| {
            let ranges = finding.needle.find_in(line, "");
            ranges.map(move |range| (place.clone(), range))
        });
        finding.hits = hits.collect();
        finding.current = None;
        self.say_what_is_found(cx);
    }

    /// Goes `steps` places further, and from the last one to the first.
    fn find_next(&mut self, steps: isize, cx: &mut Context<Self>) {
        let Some(finding) = &mut self.lines.finding else {
            return;
        };
        let count = finding.hits.len();
        if count == 0 {
            return;
        }
        let next = match finding.current {
            Some(here) => (here as isize + steps).rem_euclid(count as isize) as usize,
            None if steps < 0 => count - 1,
            None => 0,
        };
        finding.current = Some(next);
        let place = finding.hits[next].0.clone();
        self.lines.reveal(&place, cx);
        self.say_what_is_found(cx);
    }

    fn say_what_is_found(&self, cx: &mut Context<Self>) {
        let Some(finding) = &self.lines.finding else {
            return;
        };
        let l = cx.language();
        let count = finding.hits.len();
        let found = match finding.current {
            Some(nth) => Some(l.found(nth + 1, count, true)),
            None => (count > 0).then(|| l.found(0, count, true)),
        };
        finding.bar.update(cx, |bar, cx| bar.found(found, cx));
    }

    /// The places around the current one, where the text was found. A single letter can be
    /// anywhere, and nobody sees all of that at once.
    fn hits(&self, cx: &App) -> Vec<DiffSpanHighlight> {
        const SHOWN: usize = 500;
        let Some(finding) = &self.lines.finding else {
            return Vec::new();
        };
        let current = finding.current.unwrap_or_default();
        let from = current.saturating_sub(SHOWN);
        let hits = finding.hits.iter().enumerate().skip(from).take(2 * SHOWN);
        let p = cx.palette();
        let marked = hits.map(|(nth, (place, range))| {
            let (background, color) = hit_colors(finding.current == Some(nth), p);
            let hit = DiffSpanHighlight::new(place.clone(), range.clone());
            let hit = hit.with_background(background);
            match color {
                Some(color) => hit.with_foreground(color),
                None => hit,
            }
        });
        marked.collect()
    }

    // Commenting

    fn line_actions(&self, diff: Diff, cx: &mut Context<Self>) -> Diff {
        let (this, writer) = (cx.weak_entity(), cx.weak_entity());
        diff.annotations(self.annotations(cx))
            .render_annotation(move |annotation, _, cx| {
                let drawn = this.update(cx, |this, cx| this.annotation(annotation.id(), cx));
                drawn.unwrap_or_else(|_| div().into_any_element())
            })
            .on_add_annotation(move |lines, window, cx| {
                let write = |this: &mut Self, cx: &mut Context<Self>| {
                    this.comment_on(lines, window, cx);
                };
                writer.update(cx, write).ok();
            })
    }

    // On screen

    /// The open file, below its name and what can be done with it.
    pub(super) fn open_file(&self, cx: &mut Context<Self>) -> Div {
        let l = cx.language();
        let pane = div().relative().v_flex();
        let Some(file) = self.lines.file() else {
            return pane;
        };
        let note = |text: SharedString| {
            div()
                .flex_1()
                .p(pt(14.))
                .child(spoken(text).list().text_color(cx.palette().faint))
                .into_any_element()
        };
        let body = match &self.lines.state {
            State::Failed(refused) => note(l.refused(refused).into()),
            // That takes a moment, and the lines of before stay until then.
            State::Reading if self.lines.text.files.is_empty() => div().flex_1().into_any_element(),
            State::Read if self.lines.text.files.is_empty() => note(l.no_lines(file)),
            State::Reading | State::Read => {
                let diff = Diff::new(&self.lines.diff)
                    .header_visible(false)
                    .hunk_separator(DiffHunkSeparator::LineInfo)
                    .soft_wrap(!self.lines.text.has_long_lines)
                    .span_highlights(self.hits(cx));
                let diff = self.line_actions(diff, cx);
                let diff = diff
                    .border_0()
                    .font_family(MONO)
                    .font_features(FontFeatures::disable_ligatures());
                div().flex_1().min_h_0().child(diff).into_any_element()
            }
        };
        let find_top = match self.is_wide(cx) || self.lines.text.changes.is_empty() {
            true => pt(44.),
            false => pt(68.),
        };
        let find = self.lines.finding.as_ref().map(|finding| {
            let bar = div().absolute().top(find_top).right(pt(10.)).left(pt(10.));
            bar.flex().justify_end().child(finding.bar.clone())
        });
        pane.child(self.file_head(file, cx))
            .child(body)
            .children(find)
    }

    fn file_head(&self, file: &ChangedFile, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = cx.language();
        let p = cx.palette();
        let lines = &self.lines;
        let folder = file.path.parent().filter(|it| !it.as_os_str().is_empty());
        let folder = folder.map(|folder| SharedString::from(folder.to_string_lossy().into_owned()));
        let what = l.change(&file.kind);
        let counts = match file.content {
            Content::Text { added, removed } => line_counts((added, removed), cx),
            _ => div(),
        };
        let toggle_tree = self.is_wide(cx).then(|| {
            icon_button(
                "toggle-files",
                Icon::SideColumn.when_on(!self.tree_hidden),
                l.show_or_hide_changed_files(),
            )
            .selected(!self.tree_hidden)
            .on_click(cx.listener(|this, _, _, cx| this.toggle_tree(cx)))
        });
        let title = div()
            .h_flex()
            .flex_1()
            .min_w_0()
            .gap(pt(8.))
            .children(toggle_tree)
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .list()
                    .font_weight(STRONG)
                    .child(name(file)),
            )
            .children(folder.filter(|_| lines.has_room_for_two).map(|folder| {
                let folder = div().min_w_0().truncate().child(folder);
                folder.label().text_color(p.faint)
            }))
            .children(what.map(|what| {
                let what = div().min_w_0().truncate().child(what);
                what.label().text_color(p.faint)
            }))
            .child(counts);
        let has_changes = !lines.text.changes.is_empty();
        let keyed = |name, shortcut| match self.desk.read(cx).keys(shortcut).first() {
            Some(keys) => l.with_keys(&keys.to_string(), name).into(),
            None => SharedString::from(name),
        };
        let tools = has_changes.then(|| {
            let tools = div().h_flex().flex_none().gap(pt(2.));
            tools
                .child(
                    icon_button(
                        "previous-change",
                        Icon::Up,
                        keyed(l.previous_change(), Shortcut::PreviousChange),
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.step(-1, cx))),
                )
                .child(
                    icon_button(
                        "next-change",
                        Icon::Down,
                        keyed(l.next_change(), Shortcut::NextChange),
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.step(1, cx))),
                )
                .child(
                    icon_button(
                        "whole",
                        Icon::Read.when_on(lines.is_whole),
                        l.the_whole_file(),
                    )
                    .selected(lines.is_whole)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.lines.set_whole(!this.lines.is_whole, cx);
                        cx.notify();
                    })),
                )
                .children(lines.has_two_sides().then(|| {
                    let is_split = lines.is_split();
                    icon_button(
                        "side-by-side",
                        Icon::TwoPanes.when_on(is_split),
                        l.side_by_side(),
                    )
                    .selected(is_split)
                    .on_click(cx.listener(|this, _, _, cx| {
                        if this.lines.is_split() {
                            this.lines.is_joined = true;
                        } else {
                            this.lines.is_joined = false;
                            if !this.lines.has_room_for_two {
                                this.desk
                                    .update(cx, |desk, cx| desk.set_side_wide(true, cx));
                            }
                        }
                        this.lines.set_mode(cx);
                        cx.notify();
                    }))
                }))
                .child(
                    icon_button("add-comment", Icon::Messages, l.comment_on_change())
                        .on_click(cx.listener(|this, _, window, cx| this.comment_here(window, cx))),
                )
                .child(
                    icon_button("find", Icon::Search, l.find_in_the_file())
                        .on_click(cx.listener(|this, _, window, cx| this.open_find(window, cx))),
                )
        });
        let is_seen = self.is_seen();
        let see = small_button("see", l.file_is_seen())
            .icon(Icon::Done.when_on(is_seen))
            .selected(is_seen)
            .tooltip(match is_seen {
                false => l.mark_as_seen(),
                true => l.mark_as_not_seen(),
            })
            .on_click(cx.listener(|this, _, _, cx| this.see(cx)));
        if self.is_wide(cx) || tools.is_none() {
            return div()
                .h_flex()
                .flex_none()
                .h(pt(40.))
                .gap(pt(8.))
                .pl(pt(14.))
                .pr(pt(8.))
                .border_b_1()
                .border_color(p.line)
                .child(title)
                .children(tools)
                .child(see);
        }
        div()
            .v_flex()
            .flex_none()
            .gap(pt(2.))
            .pt(pt(6.))
            .pb(pt(4.))
            .pl(pt(14.))
            .pr(pt(8.))
            .border_b_1()
            .border_color(p.line)
            .child(div().h_flex().gap(pt(8.)).child(title).child(see))
            .children(tools.map(|tools| div().h_flex().justify_end().child(tools)))
    }
}

impl Language {
    /// Why there are no lines to see although the file has changed.
    fn no_lines(self, file: &ChangedFile) -> SharedString {
        let sizes = |before: u64, after: u64| match file.kind {
            ChangeKind::Created => size(after),
            ChangeKind::Deleted => size(before),
            _ => format!("{} \u{2192} {}", size(before), size(after)),
        };
        let words = match (file.content, &file.kind) {
            (Content::Binary { before, after }, _) => self.is_not_text(&sizes(before, after)),
            (Content::TooLarge { before, after }, _) => {
                self.too_large_to_be_shown(&sizes(before, after))
            }
            (Content::Repository, _) => self.submodule_is_at_another_commit().into(),
            (Content::Text { .. }, ChangeKind::Created | ChangeKind::Deleted) => {
                self.the_file_is_empty().into()
            }
            (Content::Text { .. }, _) => match file.file {
                FileKind::Executable if file.was.is_some() => self.file_can_be_run_now(),
                _ if file.was == Some(FileKind::Executable) => self.file_can_no_longer_be_run(),
                _ => self.lines_are_the_same(),
            }
            .into(),
        };
        SharedString::from(words)
    }
}

/// Rounded, as people say it.
fn size(bytes: u64) -> String {
    let (mut size, mut unit) = (bytes as f64, "B");
    for larger in ["KB", "MB", "GB"] {
        if size < 1000. {
            break;
        }
        (size, unit) = (size / 1000., larger);
    }
    match unit {
        "B" => format!("{bytes} B"),
        _ => format!("{size:.1} {unit}"),
    }
}

#[cfg(test)]
mod tests {
    use super::{DiffSide, changes, size};

    #[test]
    fn changes_are_led_to_from_their_first_to_their_last_line() {
        let hunk =
            "@@ -1,6 +1,6 @@\n a\n-b\n-c\n+B\n d\n+e\n f\n-g\n\\ No newline at end of file\n";
        let changes = changes(&"x".into(), hunk);
        let places: Vec<_> = changes
            .iter()
            .map(|it| {
                let lines = &it.lines;
                let start = (lines.side(), lines.start());
                (start, (lines.end_side(), lines.end()), it.at)
            })
            .collect();
        use DiffSide::{Modified, Original};
        let expected = [
            ((Original, 2), (Modified, 2), 2),
            ((Modified, 4), (Modified, 4), 4),
            ((Original, 6), (Original, 6), 6),
        ];
        assert_eq!(places, expected);
    }

    #[test]
    fn sizes_are_rounded() {
        let sizes = [0, 999, 1000, 1_234_567].map(size);
        assert_eq!(sizes, ["0 B", "999 B", "1.0 KB", "1.2 MB"]);
    }
}
