//! Where the user says something to a bot or worker in a conversation among them.

use gpui_kit::{
    component::input::{InputEvent, Textarea, TextareaState},
    prelude::*,
    *,
};
use mia_domain::{ChainCommand, ChainId, Party, Workbench};

use super::desk::Desk;
use crate::{ActiveLanguage as _, TextSize as _};

pub struct Tell {
    desk: Entity<Desk>,
    chain: ChainId,
    to: Party,
    words: Entity<TextareaState>,
    /// What the empty field says.
    hint: SharedString,
    telling: Option<Task<()>>,
}

impl Tell {
    pub fn new(
        chain: ChainId,
        to: Party,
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
            chain,
            to,
            words,
            hint: SharedString::default(),
            telling: None,
        };
        tell.follow(window, cx);
        tell
    }

    /// What has been written goes to someone else.
    pub fn address(&mut self, to: Party, window: &mut Window, cx: &mut Context<Self>) {
        self.to = to;
        self.follow(window, cx);
    }

    /// Whether there are words that nobody has got yet.
    pub fn holds_words(&self, cx: &App) -> bool {
        !self.words.read(cx).value().trim().is_empty()
    }

    /// Whether nobody would hear the words, because the bot is paused there.
    fn is_paused(&self, workbench: &Workbench) -> bool {
        let space = workbench.space_of(self.to);
        space.is_some_and(|space| workbench.is_paused(space))
    }

    /// Says in the empty field what it is for now.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let l = cx.language();
        let workbench = self.desk.read(cx).workbench();
        let bot = workbench.bot_of(self.to).and_then(|bot| workbench.bot(bot));
        let hint: SharedString = match bot {
            Some(bot) if self.is_paused(workbench) => l.is_paused(&l.bot(bot)).into(),
            Some(_) => l.tell_something(&l.party(self.to, workbench)).into(),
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

    /// The words stay in the field until they have arrived.
    pub fn tell(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let words = self.words.read(cx).value().trim().to_owned();
        if words.is_empty() || self.telling.is_some() {
            return;
        }
        let say = ChainCommand::Say {
            chain: self.chain,
            to: self.to,
            text: words,
        };
        let told = self.desk.update(cx, |desk, cx| desk.order(say, cx));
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
        let is_paused = self.is_paused(self.desk.read(cx).workbench());
        // It lies in a card.
        Textarea::new(&self.words)
            .aria_label(self.hint.clone())
            .disabled(is_paused)
            .appearance(false)
            .reading()
    }
}
