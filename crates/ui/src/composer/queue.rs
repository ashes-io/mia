//! What the user has said and the agent has yet to read, in the order in which it will.

use std::rc::Rc;

use gpui_kit::{
    assets::IconName,
    component::{Icon, Sizable as _, StyledExt as _},
    prelude::*,
    *,
};
use mia_domain::{Outcome, Prompt, PromptState, Session, SessionCommand, SessionState};

use crate::{
    ActiveLanguage as _, ActivePalette as _, Language, TextSize as _, button, icon_button, spoken,
    window::desk::Desk,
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
            .bg(p.canvas.alpha(0.6))
            .children(held.map(|first| queue.why_held(first, cx)))
            .child(
                div()
                    .id("queue")
                    .role(Role::List)
                    .aria_label(cx.language().pick("Waiting to be read", "等 agent 读的话"))
                    .test_support()
                    .v_flex()
                    .py(px(4.))
                    .max_h(px(34. * LINES))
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
        let send = button("go on", l.pick("Send the first one", "发送第一条"));
        div()
            .h_flex()
            .gap(px(10.))
            .pl(px(14.))
            .pr(px(6.))
            .pt(px(6.))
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
        let text = prompt.text.trim();
        let (icon, state) = match prompt.state {
            PromptState::Waiting => (IconName::Clock, l.pick("waits", "在等")),
            PromptState::Held => (IconName::Pause, l.pick("held back", "暂停中")),
            PromptState::Sent => (IconName::ArrowUp, l.pick("on its way", "正在送达")),
            PromptState::Unconfirmed => (
                IconName::CircleAlert,
                l.pick("may not have arrived", "可能没有送到"),
            ),
        };
        let says_state = matches!(prompt.state, PromptState::Sent | PromptState::Unconfirmed);
        let first_line = text.lines().next().unwrap_or_default().to_owned();
        div()
            .id(ElementId::Uuid(prompt.id.into()))
            .role(Role::ListItem)
            .aria_label(format!("{text}, {state}"))
            .test_support()
            .h_flex()
            .flex_none()
            .h(px(34.))
            .pl(px(14.))
            .pr(px(6.))
            .gap(px(8.))
            .list()
            .child(
                Icon::new(icon)
                    .size(px(14.))
                    .flex_none()
                    .text_color(p.faint),
            )
            .child(div().flex_1().min_w_0().truncate().child(first_line))
            .children(
                says_state.then(|| div().flex_none().label().text_color(p.faint).child(state)),
            )
            .children((prompt.state != PromptState::Sent).then(|| self.acts(prompt, cx)))
    }

    /// What the user can do with a prompt that the agent has not been given.
    fn acts(&self, prompt: &Prompt, cx: &App) -> impl IntoElement + use<> {
        let l = cx.language();
        let act = |id: &'static str, icon, name: &'static str| {
            icon_button(id, icon, name)
                .small()
                .size(px(24.))
                .accessibility_label(format!("{name}: {}", prompt.text.trim()))
        };
        let change = self.on_change.clone().map(|on_change| {
            let prompt = prompt.clone();
            act("change", IconName::Pencil, l.pick("Change", "修改"))
                .on_click(move |_, window, cx| on_change(&prompt, window, cx))
        });
        let take_back = SessionCommand::TakeBack {
            session: self.session.id,
            prompt: prompt.id,
        };
        div()
            .h_flex()
            .flex_none()
            .child(
                act("now", IconName::ArrowUp, l.pick("Say it now", "现在就说"))
                    .on_click(self.send_now(prompt)),
            )
            .children(change)
            .child(
                act("take back", IconName::X, l.pick("Take back", "撤回"))
                    .on_click(self.order(take_back)),
            )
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
            SessionState::Idle(Some(Outcome::Failed { .. })) => self.pick(
                "Held back, because the last turn failed",
                "先不发送，因为上一回合失败了",
            ),
            SessionState::Idle(Some(Outcome::Interrupted)) => self.pick(
                "Held back, because the last turn was stopped",
                "先不发送，因为上一回合被停下了",
            ),
            SessionState::Stopped { interrupted: true } | SessionState::CannotStart(_) => self
                .pick(
                    "Held back, because the agent was cut off",
                    "先不发送，因为 agent 中断了",
                ),
            _ => self.pick(
                "Held back until a turn succeeds",
                "先不发送，等有一回合顺利结束",
            ),
        }
    }
}
