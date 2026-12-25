use std::{collections::BTreeMap, rc::Rc, time::Duration};

use gpui_kit::{prelude::*, *};
use mia_domain::ProviderId;
use mia_models::{CallError, Cancel, Field, Helper, KeySource, Model, Provider, Runner, Settings};
use serde::Deserialize as _;
use serde_json::Value;

use super::words::Problem;
use crate::{Host, window::desk::Desk};

/// The providers and models as all pages of the settings see and change them.
pub struct Setup {
    desk: Entity<Desk>,
    /// What `settings` was read from.
    kept: Option<Value>,
    settings: Settings,
    /// Why what is kept cannot be understood. It is left alone until the user gives it up.
    unreadable: Option<String>,
    /// A provider the user is still putting together. It is not kept before it is added.
    draft: Option<Provider>,
    /// A provider that was removed although its key could not be, and why.
    left_behind: Option<(SharedString, CallError)>,
    listing: Option<Call<Vec<Model>>>,
    /// The model that is or was tried last, by its number.
    trial: Option<(usize, Call<Duration>)>,
}

/// A real call to a provider, and what came of it. It hangs up when it is dropped.
pub struct Call<T> {
    provider: ProviderId,
    /// `None` until there is an answer.
    pub outcome: Option<Result<T, CallError>>,
    cancel: Cancel,
}

impl<T> Drop for Call<T> {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

impl<T> Call<T> {
    fn error(&self) -> Option<&CallError> {
        self.outcome.as_ref()?.as_ref().err()
    }
}

impl Setup {
    pub fn new(desk: &Entity<Desk>, cx: &mut Context<Self>) -> Self {
        cx.observe(desk, |setup, _, cx| setup.read(cx)).detach();
        let mut setup = Self {
            desk: desk.clone(),
            kept: None,
            settings: Settings::default(),
            unreadable: None,
            draft: None,
            left_behind: None,
            listing: None,
            trial: None,
        };
        setup.read(cx);
        setup
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let kept = self.desk.read(cx).setting(Settings::NAME);
        if kept == self.kept.as_ref() {
            return;
        }
        self.kept = kept.cloned();
        let settings = kept.map(Settings::deserialize).transpose();
        self.unreadable = settings.as_ref().err().map(ToString::to_string);
        self.settings = settings.ok().flatten().unwrap_or_default();
        cx.notify();
    }

    fn keep(&mut self, cx: &mut Context<Self>) {
        let value = serde_json::to_value(&self.settings).expect("it consists of plain values");
        self.kept = Some(value.clone());
        self.unreadable = None;
        (self.desk).update(cx, |desk, cx| desk.set(Settings::NAME, value, cx));
        cx.notify();
    }

    pub fn unreadable(&self) -> Option<&str> {
        self.unreadable.as_deref()
    }

