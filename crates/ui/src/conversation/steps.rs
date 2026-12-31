//! What the agent does and thinks on the way: a card with a row for each step, which opens to
//! everything that is known about it.

use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

use gpui_kit::{
    base::{self, SelectableText},
    component::StyledExt as _,
    prelude::*,
    *,
};
use jiff::SignedDuration;
use mia_domain::{
    Act, ChangeKind, Entry, Inquiry, Passage, Response, Subject, ToolCall, ToolEnd, ToolKind,
};

use super::{
    Conversation, TextOf,
    acts::{Acts, MARKS},
    copy_button,
    find::Part,
    prose::Flow,
    rows::Step,
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Icon, KeyboardRing as _, Language, Sign,
    Surfaces as _, TextSize as _, Work,
    closeup::Place,
    controls::{changed_lines, count_lines, diff, line_counts},
    height, pt, radius, sign, spoken, work_icon,
};

/// So many steps are told one by one. Of more, only a summary is shown and, while the agent
/// works, the last of them.
const TOLD: usize = 3;

/// So many lines of what a tool gave back are shown before the user asks for the rest.
const LINES: usize = 12;
/// It is not worth asking for less than this.
const FEW_LINES: usize = 3;
/// More is not even shown then. It can be copied.
const MOST_LINES: usize = 1000;

/// A step with all that is known of it.
enum Told {
    /// They lead to what they were about.
    Acts(Acts),
    /// It opens to everything that is known about it.
    More(More),
}

enum More {
    Tool {
        call: ToolCall,
        output: String,
        /// `None` while it runs.
        end: Option<ToolEnd>,
        /// How long it took, or has been running.
        took: Option<SignedDuration>,
    },
    Thought {
        text: String,
        is_over: bool,
    },
    /// The user has allowed or forbidden something that never came to be.
    Allowed(ToolCall),
}

/// How much of a step is seen below its row.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Opening {
    Closed,
    /// It has opened by itself, and shows what came of it.
    Gist,
    /// The user wants to know everything.
    Whole,
}

/// What counts when several steps are summed up.
pub(super) enum Counted<'a> {
    /// So many things done with mia's own tools, other than those for the browser.
    Acts(usize),
    /// Something done with a page.
    Browser,
    Tool(&'a ToolCall, Option<ToolEnd>),
    Thought,
}

impl<'a> Counted<'a> {
    /// `None` if the entry is no work, or is told by itself.
    pub(super) fn of(entry: &'a Entry) -> Option<Self> {
        Some(match entry {
            Entry::Tool { call, end, .. } => Self::Tool(call, Some(*end)),
            Entry::Passage(Passage::Reasoning(_)) => Self::Thought,
            Entry::Act(Act::Page(_)) => Self::Browser,
            _ => return None,
        })
    }
}

impl Told {
    fn work(&self) -> Option<Counted<'_>> {
        Some(match self {
            Self::Acts(acts) if acts.in_browser() => Counted::Browser,
            Self::Acts(acts) => Counted::Acts(acts.count()),
            Self::More(More::Tool { call, end, .. }) => Counted::Tool(call, *end),
            Self::More(More::Thought { .. }) => Counted::Thought,
            Self::More(More::Allowed(_)) => return None,
        })
    }
}

impl More {
    /// Whether it is worth being seen without a question: changes once they are made, and what a
    /// command says while it is what the agent is at.
    fn opens_itself(&self, is_present: bool) -> bool {
        let Self::Tool {
            call, output, end, ..
        } = self
        else {
            return false;
        };
        let has_changed = *end == Some(ToolEnd::Succeeded) && !call.changes.is_empty();
        let speaks = call.kind == ToolKind::Run && !output.trim().is_empty();
        has_changed || is_present && speaks
    }
}

