//! Where the user says something to a bot without looking for its session.

use gpui_kit::{
    component::{
        Sizable as _,
        input::{InputEvent, Textarea, TextareaState},
    },
    prelude::*,
    *,
};
use mia_domain::BotId;

use super::desk::Desk;
use crate::{ActiveLanguage as _, ActivePalette as _, Language, TextSize as _};

pub struct Tell {
    desk: Entity<Desk>,
    bot: BotId,
    words: Entity<TextareaState>,
    /// What the empty field says.
    hint: SharedString,
    telling: Option<Task<()>>,
}

impl Tell {
    pub fn new(
        bot: BotId,
        desk: &Entity<Desk>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe_in(desk, window, |tell, _, window, cx| tell.follow(window, cx))
            .detach();
        let words = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 6)
                .submit_on_enter(true)
        });
        cx.subscribe_in(&words, window, |tell, _, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                tell.tell(window, cx);
            }
        })
        .detach();
        let mut tell = Self {
            desk: desk.clone(),
            bot,
            words,
            hint: SharedString::default(),
            telling: None,
        };
        tell.follow(window, cx);
        tell
    }

    /// Says in the empty field what it is for now.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let l = cx.language();
        let hint = match self.desk.read(cx).workbench().bot(self.bot) {
            Some(bot) if bot.paused => l.is_paused(&l.bot(bot)),
            Some(bot) => l.tell(&l.bot(bot)),
            None => return,
        };
        if self.hint == hint {
            return;
        }
        self.hint = hint.clone();
        self.words
            .update(cx, |words, cx| words.set_placeholder(hint, window, cx));
        cx.notify();
    }

    /// The words stay in the field until the bot has got them.
    fn tell(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let words = self.words.read(cx).value().trim().to_owned();
        if words.is_empty() || self.telling.is_some() {
            return;
        }
        let bot = self.bot;
        let told = self.desk.update(cx, |desk, cx| desk.tell(bot, words, cx));
        self.telling = Some(cx.spawn_in(window, async move |tell, cx| {
            let is_told = told.await;
            tell.update_in(cx, |tell, window, cx| {
                tell.telling = None;
                if is_told {
                    tell.words
                        .update(cx, |words, cx| words.set_value("", window, cx));
                }
            })
            .ok();
        }));
    }
}

impl Render for Tell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_paused = (self.desk.read(cx).workbench().bot(self.bot)).is_some_and(|it| it.paused);
        Textarea::new(&self.words)
            .aria_label(self.hint.clone())
            .small()
            .min_h(px(28.))
            .name()
            .bg(cx.palette().raised)
            .disabled(is_paused)
    }
}

impl Language {
    fn tell(self, bot: &str) -> SharedString {
        match self {
            Self::English => format!("Tell {bot} something…"),
            Self::Chinese => format!("跟{bot}说点什么…"),
        }
        .into()
    }

    fn is_paused(self, bot: &str) -> SharedString {
        match self {
            Self::English => format!("{bot} is paused"),
            Self::Chinese => format!("{bot}暂停了"),
        }
        .into()
    }
}
