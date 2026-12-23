//! Where the user writes to an agent, below what was said.

mod queue;

use std::rc::Rc;

use gpui_kit::{
    assets::IconName,
    component::{
        Disableable as _, StyledExt as _,
        button::Button,
        input::{InputEvent, MoveDown, MoveUp, Textarea, TextareaState},
    },
    prelude::*,
    *,
};
use jiff::Timestamp;
use mia_domain::{Entry, Prompt, Session, SessionCommand, SessionId, SessionState};

pub use self::queue::queue;

use crate::{
    ActiveLanguage as _, ActivePalette as _, Closeup, Language, TextSize as _, button,
    closeup::Place, language::amid, main_icon_button, spoken, window::desk::Desk,
};

/// How many lines the field shows before it scrolls.
const LINES: usize = 12;

pub struct Composer {
    desk: Entity<Desk>,
    session: SessionId,
    closeup: Entity<Closeup>,
    words: Entity<TextareaState>,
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
        let draft = desk.read(cx).draft(session).to_owned();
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
        Self {
            desk: desk.clone(),
            session,
            closeup: closeup.clone(),
            words,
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
            text: text.to_string(),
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
        let text = prompt.text.clone();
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
            .update(cx, |desk, cx| desk.set_draft(self.session, text, cx));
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
            Entry::User(text) => Some((place, text.clone())),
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
            .aria_label(cx.language().pick("Message", "要说的话"))
            .on_paste(move |item, window, cx| {
                let taken = composer.update(cx, |this, cx| this.paste(item, window, cx));
                taken.unwrap_or(false)
            })
            .reading();
        div()
            .px(px(4.))
            .pt(px(4.))
            .capture_action(cx.listener(|this, _: &MoveUp, window, cx| {
                this.recall(true, window, cx);
            }))
            .capture_action(cx.listener(|this, _: &MoveDown, window, cx| {
                this.recall(false, window, cx);
            }))
            .child(field)
    }

    /// What can be done with what is written, and what will happen then.
    fn foot(&self, session: &Session, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = cx.language();
        let is_empty = self.words.read(cx).value().trim().is_empty();
        // What is said to an agent that still starts begins its turn.
        let in_turn = session.state.is_running() && session.state != SessionState::Starting;
        let is_limited = session.state.waits_until(Timestamp::now()).is_some();
        let hint = if self.has_picture {
            Some(l.pick(
                "A picture can only be passed on as a file. Save it and drop it here.",
                "图片只能作为文件交给 agent。先保存，再把文件拖到这里。",
            ))
        } else if is_empty {
            None
        } else if in_turn {
            Some(l.pick("Waits for the end of this turn", "这一回合结束后发送"))
        } else if is_limited {
            Some(l.pick("Waits for the end of the limit", "用量限制结束后发送"))
        } else {
            None
        };
        let stop = in_turn.then(|| {
            Button::new("stop")
                .border_1()
                .size(px(28.))
                .p_0()
                .child(
                    div()
                        .size(px(10.))
                        .flex_none()
                        .rounded(px(2.))
                        .bg(cx.palette().ink),
                )
                .tooltip(l.pick("Stop · Esc", "停下 · Esc"))
                .accessibility_label(l.pick("Stop", "停下"))
                .on_click(cx.listener(|this, _, _, cx| this.stop(cx)))
        });
        let now = (!is_empty && (in_turn || is_limited)).then(|| {
            button("now", l.pick("Say it now", "现在就说"))
                .tooltip("Ctrl Enter")
                .on_click(cx.listener(|this, _, window, cx| this.say(true, window, cx)))
        });
        // While there is nothing to send, all that can be done is to stop.
        let send = (!is_empty || !in_turn).then(|| {
            main_icon_button("send", IconName::ArrowUp, l.pick("Send", "发送"))
                .disabled(is_empty)
                .on_click(cx.listener(|this, _, window, cx| this.say(false, window, cx)))
        });
        div()
            .h_flex()
            .gap(px(6.))
            .pl(px(14.))
            .pr(px(6.))
            .pb(px(6.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .children(hint.map(|hint| spoken(hint).label().text_color(cx.palette().faint))),
            )
            .children(stop)
            .children(now)
            .children(send)
    }

    /// Says to whom the user speaks here.
    fn name_the_reader(&mut self, session: &Session, window: &mut Window, cx: &mut Context<Self>) {
        let l = cx.language();
        let who = self.desk.read(cx).who(session, cx);
        let invitation = l.write_to(&who, session.is_worker());
        if self.invitation != invitation {
            self.invitation = invitation.clone();
            self.words.update(cx, |words, cx| {
                words.set_placeholder(invitation, window, cx)
            });
        }
    }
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
        let has_focus = self.words.focus_handle(cx).is_focused(window);
        div()
            .v_flex()
            .overflow_hidden()
            .rounded(px(10.))
            .border_1()
            .border_color(if has_focus { p.jade } else { p.line })
            .bg(p.raised)
            .children(queue)
            .child(self.field(cx))
            .child(self.foot(&session, cx))
    }
}

impl Language {
    /// What is said to a worker does not reach the bot itself.
    fn write_to(self, who: &str, is_worker: bool) -> SharedString {
        match (self, is_worker) {
            (Self::English, false) => format!("Write to {who}"),
            (Self::English, true) => format!("Write to {who}'s worker"),
            (Self::Chinese, false) => format!("对{}说…", amid(who)),
            (Self::Chinese, true) => format!("对{}的 worker 说…", amid(who)),
        }
        .into()
    }
}