    /// Gives up what cannot be understood and begins with nothing.
    pub fn start_over(&mut self, cx: &mut Context<Self>) {
        self.keep(cx);
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn host(&self, cx: &App) -> Rc<dyn Host> {
        self.desk.read(cx).host().clone()
    }

    pub fn providers(&self) -> &[Provider] {
        &self.settings.providers
    }

    pub fn provider(&self, id: ProviderId) -> Option<&Provider> {
        let mut all = self.settings.providers.iter().chain(&self.draft);
        all.find(|provider| provider.id == id)
    }

    /// Changes a provider, unless that leaves something wrong at `field`.
    pub fn change_provider(
        &mut self,
        id: ProviderId,
        field: Option<Field>,
        change: impl FnOnce(&mut Provider),
        cx: &mut Context<Self>,
    ) -> Result<(), Problem> {
        let Some(provider) = self.provider(id) else {
            return Ok(());
        };
        let mut changed = provider.clone();
        change(&mut changed);
        let mut problems = changed.problems().into_iter();
        if let Some(problem) = problems.find(|problem| problem.field() == field && field.is_some())
        {
            return Err(Problem::Call(problem));
        }
        if changed == *provider {
            return Ok(());
        }
        self.end_calls(id, cx);
        match self.settings.providers.iter_mut().find(|it| it.id == id) {
            Some(provider) => {
                *provider = changed;
                self.keep(cx);
            }
            None => self.draft = Some(changed),
        }
        cx.notify();
        Ok(())
    }

    /// Whether another provider goes by this name.
    pub fn is_taken(&self, name: &str, by_other_than: ProviderId) -> bool {
        let mut others = self.settings.providers.iter();
        others.any(|other| {
            other.id != by_other_than && other.name.to_lowercase() == name.to_lowercase()
        })
    }

    pub fn draft(&self) -> Option<&Provider> {
        self.draft.as_ref()
    }

    /// Whether this provider has not been added yet.
    pub fn is_draft(&self, id: ProviderId) -> bool {
        self.draft.as_ref().is_some_and(|draft| draft.id == id)
    }

    pub fn set_draft(&mut self, draft: Option<Provider>, cx: &mut Context<Self>) {
        self.draft = draft;
        cx.notify();
    }

    pub fn add_draft(&mut self, cx: &mut Context<Self>) {
        self.settings.providers.extend(self.draft.take());
        self.keep(cx);
    }

    /// Forgets a provider with its models, and deletes its key.
    pub fn remove_provider(&mut self, id: ProviderId, cx: &mut Context<Self>) {
        let all = &mut self.settings.providers;
        let Some(at) = all.iter().position(|provider| provider.id == id) else {
            return;
        };
        let provider = all.remove(at);
        self.end_calls(id, cx);
        self.left_behind = None;
        self.keep(cx);
        if provider.key != KeySource::Keyring {
            return;
        }
        let name = provider.name.clone().into();
        let delete = self.host(cx).delete_key(&provider, cx);
        cx.spawn(async move |setup, cx| {
            if let Err(error) = delete.await {
                let tell = |setup: &mut Self, cx: &mut Context<Self>| {
                    setup.left_behind = Some((name, error));
                    cx.notify();
                };
                setup.update(cx, tell).ok();
            }
        })
        .detach();
    }

    pub fn left_behind(&self) -> Option<&(SharedString, CallError)> {
        self.left_behind.as_ref()
    }

    // Models

    /// A model by its number, with its provider.
    pub fn model(&self, provider: ProviderId, nth: usize) -> Option<(&Provider, &Model)> {
        let provider = self.provider(provider)?;
        Some((provider, provider.models.get(nth)?))
    }

    /// Adds a model unless the provider has it already.
    pub fn add_model(&mut self, provider: ProviderId, model: Model, cx: &mut Context<Self>) {
        self.change_models(provider, cx, |models| {
            if models.iter().all(|known| known.id != model.id) {
                models.push(model);
            }
        });
    }

    pub fn change_model(
        &mut self,
        provider: ProviderId,
        nth: usize,
        change: impl FnOnce(&mut Model),
        cx: &mut Context<Self>,
    ) {
        let Some((_, model)) = self.model(provider, nth) else {
            return;
        };
        let (old, mut changed) = (model.id.clone(), model.clone());
        change(&mut changed);
        if changed == *model {
            return;
        }
        // Whoever uses the model finds it by its id.
        for helper in Helper::ALL {
            let mut runner = self.settings.helpers.runner(helper);
            if let Runner::Model {
                provider: of,
                model,
                ..
            } = &mut runner
                && (*of, &*model) == (provider, &old)
            {
                model.clone_from(&changed.id);
                self.settings.helpers.set(helper, runner);
            }
        }
        self.trial = None;
        self.change_models(provider, cx, |models| models[nth] = changed);
    }

    pub fn remove_model(&mut self, provider: ProviderId, nth: usize, cx: &mut Context<Self>) {
        // The trial goes by the number of its model.
        self.trial = None;
        self.change_models(provider, cx, |models| {
            if nth < models.len() {
                models.remove(nth);
            }
        });
    }

    fn change_models(
        &mut self,
        provider: ProviderId,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Vec<Model>),
    ) {
        let mut all = self.settings.providers.iter_mut();
        if let Some(provider) = all.find(|it| it.id == provider) {
            change(&mut provider.models);
            self.keep(cx);
        }
    }

    // Helpers

    pub fn runner(&self, helper: Helper) -> Runner {
        self.settings.helpers.runner(helper)
    }

    pub fn set_runner(&mut self, helper: Helper, runner: Runner, cx: &mut Context<Self>) {
        self.settings.helpers.set(helper, runner);
        self.keep(cx);
    }

    // Calls