impl Conversation {
    pub(super) fn steps(
        &mut self,
        steps: &[Step],
        is_last: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let told: Vec<_> = self.told(steps, cx);
        if told.is_empty() {
            return div().into_any_element();
        }
        let start = self.start(steps, cx);
        let (count, folds) = (told.len(), told.len() > TOLD);
        let is_open = self.open_work.contains(&start);
        let goes_on = is_last && self.state(cx).is_some_and(|it| it.state.is_running());
        let untold = match (folds && !is_open, goes_on) {
            (false, _) => 0,
            (true, false) => count,
            (true, true) => count - TOLD,
        };
        let summary = folds.then(|| {
            let summed_up = if is_open { &told[..] } else { &told[..untold] };
            let words = summed_up.iter().filter_map(|(_, told)| told.work());
            let words = capitalized(&cx.language().work(words));
            self.summary(start, words, is_open, cx)
        });
        // Whoever has asked for all of it wants to see how it went on before the details.
        let shows_itself = !(folds && is_open);
        let rows: Vec<_> = (told.into_iter().enumerate().skip(untold))
            .map(|(nth, (step, told))| match told {
                Told::Acts(acts) => self.acts(acts, cx),
                Told::More(more) => {
                    let is_present = goes_on && nth + 1 == count;
                    let opening = match self.opened.get(&step) {
                        Some(true) => Opening::Whole,
                        None if shows_itself && more.opens_itself(is_present) => Opening::Gist,
                        _ => Opening::Closed,
                    };
                    self.step(step, more, opening, cx)
                }
            })
            .collect();
        div()
            .id(("work", start.unsigned_abs()))
            .v_flex()
            .my(pt(6.))
            .py(pt(5.))
            .card(cx)
            .children(summary)
            .children(rows)
            .into_any_element()
    }

    /// The place of the first step, by which a stretch of work is known.
    pub(super) fn start(&self, steps: &[Step], cx: &App) -> Place {
        match steps.first() {
            Some(Step::Entry(place) | Step::Act(place)) => *place,
            // The first entry that comes of it will have this place.
            _ => (self.closeup.read(cx).events().next_back()).map_or(0, |(place, _)| place + 1),
        }
    }

    /// Looks up the steps, and leaves out what another step says already.
    fn told(&self, steps: &[Step], cx: &App) -> Vec<(Step, Told)> {
        let closeup = self.closeup.read(cx);
        let live = closeup.live();
        let event = |step: &Step| match step {
            Step::Entry(place) | Step::Act(place) => closeup.event(*place),
            _ => None,
        };
        let entry = |step: &Step| event(step).map(|event| &event.entry);
        let now = cx.background_executor().now();
        let known_calls: HashSet<&str> = steps
            .iter()
            .filter_map(|step| match (step, entry(step)) {
                (Step::Running(call), _) => Some(call.as_str()),
                (_, Some(Entry::Tool { call, .. })) => Some(call.id.as_str()),
                _ => None,
            })
            .collect();
        let tell = |step: &Step| -> Option<More> {
            match step {
                Step::Thinking => match &live.writing {
                    Some(Passage::Reasoning(text)) => Some(More::Thought {
                        text: text.clone(),
                        is_over: false,
                    }),
                    _ => None,
                },
                Step::Running(id) => {
                    let running = live.running.iter().find(|it| it.call.id == *id)?;
                    Some(More::Tool {
                        call: running.call.clone(),
                        output: running.output.clone(),
                        end: None,
                        took: (closeup.runs_for(id, now))
                            .and_then(|time| SignedDuration::try_from(time).ok()),
                    })
                }
                Step::Entry(_) => match entry(step)? {
                    Entry::Tool { call, end, output } => Some(More::Tool {
                        call: call.clone(),
                        output: output.clone(),
                        end: Some(*end),
                        took: event(step)?.took,
                    }),
                    Entry::Passage(Passage::Reasoning(text)) => Some(More::Thought {
                        text: text.clone(),
                        is_over: true,
                    }),
                    Entry::Answered {
                        inquiry:
                            Inquiry {
                                subject: Subject::Tool { call, .. },
                                ..
                            },
                        response: Response::Approval(_),
                    } if !known_calls.contains(call.id.as_str()) => {
                        Some(More::Allowed(call.clone()))
                    }
                    _ => None,
                },
                Step::Act(_) => None,
            }
        };
        let workbench = self.desk.read(cx).workbench();
        let mut told = Vec::<(Step, Told)>::new();
        for step in steps {
            if let (Step::Entry(place) | Step::Act(place), Some(Entry::Act(act))) =
                (step, entry(step))
            {
                let next = Acts::new(*place, act, cx.language(), workbench);
                if let Some((_, Told::Acts(acts))) = told.last_mut()
                    && acts.join(&next)
                {
                    continue;
                }
                told.push((step.clone(), Told::Acts(next)));
            } else if let Some(more) = tell(step) {
                told.push((step.clone(), Told::More(more)));
            }
        }
        told
    }

