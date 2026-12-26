//! Finds text in everything that was said and done, also where it is folded away.

use std::ops::Range;

use gpui_kit::{base::SelectableText, component::text::RangeHighlight, prelude::*, *};
use mia_domain::{Entry, Line, MessageId, Notice, Outcome, Passage, Response, Subject, Workbench};

use super::{
    Conversation, Row, Step, acts,
    said::beginning,
    steps::{Cut, tells_more},
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Find, FindBar, Language, Measures as _, Palette,
    closeup::Place,
    controls::{Needle, hit_colors},
    pt,
};

/// Which text of an entry it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// What the user, the agent or mia said.
    Words,
    Message(MessageId),
    Question(usize),
    /// One answer to one of the questions.
    Answer(usize, usize),
    /// The title of what has happened on GitHub.
    Happened(usize),
    /// What a tool is about.
    Title,
    Input,
    Output,
    Changes,
}

/// One place where the text stands.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Hit {
    place: Place,
    part: Part,
    range: Range<usize>,
}

/// What Markdown puts between the letters of a text.
const MARKS: &str = "*_`";

/// What the user is looking for.
pub struct Finding {
    bar: Entity<FindBar>,
    needle: Needle,
    /// From the first to the last.
    hits: Vec<Hit>,
    current: Option<usize>,
    /// The current hit has yet to be brought on the screen.
    is_due: bool,
    /// Counts up whenever other text is to be marked.
    pub(super) version: usize,
    _wishes: Subscription,
}

