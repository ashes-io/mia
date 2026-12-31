//! One session as a conversation: what was said and done, and what goes on now.

mod acts;
mod aloud;
mod bar;
mod find;
mod links;
mod names;
mod notes;
mod prose;
mod rows;
mod said;
mod steps;
mod texts;
mod turns;

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
    time::Duration,
};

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
use mia_domain::{Entry, MissionId, Passage, Session, SessionId, SessionState};

pub(crate) use self::names::protected_ranges;
pub use self::{
    bar::Bar,
    links::with_links_and_mentions,
    names::{
        board_mention_candidates, board_mentions, composer_targets, general_mention_candidates,
        general_mentions, project_room_mention_candidates, project_room_mentions,
    },
    notes::rounded,
    prose::{Flow, prose, written},
    said::{SPEAKS, bubble, pictured, speaker},
    texts::{Prose, ProseBook},
};

use self::{
    bar::SAID,
    find::Finding,
    rows::{Earlier, Row, Rows, Step},
    texts::TextOf,
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Closeup, Surfaces as _, TextSize as _,
    album::{Album, Thing},
    button,
    closeup::{Change, Place},
    composer::Composer,
    declared::steps_card,
    mission::ProposalCard,
    pt, spoken,
    standing::standing,
    window::desk::{Desk, Finds},
};

/// The entries before the ones that are known are loaded once this many rows or less are left
/// above.
const NEAR_THE_START: usize = 6;

/// Gives the answer with this number to what the agent has stopped for.
#[derive(Action, Clone, PartialEq)]
#[action(namespace = mia, no_json)]
pub(crate) struct GiveAnswer(pub usize);

pub(crate) const KEYS: &str = "Conversation";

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
    album: Entity<Album>,
    rows: Rows,
    scroller: Entity<MessageScrollerState>,
    composer: Entity<Composer>,
    texts: ProseBook<TextOf>,
    /// Steps that the user has opened or closed. All others do that by themselves.
    opened: HashMap<Step, bool>,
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
    /// What the bot has proposed here and still waits for the user.
    proposal: Option<(MissionId, Entity<ProposalCard>)>,
}

impl Conversation {
    pub fn new(
        session: SessionId,
        desk: &Entity<Desk>,
        album: &Entity<Album>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let closeup = desk.update(cx, |desk, cx| desk.closeup(session, cx));
        cx.observe(desk, |this, _, cx| {
            this.mind_the_time(cx);
            cx.notify();
        })
        .detach();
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
        // How wide a picture is, and so how many stand side by side, is known only once it is there.
        cx.observe(album, |this, _, cx| {
            this.scroller
                .update(cx, |scroller, cx| scroller.remeasure(cx));
            cx.notify();
        })
        .detach();
        let composer = cx.new(|cx| Composer::new(session, desk, &closeup, album, window, cx));
        let mut conversation = Self {
            desk: desk.clone(),
            session,
            album: album.clone(),
            rows: Rows::default(),
            scroller,
            composer,
            texts: ProseBook::default(),
            opened: HashMap::new(),
            open_work: HashSet::new(),
            unabridged: HashSet::new(),
            finding: None,
            on_screen: Rc::default(),
            focus: cx.focus_handle(),
            aloud: SharedString::default(),
            ticking: None,
            proposal: None,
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
            if let Some(is_open) = self.opened.remove(&before) {
                self.opened.insert(Step::Entry(place), is_open);
            }
            if self.unabridged.remove(&before) {
                self.unabridged.insert(Step::Entry(place));
            }
        }
        if let Some((place, text)) = written {
            self.texts
                .move_entry(&TextOf::Writing, TextOf::Entry(place), &text, cx);
        }
    }