    fn summary(
        &self,
        start: Place,
        words: String,
        is_open: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let words = SharedString::from(words);
        in_card(line("summary", words.clone(), is_open, cx))
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.open_work.remove(&start) {
                    this.open_work.insert(start);
                }
                cx.notify();
            }))
            .child(chevron(is_open, cx))
            .child(div().min_w_0().truncate().child(words))
    }

    fn step(
        &mut self,
        step: Step,
        more: More,
        opening: Opening,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let l = cx.language();
        let p = cx.palette();
        let is_open = opening != Opening::Closed;
        let id = match &step {
            Step::Entry(place) | Step::Act(place) => {
                ElementId::from(("step", place.unsigned_abs()))
            }
            Step::Thinking => "thinking".into(),
            Step::Running(call) => ElementId::Name(call.clone().into()),
        };
        let Head {
            name,
            picture,
            words: [before, title, after],
            is_code,
            state,
            took,
        } = Head::of(&more, l, cx);
        let changes = match &more {
            More::Tool { call, .. } => &call.changes[..],
            _ => &[],
        };
        let found = match &step {
            Step::Entry(place) => [Part::Title, Part::Changes]
                .into_iter()
                .find(|part| self.is_found(*place, *part))
                .map(|part| (*place, part)),
            _ => None,
        };
        let bring = found.and_then(|(place, part)| self.bring(place, part));
        let toggle = {
            let step = step.clone();
            cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.opened.insert(step.clone(), !is_open);
                cx.notify();
            })
        };
        let words = |words: String| (!words.is_empty()).then(|| div().flex_none().child(words));
        let title = div()
            .min_w_0()
            .truncate()
            .map(|title| if is_code { title.code() } else { title })
            .text_color(p.ink)
            .child(title);
        let state = state.map(|(state, word)| {
            div()
                .h_flex()
                .flex_none()
                .gap(pt(5.))
                .children(word.map(|word| spoken(word).second().text_color(p.soft)))
                .child(sign(state, pt(13.), cx))
        });
        let head = in_card(line("line", name, is_open, cx))
            .on_click(toggle)
            .when(found.is_some(), |line| line.bg(p.quiet))
            .relative()
            .children(bring)
            .child(picture)
            .children(words(before))
            .child(title)
            .children(words(after))
            .children((!changes.is_empty()).then(|| line_counts(count_lines(changes), cx)))
            .child(
                div()
                    .flex_none()
                    .opacity(0.)
                    .group_hover("line", |it| it.opacity(1.))
                    .child(chevron(is_open, cx)),
            )
            .child(div().flex_1())
            .children(took.map(|took| {
                spoken(took)
                    .flex_none()
                    .second()
                    .tabular()
                    .text_color(p.faint)
            }))
            .children(state);
        let all = is_open.then(|| {
            div()
                .v_flex()
                .gap(pt(6.))
                .pt(pt(2.))
                .pb(pt(8.))
                .children(self.below(&step, more, opening, cx))
        });
        div()
            .id(id)
            .v_flex()
            .child(head)
            .children(all)
            .into_any_element()
    }

    /// Brings the line it is laid over on the screen, if that is due for what was found in it.
    pub(super) fn bring(&mut self, place: Place, part: Part) -> Option<impl IntoElement + use<>> {
        self.take_due(place, part).then(|| {
            canvas(
                |bounds, window, _| window.request_autoscroll(bounds),
                |_, (), _, _| {},
            )
            .absolute()
            .size_full()
        })
    }

    /// What is known of a step.
    fn below(
        &mut self,
        step: &Step,
        more: More,
        opening: Opening,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let l = cx.language();
        let p = cx.palette();
        let (call, output) = match more {
            More::Thought { text, is_over } => {
                let (of, flow) = match step {
                    Step::Entry(place) => (TextOf::Entry(*place), Flow::Still),
                    _ => (TextOf::Writing, Flow::Streaming),
                };
                let flow = if is_over { Flow::Still } else { flow };
                let prose = self.prose(of, &text, flow, cx);
                let text = set_in(div()).list().line_height(relative(1.6));
                let text = text.text_color(p.soft);
                return vec![text.child(prose).into_any_element()];
            }
            More::Allowed(call) => (call, String::new()),
            More::Tool { call, output, .. } => (call, output),
        };
        let kind = call.kind;
        let mut all = Vec::new();
        if call.changes.is_empty() {
            if opening == Opening::Whole && tells_more(&call) {
                all.push(self.block(step, l.input(), &call.input, Part::Input, kind, cx));
            }
        } else {
            let lines: usize = (call.changes.iter().flat_map(|change| &change.hunks))
                .map(|hunk| hunk.lines.len())
                .sum();
            let is_whole = self.unabridged.contains(step);
            let is_long = lines >= LINES + FEW_LINES;
            let limit = match (is_long, is_whole) {
                (true, false) => LINES,
                _ => MOST_LINES,
            };
            match &call.changes[..] {
                // Its name stands in the row above.
                [one] => all.extend(changed_lines(one, limit, cx).map(|it| it.into_any_element())),
                several => all.push(diff(several, limit, cx).into_any_element()),
            }
            if is_long {
                let rest = self.rest(step.clone(), is_whole, cx);
                all.push(div().flex().ml(pt(2.)).child(rest).into_any_element());
            }
        }
        // What came of a change is the change.
        let is_wanted = opening == Opening::Whole || call.changes.is_empty();
        if is_wanted && !output.is_empty() {
            all.push(self.block(step, l.output(), &output, Part::Output, kind, cx));
        }
        if all.is_empty() {
            let nothing = l.nothing_more_is_known();
            all.push(
                set_in(div())
                    .list()
                    .text_color(p.faint)
                    .child(nothing)
                    .into_any_element(),
            );
        }
        all
    }

    /// Text that a program has read or written.
    fn block(
        &mut self,
        step: &Step,
        name: &'static str,
        text: &str,
        part: Part,
        kind: ToolKind,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = cx.palette();
        let is_whole = self.unabridged.contains(step);
        let limit = if is_whole { MOST_LINES } else { LINES };
        let text = text.trim_end_matches('\n');
        let cut = Cut::of(part, kind);
        let (shown, hidden) = cut.apply(text, limit);
        let from = match cut {
            Cut::Beginning => text.len() - shown.len(),
            Cut::End => 0,
        };
        let content = match step {
            Step::Entry(place) => self.found_text("text", shown, from, *place, part, cx),
            _ => SelectableText::new("text", shown.to_owned()).in_paint_order(),
        };
        let left_out = (hidden > 0).then(|| {
            div()
                .text_color(p.faint)
                .child(cx.language().more_lines(hidden))
        });
        let (above, below) = match cut {
            Cut::Beginning => (left_out, None),
            Cut::End => (None, left_out),
        };
        let has_rest = hidden > 0 || is_whole;
        set_in(div())
            .id(name)
            .role(Role::Group)
            .aria_label(format!("{name}: {shown}"))
            .test_support()
            .relative()
            .v_flex()
            .well(cx)
            .px(pt(10.))
            .py(pt(6.))
            .code()
            .children(above)
            .child(div().pr(pt(20.)).child(content))
            .children(below)
            .child(
                div()
                    .absolute()
                    .top(pt(4.))
                    .right(pt(4.))
                    .child(copy_button("copy", text.to_owned(), cx)),
            )
            .children(has_rest.then(|| {
                let rest = self.rest(step.clone(), is_whole, cx);
                div().flex().mt(pt(4.)).ml(pt(-10.)).child(rest)
            }))
            .into_any_element()
    }
}

