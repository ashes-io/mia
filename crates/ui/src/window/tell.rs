//! Where the user says something to a bot or worker without looking for its session.

use gpui_kit::{
    component::{
        Sizable as _,
        input::{InputEvent, Textarea, TextareaState},
    },
    prelude::*,
    *,
};
use mia_domain::{Bot, BotId, ChainCommand, ChainId, Party, Space, Workbench};

use super::desk::Desk;
use crate::{ActiveLanguage as _, ActivePalette as _, TextSize as _, height};

/// Where the words of the user go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum To {
    /// The Home of a bot without a project, which is opened then.
    Home(BotId),
    /// Someone who takes part in a conversation.
    Chain(ChainId, Party),
}

impl To {
    fn party(self) -> Party {
        match self {
            Self::Home(bot) => Party::Bot(Space::without_project(bot)),
            Self::Chain(_, party) => party,
        }
    }

    /// The bot that has to be at work for the words to be heard.
    fn bot(self, workbench: &Workbench) -> Option<&Bot> {
        workbench.bot(workbench.bot_of(self.party())?)
    }
}

pub struct Tell {
    desk: Entity<Desk>,
    to: To,
    words: Entity<TextareaState>,
    /// What the empty field says.
    hint: SharedString,
    telling: Option<Task<()>>,
}

impl Tell {
    pub fn new(to: To, desk: &Entity<Desk>, window: &mut Window, cx: &mut Context<Self>) -> Self {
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
            to,
            words,
            hint: SharedString::default(),
            telling: None,
        };
        tell.follow(window, cx);
        tell
    }

    /// What has been written goes to someone else.
    pub fn address(&mut self, to: To, window: &mut Window, cx: &mut Context<Self>) {
        self.to = to;
        self.follow(window, cx);
    }

    /// Whether there are words that nobody has got yet.
    pub fn holds_words(&self, cx: &App) -> bool {
        !self.words.read(cx).value().trim().is_empty()
    }

    /// Says in the empty field what it is for now.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let l = cx.language();
        let workbench = self.desk.read(cx).workbench();
        let hint: SharedString = match self.to.bot(workbench) {
            Some(bot) if bot.paused => l.is_paused(&l.bot(bot)).into(),
            Some(_) => l
                .tell_something(&l.party(self.to.party(), workbench))
                .into(),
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
        let to = self.to;
        let told = self.desk.update(cx, |desk, cx| match to {
            To::Home(bot) => desk.tell(bot, words, cx),
            To::Chain(chain, to) => {
                let text = words;
                desk.order(ChainCommand::Say { chain, to, text }, cx)
            }
        });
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
        let bot = self.to.bot(self.desk.read(cx).workbench());
        let is_paused = bot.is_some_and(|it| it.paused);
        let field = Textarea::new(&self.words)
            .aria_label(self.hint.clone())
            .disabled(is_paused);
        match self.to {
            To::Home(_) => {
                let field = field.small().min_h(height::SMALL).list();
                field.bg(cx.palette().card)
            }
            // It lies in a card there.
            To::Chain(..) => field.appearance(false).reading(),
        }
    }
}