    /// Keeps the card for what waits, with all that the user has changed on it. Another proposal
    /// has another one.
    fn mind_the_proposal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let proposals = &self.desk.read(cx).workbench().proposals;
        let waiting = proposals.iter().find(|it| it.session == self.session);
        let shown = self.proposal.as_ref().map(|(id, _)| *id);
        if waiting.map(|it| it.id) == shown {
            return;
        }
        self.proposal = waiting.cloned().map(|proposal| {
            let card = ProposalCard::new(&proposal, &self.desk, window, cx);
            // It may be of another height with every change.
            cx.observe(&card, |this, _, cx| this.remeasure(cx)).detach();
            (proposal.id, card)
        });
        self.remeasure(cx);
    }

    /// Brings what was proposed to the top once the user wants to read it.
    fn lead_to_the_proposal(&mut self, cx: &mut Context<Self>) {
        let Some((id, _)) = self.proposal else { return };
        // It stands with how things stand now.
        let Some(row) = self.rows.all().len().checked_sub(1) else {
            return;
        };
        if self.desk.update(cx, |desk, _| desk.take_sought(id)) {
            self.scroller.update(cx, |scroller, cx| {
                let top = ListOffset {
                    item_ix: row,
                    offset_in_item: px(0.),
                };
                scroller.scroll_to_offset(top, cx);
            });
        }
    }

    fn remeasure(&self, cx: &mut Context<Self>) {
        let scroller = &self.scroller;
        scroller.update(cx, |scroller, cx| scroller.remeasure(cx));
        cx.notify();
    }

    /// Counts the seconds while the agent is at work, and down to another attempt to reach the
    /// model.
    fn mind_the_time(&mut self, cx: &mut Context<Self>) {
        let state = self.state(cx).map(|session| &session.state);
        let counts = matches!(state, Some(SessionState::Working | SessionState::Starting));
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

    fn give_answer(&mut self, GiveAnswer(number): &GiveAnswer, cx: &mut Context<Self>) {
        self.desk.update(cx, |desk, cx| {
            if let Some(asked) = desk.question(self.session, cx) {
                desk.answer_by_number(&asked, *number, cx);
            }
        });
    }

    /// Below everything that was said: how far the agent is with what it has set itself.
    fn now(&self, cx: &App) -> AnyElement {
        let is_running = self.state(cx).is_some_and(|it| it.state.is_running());
        let steps = &self.closeup.read(cx).live().steps;
        let card = is_running.then(|| steps_card(steps, self.tones(cx), cx));
        // Whatever is said about it afterwards must not push it out of sight.
        let proposal = self.proposal.as_ref().map(|(_, card)| card.clone());
        div()
            .when_some(card.flatten(), |row, card| row.py(pt(6.)).child(card))
            .when_some(proposal, |row, card| {
                row.child(div().py(pt(8.)).child(card))
            })
            .into_any_element()
    }

    /// Right above the field: what the agent is doing, or why it does nothing.
    fn standing(&self, cx: &mut App) -> Option<impl IntoElement + use<>> {
        let session = self.state(cx)?.clone();
        let standing = standing(&self.desk, &session, &self.closeup, cx)?;
        Some(div().px(pt(6.)).pb(pt(7.)).child(standing))
    }

    /// What the agent says to the user.
    fn passage(&mut self, of: TextOf, text: &str, cx: &mut Context<Self>) -> AnyElement {
        let flow = match of {
            TextOf::Writing => Flow::Streaming,
            _ => Flow::Still,
        };
        let prose = self.prose(of, text, flow, cx);
        // Nobody can answer before it is said to the end.
        let bar = (flow == Flow::Still).then(|| self.floating_bar(text, cx));
        div()
            .group(SAID)
            .relative()
            .py(pt(6.))
            .reading()
            .child(prose)
            .children(bar)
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
        self.mind_the_proposal(window, cx);
        self.lead_to_the_proposal(cx);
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
                this.composer.update(cx, |composer, cx| {
                    composer.add(Thing::files(files), window, cx)
                });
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
                    .px(pt(10.))
                    .children(self.standing(cx))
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