/// Which part of a long text is left out.
#[derive(Clone, Copy)]
pub(super) enum Cut {
    Beginning,
    End,
}

impl Cut {
    pub(super) fn of(part: Part, kind: ToolKind) -> Self {
        match (part, kind) {
            // The end of what a command says tells how it went.
            (Part::Output, ToolKind::Run) => Self::Beginning,
            _ => Self::End,
        }
    }

    /// Whether this part of a text is shown before the user asks for the rest.
    pub(super) fn is_shown(self, text: &str, part: &Range<usize>) -> bool {
        let text = text.trim_end_matches('\n');
        let (shown, _) = self.apply(text, LINES);
        match self {
            Self::Beginning => part.start >= text.len() - shown.len(),
            Self::End => part.end <= shown.len(),
        }
    }

    /// What remains, and how many lines do not.
    fn apply(self, text: &str, limit: usize) -> (&str, usize) {
        let count = text.lines().count();
        let hidden = count.saturating_sub(limit);
        if hidden < FEW_LINES {
            return (text, 0);
        }
        let at = |line: usize| {
            text.match_indices('\n')
                .nth(line - 1)
                .map_or(0, |(at, _)| at)
        };
        let shown = match self {
            Self::Beginning => &text[at(hidden) + 1..],
            Self::End => &text[..at(limit)],
        };
        (shown, hidden)
    }
}

