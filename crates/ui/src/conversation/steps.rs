//! What the agent does and thinks on the way: a card with a row for each step, which opens to
//! everything that is known about it.

use std::collections::HashSet;

use gpui_kit::{
    base::{self, SelectableText},
    component::StyledExt as _,
    prelude::*,
    *,
};
use jiff::SignedDuration;
use mia_domain::{
    Entry, Inquiry, Passage, Response, Subject, ToolCall, ToolEnd, ToolKind, WorkKind, count_lines,
    rows::Step,
};
use mia_language::{
    acts::Acts,
    work::{Counted, Cut, FEW_LINES, Head, LINES, MOST_LINES, capitalized, tells_more},
};

use super::{Conversation, TextOf, copy_button, find::Part, prose::Flow};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Icon, KeyboardRing as _, Language, Surfaces as _,
    TextSize as _,
    closeup::Place,
    controls::{changed_lines, diff, line_counts},
    height, pt, radius, sign, spoken, work_icon,
};

/// So many steps are told one by one. Of more, only a summary is shown and, while the agent
/// works, the last of them.
const TOLD: usize = 3;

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

    fn head(&self, l: Language) -> Head {
        match self {
            Self::Tool {
                call, end, took, ..
            } => Head::tool(call, *end, *took, *l),
            Self::Thought { text, is_over } => Head::thought(text, *is_over, *l),
            Self::Allowed(call) => Head::answered(call, *l),
        }
    }

    fn picture(&self, cx: &App) -> component::Icon {
        let picture = match self {
            Self::Tool { call, .. } => work_icon(call.kind, cx),
            Self::Thought { .. } => work_icon(WorkKind::Thinking, cx),
            Self::Allowed(_) => {
                let picture = Icon::Permission.filled();
                picture.text_color(cx.palette().plain.sign)
            }
        };
        picture.flex_none()
    }
}

impl Conversation {
    pub(super) fn steps(
        &mut self,
        steps: &[Step],
        goes_on: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let told: Vec<_> = self.told(steps, cx);
        if told.is_empty() {
            return div().into_any_element();
        }
        let start = self.start(steps, cx);
        let (count, folds) = (told.len(), told.len() > TOLD);
        let is_open = self.open_work.contains(&start);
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
                let next = Acts::new(*place, act, *cx.language(), workbench);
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
            words: [before, title, after],
            is_code,
            state,
            took,
        } = more.head(l);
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
            .child(more.picture(cx))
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
        let cut = cut_of(part, kind);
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

/// Which part of a long text of a step is left out.
pub(super) fn cut_of(part: Part, kind: ToolKind) -> Cut {
    match part {
        Part::Output => Cut::of_output(kind),
        _ => Cut::End,
    }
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