impl Conversation {
    pub(super) fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let finding = self.finding.get_or_insert_with(|| {
            let bar = cx.new(|cx| FindBar::new(window, cx));
            let wishes = cx.subscribe_in(
                &bar,
                window,
                |this, _, wish: &Find, window, cx| match wish {
                    Find::Text(text) => this.find(Needle::new(text), cx),
                    Find::Earlier => this.find_next(-1, cx),
                    Find::Later => this.find_next(1, cx),
                    Find::Close => {
                        this.finding = None;
                        let focus = this.composer.focus_handle(cx);
                        window.focus(&focus, cx);
                        cx.notify();
                    }
                },
            );
            Finding {
                bar,
                needle: Needle::default(),
                hits: Vec::new(),
                current: None,
                is_due: false,
                version: 0,
                _wishes: wishes,
            }
        });
        let bar = finding.bar.clone();
        bar.update(cx, |bar, cx| bar.focus(window, cx));
        cx.notify();
    }

    pub(super) fn find_bar(&self) -> Option<&Entity<FindBar>> {
        Some(&self.finding.as_ref()?.bar)
    }

    fn find(&mut self, needle: Needle, cx: &mut Context<Self>) {
        let Some(finding) = &mut self.finding else {
            return;
        };
        finding.needle = needle;
        finding.hits.clear();
        finding.current = None;
        let all = self.closeup.read(cx).events().len();
        self.find_in_later(all, cx);
        self.find_next(0, cx);
    }

    /// Goes `steps` hits towards the end.
    fn find_next(&mut self, steps: isize, cx: &mut Context<Self>) {
        let Some(finding) = &mut self.finding else {
            return;
        };
        let count = finding.hits.len() as isize;
        // The last one comes first.
        let from = finding.current.map_or(count - 1, |nth| nth as isize);
        finding.current = (count > 0).then(|| (from + steps).rem_euclid(count) as usize);
        finding.version += 1;
        self.bring_up(cx);
        self.tell_found(cx);
        cx.notify();
    }

    /// Looks through so many entries at the end.
    pub(super) fn find_in_later(&mut self, count: usize, cx: &mut Context<Self>) {
        let Some(finding) = &mut self.finding else {
            return;
        };
        let l = cx.language();
        let workbench = self.desk.read(cx).workbench();
        let events = self.closeup.read(cx).events();
        let known = events.len() - count;
        for (place, event) in events.skip(known) {
            let hits = hits(&finding.needle, place, &event.entry, workbench, l);
            finding.hits.extend(hits);
        }
        finding.version += 1;
        self.tell_found(cx);
    }

    /// Looks through so many entries at the beginning.
    pub(super) fn find_in_earlier(&mut self, count: usize, cx: &mut Context<Self>) {
        let Some(finding) = &mut self.finding else {
            return;
        };
        let l = cx.language();
        let workbench = self.desk.read(cx).workbench();
        let events = self.closeup.read(cx).events().take(count);
        let hits: Vec<_> = events
            .flat_map(|(place, event)| hits(&finding.needle, place, &event.entry, workbench, l))
            .collect();
        let was_missing = finding.current.is_none();
        finding.current = finding.current.map(|current| current + hits.len());
        finding.hits.splice(0..0, hits);
        if was_missing {
            self.find_next(0, cx);
        } else {
            self.tell_found(cx);
        }
    }

    /// Says which hit of how many it is, and has everything looked through.
    fn tell_found(&mut self, cx: &mut Context<Self>) {
        let Some(finding) = &self.finding else {
            return;
        };
        let is_whole = self.closeup.read(cx).is_whole() || finding.needle.is_empty();
        let count = finding.hits.len();
        let l = cx.language();
        let found = match finding.current {
            Some(current) => Some(l.found(current + 1, count, is_whole)),
            None if !is_whole => Some("…".into()),
            None => None,
        };
        finding.bar.update(cx, |bar, cx| bar.found(found, cx));
        if !is_whole && self.closeup.read(cx).failure().is_none() {
            self.closeup
                .update(cx, |closeup, cx| closeup.load_earlier(cx));
        }
    }

    /// Unfolds what the current hit is in, and scrolls to it.
    fn bring_up(&mut self, cx: &mut Context<Self>) {
        let Some(finding) = &mut self.finding else {
            return;
        };
        let Some(hit) = finding.current.map(|nth| finding.hits[nth].clone()) else {
            return;
        };
        finding.is_due = true;
        let Some(mut row) = self.rows.of(hit.place) else {
            return;
        };
        if let Row::Turn(_) = self.rows.all()[row] {
            self.toggle_turn(row, cx);
            row = self.rows.of(hit.place).unwrap_or(row);
        }
        let step = Step::Entry(hit.place);
        if let Row::Steps(steps) = &self.rows.all()[row] {
            let start = self.start(steps, cx);
            self.open_work.insert(start);
            if hit.part != Part::Title {
                self.opened.insert(step.clone(), true);
            }
        }
        let event = self.closeup.read(cx).event(hit.place);
        if event.is_some_and(|event| !is_shown(&event.entry, &hit)) {
            self.unabridged.insert(step);
        }
        let pad = cx.pixels(pt(12.));
        self.scroller.update(cx, |scroller, cx| {
            scroller.remeasure_items(row..row + 1, cx);
            if !self.on_screen.borrow().contains(&row) {
                if row > 0 {
                    scroller.scroll_to_offset(
                        ListOffset {
                            item_ix: row,
                            offset_in_item: -pad,
                        },
                        cx,
                    );
                } else {
                    scroller.scroll_to_item(row, cx);
                }
            }
        });
    }

    /// Whether the current hit is this one and has yet to be brought on the screen. It counts as
    /// done from then on.
    pub(super) fn take_due(&mut self, place: Place, part: Part) -> bool {
        let Some(finding) = &mut self.finding else {
            return false;
        };
        let is_it = finding.is_due && finding.is_current(place, part);
        finding.is_due &= !is_it;
        is_it
    }

    pub(super) fn is_found(&self, place: Place, part: Part) -> bool {
        (self.finding.as_ref()).is_some_and(|finding| finding.is_current(place, part))
    }

    /// Plain text with what was found in it. `from` is where it begins in the whole text.
    pub(super) fn found_text(
        &mut self,
        id: &'static str,
        text: &str,
        from: usize,
        place: Place,
        part: Part,
        cx: &App,
    ) -> SelectableText {
        let marks = self.marks(place, part);
        let len = text.len();
        let text = SelectableText::new(id, text.to_owned()).in_paint_order();
        let mut current = None;
        let marks: Vec<_> = marks
            .into_iter()
            .filter_map(|(range, is_current)| {
                let range = range.start.checked_sub(from)?..range.end - from;
                if is_current {
                    current = Some(range.clone());
                }
                (range.end <= len).then_some((range, is_current))
            })
            .map(|(range, is_current)| {
                let (background, color) = hit_colors(is_current, cx.palette());
                let style = HighlightStyle {
                    background_color: Some(background),
                    color,
                    ..HighlightStyle::default()
                };
                (range, style)
            })
            .collect();
        let text = text.highlights(marks);
        match current {
            Some(range) if self.take_due(place, part) => text.reveal_range(range),
            _ => text,
        }
    }

    /// The hits in one text, and which of them is the current one.
    pub(super) fn marks(&self, place: Place, part: Part) -> Vec<(Range<usize>, bool)> {
        let Some(finding) = &self.finding else {
            return Vec::new();
        };
        let first = finding.hits.partition_point(|hit| hit.place < place);
        (finding.hits[first..].iter().enumerate())
            .take_while(|(_, hit)| hit.place == place)
            .filter(|(_, hit)| hit.part == part)
            .map(|(nth, hit)| (hit.range.clone(), finding.current == Some(first + nth)))
            .collect()
    }
}

