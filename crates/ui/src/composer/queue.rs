//! What the user has said and the agent has yet to read, in the order in which it will.

use std::rc::Rc;

use gpui_kit::{
    component::{Sizable as _, StyledExt as _},
    prelude::*,
    *,
};
use mia_domain::{
    InputId, Outcome, Prompt, PromptState, Session, SessionCommand, SessionState, Words,
};

use crate::{
    ActiveLanguage as _, ActivePalette as _, Icon, Language, TextSize as _, button, height,
    icon_button, pt, spoken, window::desk::Desk,
};

/// So many lines are seen at once.
const LINES: f32 = 5.5;

/// Lets the user go on writing a prompt.
pub type OnChange = Rc<dyn Fn(&Prompt, &mut Window, &mut App)>;

/// Nothing, if nothing waits. Without `on_change` there is no place to write.
pub fn queue(
    desk: &Entity<Desk>,
    session: &Session,
    on_change: Option<OnChange>,
    cx: &App,
) -> Option<impl IntoElement + use<>> {
    let p = cx.palette();
    let prompts = session.queue.prompts();
    if prompts.is_empty() {
        return None;
    }
    let queue = Queue {
        desk,
        session,
        on_change,
    };
    let held = prompts.iter().find(|it| it.state == PromptState::Held);
    let lines = prompts
        .iter()
        .enumerate()
        .map(|(idx, it)| queue.line(idx, it, cx));
    Some(
        div()
            .v_flex()
            .bg(p.well)
            .children(held.map(|first| queue.why_held(first, cx)))
            .child(
                div()
                    .id("queue")
                    .role(Role::List)
                    .aria_label(cx.language().waiting_to_be_read())
                    .test_support()
                    .v_flex()
                    .py(pt(4.))
                    .max_h(pt(34. * LINES))
                    .overflow_y_scroll()
                    .children(lines),
            ),
    )
}

struct Queue<'a> {
    desk: &'a Entity<Desk>,
    session: &'a Session,
    on_change: Option<OnChange>,
}

