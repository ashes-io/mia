//! Where the user writes to an agent, below what was said.

mod queue;

use std::{cell::RefCell, collections::HashSet, rc::Rc};

use gpui_kit::{
    component::{
        Disableable as _, StyledExt as _,
        input::{MoveDown, MoveUp},
        menu::{DropdownMenu as _, PopupMenuItem},
    },
    prelude::*,
    *,
};
use jiff::Timestamp;
use mia_domain::{
    Bot, Entry, PictureId, Prompt, Role, Session, SessionCommand, SessionId, SessionState,
    WishedMission, Words,
};

pub use self::queue::queue;

use crate::{
    ActiveLanguage as _, ActivePalette as _, Closeup, Icon, Measures as _, Surfaces as _,
    TextSize as _,
    album::{Album, Thing},
    asking, circle,
    closeup::Place,
    conversation::general_mention_candidates,
    icon_button, main_icon_button,
    mission::wish_choice,
    pt,
    setup::{Room, Setup},
    small_button, spoken,
    team::teams,
    window::desk::Desk,
    words_field::{WordsField, Wrote},
};

/// How many lines the field shows before it scrolls.
const LINES: usize = 12;

pub struct Composer {
    desk: Entity<Desk>,
    session: SessionId,
    closeup: Entity<Closeup>,
    words: Entity<WordsField>,
    /// How the bot is to work on what the user says, until a mission has come of it.
    wish: Option<WishedMission>,
    setup: Entity<Setup>,
    room: Room,
    /// Which of the user's earlier words stand in the field, until they are changed.
    recalled: Option<Place>,
    /// Pictures brought back with recalled words, cleared if the recalled words are erased.
    recalled_pictures: HashSet<PictureId>,
    /// What the empty field says.
    invitation: SharedString,
}