impl Finding {
    fn is_current(&self, place: Place, part: Part) -> bool {
        let hit = self.current.map(|nth| &self.hits[nth]);
        hit.is_some_and(|hit| hit.place == place && hit.part == part)
    }
}

pub(super) fn highlight(range: Range<usize>, is_current: bool, p: &Palette) -> RangeHighlight {
    let (background, color) = hit_colors(is_current, p);
    let highlight = RangeHighlight::new(range, background);
    match color {
        Some(color) => highlight.with_foreground(color),
        None => highlight,
    }
}

/// Whether a hit is in what is shown of a long text at first.
fn is_shown(entry: &Entry, hit: &Hit) -> bool {
    let (text, kind) = match (entry, hit.part) {
        (Entry::User(words), Part::Words) => {
            return hit.range.end <= beginning(&words.text).len();
        }
        (Entry::Woken { instructions, .. }, Part::Words) => {
            return hit.range.end <= beginning(instructions).len();
        }
        (Entry::Tool { call, .. }, Part::Input) => (&call.input, call.kind),
        (Entry::Tool { call, output, .. }, Part::Output) => (output, call.kind),
        (Entry::Tool { .. }, Part::Changes) => return false,
        _ => return true,
    };
    Cut::of(hit.part, kind).is_shown(text, &hit.range)
}

/// Everywhere in an entry where the text stands.
fn hits(
    needle: &Needle,
    place: Place,
    entry: &Entry,
    workbench: &Workbench,
    l: Language,
) -> Vec<Hit> {
    let mut hits = Vec::new();
    let mut look = |part: Part, text: &str, marks: &str| {
        let ranges = needle.find_in(text, marks);
        hits.extend(ranges.map(|range| Hit { place, part, range }));
    };
    match entry {
        Entry::User(words) => look(Part::Words, &words.text, ""),
        Entry::Passage(Passage::Text(text) | Passage::Reasoning(text)) => {
            look(Part::Words, text, MARKS);
        }
        Entry::Messages(messages) => {
            for id in messages {
                if let Some(message) = workbench.message(*id) {
                    look(Part::Message(*id), &message.text, MARKS);
                }
            }
        }
        Entry::Woken {
            instructions,
            events,
            ..
        } => {
            look(Part::Words, instructions, MARKS);
            for (nth, event) in events.iter().enumerate() {
                look(Part::Happened(nth), &event.title, "");
            }
        }
        Entry::Tool { call, output, .. } => {
            look(Part::Title, &call.title, "");
            if call.changes.is_empty() {
                if tells_more(call) {
                    look(Part::Input, &call.input, "");
                }
            } else {
                let hunks = call.changes.iter().flat_map(|change| &change.hunks);
                for line in hunks.flat_map(|hunk| &hunk.lines) {
                    let (Line::Same(line) | Line::Added(line) | Line::Removed(line)) = line;
                    look(Part::Changes, line, "");
                }
            }
            look(Part::Output, output, "");
        }
        Entry::Act(act) => look(Part::Title, &acts::tell(act, l, workbench).text(), ""),
        Entry::Answered { inquiry, response } => {
            if let (Subject::Decisions(decisions), Response::Answers(answers)) =
                (&inquiry.subject, response)
            {
                for (nth, (decision, answers)) in decisions.iter().zip(answers).enumerate() {
                    look(Part::Question(nth), &decision.question, "");
                    for (mth, answer) in answers.iter().enumerate() {
                        look(Part::Answer(nth, mth), answer, "");
                    }
                }
            }
        }
        Entry::Notice(Notice::Remark(words)) => look(Part::Words, words, ""),
        Entry::Notice(Notice::Crashed(crash)) => look(Part::Words, &crash.words, ""),
        Entry::Ended {
            outcome: Outcome::Failed { reason, .. },
            ..
        } => look(Part::Words, reason, ""),
        Entry::Notice(_) | Entry::Ended { .. } => {}
    }
    hits
}