impl Queue<'_> {
    /// Why nothing goes on by itself, and the way on.
    fn why_held(&self, first: &Prompt, cx: &App) -> impl IntoElement + use<> {
        let l = cx.language();
        let send = button("go on", l.send_the_first_one());
        div()
            .h_flex()
            .gap(pt(8.))
            .pl(pt(12.))
            .pr(pt(6.))
            .pt(pt(6.))
            .list()
            .child(
                spoken(l.held_back(&self.session.state))
                    .flex_1()
                    .min_w_0()
                    .text_color(cx.palette().soft),
            )
            .child(send.flex_none().on_click(self.send_now(first)))
    }

    fn line(&self, idx: usize, prompt: &Prompt, cx: &App) -> impl IntoElement + use<> {
        let l = cx.language();
        let p = cx.palette();
        let words = l.words(&prompt.words);
        let pictures = prompt.words.pictures.len();
        let pictures = (pictures > 0).then(|| l.pictures(pictures));
        let text = prompt.words.text.trim().lines().next();
        let (first_line, beside) = match text {
            Some(text) => (text.to_owned(), pictures),
            None => (pictures.unwrap_or_default(), None),
        };
        let (icon, state) = match prompt.state {
            PromptState::Waiting => (Icon::Waiting, l.prompt_waits()),
            PromptState::Held => (Icon::Pause, l.prompt_is_held_back()),
            PromptState::Sent => (Icon::Send, l.prompt_is_on_its_way()),
            PromptState::Unconfirmed => (Icon::Problem, l.may_not_have_arrived()),
        };
        let says_state = matches!(prompt.state, PromptState::Sent | PromptState::Unconfirmed);
        div()
            .id(ElementId::Uuid(prompt.id.into()))
            .role(Role::ListItem)
            .aria_label(format!("{words}, {state}"))
            .test_support()
            .h_flex()
            .flex_none()
            .h(height::ROW)
            .pl(pt(12.))
            .pr(pt(6.))
            .gap(pt(6.))
            .list()
            .child(icon.regular().flex_none().text_color(p.faint))
            .child(div().flex_1().min_w_0().truncate().child(first_line))
            .children(beside.map(|it| div().flex_none().label().text_color(p.faint).child(it)))
            .children(
                says_state.then(|| div().flex_none().label().text_color(p.faint).child(state)),
            )
            .children((prompt.state != PromptState::Sent).then(|| self.acts(idx, prompt, cx)))
    }

    fn can_swap(&self, first_idx: usize, cx: &App) -> bool {
        let now = self.desk.read(cx).now();
        let holds_waiting = (self.session.state.is_running()
            && self.session.state != SessionState::Starting)
            || self.session.state.waits_until(now).is_some();
        if !holds_waiting {
            return false;
        }
        let prompts = self.session.queue.prompts();
        if first_idx + 1 >= prompts.len() {
            return false;
        }
        prompts[first_idx..].iter().all(|prompt| {
            prompt.state == PromptState::Waiting && prompt.chain.is_none() && prompt.post.is_none()
        })
    }

    /// Swaps `prompts[first_idx]` with `prompts[first_idx + 1]` by taking back `prompts[first_idx]`
    /// (and any prompts after `first_idx + 1`) and re-queueing them after `prompts[first_idx + 1]`,
    /// preserving `Words.wish` and `Words.pictures`.
    fn swap(
        &self,
        first_idx: usize,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static + use<> {
        let desk = self.desk.clone();
        let session = self.session.id;
        let prompts = self.session.queue.prompts();
        let mut to_move: Vec<(InputId, Words)> = Vec::new();
        if let Some(first) = prompts.get(first_idx) {
            to_move.push((first.id, first.words.clone()));
            if let Some(tail) = prompts.get(first_idx + 2..) {
                to_move.extend(tail.iter().map(|it| (it.id, it.words.clone())));
            }
        }
        move |_, _, cx| {
            if to_move.is_empty() {
                return;
            }
            let to_move = to_move.clone();
            desk.update(cx, |_, cx| {
                cx.spawn(async move |desk, cx| {
                    let mut removed: Vec<Words> = Vec::with_capacity(to_move.len());
                    for (prompt, words) in to_move {
                        let task = desk.update(cx, |desk, cx| {
                            desk.order(SessionCommand::TakeBack { session, prompt }, cx)
                        });
                        if let Ok(task) = task
                            && task.await
                        {
                            removed.push(words);
                        } else {
                            break;
                        }
                    }
                    for words in removed {
                        let task = desk.update(cx, |desk, cx| {
                            desk.order(
                                SessionCommand::Say {
                                    session,
                                    words,
                                    steer: false,
                                },
                                cx,
                            )
                        });
                        if let Ok(task) = task {
                            task.await;
                        }
                    }
                })
                .detach();
            });
        }
    }

    /// What the user can do with a prompt that the agent has not been given.
    fn acts(&self, idx: usize, prompt: &Prompt, cx: &App) -> impl IntoElement + use<> {
        let l = cx.language();
        let act = |id: &'static str, icon: Icon, name: &'static str| {
            icon_button(id, icon.regular(), name)
                .small()
                .size(pt(24.))
                .accessibility_label(format!("{name}: {}", l.words(&prompt.words)))
        };
        let move_up = (idx > 0 && self.can_swap(idx - 1, cx))
            .then(|| act("move-up", Icon::Up, l.move_prompt_up()).on_click(self.swap(idx - 1)));
        let move_down = self
            .can_swap(idx, cx)
            .then(|| act("move-down", Icon::Down, l.move_prompt_down()).on_click(self.swap(idx)));
        let change = self.on_change.clone().map(|on_change| {
            let prompt = prompt.clone();
            act("change", Icon::Edit, l.change_this())
                .on_click(move |_, window, cx| on_change(&prompt, window, cx))
        });
        let take_back = SessionCommand::TakeBack {
            session: self.session.id,
            prompt: prompt.id,
        };
        let waits = self.session.state.is_running() && prompt.words.is_command();
        let now = (!waits)
            .then(|| act("now", Icon::Send, l.say_it_now()).on_click(self.send_now(prompt)));
        div()
            .h_flex()
            .flex_none()
            .gap(pt(4.))
            .children(move_up)
            .children(move_down)
            .children(now)
            .children(change)
            .child(act("take back", Icon::Close, l.take_back()).on_click(self.order(take_back)))
    }

    fn send_now(&self, prompt: &Prompt) -> impl Fn(&ClickEvent, &mut Window, &mut App) + use<> {
        self.order(SessionCommand::SendNow {
            session: self.session.id,
            prompt: prompt.id,
        })
    }

    fn order(
        &self,
        command: SessionCommand,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + use<> {
        let desk = self.desk.clone();
        move |_, _, cx| desk.update(cx, |desk, cx| desk.send(command.clone(), cx))
    }
}

impl Language {
    fn held_back(self, state: &SessionState) -> &'static str {
        match state {
            SessionState::Idle(Some(Outcome::Failed { .. })) => self.held_back_after_a_failure(),
            SessionState::Idle(Some(Outcome::Interrupted)) => self.held_back_after_a_stop(),
            SessionState::Stopped { interrupted: true } | SessionState::CannotStart(_) => {
                self.held_back_after_a_cut()
            }
            _ => self.held_back_until_a_success(),
        }
    }
}