/// The row that stands for a step.
struct Head {
    /// All of it, for whoever hears it.
    name: String,
    picture: component::Icon,
    /// What it was done to, with what is said before that and after it.
    words: [String; 3],
    is_code: bool,
    /// With a word if it did not end as it should.
    state: Option<(Sign, Option<&'static str>)>,
    took: Option<String>,
}

impl Head {
    fn of(more: &More, l: Language, cx: &App) -> Self {
        let plain = |name: String, picture| Self {
            words: [String::new(), name.clone(), String::new()],
            name,
            picture,
            is_code: false,
            state: None,
            took: None,
        };
        match more {
            More::Tool {
                call, end, took, ..
            } => {
                let title = first_line(&call.title);
                let runs = end.is_none();
                let ended = end.and_then(|end| l.end(end));
                let took = took.and_then(|took| l.lasted(took));
                // Nobody wants to hear another name every second.
                let heard = took.clone().filter(|_| !runs);
                let say = |title: &str| match (&call.changes[..], end) {
                    ([one], Some(ToolEnd::Succeeded)) => l.changed(&one.kind, title),
                    _ => l.tool(call.kind, runs, title),
                };
                let changed = (!call.changes.is_empty()).then(|| {
                    let (added, removed) = count_lines(&call.changes);
                    l.lines_changed(added, removed)
                });
                let name = [Some(say(&title)), changed, ended.map(Into::into), heard];
                let name: Vec<_> = name.into_iter().flatten().collect();
                let [before, after] = match call.kind {
                    // A command says itself what it does.
                    ToolKind::Run => [String::new(), String::new()],
                    _ => around(say),
                };
                let is_code = !matches!(
                    call.kind,
                    ToolKind::Search | ToolKind::Mia | ToolKind::Other
                );
                let state = match end {
                    None => Some((Sign::AtWork, None)),
                    Some(_) => ended.map(|word| (Sign::from(*end), Some(word))),
                };
                Self {
                    name: name.join(l.between_clauses()),
                    picture: work_icon(call.kind, cx).flex_none(),
                    words: [before, title, after],
                    is_code,
                    state,
                    took,
                }
            }
            More::Thought { text, is_over } => {
                let hint = if *is_over {
                    hint(text.lines())
                } else {
                    hint(text.lines().rev())
                };
                let picture = work_icon(Work::Thinking, cx).flex_none();
                plain(l.thought(*is_over, &hint), picture)
            }
            More::Allowed(call) => {
                let picture = Icon::Permission.filled().flex_none();
                let picture = picture.text_color(cx.palette().plain.sign);
                plain(l.answered(&first_line(&call.title)), picture)
            }
        }
    }
}

/// What a sentence says before the name of what it is about, and after it.
fn around(say: impl Fn(&str) -> String) -> [String; 2] {
    let form = say(MARKS[0]);
    let (before, after) = form.split_once(MARKS[0]).unwrap_or((&form, ""));
    [before.trim().into(), after.trim().into()]
}

/// A line that opens and closes what is below it.
pub(super) fn line(
    id: &'static str,
    name: impl Into<SharedString>,
    is_open: bool,
    cx: &App,
) -> base::Button {
    let p = cx.palette();
    base::Button::new(id)
        .accessibility_label(name)
        .aria_expanded(is_open)
        .keyboard_ring(cx)
        .group("line")
        .justify_start()
        .h(height::CONTROL)
        .px(pt(6.))
        .gap(pt(6.))
        .rounded(radius::CONTROL)
        .detail()
        .text_color(p.soft)
        .hover(|line| line.bg(p.hover))
}

/// A row in a card. What it says begins 12 from the edge.
pub(super) fn in_card<T: Styled>(row: T) -> T {
    row.mx(pt(5.)).px(pt(7.)).gap(pt(8.))
}

/// What belongs to a row and lies below it.
fn set_in(content: Div) -> Div {
    content.mx(pt(12.))
}

pub(super) fn chevron(is_open: bool, cx: &App) -> component::Icon {
    let icon = match is_open {
        true => Icon::Down,
        false => Icon::Forward,
    };
    icon.regular()
        .flex_none()
        .size(pt(12.))
        .text_color(cx.palette().faint)
}

/// Whether the input says more than the title.
pub(super) fn tells_more(call: &ToolCall) -> bool {
    let input = call.input.trim();
    let only = input.split_once(": ").map_or(input, |(_, value)| value);
    !input.is_empty() && only != call.title.trim()
}

/// The text as the beginning of a line.
pub(super) fn capitalized(text: &str) -> String {
    let mut letters = text.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect()
}

fn first_line(text: &str) -> String {
    let mut lines = text.trim().lines();
    let first = lines.next().unwrap_or_default();
    match lines.next() {
        Some(_) => format!("{first} …"),
        None => first.into(),
    }
}

/// The first line with something on it, without the marks of Markdown.
fn hint<'a>(mut lines: impl Iterator<Item = &'a str>) -> String {
    let marks = |c: char| c.is_whitespace() || "#*_`>-".contains(c);
    lines
        .find_map(|line| Some(line.trim_matches(marks)).filter(|line| !line.is_empty()))
        .unwrap_or_default()
        .replace("**", "")
        .replace('`', "")
}