impl Composer {
    pub fn new(
        session: SessionId,
        desk: &Entity<Desk>,
        closeup: &Entity<Closeup>,
        album: &Entity<Album>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(desk, |this, _, cx| {
            if this.wish.is_some() && this.may_wish(cx).is_none() {
                this.wish = None;
                this.keep(cx);
            }
            cx.notify();
        })
        .detach();
        let draft = desk.read(cx).draft(session);
        let wish = draft.wish;
        let words = cx.new(|cx| {
            let mut field = WordsField::new(LINES, draft, album, window, cx);
            let desk = desk.clone();
            field.set_mentions(move |cx| {
                let workbench = desk.read(cx).workbench();
                let current = workbench.session(session);
                let project = current.and_then(|it| it.project);
                let space = current.and_then(Session::space);
                general_mention_candidates(project, space, &[], workbench, cx.language())
            });
            field
        });
        cx.observe(&words, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(&words, window, |this, _, event, window, cx| match event {
            Wrote::Change => {
                this.recalled = None;
                if !this.recalled_pictures.is_empty()
                    && this.words.read(cx).words(cx).text.is_empty()
                {
                    let ids = std::mem::take(&mut this.recalled_pictures);
                    this.words
                        .update(cx, |field, cx| field.remove_pictures(&ids, cx));
                }
                this.keep(cx);
            }
            Wrote::Go { at_once } => this.say(*at_once, window, cx),
            Wrote::Refused(refused) => {
                (this.desk).update(cx, |desk, cx| desk.refuse(refused.clone(), cx));
            }
        })
        .detach();
        let setup = cx.new(|cx| Setup::new(session, desk, closeup, cx));
        cx.observe(&setup, |_, _, cx| cx.notify()).detach();
        Self {
            desk: desk.clone(),
            session,
            closeup: closeup.clone(),
            words,
            wish,
            setup,
            room: Room::Enough,
            recalled: None,
            recalled_pictures: HashSet::new(),
            invitation: SharedString::default(),
        }
    }

    /// Stops an agent that is at work.
    pub fn stop(&self, cx: &mut Context<Self>) {
        self.desk.update(cx, |desk, cx| {
            let session = desk.workbench().session(self.session);
            if session.is_some_and(|session| session.state.is_running()) {
                desk.send(SessionCommand::Interrupt(self.session), cx);
            }
        });
    }

    /// Adds pictures to what is written, and the paths of other files.
    pub fn add(&mut self, things: Vec<Thing>, window: &mut Window, cx: &mut Context<Self>) {
        self.words
            .update(cx, |words, cx| words.add(things, window, cx));
    }

    /// Puts what somebody has said below the user's own words, for an answer to it.
    pub fn quote(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.words
            .update(cx, |words, cx| words.quote(text, window, cx));
    }

    /// Gives the agent what is written and shown. `at_once` does not wait for the end of its turn.
    fn say(&mut self, at_once: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(asked) = self.desk.read(cx).text_question(self.session, cx) {
            let words = self.words.read(cx).said(cx);
            self.write(Words::default(), window, cx);
            let answered = self.desk.update(cx, |desk, cx| {
                desk.answer_in_words(&asked, words.clone(), window, cx)
            });
            cx.spawn_in(window, async move |this, cx| {
                if !answered.await {
                    this.update_in(cx, |this, window, cx| this.put_back(words, window, cx))
                        .ok();
                }
            })
            .detach();
            return;
        }
        let words = Words {
            wish: self.wish,
            ..self.words.read(cx).words(cx)
        };
        self.write(Words::default(), window, cx);
        let say = SessionCommand::Say {
            session: self.session,
            words: words.clone(),
            steer: at_once,
        };
        let said = self.desk.update(cx, |desk, cx| desk.order(say, cx));
        cx.spawn_in(window, async move |this, cx| {
            if !said.await {
                this.update_in(cx, |this, window, cx| this.put_back(words, window, cx))
                    .ok();
            }
        })
        .detach();
    }

    /// Has what is written and shown go to the agent.
    fn go(&self, at_once: bool, cx: &mut App) {
        self.words.update(cx, |words, cx| words.go(at_once, cx));
    }

    /// Lets the user go on writing what the agent has not read yet.
    fn change(&mut self, prompt: &Prompt, window: &mut Window, cx: &mut Context<Self>) {
        let words = prompt.words.clone();
        let take_back = SessionCommand::TakeBack {
            session: self.session,
            prompt: prompt.id,
        };
        let taken = self.desk.update(cx, |desk, cx| desk.order(take_back, cx));
        cx.spawn_in(window, async move |this, cx| {
            if taken.await {
                this.update_in(cx, |this, window, cx| this.put_back(words, window, cx))
                    .ok();
            }
        })
        .detach();
    }

    fn put_back(&mut self, words: Words, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(wish) = words.wish
            && self.may_wish(cx).is_some()
        {
            self.wish = Some(wish);
        }
        self.words
            .update(cx, |field, cx| field.put_back(words, window, cx));
        self.keep(cx);
    }

    fn write(&mut self, words: Words, window: &mut Window, cx: &mut Context<Self>) {
        self.recalled = None;
        self.recalled_pictures.clear();
        self.words
            .update(cx, |field, cx| field.write(words, window, cx));
        self.keep(cx);
    }

    /// Keeps what is written and shown for when the user comes back.
    fn keep(&self, cx: &mut Context<Self>) {
        let draft = Words {
            wish: self.wish,
            ..self.words.read(cx).words(cx)
        };
        self.desk
            .update(cx, |desk, cx| desk.set_draft(self.session, draft, cx));
        cx.notify();
    }

    /// Goes through what the user has said here, unless something new was begun.
    fn recall(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.words.read(cx).has_mentions_open(window, cx) {
            return;
        }
        if self.recalled.is_none() && (!self.is_empty(cx) || !back) {
            return;
        }
        cx.stop_propagation();
        match self.said(back, cx) {
            Some((place, words)) => {
                let tracked_pictures =
                    if !words.text.trim().is_empty() && !words.pictures.is_empty() {
                        words.pictures.iter().copied().collect::<HashSet<_>>()
                    } else {
                        HashSet::new()
                    };
                self.write(words, window, cx);
                self.recalled = Some(place);
                self.recalled_pictures = tracked_pictures;
            }
            None if back => self.closeup.update(cx, Closeup::load_earlier),
            None => self.write(Words::default(), window, cx),
        }
    }

    /// What the user has said before what is recalled now, or after it.
    fn said(&self, before: bool, cx: &App) -> Option<(Place, Words)> {
        let events = self.closeup.read(cx).events();
        let mut said = events.filter_map(|(place, event)| match &event.entry {
            Entry::User(words) => Some((place, words.clone())),
            _ => None,
        });
        match (self.recalled, before) {
            (None, _) => said.next_back(),
            (Some(now), true) => said.rfind(|(place, _)| *place < now),
            (Some(now), false) => said.find(|(place, _)| *place > now),
        }
    }

    /// The bot that can begin a mission because of what the user says here. It needs a project for
    /// that, and has one mission at a time in it.
    fn may_wish<'a>(&self, cx: &'a App) -> Option<&'a Bot> {
        let workbench = self.desk.read(cx).workbench();
        let Role::Home(space) = workbench.session(self.session)?.role else {
            return None;
        };
        let has_room = space.project.is_some() && workbench.mission_in(space).is_none();
        has_room.then(|| workbench.bot(space.bot)).flatten()
    }

    fn wish(&self, cx: &Context<Self>) -> Option<AnyElement> {
        if let Some(bot) = self.may_wish(cx) {
            let this = cx.weak_entity();
            let set = move |wish, _: &mut Window, cx: &mut App| {
                let set = |composer: &mut Self, cx: &mut Context<Self>| {
                    composer.wish = wish;
                    composer.keep(cx);
                };
                this.update(cx, set).ok();
            };
            return Some(wish_choice(bot, self.wish, &teams(&self.desk, cx), set, cx));
        }
        let workbench = self.desk.read(cx).workbench();
        let Role::Home(space) = workbench.session(self.session)?.role else {
            return None;
        };
        if space.project.is_some() {
            return None;
        }
        let trusted: Vec<_> = workbench
            .projects
            .iter()
            .filter(|it| {
                it.trusted && !workbench.has_space(mia_domain::Space::in_project(space.bot, it.id))
            })
            .map(|it| (it.id, it.name.clone()))
            .collect();
        if trusted.is_empty() {
            return None;
        }
        let desk = self.desk.clone();
        let bot = space.bot;
        let chip = crate::pictured_chip(
            "join-project",
            Some(Icon::Projects.regular()),
            cx.language().add_to_project_more(),
            cx,
        )
        .child(Icon::Down.regular().size(pt(12.)).flex_none())
        .dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, _| {
            trusted.iter().fold(menu, |menu, (project, name)| {
                let (desk, project) = (desk.clone(), *project);
                menu.item(PopupMenuItem::new(name.clone()).on_click(move |_, _, cx| {
                    let target = mia_domain::Space::in_project(bot, project);
                    let command = mia_domain::BotCommand::Join { bot, project };
                    desk.update(cx, |desk, cx| desk.send(command, cx));
                    if let Some(home) = desk.read(cx).workbench().home(target).map(|it| it.id) {
                        desk.update(cx, |desk, cx| desk.open(home, cx));
                        return;
                    }
                    let held: Rc<RefCell<Option<Subscription>>> = Rc::default();
                    let slot = held.clone();
                    let sub = cx.observe(&desk, move |desk, cx| {
                        let home = desk.read(cx).workbench().home(target).map(|it| it.id);
                        if let Some(home) = home {
                            slot.borrow_mut().take();
                            if desk.read(cx).page().is_none() {
                                desk.update(cx, |desk, cx| desk.open(home, cx));
                            }
                        }
                    });
                    *held.borrow_mut() = Some(sub);
                }))
            })
        });
        Some(chip.into_any_element())
    }

    fn field(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let field = WordsField::text(&self.words, cx)
            .appearance(false)
            .aria_label(cx.language().what_to_say())
            .reading();
        div()
            .px(pt(5.))
            .pt(pt(5.))
            .capture_action(cx.listener(|this, _: &MoveUp, window, cx| {
                this.recall(true, window, cx);
            }))
            .capture_action(cx.listener(|this, _: &MoveDown, window, cx| {
                this.recall(false, window, cx);
            }))
            .child(field)
    }

    /// What the user is about to show.
    fn shown(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let pictures = WordsField::pictures(&self.words, cx)?;
        Some(pictures.px(pt(13.)).pt(pt(12.)))
    }

    /// What the agent has stopped for, because the user can answer it or write something else.
    fn question(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let card = asking::in_session(&self.desk, self.session, window, cx)?;
        // Leave enough height for queued prompts, input field, and footer so approval buttons stay
        // pinned inside short or narrow panes while long command/diff previews scroll inside the card.
        let max_h = (window.viewport_size().height - px(215.)).max(px(180.));
        let question = div()
            .id("question")
            .v_flex()
            .max_h(max_h)
            .overflow_hidden()
            .px(pt(13.))
            .pt(pt(12.))
            .pb(pt(4.))
            .child(card.bare().numbered().above_field());
        Some(question.into_any_element())
    }

    /// What will happen with what is written, unless it goes to the agent at once.
    fn hint(&self, session: &Session, cx: &App) -> Option<impl IntoElement + use<>> {
        let l = cx.language();
        let hint = if self.is_empty(cx) {
            return None;
        } else if self.desk.read(cx).text_question(self.session, cx).is_some() {
            l.answers_the_question()
        } else if in_turn(session) {
            l.waits_for_the_end_of_the_turn()
        } else if is_limited(session, self.desk.read(cx).now()) {
            l.waits_for_the_end_of_the_limit()
        } else {
            return None;
        };
        Some(spoken(hint).label().text_color(cx.palette().faint))
    }

    fn is_empty(&self, cx: &App) -> bool {
        self.words.read(cx).is_empty(cx)
    }

    /// What to add and what the agent may do without asking, its model, and what can be done with
    /// what is written.
    fn foot(&self, session: &Session, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = cx.language();
        let (is_empty, in_turn) = (self.is_empty(cx), in_turn(session));
        let answers_question = self.desk.read(cx).text_question(self.session, cx).is_some();
        let stop = in_turn.then(|| {
            let (icon, name) = (Icon::Stop.filled(), l.stop_with_escape());
            // Beside another main button it steps back.
            let stop = match is_empty {
                true => main_icon_button("stop", icon, name),
                false => icon_button("stop", icon, name),
            };
            circle(stop)
                .accessibility_label(l.stop_the_turn())
                .on_click(cx.listener(|this, _, _, cx| this.stop(cx)))
        });
        let limited = is_limited(session, self.desk.read(cx).now());
        let now = (!is_empty && !answers_question && (in_turn || limited)).then(|| {
            small_button("now", l.say_it_now())
                .tooltip("Ctrl Enter")
                .on_click(cx.listener(|this, _, _, cx| this.go(true, cx)))
        });
        // While there is nothing to send, all that can be done is to stop.
        let send = (!is_empty || !in_turn).then(|| {
            let tooltip: SharedString = if !is_empty && in_turn && !answers_question {
                format!("{} · Enter", l.waits_for_the_end_of_the_turn()).into()
            } else if !is_empty && limited && !answers_question {
                format!("{} · Enter", l.waits_for_the_end_of_the_limit()).into()
            } else {
                l.send().into()
            };
            circle(main_icon_button("send", Icon::Send.filled(), tooltip))
                .accessibility_label(l.send())
                .disabled(is_empty)
                .on_click(cx.listener(|this, _, _, cx| this.go(false, cx)))
        });
        let add = icon_button("add", Icon::Add.regular(), l.add_files()).on_click(cx.listener(
            |this, _, window, cx| {
                this.words
                    .update(cx, |words, cx| words.add_files(window, cx));
            },
        ));
        let room = self.room;
        let (permission, model, fill) = self.setup.update(cx, |setup, cx| {
            let permission = setup.permission(session, cx).into_any_element();
            let model = setup.model(session, room, cx).into_any_element();
            (permission, model, setup.fill(cx))
        });
        let hint = self.hint(session, cx);
        let (above, beside) = match room {
            Room::Enough => (None, hint),
            Room::Little => (hint, None),
        };
        let left = div()
            .h_flex()
            .min_w_0()
            .gap(pt(2.))
            .child(add)
            .child(div().min_w_0().child(permission))
            .children(self.wish(cx).map(|wish| div().min_w_0().child(wish)));
        let right = div()
            .h_flex()
            .ml_auto()
            .max_w_full()
            .min_w_0()
            .gap(pt(4.))
            .children(fill)
            .child(div().min_w(pt(64.)).child(model))
            .children(beside.map(|hint| div().flex_none().px(pt(2.)).child(hint)))
            .child(
                div()
                    .h_flex()
                    .flex_none()
                    .gap(pt(6.))
                    .children(stop)
                    .children(now)
                    .children(send),
            );
        let row = div()
            .h_flex()
            .flex_wrap()
            .gap_x(pt(6.))
            .gap_y(pt(4.))
            .child(left)
            .child(right);
        div()
            .v_flex()
            .gap(pt(4.))
            .px(pt(7.))
            .pt(pt(3.))
            .pb(pt(7.))
            .children(above.map(|hint| div().px(pt(7.)).text_right().child(hint)))
            .child(row)
    }

    /// Says to whom the user speaks here.
    fn name_the_reader(&mut self, session: &Session, window: &mut Window, cx: &mut Context<Self>) {
        let l = cx.language();
        let desk = self.desk.read(cx);
        let answers = desk.text_question(self.session, cx);
        let who = desk.who(session, cx);
        let is_member = desk.workbench().mission_of(session.id).is_some();
        let invitation = SharedString::from(match answers {
            Some(asked) if desk.reply_has_choices(&asked, cx) => {
                l.or_say_what_you_think().to_owned()
            }
            Some(_) => l.in_your_own_words().to_owned(),
            // What is said to a worker does not reach the bot itself.
            None if session.is_worker() && !is_member => l.write_to_a_worker_of(&who),
            None => l.write_to(&who),
        });
        if self.invitation != invitation {
            self.invitation = invitation.clone();
            self.words
                .update(cx, |words, cx| words.invite(invitation, window, cx));
        }
    }

    /// Finds out how much room there is, which is known only once it has been drawn.
    fn mind_the_room(
        &self,
        cx: &Context<Self>,
    ) -> impl Fn(Vec<Bounds<Pixels>>, &mut Window, &mut App) + 'static + use<> {
        let (composer, known) = (cx.weak_entity(), self.room);
        move |parts, window, cx| {
            let width = parts.first().map(|part| cx.points(part.size.width));
            let room = width.map_or(known, Room::of);
            if room == known {
                return;
            }
            let composer = composer.clone();
            window.defer(cx, move |_, cx| {
                let learn = |composer: &mut Self, cx: &mut Context<Self>| {
                    composer.room = room;
                    cx.notify();
                };
                composer.update(cx, learn).ok();
            });
        }
    }
}

