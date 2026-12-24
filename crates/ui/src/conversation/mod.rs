//! One session as a conversation: what was said and done, and what goes on now.

mod acts;
mod aloud;
mod find;
mod notes;
mod prose;
mod rows;
mod said;
mod steps;
mod texts;
mod turns;

use std::{cell::RefCell, collections::HashSet, rc::Rc, time::Duration};

use gpui_kit::{
    base::TextSelection,
    component::{
        Sizable as _, StyledExt as _, Theme,
        clipboard::Clipboard,
        message_scroller::{MessageScroller, MessageScrollerState},
    },
    prelude::*,
    *,
};
use mia_domain::{Entry, Passage, Session, SessionId};

pub use self::{
    notes::rounded,
    prose::{Flow, prose},
    said::frame,
};

use self::{
    find::Finding,
    rows::{Earlier, Row, Rows, Step},
    texts::{TextOf, Texts},
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Closeup, Surfaces as _, TextSize as _, asking, button,
    closeup::{Change, Place},
    composer::Composer,
    pt, spoken,
    standing::standing,
    window::{
        desk::{Asked, Desk, Finds, Shown},
        entries,
    },
};

/// The entries before the ones that are known are loaded once this many rows or less are left
/// above.
const NEAR_THE_START: usize = 6;

/// Gives the answer with this number to what the agent has stopped for.
#[derive(Action, Clone, PartialEq)]
#[action(namespace = mia, no_json)]
struct GiveAnswer(usize);

const KEYS: &str = "Conversation";

pub(crate) fn init(cx: &mut App) {
    let keys = [
        "alt-1", "alt-2", "alt-3", "alt-4", "alt-5", "alt-6", "alt-7", "alt-8", "alt-9",
    ];
    let give = |(key, number)| KeyBinding::new(key, GiveAnswer(number), Some(KEYS));
    cx.bind_keys(keys.into_iter().zip(1..).map(give));
}

pub struct Conversation {
    desk: Entity<Desk>,
    session: SessionId,
    closeup: Entity<Closeup>,
    rows: Rows,
    scroller: Entity<MessageScrollerState>,
    composer: Entity<Composer>,
    texts: Texts,
    /// Steps of which everything is shown.
    open_steps: HashSet<Step>,
    /// Stretches of work that show all their steps, by the place of the first.
    open_work: HashSet<Place>,
    /// Long things that are shown to the end.
    unabridged: HashSet<Step>,
    finding: Option<Finding>,
    /// The rows that somebody can see now.
    on_screen: Rc<RefCell<HashSet<usize>>>,
    focus: FocusHandle,
    /// What a screen reader has said last by itself.
    aloud: SharedString,
    /// Shows every second how much time has passed.
    ticking: Option<Task<()>>,
}

