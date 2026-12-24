//! Where the user writes to an agent, below what was said.

mod queue;

use std::rc::Rc;

use gpui_kit::{
    component::{
        Disableable as _, StyledExt as _,
        input::{InputEvent, MoveDown, MoveUp, Textarea, TextareaState},
    },
    prelude::*,
    *,
};
use jiff::Timestamp;
use mia_domain::{Entry, Prompt, Session, SessionCommand, SessionId, SessionState};

pub use self::queue::queue;

use crate::{
    ActiveLanguage as _, ActivePalette as _, Closeup, Icon, Measures as _, Surfaces as _,
    TextSize as _, asking, circle,
    closeup::Place,
    icon_button, main_icon_button, pt,
    setup::{Room, Setup},
    small_button, spoken,
    window::{
        desk::{Asked, Desk, Shown},
        entries,
    },
};

/// How many lines the field shows before it scrolls.
const LINES: usize = 12;

pub struct Composer {
    desk: Entity<Desk>,
    session: SessionId,
    closeup: Entity<Closeup>,
    words: Entity<TextareaState>,
    setup: Entity<Setup>,
    room: Room,
    /// Which of the user's earlier words stand in the field, until they are changed.
    recalled: Option<Place>,
    /// The user has pasted a picture, which cannot be passed on.
    has_picture: bool,
    /// What the empty field says.
    invitation: SharedString,
}

impl Composer {
    pub fn new(
        session: SessionId,
        desk: &Entity<Desk>,
        closeup: &Entity<Closeup>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(desk, |_, _, cx| cx.notify()).detach();
        let draft = desk.read(cx).draft(session).text;
        let words = cx.new(|cx| {
            let end = draft.len();
            let mut words = TextareaState::new(window, cx)
                .auto_grow(1, LINES)
                .submit_on_enter(true)
                .default_value(draft);
            words.set_selected_range(end..end, cx);
            words
        });
        cx.subscribe_in(
            &words,
            window,
            |this, words, event, window, cx| match event {
                InputEvent::Change => {
                    let text = words.read(cx).value();
                    this.recalled = None;
                    this.has_picture = false;
                    this.keep(&text, cx);
                }
                InputEvent::PressEnter {
                    shift: false,
                    secondary,
                } => this.say(*secondary, window, cx),
                _ => {}
            },
        )
        .detach();
        let setup = cx.new(|cx| Setup::new(session, desk, closeup, cx));
        cx.observe(&setup, |_, _, cx| cx.notify()).detach();
        Self {
            desk: desk.clone(),
            session,
            closeup: closeup.clone(),
            words,
            setup,
            room: Room::Enough,
            recalled: None,
            has_picture: false,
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

    /// Writes down where the files are. An agent can read them there.
    pub fn name_files(
        &mut self,
        files: &ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = |path: &std::path::PathBuf| match path.display().to_string() {
            path if path.contains(char::is_whitespace) => format!("\"{path}\" "),
            path => format!("{path} "),
        };
        let mut names: String = files.paths().iter().map(name).collect();
        self.words.update(cx, |words, cx| {
            let text = words.value();
            if text[..words.cursor()].ends_with(|char: char| !char.is_whitespace()) {
                names.insert(0, ' ');
            }
            words.replace(names, window, cx);
            words.focus(window, cx);
        });
    }

    /// Lets the user choose files to write down.
    fn add_files(&self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: true,
            multiple: true,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(files))) = chosen.await {
                let files = ExternalPaths(files.into());
                this.update_in(cx, |this, window, cx| this.name_files(&files, window, cx))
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
            "" => self.write(&format!("{quoted}\n"), window, cx),
            now => self.write(&format!("{now}\n\n{quoted}\n"), window, cx),
        }
        self.words.update(cx, |words, cx| words.focus(window, cx));
    }

