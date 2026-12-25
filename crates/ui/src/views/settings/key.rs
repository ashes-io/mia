use std::time::Duration;

use gpui_kit::{
    component::{
        Disableable as _, StyledExt as _,
        button::ButtonVariants as _,
        input::{InputContentType, InputEvent, InputState},
        spinner::Spinner,
    },
    prelude::*,
    *,
};
use mia_domain::{ProviderId, Secret};
use mia_models::{CallError, Field, KeySource, Provider};

use super::{ask_once, setup::Setup, well, words::Problem};
use crate::{
    ActiveLanguage as _, FormLine, Host, Language, LiveText, TextSize as _, button, choice, height,
    pt, text_field,
};

/// How long to wait for the user to finish an address before the key is looked for.
const QUIET: Duration = Duration::from_millis(500);

/// Where the key of a provider comes from, and whether it is there. A key is typed once, goes to
/// the system's keyring, and is never shown.
pub struct Key {
    setup: Entity<Setup>,
    provider: ProviderId,
    /// What the user has chosen. The provider has it as soon as nothing is missing.
    source: Source,
    variable: Entity<LiveText<Problem>>,
    typed: Entity<InputState>,
    /// Whether the user wants to type another key though there is one.
    replacing: bool,
    state: State,
    /// Whose key `state` is about.
    looked_for: (KeySource, String),
    /// The last address that the keyring had a key for.
    known_for: Option<String>,
    working: Option<Task<()>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Source {
    None,
    Environment,
    Keyring,
}

impl Source {
    const ALL: [Self; 3] = [Self::None, Self::Environment, Self::Keyring];
}

enum State {
    /// The system is asked for it.
    Looking,
    /// The system is given it.
    Storing,
    Found,
    Missing(CallError),
    /// It was to be stored before it was typed.
    Untyped,
}

impl Key {
    /// `variable` is what the environment variable is probably called.
    pub fn new(
        setup: &Entity<Setup>,
        provider: &Provider,
        variable: &str,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| {
            let (source, variable) = match &provider.key {
                KeySource::None => (Source::None, variable),
                KeySource::Environment(name) => (Source::Environment, name.as_str()),
                KeySource::Keyring => (Source::Keyring, variable),
            };
            let this = cx.entity().downgrade();
            let use_name = move |name: &str, cx: &mut App| {
                let name = name.to_owned();
                let used = this.update(cx, |key: &mut Self, cx| key.use_variable(name, cx));
                used.unwrap_or(Ok(()))
            };
            let variable =
                LiveText::new(variable.to_owned(), "OPENAI_API_KEY", use_name, window, cx);
            let typed = cx.new(|cx| InputState::new(window, cx).masked(true));
            cx.subscribe_in(&typed, window, |key: &mut Self, _, event, window, cx| {
                if let InputEvent::PressEnter { .. } = event
                    && !key.is_draft(cx)
                {
                    key.store(window, cx);
                }
            })
            .detach();
            cx.observe(&variable, |_, _, cx| cx.notify()).detach();
            cx.observe(setup, |key: &mut Self, _, cx| key.look_again(cx))
                .detach();
            let mut key = Self {
                setup: setup.clone(),
                provider: provider.id,
                source,
                variable,
                typed,
                replacing: false,
                state: State::Looking,
                looked_for: (provider.key.clone(), provider.base_url.clone()),
                known_for: None,
                working: None,
            };
            key.look(Duration::ZERO, cx);
            key
        })
    }

    fn is_draft(&self, cx: &App) -> bool {
        self.setup.read(cx).is_draft(self.provider)
    }

    fn choose(&mut self, source: Source, cx: &mut Context<Self>) {
        self.source = source;
        match source {
            Source::None => self.use_source(KeySource::None, cx),
            Source::Keyring => self.use_source(KeySource::Keyring, cx),
            // The field for its name goes on from here.
            Source::Environment => {}
        }
        cx.notify();
    }

    fn use_variable(&mut self, name: String, cx: &mut Context<Self>) -> Result<(), Problem> {
        if self.source != Source::Environment {
            return Ok(());
        }
        if name.is_empty() {
            return Err(Problem::Missing);
        }
        self.use_source(KeySource::Environment(name), cx);
        Ok(())
    }

    fn use_source(&mut self, source: KeySource, cx: &mut Context<Self>) {
        let id = self.provider;
        self.setup.update(cx, |setup, cx| {
            let change = |provider: &mut Provider| provider.key = source;
            setup.change_provider(id, None, change, cx).ok();
        });
    }