impl Conversation {
    pub fn new(
        session: SessionId,
        desk: &Entity<Desk>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let closeup = desk.update(cx, |desk, cx| desk.closeup(session, cx));
        cx.observe(desk, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(&closeup, window, |this, _, change, window, cx| {
            this.follow(*change, window, cx);
        })
        .detach();
        cx.subscribe_in(desk, window, |this, _, Finds(session), window, cx| {
            if *session == this.session {
                this.open_find(window, cx);
            }
        })
        .detach();
        let scroller = cx.new(|cx| MessageScrollerState::new(0, cx));
        // Everything may have another height now.
        cx.observe_global::<Theme>(|this, cx| {
            this.scroller
                .update(cx, |scroller, cx| scroller.remeasure(cx));
        })
        .detach();
        let composer = cx.new(|cx| Composer::new(session, desk, &closeup, window, cx));
        let mut conversation = Self {
            desk: desk.clone(),
            session,
            rows: Rows::default(),
            scroller,
            composer,
            texts: Texts::default(),
            open_steps: HashSet::new(),
            open_work: HashSet::new(),
            unabridged: HashSet::new(),
            finding: None,
            on_screen: Rc::default(),
            focus: cx.focus_handle(),
            aloud: SharedString::default(),
            ticking: None,
            closeup,
        };
        // Somebody else may have been looking already.
        let known = conversation.closeup.read(cx).events().len();
        if conversation.closeup.read(cx).has_begun() {
            conversation.follow(Change::News(known), window, cx);
        }
        conversation
    }

    fn follow(&mut self, change: Change, window: &mut Window, cx: &mut Context<Self>) {
        let entry = |(place, event)| {
            let event: &mia_domain::Event = event;
            (place, &event.entry)
        };
        match change {
            Change::News(added) => {
                // What was there already when somebody began to look is no news.
                if self.scroller.read(cx).item_count() > 0 {
                    self.tell_aloud(added, cx);
                }
                let may_fold = self.may_fold(window, cx);
                self.hold_still(window, cx);
                self.settle(added, cx);
                let closeup = self.closeup.read(cx);
                let events = closeup.events();
                let known = events.len() - added;
                let before = self.rows.all().len();
                let entries = events.skip(known).map(entry);
                let changed = self.rows.follow(entries, closeup.live(), may_fold);
                let after = self.rows.all().len();
                self.scroller.update(cx, |scroller, cx| {
                    scroller.splice(after.min(before)..before, after.saturating_sub(before), cx);
                    scroller.remeasure_items(changed.min(after)..after.min(before), cx);
                });
                self.find_in_later(added, cx);
                self.mind_the_time(cx);
            }
            Change::Earlier(added) => {
                let earlier = self.closeup.read(cx).events().take(added).map(entry);
                let Earlier {
                    before,
                    gone,
                    within,
                } = self.rows.precede(earlier);
                self.scroller.update(cx, |scroller, cx| {
                    scroller.prepend(before, cx);
                    scroller.splice(before + 1..before + 1 + gone, within, cx);
                    scroller.remeasure_items(before..before + 1, cx);
                });
                self.on_screen.borrow_mut().clear();
                self.find_in_earlier(added, cx);
            }
            Change::Inquiries => self.ask_aloud(cx),
            Change::Failed => {}
        }
        cx.notify();
    }

    /// What was going on has become a part of the transcript, and looks as it did.
    fn settle(&mut self, added: usize, cx: &mut Context<Self>) {
        let events = self.closeup.read(cx).events();
        let known = events.len() - added;
        let mut written = None;
        for (place, event) in events.skip(known) {
            let before = match &event.entry {
                Entry::Tool { call, .. } => Step::Running(call.id.clone()),
                Entry::Passage(passage) => {
                    let (Passage::Text(text) | Passage::Reasoning(text)) = passage;
                    written.get_or_insert_with(|| (place, text.clone()));
                    Step::Thinking
                }
                _ => continue,
            };
            for kept in [&mut self.open_steps, &mut self.unabridged] {
                if kept.remove(&before) {
                    kept.insert(Step::Entry(place));
                }
            }
        }
        if let Some((place, text)) = written {
            self.texts.settle(place, &text, cx);
        }
    }

    /// Counts the seconds while a tool runs, and down to another attempt to reach the model.
    fn mind_the_time(&mut self, cx: &mut Context<Self>) {
        let live = self.closeup.read(cx).live();
        let counts = live.retrying.is_some() || !live.running.is_empty();
        if counts && self.ticking.is_none() {
            self.ticking = Some(cx.spawn(async |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            }));
        } else if !counts {
            self.ticking = None;
        }
    }

    /// Leaves what is on the screen where it is while something is selected.
    fn hold_still(&self, window: &mut Window, cx: &mut App) {
        let is_selected = TextSelection::has_selection(window, cx);
        if is_selected && self.scroller.read(cx).is_following_tail() {
            self.scroller.update(cx, |scroller, cx| {
                scroller.scroll_to_offset(scroller.logical_scroll_top(), cx);
            });
        }
    }