impl Language {
    /// What several steps came to.
    pub(super) fn work<'a>(self, steps: impl Iterator<Item = Counted<'a>>) -> String {
        let mut calls = HashMap::<ToolKind, HashSet<(&str, usize)>>::new();
        let (mut acts, mut failed, mut thoughts) = (0, 0, 0);
        let mut in_browser = false;
        for (nth, work) in steps.enumerate() {
            match work {
                Counted::Acts(count) => acts += count,
                Counted::Browser => in_browser = true,
                Counted::Tool(call, end) => {
                    // The same file read twice is still one file.
                    let which = match call.kind {
                        ToolKind::Read | ToolKind::Edit => 0,
                        _ => nth,
                    };
                    let calls = calls.entry(call.kind).or_default();
                    calls.insert((&call.title, which));
                    failed += usize::from(end == Some(ToolEnd::Failed));
                }
                Counted::Thought => thoughts += 1,
            }
        }
        let count = |kind| calls.get(&kind).map_or(0, HashSet::len);
        let mut said: Vec<_> = [
            (
                count(ToolKind::Read),
                self.read_files(count(ToolKind::Read)),
            ),
            (
                count(ToolKind::Edit),
                self.changed_files(count(ToolKind::Edit)),
            ),
            (
                count(ToolKind::Search),
                self.searched_times(count(ToolKind::Search)),
            ),
            (
                count(ToolKind::Run),
                self.ran_commands(count(ToolKind::Run)),
            ),
            (
                count(ToolKind::Fetch),
                self.opened_pages(count(ToolKind::Fetch)),
            ),
            (
                count(ToolKind::Other),
                self.used_other_tools(count(ToolKind::Other)),
            ),
        ]
        .into_iter()
        .filter_map(|(count, words)| (count > 0).then_some(words))
        .collect();
        if in_browser {
            said.push(self.did_use_browser().into());
        }
        if acts > 0 {
            said.push(self.did_things(acts));
        }
        if said.is_empty() && thoughts > 0 {
            said.push(self.thought_about_it().into());
        }
        if failed > 0 {
            said.push(self.how_many_failed(failed));
        }
        said.join(self.between_clauses())
    }

    /// What a tool does or did.
    fn tool(self, kind: ToolKind, runs: bool, title: &str) -> String {
        match kind {
            _ if runs => self.doing_with(kind, title),
            ToolKind::Read => self.has_read(title),
            ToolKind::Edit => self.has_changed(title),
            ToolKind::Search => self.searched_for(title),
            ToolKind::Run => self.has_run(title),
            ToolKind::Fetch => self.has_opened(title),
            ToolKind::Mia | ToolKind::Other => self.has_used(title),
        }
    }

    /// What was done to a file.
    fn changed(self, kind: &ChangeKind, file: &str) -> String {
        match kind {
            ChangeKind::Edited => self.has_changed(file),
            ChangeKind::Created => self.has_created_file(file),
            ChangeKind::Deleted => self.has_deleted_file(file),
            ChangeKind::Moved { from } => self.has_moved_file(file, from),
        }
    }

    /// How a tool ended, if that is worth a word.
    fn end(self, end: ToolEnd) -> Option<&'static str> {
        Some(match end {
            ToolEnd::Succeeded => return None,
            ToolEnd::Failed => self.tool_failed(),
            ToolEnd::Denied => self.not_allowed(),
            ToolEnd::Canceled => self.tool_cut_off(),
        })
    }

    fn thought(self, is_over: bool, hint: &str) -> String {
        match (is_over, hint) {
            (true, "") => self.thought_once().into(),
            (false, "") => self.thinking().into(),
            (true, _) => self.thought_that(hint),
            (false, _) => self.thinking_that(hint),
        }
    }
}