    /// Looks for the key again if it has to be another one now.
    fn look_again(&mut self, cx: &mut Context<Self>) {
        let Some(provider) = self.setup.read(cx).provider(self.provider) else {
            return;
        };
        let wanted = (provider.key.clone(), provider.base_url.clone());
        if wanted != self.looked_for {
            self.looked_for = wanted;
            self.replacing = false;
            self.look(QUIET, cx);
        }
    }

    fn look(&mut self, after: Duration, cx: &mut Context<Self>) {
        self.work(
            after,
            |host, provider, cx| host.check_key(provider, cx),
            |_, _, _| {},
            cx,
        );
    }

    /// Has the service's keyring or environment do something with the key, which can take as long
    /// as the user takes to unlock the keyring.
    fn work(
        &mut self,
        after: Duration,
        work: impl FnOnce(&dyn Host, &Provider, &mut App) -> Task<Result<(), CallError>> + 'static,
        then: impl FnOnce(&mut Self, bool, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(provider) = self.setup.read(cx).provider(self.provider).cloned() else {
            return;
        };
        let host = self.setup.read(cx).host(cx);
        self.state = State::Looking;
        self.working = Some(cx.spawn(async move |key, cx| {
            cx.background_executor().timer(after).await;
            let address = (provider.key == KeySource::Keyring).then(|| provider.base_url.clone());
            let result = cx.update(|cx| work(&*host, &provider, cx)).await;
            key.update(cx, |key, cx| {
                let found = result.is_ok();
                key.state = match result {
                    Ok(()) => State::Found,
                    Err(error) => State::Missing(error),
                };
                if found && address.is_some() {
                    key.known_for = address;
                }
                then(key, found, cx);
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn store(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.store_and(|_| {}, window, cx);
    }

    /// Stores what was typed, and goes on with `then` once that has worked.
    fn store_and(
        &mut self,
        then: impl FnOnce(&mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let typed = self.typed.read(cx).value();
        if typed.trim().is_empty() {
            self.working = None;
            self.state = State::Untyped;
            return cx.notify();
        }
        let secret = Secret::new(typed.to_string());
        let store = move |host: &dyn Host, provider: &Provider, cx: &mut App| {
            host.store_key(provider, secret, cx)
        };
        let window = window.window_handle();
        self.work(
            Duration::ZERO,
            store,
            move |key, stored, cx| {
                if stored {
                    key.replacing = false;
                    // What another key has led to says nothing any more.
                    let provider = key.provider;
                    key.setup
                        .update(cx, |setup, cx| setup.end_calls(provider, cx));
                    let typed = key.typed.clone();
                    let forget = |_, window: &mut Window, cx: &mut App| {
                        typed.update(cx, |typed, cx| typed.set_value("", window, cx));
                    };
                    window.update(cx, forget).ok();
                    then(cx);
                }
            },
            cx,
        );
        self.state = State::Storing;
    }

    /// Puts everything about the key in order before its provider is added, and then goes on
    /// with `then`. What is missing is said at its field.
    pub fn settle(
        this: &Entity<Self>,
        then: impl FnOnce(&mut App) + 'static,
        window: &mut Window,
        cx: &mut App,
    ) {
        match this.read(cx).source {
            Source::None => then(cx),
            Source::Environment => {
                let variable = this.read(cx).variable.clone();
                if variable.update(cx, |name, cx| name.insist(cx)) {
                    then(cx);
                }
            }
            Source::Keyring => {
                this.update(cx, |key, cx| key.store_and(|cx| then(cx), window, cx));
            }
        }
    }

    fn delete(&mut self, cx: &mut Context<Self>) {
        let delete = |host: &dyn Host, provider: &Provider, cx: &mut App| {
            let deleted = host.delete_key(provider, cx);
            let checked = host.check_key(provider, cx);
            cx.spawn(async move |_| {
                deleted.await?;
                checked.await
            })
        };
        self.known_for = None;
        self.work(Duration::ZERO, delete, |_, _, _| {}, cx);
    }

    /// Whether the key that was typed is on its way into the keyring.
    pub fn is_storing(&self) -> bool {
        matches!(self.state, State::Storing)
    }

    /// The lines about the key in the form of its provider.
    pub fn lines(&self, cx: &mut Context<Self>) -> Vec<FormLine> {
        let l = cx.language();
        let this = cx.entity();
        let source = choice(
            "key-source",
            Source::ALL.map(|source| l.source(source)),
            self.source as usize,
            move |nth, window, cx| {
                this.update(cx, |key, cx| key.choose(Source::ALL[nth], cx));
                let variable = this.read(cx).variable.clone();
                variable.update(cx, LiveText::recheck);
                if Source::ALL[nth] == Source::Environment {
                    variable.update(cx, |variable, cx| variable.focus(window, cx));
                }
            },
            cx,
        );
        let source = FormLine::new(l.where_it_comes_from(), source);
        let second = match self.source {
            Source::None => None,
            Source::Environment => Some(self.variable_line(l, cx)),
            Source::Keyring if self.is_draft(cx) => Some(self.typed_line(l, false, cx)),
            Source::Keyring => match self.state {
                State::Found if !self.replacing => Some(self.stored_line(l, cx)),
                _ => Some(self.typed_line(l, true, cx)),
            },
        };
        [source].into_iter().chain(second).collect()
    }

    fn variable_line(&self, l: Language, cx: &mut Context<Self>) -> FormLine {
        let name = l.variable();
        let variable = self.variable.read(cx);
        let field = text_field(variable.input(), name, cx).code();
        let wrong = variable.problem().map(|problem| l.complaint(problem));
        let (missing, note) = match &self.state {
            _ if wrong.is_some() => (None, None),
            State::Missing(error) => (Some(l.call_error(error).into()), None),
            State::Found => {
                let seen = l.mia_sees_this_variable();
                (None, Some(well(seen, cx)))
            }
            State::Looking | State::Storing | State::Untyped => (None, None),
        };
        FormLine::new(name, field)
            .problem(wrong.or(missing))
            .note(note)
    }

    fn stored_line(&self, l: Language, cx: &mut Context<Self>) -> FormLine {
        let replace = button("replace-key", l.replace())
            .accessibility_label(l.replace_the_key())
            .on_click(cx.listener(|key, _, window, cx| {
                key.replacing = true;
                key.typed.update(cx, |typed, cx| typed.focus(window, cx));
                cx.notify();
            }));
        let this = cx.entity();
        let delete = button("delete-key", l.delete_something())
            .accessibility_label(l.delete_the_key())
            .on_click(move |_, window, cx| {
                let this = this.clone();
                ask_once(
                    |l| {
                        (
                            l.delete_the_key_question(),
                            l.key_cannot_be_brought_back(),
                            l.delete_the_key(),
                        )
                    },
                    move |_, cx| this.update(cx, Self::delete),
                    window,
                    cx,
                );
            });
        let stored = l.stored_in_the_system_keyring();
        let control = div()
            .h_flex()
            .flex_wrap()
            .gap(pt(6.))
            .min_h(height::SMALL)
            .child(well(stored, cx).mr(pt(6.)))
            .child(replace)
            .child(delete);
        FormLine::new(l.key(), control)
    }

    /// The field for a new key. That of a draft is stored when its provider is added.
    fn typed_line(&self, l: Language, with_button: bool, cx: &mut Context<Self>) -> FormLine {
        let name = l.key();
        let field = text_field(&self.typed, name, cx)
            .content_type(InputContentType::Password)
            .code();
        let busy = matches!(self.state, State::Looking | State::Storing);
        let store = with_button.then(|| {
            button("store-key", l.store_the_key())
                .disabled(self.is_storing())
                .on_click(cx.listener(|key, _, window, cx| key.store(window, cx)))
        });
        let cancel = self.replacing.then(|| {
            button("keep-key", l.cancel())
                .ghost()
                .on_click(cx.listener(|key, _, _, cx| {
                    key.replacing = false;
                    key.look(Duration::ZERO, cx);
                }))
        });
        let row = div()
            .h_flex()
            .w_full()
            .gap(pt(6.))
            .child(div().flex_1().min_w_0().child(field))
            .children(store)
            .children(cancel)
            .children((busy && with_button).then(Spinner::new));
        let problem = match &self.state {
            State::Untyped => Some(l.enter_the_key().into()),
            // That it is missing is no news before the user has tried to go on without it.
            State::Missing(CallError::MissingKey) => self
                .known_for
                .as_ref()
                .map(|address| l.key_belongs_to_another_address(address)),
            // Anything else, such as a wrong address, is said where it is wrong.
            State::Missing(error) if error.field() == Some(Field::Key) => Some(l.call_error(error)),
            _ => None,
        };
        FormLine::new(name, row)
            .hint(l.key_is_never_shown_again())
            .problem(problem)
    }
}

impl Language {
    fn source(self, source: Source) -> &'static str {
        match source {
            Source::None => self.no_key(),
            Source::Environment => self.environment(),
            Source::Keyring => self.keyring(),
        }
    }
}