    fn state<'a>(&self, cx: &'a App) -> Option<&'a Session> {
        self.desk.read(cx).workbench().session(self.session)
    }

    fn row(&mut self, nth: usize, cx: &mut Context<Self>) -> AnyElement {
        // After a failure it is up to the user to try again.
        if nth < NEAR_THE_START && self.closeup.read(cx).failure().is_none() {
            self.closeup.update(cx, Closeup::load_earlier);
        }
        let Some(row) = self.rows.all().get(nth).cloned() else {
            return div().into_any_element();
        };
        let is_first = nth == 0;
        let content = match row {
            Row::Entry(place) | Row::Said(place) | Row::Aside(place) => self.entry(place, cx),
            Row::Turn(turn) => self.turn(nth, &turn, cx),
            Row::Steps(steps) => {
                let is_last = nth + 2 == self.rows.all().len();
                self.steps(&steps, is_last, cx)
            }
            Row::Writing => {
                let text = match &self.closeup.read(cx).live().writing {
                    Some(Passage::Text(text)) => text.clone(),
                    _ => String::new(),
                };
                self.passage(TextOf::Writing, &text, cx)
            }
            Row::Now => self.now(cx),
        };
        let on_screen = self.on_screen.clone();
        div()
            .on_children_prepainted(move |_, _, _| {
                on_screen.borrow_mut().insert(nth);
            })
            .id(nth)
            .w_full()
            .px(pt(16.))
            .when(is_first, |row| row.pt(pt(16.)))
            .child(content)
            .into_any_element()
    }

    /// What the agent has stopped for, right above the field, because the user can answer it or
    /// write something else.
    fn question(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let desk = &self.desk;
        let card = match desk.read(cx).question(self.session, cx)? {
            Asked::BySession(session, id) => {
                let inquiry = self.closeup.read(cx).inquiry(&id).cloned()?;
                let since = self.state(cx)?.since;
                asking::card(desk, session, &inquiry, Shown::InPlace, window, cx).since(since)
            }
            Asked::ByItem(item) => {
                let item = desk.read(cx).workbench().item(item).cloned()?;
                entries::decision(desk, &item, Shown::InPlace, window, cx)?
            }
        };
        let question = div()
            .id("question")
            .flex_none()
            // It may be a long command, and what was said before belongs to it.
            .max_h(window.viewport_size().height / 2.)
            .overflow_y_scroll()
            // Its edge lies outside of the card.
            .px(pt(1.))
            .pt(pt(1.))
            .pb(pt(8.))
            .child(card);
        Some(question.into_any_element())
    }

    fn give_answer(&mut self, GiveAnswer(number): &GiveAnswer, cx: &mut Context<Self>) {
        self.desk.update(cx, |desk, cx| {
            if let Some(asked) = desk.question(self.session, cx) {
                desk.answer_by_number(&asked, *number, cx);
            }
        });
    }

    /// Below everything that was said.
    fn now(&self, cx: &App) -> AnyElement {
        let standing = self
            .state(cx)
            .and_then(|session| standing(&self.desk, session, self.closeup.read(cx), cx));
        standing.unwrap_or_else(|| div().into_any_element())
    }

    /// What the agent says to the user.
    fn passage(&mut self, of: TextOf, text: &str, cx: &mut Context<Self>) -> AnyElement {
        let flow = match of {
            TextOf::Writing => Flow::Streaming,
            _ => Flow::Still,
        };
        let state = self.text(of, text, cx);
        div()
            .py(pt(6.))
            .reading()
            .child(prose(&state, flow, cx))
            .into_any_element()
    }

    /// Says so when earlier entries could not be loaded.
    fn failure(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let refused = self.closeup.read(cx).failure()?;
        let l = cx.language();
        let closeup = self.closeup.clone();
        Some(
            div()
                .id("earlier")
                .role(Role::Alert)
                .absolute()
                .top(pt(8.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .h_flex()
                        .occlude()
                        .gap(pt(8.))
                        .pl(pt(12.))
                        .pr(pt(6.))
                        .py(pt(6.))
                        .floating(cx)
                        .list()
                        .child(spoken(l.cannot_go_back(&l.refused(refused))))
                        .child(
                            button("again", l.try_again()).on_click(move |_, _, cx| {
                                closeup.update(cx, Closeup::load_earlier)
                            }),
                        ),
                ),
        )
    }
}

/// The keyboard belongs to the field in which the user writes.
impl Focusable for Conversation {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.composer.focus_handle(cx)
    }
}

impl Render for Conversation {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let p = cx.palette();
        let question = self.question(window, cx);
        self.texts.begin_frame();
        self.on_screen.borrow_mut().clear();
        let rows = MessageScroller::new(
            "transcript",
            self.scroller.clone(),
            cx.processor(|this, nth, _, cx| this.row(nth, cx)),
        )
        .with_row_style(StyleRefinement::default().px_0().pb_0())
        .with_list_style(StyleRefinement::default().pt_0().pb(pt(16.)))
        .with_jump_button_label(l.to_the_end());
        let find_bar = self.find_bar().map(|bar| {
            div()
                .flex()
                .flex_none()
                .justify_end()
                .px(pt(12.))
                .py(pt(6.))
                .border_b_1()
                .border_color(p.line)
                .child(bar.clone())
        });
        div()
            .id("conversation")
            .role(Role::Region)
            .aria_label(l.the_conversation())
            .test_support()
            .key_context(KEYS)
            .on_action(cx.listener(|this, answer, _, cx| this.give_answer(answer, cx)))
            .track_focus(&self.focus)
            .v_flex()
            .size_full()
            .text_color(p.ink)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    this.composer.update(cx, |composer, cx| composer.stop(cx));
                }
            }))
            .drag_over::<ExternalPaths>(|over, _, _, cx| over.bg(cx.palette().quiet))
            .on_drop(cx.listener(|this, files: &ExternalPaths, window, cx| {
                this.composer
                    .update(cx, |composer, cx| composer.name_files(files, window, cx));
            }))
            .child(self.aloud())
            .children(find_bar)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(rows)
                    .children(self.failure(cx)),
            )
            .child(
                div()
                    .flex_none()
                    // Its text stands under that of the conversation.
                    .px(pt(8.))
                    .pb(pt(8.))
                    .children(question)
                    .child(self.composer.clone()),
            )
    }
}

/// Copies a text, and shows for a moment that it has.
fn copy_button(id: impl Into<ElementId>, text: impl Into<SharedString>, cx: &App) -> Clipboard {
    let name = cx.language().copy();
    Clipboard::new(id)
        .value(text)
        .small()
        .tooltip(name)
        .accessibility_label(name)
}
