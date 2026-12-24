//! What the user has said and the agent has yet to read, in the order in which it will.

use std::rc::Rc;

use gpui_kit::{
    component::{Sizable as _, StyledExt as _},
    prelude::*,
    *,
};
use mia_domain::{Outcome, Prompt, PromptState, Session, SessionCommand, SessionState};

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
    let lines = prompts.iter().map(|it| queue.line(it, cx));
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

    fn line(&self, prompt: &Prompt, cx: &App) -> impl IntoElement + use<> {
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
            .children((prompt.state != PromptState::Sent).then(|| self.acts(prompt, cx)))
    }

    /// What the user can do with a prompt that the agent has not been given.
    fn acts(&self, prompt: &Prompt, cx: &App) -> impl IntoElement + use<> {
        let l = cx.language();
        let act = |id: &'static str, icon: Icon, name: &'static str| {
            icon_button(id, icon.regular(), name)
                .small()
                .size(pt(20.))
                .accessibility_label(format!("{name}: {}", l.words(&prompt.words)))
        };
        let change = self.on_change.clone().map(|on_change| {
            let prompt = prompt.clone();
            act("change", Icon::Edit, l.change_this())
                .on_click(move |_, window, cx| on_change(&prompt, window, cx))
        });
        let take_back = SessionCommand::TakeBack {
            session: self.session.id,
            prompt: prompt.id,
        };
        div()
            .h_flex()
            .flex_none()
            .child(act("now", Icon::Send, l.say_it_now()).on_click(self.send_now(prompt)))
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
