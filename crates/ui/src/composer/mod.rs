//! Where the user writes to an agent, below what was said.

mod queue;

use std::{collections::HashSet, rc::Rc};

use gpui_kit::{
    component::{
        Disableable as _, Sizable as _, StyledExt as _,
        input::{InputEvent, MoveDown, MoveUp, Textarea, TextareaState},
    },
    prelude::*,
    *,
};
use jiff::Timestamp;
use mia_domain::{
    Bot, Entry, PictureId, Prompt, Refused, Role, Session, SessionCommand, SessionId, SessionState,
    WishedMission, Words,
};

pub use self::queue::queue;

use crate::{
    ActiveLanguage as _, ActivePalette as _, Closeup, Icon, Measures as _, Surfaces as _,
    TextSize as _,
    album::{Album, Thing, in_words, small_picture},
    asking, circle,
    closeup::Place,
    icon_button, main_icon_button,
    mission::wish_choice,
    pt,
    setup::{Room, Setup},
    small_button, spoken,
    team::teams,
    window::{
        desk::{Asked, Desk, Shown},
        entries,
    },
};

/// How many lines the field shows before it scrolls.
const LINES: usize = 12;

/// How high the pictures are above what is written.
const PICTURE: Rems = pt(60.);

pub struct Composer {
    desk: Entity<Desk>,
    session: SessionId,
    closeup: Entity<Closeup>,
    words: Entity<TextareaState>,
    album: Entity<Album>,
    /// What the user is about to show with the words.
    pictures: Vec<PictureId>,
    /// How the bot is to work on what the user says, until a mission has come of it.
    wish: Option<WishedMission>,
    /// Those of them that are still being read or kept.
    coming: HashSet<PictureId>,
    /// The user has sent what waits for the last picture. If this is true, it goes at once.
    goes: Option<bool>,
    setup: Entity<Setup>,
    room: Room,
    /// Which of the user's earlier words stand in the field, until they are changed.
    recalled: Option<Place>,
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
        cx.observe(album, |_, _, cx| cx.notify()).detach();
        let Words {
            text,
            pictures,
            wish,
        } = desk.read(cx).draft(session);
        let words = cx.new(|cx| {
            let end = text.len();
            let mut words = TextareaState::new(window, cx)
                .auto_grow(1, LINES)
                .submit_on_enter(true)
                .default_value(text);
            words.set_selected_range(end..end, cx);
            words
        });
        cx.subscribe_in(&words, window, |this, _, event, window, cx| match event {
            InputEvent::Change => {
                this.recalled = None;
                this.keep(cx);
            }
            InputEvent::PressEnter {
                shift: false,
                secondary,
            } => this.say(*secondary, window, cx),
            _ => {}
        })
        .detach();
        let setup = cx.new(|cx| Setup::new(session, desk, closeup, cx));
        cx.observe(&setup, |_, _, cx| cx.notify()).detach();
        Self {
            desk: desk.clone(),
            session,
            closeup: closeup.clone(),
            words,
            album: album.clone(),
            pictures,
            wish,
            coming: HashSet::new(),
            goes: None,
            setup,
            room: Room::Enough,
            recalled: None,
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

    /// Adds pictures to what is written, and the paths of other files. An agent can read them
    /// there.
    pub fn add(&mut self, things: Vec<Thing>, window: &mut Window, cx: &mut Context<Self>) {
        let mut names = String::new();
        for thing in things {
            match thing.other_file() {
                Some(file) => names += &in_words(file),
                None => self.show(thing, window, cx),
            }
        }
        self.words.update(cx, |words, cx| {
            words.focus(window, cx);
            if names.is_empty() {
                return;
            }
            let text = words.value();
            if text[..words.cursor()].ends_with(|char: char| !char.is_whitespace()) {
                names.insert(0, ' ');
            }
            words.replace(names, window, cx);
        });
    }

    fn show(&mut self, picture: Thing, window: &mut Window, cx: &mut Context<Self>) {
        let (id, kept) = self.album.update(cx, |album, cx| album.add(picture, cx));
        self.pictures.push(id);
        self.coming.insert(id);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let kept = kept.await.map(drop);
            this.update_in(cx, |this, window, cx| this.has_come(id, kept, window, cx))
                .ok();
        })
        .detach();
    }

    /// The picture is kept, or cannot be.
    fn has_come(
        &mut self,
        id: PictureId,
        kept: Result<(), Refused>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The user may have taken it back meanwhile.
        if !self.coming.remove(&id) {
            return;
        }
        if let Err(refused) = kept {
            self.take_back(id, cx);
            self.desk.update(cx, |desk, cx| desk.refuse(refused, cx));
            return;
        }
        self.keep(cx);
        if self.coming.is_empty()
            && let Some(at_once) = self.goes.take()
        {
            self.say(at_once, window, cx);
        }
    }

    fn take_back(&mut self, picture: PictureId, cx: &mut Context<Self>) {
        self.pictures.retain(|it| *it != picture);
        self.coming.remove(&picture);
        self.goes = None;
        self.keep(cx);
    }

    /// Lets the user choose files to add.
    fn add_files(&self, window: &mut Window, cx: &mut Context<Self>) {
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

    /// Puts what somebody has said below the user's own words, for an answer to it.
    pub fn quote(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let quoted = text.trim().lines().map(|line| format!("> {line}\n"));
        let quoted: String = quoted.collect();
        let now = self.words.read(cx).value();
        match now.trim_end() {
            "" => self.set_text(&format!("{quoted}\n"), window, cx),
            now => self.set_text(&format!("{now}\n\n{quoted}\n"), window, cx),
        }
        self.words.update(cx, |words, cx| words.focus(window, cx));
    }

    /// Takes a paste that is no text.
    fn paste(&mut self, item: &ClipboardItem, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let things = Thing::pasted(item);
        let has_things = !things.is_empty();
        if has_things {
            self.add(things, window, cx);
        }
        has_things
    }

    /// Gives the agent what is written and shown. `at_once` does not wait for the end of its turn.
    fn say(&mut self, at_once: bool, window: &mut Window, cx: &mut Context<Self>) {
        let words = Words {
            text: self.words.read(cx).value().into(),
            pictures: self.pictures.clone(),
            wish: self.wish,
        };
        if words.is_empty() {
            return;
        }
        if !self.coming.is_empty() {
            self.goes = Some(at_once);
            return;
        }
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

    /// Puts something that was sent into the field again, before what is there by now.
    fn put_back(&mut self, mut words: Words, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.words.read(cx).value();
        if !now.trim().is_empty() {
            if !words.text.is_empty() {
                words.text.push('\n');
            }
            words.text += &now;
        }
        words.pictures.append(&mut self.pictures);
        self.write(words, window, cx);
        self.words.update(cx, |words, cx| words.focus(window, cx));
    }

    fn write(&mut self, words: Words, window: &mut Window, cx: &mut Context<Self>) {
        self.pictures = words.pictures;
        self.set_text(&words.text, window, cx);
    }

    fn set_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.recalled = None;
        self.words.update(cx, |words, cx| {
            words.set_value(text.to_owned(), window, cx);
            words.set_selected_range(text.len()..text.len(), cx);
        });
        self.keep(cx);
    }

    /// Keeps what is written and shown for when the user comes back.
    fn keep(&self, cx: &mut Context<Self>) {
        let is_there = |picture: &PictureId| !self.coming.contains(picture);
        let draft = Words {
            text: self.words.read(cx).value().into(),
            pictures: self.pictures.iter().copied().filter(is_there).collect(),
            wish: self.wish,
        };
        self.desk
            .update(cx, |desk, cx| desk.set_draft(self.session, draft, cx));
        cx.notify();
    }

    /// Goes through what the user has said here, unless something new was begun.
    fn recall(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let is_begun = !self.words.read(cx).value().is_empty() || !self.pictures.is_empty();
        if self.recalled.is_none() && (is_begun || !back) {
            return;
        }
        cx.stop_propagation();
        match self.said(back, cx) {
            Some((place, words)) => {
                self.write(words, window, cx);
                self.recalled = Some(place);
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
        let bot = self.may_wish(cx)?;
        let this = cx.weak_entity();
        let set = move |wish, _: &mut Window, cx: &mut App| {
            let set = |composer: &mut Self, cx: &mut Context<Self>| {
                composer.wish = wish;
                composer.keep(cx);
            };
            this.update(cx, set).ok();
        };
        Some(wish_choice(bot, self.wish, &teams(&self.desk, cx), set, cx))
    }

    fn field(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let composer = cx.weak_entity();
        let field = Textarea::new(&self.words)
            .appearance(false)
            .aria_label(cx.language().what_to_say())
            .on_paste(move |item, window, cx| {
                let taken = composer.update(cx, |this, cx| this.paste(item, window, cx));
                taken.unwrap_or(false)
            })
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

    /// What the user is about to show, each picture with a way to take it back.
    fn shown(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        if self.pictures.is_empty() {
            return None;
        }
        let l = cx.language();
        let mut pictures = Vec::new();
        for (nth, id) in (1..).zip(self.pictures.iter().copied()) {
            let size = pt(16.);
            let take_back = l.take_picture_back(nth);
            let take_back = main_icon_button("take back", Icon::Close.regular(), take_back);
            let take_back = Styled::rounded(take_back.xsmall().size(size), size / 2.).on_click(
                cx.listener(move |this, _, window, cx| {
                    this.take_back(id, cx);
                    this.words.update(cx, |words, cx| words.focus(window, cx));
                }),
            );
            let picture = small_picture(&self.album, id, l.picture_number(nth), PICTURE, cx);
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
        let pictures = div()
            .h_flex()
            .flex_wrap()
            .gap(pt(8.))
            .px(pt(13.))
            .pt(pt(12.))
            .children(pictures);
        Some(pictures)
    }

    /// What the agent has stopped for, because the user can answer it or write something else.
    fn question(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let desk = &self.desk;
        let card = match desk.read(cx).question(self.session, cx)? {
            Asked::BySession(session, id) => {
                let inquiry = self.closeup.read(cx).inquiry(&id).cloned()?;
                asking::card(desk, session, &inquiry, Shown::InPlace, window, cx)
            }
            Asked::ByItem(item) => {
                let item = desk.read(cx).workbench().item(item).cloned()?;
                entries::decision(desk, &item, Shown::InPlace, window, cx)?
            }
        };
        let question = div()
            .id("question")
            // It may be a long command, and what was said before belongs to it.
            .max_h(window.viewport_size().height / 2.)
            .overflow_y_scroll()
            .px(pt(13.))
            .pt(pt(12.))
            .pb(pt(4.))
            .child(card.bare().numbered());
        Some(question.into_any_element())
    }

    /// What will happen with what is written, unless it goes to the agent at once.
    fn hint(&self, session: &Session, cx: &App) -> Option<impl IntoElement + use<>> {
        let l = cx.language();
        let hint = if self.is_empty(cx) {
            return None;
        } else if in_turn(session) {
            l.waits_for_the_end_of_the_turn()
        } else if is_limited(session) {
            l.waits_for_the_end_of_the_limit()
        } else {
            return None;
        };
        Some(spoken(hint).label().text_color(cx.palette().faint))
    }

    fn is_empty(&self, cx: &App) -> bool {
        self.words.read(cx).value().trim().is_empty() && self.pictures.is_empty()
    }

    /// What to add and what the agent may do without asking, its model, and what can be done with
    /// what is written.
    fn foot(&self, session: &Session, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = cx.language();
        let (is_empty, in_turn) = (self.is_empty(cx), in_turn(session));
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
        let now = (!is_empty && (in_turn || is_limited(session))).then(|| {
            small_button("now", l.say_it_now())
                .tooltip("Ctrl Enter")
                .on_click(cx.listener(|this, _, window, cx| this.say(true, window, cx)))
        });
        // While there is nothing to send, all that can be done is to stop.
        let send = (!is_empty || !in_turn).then(|| {
            circle(main_icon_button("send", Icon::Send.filled(), l.send()))
                .disabled(is_empty)
                .on_click(cx.listener(|this, _, window, cx| this.say(false, window, cx)))
        });
        let add = icon_button("add", Icon::Add.regular(), l.add_files())
            .on_click(cx.listener(|this, _, window, cx| this.add_files(window, cx)));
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
        let row = div()
            .h_flex()
            .gap(pt(2.))
            .child(add)
            .child(div().flex_none().child(permission))
            .children(self.wish(cx).map(|wish| div().flex_none().child(wish)))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .justify_end()
                    .px(pt(6.))
                    .children(beside),
            )
            .children(fill)
            .child(div().min_w_0().child(model))
            .child(
                div()
                    .h_flex()
                    .flex_none()
                    .ml(pt(4.))
                    .gap(pt(6.))
                    .children(stop)
                    .children(now)
                    .children(send),
            );
        div()
            .v_flex()
            .gap(pt(4.))
            .px(pt(7.))
            .pt(pt(3.))
            .pb(pt(7.))
            .children(above.map(|hint| div().px(pt(7.)).child(hint)))
            .child(row)
    }

    /// Says to whom the user speaks here.
    fn name_the_reader(&mut self, session: &Session, window: &mut Window, cx: &mut Context<Self>) {
        let l = cx.language();
        let desk = self.desk.read(cx);
        let who = desk.who(session, cx);
        let is_member = desk.workbench().mission_of(session.id).is_some();
        let invitation = SharedString::from(match desk.question(session.id, cx) {
            Some(Asked::ByItem(_)) => l.or_say_what_you_think().to_owned(),
            // What is said to a worker does not reach the bot itself.
            _ if session.is_worker() && !is_member => l.write_to_a_worker_of(&who),
            _ => l.write_to(&who),
        });
        if self.invitation != invitation {
            self.invitation = invitation.clone();
            self.words.update(cx, |words, cx| {
                words.set_placeholder(invitation, window, cx)
            });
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

fn is_limited(session: &Session) -> bool {
    session.state.waits_until(Timestamp::now()).is_some()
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
        self.name_the_reader(&session, window, cx);
        let on_change = cx.listener(|this, prompt: &Prompt, window, cx| {
            this.change(prompt, window, cx);
        });
        let queue = queue(&self.desk, &session, Some(Rc::new(on_change)), cx);
        let queue = queue.map(|queue| div().border_b_1().border_color(p.line).child(queue));
        let question = self.question(window, cx);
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