    /// Asks the provider for its models.
    pub fn list_models(&mut self, provider: ProviderId, cx: &mut Context<Self>) {
        self.listing = self.call(
            provider,
            |host, provider, cancel, cx| host.list_models(provider, cancel, cx),
            |setup| setup.listing.as_mut(),
            cx,
        );
    }

    pub fn listing(&self, provider: ProviderId) -> Option<&Call<Vec<Model>>> {
        self.listing
            .as_ref()
            .filter(|call| call.provider == provider)
    }

    /// Tries a model with one short call.
    pub fn try_model(&mut self, provider: ProviderId, nth: usize, cx: &mut Context<Self>) {
        let Some((_, model)) = self.model(provider, nth) else {
            return;
        };
        let model = model.clone();
        let test = move |host: &dyn Host, provider: &Provider, cancel: Cancel, cx: &mut App| {
            host.test_model(provider, &model, &BTreeMap::new(), cancel, cx)
        };
        fn place(setup: &mut Setup) -> Option<&mut Call<Duration>> {
            setup.trial.as_mut().map(|(_, call)| call)
        }
        let call = self.call(provider, test, place, cx);
        self.trial = call.map(|call| (nth, call));
    }

    /// How it goes with the model with this number, if it was the last to be tried.
    pub fn trial(&self, provider: ProviderId, nth: usize) -> Option<&Call<Duration>> {
        let (tried, call) = self.trial.as_ref()?;
        (*tried == nth && call.provider == provider).then_some(call)
    }

    pub fn end_trial(&mut self, cx: &mut Context<Self>) {
        self.trial = None;
        cx.notify();
    }

    /// Hangs up, and forgets what calls to this provider have shown, because it has changed.
    pub fn end_calls(&mut self, provider: ProviderId, cx: &mut Context<Self>) {
        self.listing.take_if(|call| call.provider == provider);
        self.trial.take_if(|(_, call)| call.provider == provider);
        cx.notify();
    }

    /// Calls the provider through the service. `place` is where the call is kept.
    fn call<T: 'static>(
        &mut self,
        provider: ProviderId,
        work: impl FnOnce(&dyn Host, &Provider, Cancel, &mut App) -> Task<Result<T, CallError>>,
        place: fn(&mut Self) -> Option<&mut Call<T>>,
        cx: &mut Context<Self>,
    ) -> Option<Call<T>> {
        let known = self.provider(provider)?.clone();
        let cancel = Cancel::new();
        let call = Call {
            provider,
            outcome: None,
            cancel: cancel.clone(),
        };
        let host = self.host(cx);
        let task = work(&*host, &known, cancel.clone(), cx);
        cx.spawn(async move |setup, cx| {
            let outcome = task.await;
            let tell = |setup: &mut Self, cx: &mut Context<Self>| {
                // Another call may have taken its place.
                if !cancel.is_canceled()
                    && let Some(call) = place(setup)
                {
                    call.outcome = Some(outcome);
                    cx.notify();
                }
            };
            setup.update(cx, tell).ok();
        })
        .detach();
        cx.notify();
        Some(call)
    }

    // What calls have shown to be wrong

    fn troubles(&self, provider: ProviderId) -> impl Iterator<Item = &CallError> {
        let listing = self.listing(provider).and_then(Call::error);
        let trial = self.trial.as_ref().map(|(_, call)| call);
        let trial = trial.filter(|call| call.provider == provider);
        trial.and_then(Call::error).into_iter().chain(listing)
    }

    pub fn trouble_at(&self, provider: ProviderId, field: &Field) -> Option<&CallError> {
        let mut all = self.troubles(provider);
        all.find(|error| error.field().as_ref() == Some(field))
    }

    /// What is wrong at a field of a model.
    pub fn trouble_of_model(
        &self,
        provider: ProviderId,
        nth: usize,
        field: &Field,
    ) -> Option<&CallError> {
        let error = self.trial(provider, nth)?.error()?;
        (error.field().as_ref() == Some(field)).then_some(error)
    }

    /// What is wrong at a field of the provider itself.
    pub fn trouble_of_provider(&self, provider: ProviderId) -> Option<&CallError> {
        self.troubles(provider).find(|error| {
            matches!(
                error.field(),
                Some(
                    Field::Protocol
                        | Field::Address
                        | Field::Key
                        | Field::Header(_)
                        | Field::Timeout
                        | Field::Proxy
                )
            )
        })
    }
}