/// Whether what is said now comes in the middle of a turn. To an agent that still starts it is
/// the beginning of one.
fn in_turn(session: &Session) -> bool {
    session.state.is_running() && session.state != SessionState::Starting
}

fn is_limited(session: &Session, now: Timestamp) -> bool {
    session.state.waits_until(now).is_some()
}

impl Focusable for Composer {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.words.focus_handle(cx)
    }
}

impl Render for Composer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette();
        let session = self.desk.read(cx).workbench().session(self.session);
        let Some(session) = session.cloned() else {
            return div();
        };
        let on_change = cx.listener(|this, prompt: &Prompt, window, cx| {
            this.change(prompt, window, cx);
        });
        let queue = queue(&self.desk, &session, Some(Rc::new(on_change)), cx);
        let queue = queue.map(|queue| div().border_b_1().border_color(p.line).child(queue));
        let question = self.question(window, cx);
        self.name_the_reader(&session, window, cx);
        let place = self.setup.read(cx).place(&session, cx);
        let card = div()
            .v_flex()
            .overflow_hidden()
            .field_card(cx)
            .children(queue)
            .children(question)
            .children(self.shown(cx))
            .child(self.field(cx))
            .child(self.foot(&session, cx));
        let below = match place {
            Some(place) => div().px(pt(6.)).pt(pt(7.)).pb(pt(9.)).child(place),
            None => div().h(pt(12.)),
        };
        div()
            .v_flex()
            .on_children_prepainted(self.mind_the_room(cx))
            .child(card)
            .child(below)
    }
}
