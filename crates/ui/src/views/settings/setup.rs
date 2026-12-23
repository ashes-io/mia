use gpui_kit::{prelude::*, *};
use mia_domain::ProviderId;
use mia_models::{CallError, Field, KeySource, Provider, Settings};
use serde::Deserialize as _;
use serde_json::Value;

use super::words::Problem;
use crate::{thread::on_a_thread, window::desk::Desk};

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
        self.left_behind = None;
        self.keep(cx);
        if provider.key != KeySource::Keyring {
            return;
        }
        let name = provider.name.clone().into();
        let delete = on_a_thread(move || provider.delete_key());
        cx.spawn(async move |setup, cx| {
            if let Some(Err(error)) = delete.await {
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
}