    /// Takes a paste that is no text.
    fn paste(&mut self, item: &ClipboardItem, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let files = item.entries().iter().find_map(|entry| match entry {
            ClipboardEntry::ExternalPaths(files) => Some(files),
            _ => None,
        });
        if let Some(files) = files {
            self.name_files(files, window, cx);
            return true;
        }
        self.has_picture = item.text().is_none();
        cx.notify();
        self.has_picture
    }

    /// Gives the agent what is written. `at_once` does not wait for the end of its turn.
    fn say(&mut self, at_once: bool, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.words.read(cx).value();
        if text.trim().is_empty() {
            return;
        }
        self.write("", window, cx);
        let say = SessionCommand::Say {
            session: self.session,
            words: text.to_string().into(),
            steer: at_once,
        };
        let said = self.desk.update(cx, |desk, cx| desk.order(say, cx));
        cx.spawn_in(window, async move |this, cx| {
            if !said.await {
                this.update_in(cx, |this, window, cx| this.put_back(&text, window, cx))
                    .ok();
            }
        })
        .detach();
    }

    /// Lets the user go on writing what the agent has not read yet.
    fn change(&mut self, prompt: &Prompt, window: &mut Window, cx: &mut Context<Self>) {
        let text = prompt.words.text.clone();
        let take_back = SessionCommand::TakeBack {
            session: self.session,
            prompt: prompt.id,
        };
        let taken = self.desk.update(cx, |desk, cx| desk.order(take_back, cx));
        cx.spawn_in(window, async move |this, cx| {
            if taken.await {
                this.update_in(cx, |this, window, cx| this.put_back(&text, window, cx))
                    .ok();
            }
        })
        .detach();
    }

    /// Puts something that was sent into the field again, before what is there by now.
    fn put_back(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.words.read(cx).value();
        match now.trim().is_empty() {
            true => self.write(text, window, cx),
            false => self.write(&format!("{text}\n{now}"), window, cx),
        }
        self.words.update(cx, |words, cx| words.focus(window, cx));
    }

    fn write(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.recalled = None;
        self.words.update(cx, |words, cx| {
            words.set_value(text.to_owned(), window, cx);
            words.set_selected_range(text.len()..text.len(), cx);
        });
        self.keep(text, cx);
    }

    fn keep(&self, text: &str, cx: &mut Context<Self>) {
        self.desk
            .update(cx, |desk, cx| desk.set_draft(self.session, text.into(), cx));
        cx.notify();
    }

    /// Goes through what the user has said here, unless something new was begun.
    fn recall(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let is_begun = !self.words.read(cx).value().is_empty();
        if self.recalled.is_none() && (is_begun || !back) {
            return;
        }
        cx.stop_propagation();
        match self.said(back, cx) {
            Some((place, text)) => {
                self.write(&text, window, cx);
                self.recalled = Some(place);
            }
            None if back => self.closeup.update(cx, Closeup::load_earlier),
            None => self.write("", window, cx),
        }
    }

    /// What the user has said before what is recalled now, or after it.
    fn said(&self, before: bool, cx: &App) -> Option<(Place, String)> {
        let events = self.closeup.read(cx).events();
        let mut said = events.filter_map(|(place, event)| match &event.entry {
            Entry::User(words) => Some((place, words.text.clone())),
            _ => None,
        });
        match (self.recalled, before) {
            (None, _) => said.next_back(),
            (Some(now), true) => said.rfind(|(place, _)| *place < now),
            (Some(now), false) => said.find(|(place, _)| *place > now),
        }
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
        let hint = if self.has_picture {
            l.pictures_are_files()
        } else if self.is_empty(cx) {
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
        self.words.read(cx).value().trim().is_empty()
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
        let invitation = SharedString::from(match desk.question(session.id, cx) {
            Some(Asked::ByItem(_)) => l.or_say_what_you_think().to_owned(),
            // What is said to a worker does not reach the bot itself.
            _ if session.is_worker() => l.write_to_a_worker_of(&who),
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