#[cfg(test)]
mod tests {
    use mia_domain::{ToolCall, ToolEnd, ToolKind};

    use super::{Counted, Cut, LINES, hint};
    use crate::Language;

    #[test]
    fn a_long_output_loses_its_beginning_or_its_end() {
        let text = "1\n2\n3\n4\n5";
        assert_eq!(Cut::Beginning.apply(text, 2), ("4\n5", 3));
        assert_eq!(Cut::End.apply(text, 1), ("1", 4));
        // Nobody has to ask for a line or two.
        assert_eq!(Cut::End.apply(text, 3), (text, 0));
    }

    #[test]
    fn a_part_that_was_left_out_is_not_shown() {
        let text = "line\n".repeat(2 * LINES);
        let (first, last) = (0..4, text.len() - 5..text.len() - 1);
        assert!(Cut::End.is_shown(&text, &first) && !Cut::End.is_shown(&text, &last));
        assert!(Cut::Beginning.is_shown(&text, &last) && !Cut::Beginning.is_shown(&text, &first));
    }

    #[test]
    fn a_hint_is_the_first_line_that_says_something() {
        let thought = "\n**Checking the decoder**\n\nIt drops *bytes*.\n\n---\n";
        assert_eq!(hint(thought.lines()), "Checking the decoder");
        assert_eq!(hint(thought.lines().rev()), "It drops *bytes*.");
        let named = "It is **not** in `src/cart.py`.";
        assert_eq!(hint(named.lines()), "It is not in src/cart.py.");
        assert_eq!(hint("".lines()), "");
    }

    #[test]
    fn work_is_summed_up_in_a_line() {
        let call = |kind, title: &str| ToolCall {
            id: String::new(),
            kind,
            title: title.into(),
            input: String::new(),
            changes: Vec::new(),
        };
        let calls = [
            (call(ToolKind::Read, "a.rs"), ToolEnd::Succeeded),
            (call(ToolKind::Read, "b.rs"), ToolEnd::Succeeded),
            (call(ToolKind::Read, "a.rs"), ToolEnd::Succeeded),
            (call(ToolKind::Run, "cargo test"), ToolEnd::Failed),
            (call(ToolKind::Run, "cargo test"), ToolEnd::Succeeded),
            (call(ToolKind::Edit, "a.rs"), ToolEnd::Succeeded),
        ];
        let steps = || {
            let calls = calls
                .iter()
                .map(|(call, end)| Counted::Tool(call, Some(*end)));
            std::iter::once(Counted::Thought).chain(calls)
        };
        assert_eq!(
            Language::EN.work(steps()),
            "read 2 files, changed 1 file, ran 2 commands, 1 failed"
        );
        assert_eq!(
            Language::ZH_HANS.work(steps()),
            "读取了 2 个文件，修改了 1 个文件，运行了 2 条命令，1 次失败"
        );
        let few = |steps: Vec<Counted>| Language::EN.work(steps.into_iter());
        assert_eq!(few(vec![Counted::Thought]), "thought about it");
        assert_eq!(
            few(vec![Counted::Thought, Counted::Acts(1)]),
            "did one thing in Mia"
        );
        assert_eq!(
            few(vec![Counted::Browser, Counted::Browser]),
            "used the browser"
        );
    }
}
