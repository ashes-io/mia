//! What the agent does and thinks on the way: a quiet line for each step, which opens to
//! everything that is known about it.

use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

use gpui_kit::{
    assets::IconName,
    base::{self, SelectableText},
    component::{Icon, StyledExt as _},
    prelude::*,
    *,
};
use jiff::SignedDuration;
use mia_domain::{Entry, Inquiry, Passage, Response, Subject, ToolCall, ToolEnd, ToolKind};

use super::{
    Conversation, TextOf, copy_button,
    find::Part,
    prose::{Flow, prose},
    rows::Step,
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, KeyboardRing as _, Language, TextSize as _,
    closeup::Place,
    controls::{diff, line_counts},
    spoken,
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
const DIFF_LINES: usize = 60;

/// A step with all that is known of it.
enum Told {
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

impl Conversation {
    pub(super) fn steps(
        &mut self,
        steps: &[Step],
        is_last: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let told: Vec<_> = self.told(steps, cx);
        let start = self.start(steps, cx);
        let folds = told.len() > TOLD;
        let is_open = self.open_work.contains(&start);
        let goes_on = is_last && self.state(cx).is_some_and(|it| it.state.is_running());
        let untold = match (folds && !is_open, goes_on) {
            (false, _) => 0,
            (true, false) => told.len(),
            (true, true) => told.len() - TOLD,
        };
        let summary = folds.then(|| {
            let summed_up = if is_open { &told[..] } else { &told[..untold] };
            let words = cx.language().work(summed_up.iter().map(|(_, told)| told));
            self.summary(start, words, is_open, cx)
        });
        let lines: Vec<_> = (told.into_iter().skip(untold))
            .map(|(step, told)| self.step(step, told, cx))
            .collect();
        div()
            .id(("work", start.unsigned_abs()))
            .v_flex()
            .py(px(4.))
            // The text of a line stands under that of the conversation, not its frame.
            .mx(px(-8.))
            .children(summary)
            .children(lines)
            .into_any_element()
    }

    /// The place of the first step, by which a stretch of work is known.
    pub(super) fn start(&self, steps: &[Step], cx: &App) -> Place {
        match steps.first() {
            Some(Step::Entry(place)) => *place,
            // The first entry that comes of it will have this place.
            _ => (self.closeup.read(cx).events().next_back()).map_or(0, |(place, _)| place + 1),
        }
    }

    /// Looks up the steps, and leaves out what another step says already.
    fn told(&self, steps: &[Step], cx: &App) -> Vec<(Step, Told)> {
        let closeup = self.closeup.read(cx);
        let live = closeup.live();
        let event = |step: &Step| match step {
            Step::Entry(place) => closeup.event(*place),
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
        let tell = |step: &Step| -> Option<Told> {
            match step {
                Step::Thinking => match &live.writing {
                    Some(Passage::Reasoning(text)) => Some(Told::Thought {
                        text: text.clone(),
                        is_over: false,
                    }),
                    _ => None,
                },
                Step::Running(id) => {
                    let running = live.running.iter().find(|it| it.call.id == *id)?;
                    Some(Told::Tool {
                        call: running.call.clone(),
                        output: running.output.clone(),
                        end: None,
                        took: (closeup.runs_for(id, now))
                            .and_then(|time| SignedDuration::try_from(time).ok()),
                    })
                }
                Step::Entry(_) => match entry(step)? {
                    Entry::Tool { call, end, output } => Some(Told::Tool {
                        call: call.clone(),
                        output: output.clone(),
                        end: Some(*end),
                        took: event(step)?.took,
                    }),
                    Entry::Passage(Passage::Reasoning(text)) => Some(Told::Thought {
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
                        Some(Told::Allowed(call.clone()))
                    }
                    _ => None,
                },
            }
        };
        let told = steps.iter().map(|step| Some((step.clone(), tell(step)?)));
        told.flatten().collect()
    }

    fn summary(
        &self,
        start: Place,
        words: String,
        is_open: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let words = SharedString::from(words);
        line("summary", words.clone(), is_open, cx)
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.open_work.remove(&start) {
                    this.open_work.insert(start);
                }
                cx.notify();
            }))
            .child(chevron(is_open, cx))
            .child(div().min_w_0().truncate().child(words))
    }

    fn step(&mut self, step: Step, told: Told, cx: &mut Context<Self>) -> AnyElement {
        let l = cx.language();
        let p = cx.palette();
        let is_open = self.open_steps.contains(&step);
        let id = match &step {
            Step::Entry(place) => ElementId::from(("step", place.unsigned_abs())),
            Step::Thinking => "thinking".into(),
            Step::Running(call) => ElementId::Name(call.clone().into()),
        };
        let icon = |icon: IconName, color: Rgba| {
            Icon::new(icon).size(px(14.)).flex_none().text_color(color)
        };
        let took = match &told {
            Told::Tool { took, .. } => took.and_then(|took| l.lasted(took)),
            _ => None,
        };
        let (name, picture, title, end) = match &told {
            Told::Tool { call, end, .. } => {
                let title = first_line(&call.title);
                let color = match end {
                    Some(ToolEnd::Failed) => p.removed,
                    Some(_) => p.faint,
                    None => p.jade,
                };
                let is_code = !matches!(call.kind, ToolKind::Search | ToolKind::Other);
                let name = l.tool(call.kind, end.is_none(), &title, *end);
                let name = match &took {
                    Some(took) if end.is_some() => format!("{name}{}{took}", l.pick(", ", "，")),
                    // Nobody wants to hear another name every second.
                    _ => name,
                };
                (
                    name,
                    icon(sign(call.kind), color),
                    div()
                        .min_w_0()
                        .truncate()
                        .child(title)
                        .map(|title| if is_code { title.code() } else { title }),
                    end.and_then(|end| l.end(end)),
                )
            }
            Told::Thought { text, is_over } => {
                let hint = if *is_over {
                    hint(text.lines())
                } else {
                    hint(text.lines().rev())
                };
                let name = l.thought(*is_over, &hint);
                let title = div().min_w_0().truncate().child(name.clone());
                (name, icon(IconName::Lightbulb, p.faint), title, None)
            }
            Told::Allowed(call) => {
                let name = l.answered(&first_line(&call.title));
                let title = div().min_w_0().truncate().child(name.clone());
                (name, icon(IconName::Hand, p.faint), title, None)
            }
        };
        let changes = match &told {
            Told::Tool { call, .. } => &call.changes[..],
            _ => &[],
        };
        let found = match &step {
            Step::Entry(place) => [Part::Title, Part::Changes]
                .into_iter()
                .find(|part| self.is_found(*place, *part))
                .map(|part| (*place, part)),
            _ => None,
        };
        let is_due = found.is_some_and(|(place, part)| self.take_due(place, part));
        // Brings the line on the screen.
        let bring = is_due.then(|| {
            canvas(
                |bounds, window, _| window.request_autoscroll(bounds),
                |_, (), _, _| {},
            )
            .absolute()
            .size_full()
        });
        let toggle = {
            let step = step.clone();
            cx.listener(move |this, _: &ClickEvent, _, cx| {
                if !this.open_steps.remove(&step) {
                    this.open_steps.insert(step.clone());
                }
                cx.notify();
            })
        };
        let head = line("line", name, is_open, cx)
            .on_click(toggle)
            .when(found.is_some(), |line| line.bg(p.jade_tint))
            .relative()
            .children(bring)
            .child(picture)
            .child(title)
            .children((!changes.is_empty()).then(|| line_counts(changes, cx)))
            .children(
                [end.map(SharedString::from), took.map(SharedString::from)]
                    .into_iter()
                    .flatten()
                    .map(|word| spoken(word).flex_none().label().text_color(p.faint)),
            )
            .child(
                div()
                    .flex_none()
                    .when(!is_open, |it| {
                        it.opacity(0.).group_hover("line", |it| it.opacity(1.))
                    })
                    .child(chevron(is_open, cx)),
            );
        let all = is_open.then(|| {
            div()
                .v_flex()
                .gap(px(8.))
                .ml(px(14.))
                .pl(px(16.))
                .pr(px(8.))
                .pt(px(4.))
                .pb(px(10.))
                .border_l_1()
                .border_color(p.line)
                .children(self.everything(&step, told, cx))
        });
        div()
            .id(id)
            .v_flex()
            .child(head)
            .children(all)
            .into_any_element()
    }

    /// All that is known of a step.
    fn everything(&mut self, step: &Step, told: Told, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let l = cx.language();
        let p = cx.palette();
        let (call, output) = match told {
            Told::Thought { text, is_over } => {
                let (of, flow) = match step {
                    Step::Entry(place) => (TextOf::Entry(*place), Flow::Still),
                    _ => (TextOf::Writing, Flow::Streaming),
                };
                let state = self.text(of, &text, cx);
                let flow = if is_over { Flow::Still } else { flow };
                let text = div().name().line_height(relative(1.6)).text_color(p.soft);
                return vec![text.child(prose(&state, flow, cx)).into_any_element()];
            }
            Told::Allowed(call) => (call, String::new()),
            Told::Tool { call, output, .. } => (call, output),
        };
        let kind = call.kind;
        let mut all = Vec::new();
        if call.changes.is_empty() {
            if tells_more(&call) {
                all.push(self.block(
                    step,
                    l.pick("Input", "输入"),
                    &call.input,
                    Part::Input,
                    kind,
                    cx,
                ));
            }
        } else {
            let lines: usize = (call.changes.iter().flat_map(|change| &change.hunks))
                .map(|hunk| hunk.lines.len())
                .sum();
            let is_whole = self.unabridged.contains(step);
            let limit = if is_whole { MOST_LINES } else { DIFF_LINES };
            all.push(diff(&call.changes, limit, cx).into_any_element());
            if lines > DIFF_LINES {
                all.push(self.rest(step.clone(), is_whole, cx).into_any_element());
            }
        }
        if !output.is_empty() {
            all.push(self.block(
                step,
                l.pick("Output", "输出"),
                &output,
                Part::Output,
                kind,
                cx,
            ));
        }
        if all.is_empty() {
            let nothing = l.pick("Nothing more is known", "没有更多内容");
            all.push(
                div()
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
        div()
            .id(name)
            .role(Role::Group)
            .aria_label(format!("{name}: {shown}"))
            .test_support()
            .relative()
            .v_flex()
            .rounded(px(8.))
            .bg(p.canvas.alpha(0.6))
            .px(px(12.))
            .py(px(8.))
            .code()
            .children(above)
            .child(div().pr(px(24.)).child(content))
            .children(below)
            .child(
                div()
                    .absolute()
                    .top(px(4.))
                    .right(px(4.))
                    .child(copy_button("copy", text.to_owned(), cx)),
            )
            .children(has_rest.then(|| {
                let rest = self.rest(step.clone(), is_whole, cx);
                div().flex().mt(px(4.)).ml(px(-12.)).child(rest)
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

/// A line that opens and closes what is below it.
fn line(id: &'static str, name: impl Into<SharedString>, is_open: bool, cx: &App) -> base::Button {
    let p = cx.palette();
    base::Button::new(id)
        .accessibility_label(name)
        .aria_expanded(is_open)
        .keyboard_ring(cx)
        .group("line")
        .w_full()
        .justify_start()
        .h(px(28.))
        .px(px(8.))
        .gap(px(8.))
        .rounded(px(6.))
        .list()
        .text_color(p.soft)
        .hover(|line| line.bg(p.canvas.alpha(0.6)))
}

fn chevron(is_open: bool, cx: &App) -> Icon {
    let icon = match is_open {
        true => IconName::ChevronDown,
        false => IconName::ChevronRight,
    };
    Icon::new(icon)
        .size(px(14.))
        .flex_none()
        .text_color(cx.palette().faint)
}

fn sign(kind: ToolKind) -> IconName {
    match kind {
        ToolKind::Read => IconName::FileText,
        ToolKind::Edit => IconName::FilePen,
        ToolKind::Search => IconName::Search,
        ToolKind::Run => IconName::SquareTerminal,
        ToolKind::Fetch => IconName::Globe,
        ToolKind::Other => IconName::Wrench,
    }
}

/// Whether the input says more than the title.
pub(super) fn tells_more(call: &ToolCall) -> bool {
    let input = call.input.trim();
    let only = input.split_once(": ").map_or(input, |(_, value)| value);
    !input.is_empty() && only != call.title.trim()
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
        .to_owned()
}

impl Language {
    /// What several steps came to.
    fn work<'a>(self, steps: impl Iterator<Item = &'a Told>) -> String {
        let mut calls = HashMap::<ToolKind, HashSet<(&str, usize)>>::new();
        let (mut failed, mut thoughts) = (0, 0);
        for (nth, told) in steps.enumerate() {
            match told {
                Told::Tool { call, end, .. } => {
                    // The same file read twice is still one file.
                    let which = match call.kind {
                        ToolKind::Read | ToolKind::Edit => 0,
                        _ => nth,
                    };
                    let calls = calls.entry(call.kind).or_default();
                    calls.insert((&call.title, which));
                    failed += usize::from(*end == Some(ToolEnd::Failed));
                }
                Told::Thought { .. } => thoughts += 1,
                Told::Allowed(_) => {}
            }
        }
        let count = |kind| calls.get(&kind).map_or(0, HashSet::len);
        let parts = [
            (
                count(ToolKind::Read),
                ["read", "file", "files"],
                ["读了", "个文件"],
            ),
            (
                count(ToolKind::Edit),
                ["changed", "file", "files"],
                ["改了", "个文件"],
            ),
            (
                count(ToolKind::Search),
                ["searched", "time", "times"],
                ["搜索了", "次"],
            ),
            (
                count(ToolKind::Run),
                ["ran", "command", "commands"],
                ["运行了", "条命令"],
            ),
            (
                count(ToolKind::Fetch),
                ["opened", "page", "pages"],
                ["打开了", "个网页"],
            ),
            (
                count(ToolKind::Other),
                ["used", "other tool", "other tools"],
                ["用了", "次其他工具"],
            ),
        ];
        let parts = parts.into_iter().filter(|(count, ..)| *count > 0);
        let mut said: Vec<_> = parts
            .map(|(count, [did, one, many], [chinese, unit])| match self {
                Self::English => format!("{did} {count} {}", if count == 1 { one } else { many }),
                Self::Chinese => format!("{chinese} {count} {unit}"),
            })
            .collect();
        if said.is_empty() && thoughts > 0 {
            said.push(self.pick("thought about it", "思考过").into());
        }
        if failed > 0 {
            said.push(match self {
                Self::English => format!("{failed} failed"),
                Self::Chinese => format!("{failed} 次失败"),
            });
        }
        let line = said.join(self.pick(", ", "，"));
        let mut letters = line.chars();
        let first = letters.next().into_iter().flat_map(char::to_uppercase);
        first.chain(letters).collect()
    }

    /// What a tool does or did.
    fn tool(self, kind: ToolKind, runs: bool, title: &str, end: Option<ToolEnd>) -> String {
        let doing = match (kind, runs) {
            (ToolKind::Read, true) => self.pick("Reading", "正在读取"),
            (ToolKind::Read, false) => self.pick("Read", "读取"),
            (ToolKind::Edit, true) => self.pick("Changing", "正在修改"),
            (ToolKind::Edit, false) => self.pick("Changed", "修改"),
            (ToolKind::Search, true) => self.pick("Searching for", "正在搜索"),
            (ToolKind::Search, false) => self.pick("Searched for", "搜索"),
            (ToolKind::Run, true) => self.pick("Running", "正在运行"),
            (ToolKind::Run, false) => self.pick("Ran", "运行"),
            (ToolKind::Fetch, true) => self.pick("Opening", "正在打开"),
            (ToolKind::Fetch, false) => self.pick("Opened", "打开"),
            (ToolKind::Other, true) => self.pick("Using", "正在使用"),
            (ToolKind::Other, false) => self.pick("Used", "使用"),
        };
        let end = end.and_then(|end| self.end(end));
        let end = end.map(|end| format!("{}{end}", self.pick(", ", "，")));
        format!("{doing} {title}{}", end.unwrap_or_default())
    }

    /// How a tool ended, if that is worth a word.
    fn end(self, end: ToolEnd) -> Option<&'static str> {
        Some(match end {
            ToolEnd::Succeeded => return None,
            ToolEnd::Failed => self.pick("failed", "失败"),
            ToolEnd::Denied => self.pick("not allowed", "未允许"),
            ToolEnd::Canceled => self.pick("cut off", "被中断"),
        })
    }

    fn thought(self, is_over: bool, hint: &str) -> String {
        let doing = match is_over {
            true => self.pick("Thought", "想过"),
            false => self.pick("Thinking", "正在思考"),
        };
        match hint {
            "" => doing.into(),
            _ => format!("{doing}{}{hint}", self.pick(": ", "：")),
        }
    }

    fn answered(self, title: &str) -> String {
        match self {
            Self::English => format!("You were asked about {title}"),
            Self::Chinese => format!("问过你：{title}"),
        }
    }

    fn more_lines(self, count: usize) -> String {
        match (self, count) {
            (Self::English, 1) => "1 more line".into(),
            (Self::English, _) => format!("{count} more lines"),
            (Self::Chinese, _) => format!("还有 {count} 行"),
        }
    }
}

#[cfg(test)]
mod tests {
    use mia_domain::{ToolCall, ToolEnd, ToolKind};

    use super::{Cut, LINES, Told, hint};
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
        assert_eq!(hint("".lines()), "");
    }

    #[test]
    fn work_is_summed_up_in_a_line() {
        let tool = |kind, title: &str, end| Told::Tool {
            call: ToolCall {
                id: String::new(),
                kind,
                title: title.into(),
                input: String::new(),
                changes: Vec::new(),
            },
            output: String::new(),
            end: Some(end),
            took: None,
        };
        let thought = || Told::Thought {
            text: "Hm".into(),
            is_over: true,
        };
        let steps = [
            thought(),
            tool(ToolKind::Read, "a.rs", ToolEnd::Succeeded),
            tool(ToolKind::Read, "b.rs", ToolEnd::Succeeded),
            tool(ToolKind::Read, "a.rs", ToolEnd::Succeeded),
            tool(ToolKind::Run, "cargo test", ToolEnd::Failed),
            tool(ToolKind::Run, "cargo test", ToolEnd::Succeeded),
            tool(ToolKind::Edit, "a.rs", ToolEnd::Succeeded),
        ];
        assert_eq!(
            Language::English.work(steps.iter()),
            "Read 2 files, changed 1 file, ran 2 commands, 1 failed"
        );
        assert_eq!(
            Language::Chinese.work(steps.iter()),
            "读了 2 个文件，改了 1 个文件，运行了 2 条命令，1 次失败"
        );
        assert_eq!(
            Language::English.work([thought()].iter()),
            "Thought about it"
        );
    }
}
