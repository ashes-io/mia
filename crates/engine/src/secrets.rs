//! Secrets of agents and providers, and the calls to providers that use them.

use std::{collections::BTreeMap, ffi::OsString, sync::Arc, time::Duration};

use mia_domain::{AgentId, Cancel, InputId, KeyringError, OptionValue, Refused, Secret};
use mia_keyring::{Keyring, Place};
use mia_models::{CallError, Helper, Keys, Model, Provider, sendable_key};

use crate::{
    core::{Core, new_id},
    launch::Sender,
};

pub struct EngineKeys {
    pub environment: Vec<(OsString, OsString)>,
    pub keyring: Arc<dyn Keyring>,
}

impl Keys for EngineKeys {
    fn variable(&self, name: &str) -> Option<String> {
        let (_, value) = self
            .environment
            .iter()
            .rfind(|(known, _)| known.to_str() == Some(name))?;
        value.to_str().map(str::to_owned)
    }

    fn stored(&self, provider: &Provider, address: &str) -> Result<Option<Secret>, KeyringError> {
        let place = Place::key(provider.id, &provider.name).at(address);
        self.keyring.find(&place)
    }
}

impl Core {
    pub fn keys(&self) -> EngineKeys {
        EngineKeys {
            environment: self.environment.clone(),
            keyring: self.keyring.clone(),
        }
    }

    /// Lets paused helpers try again, because a secret or a setting has changed.
    pub fn resume_helpers(&self) {
        for helper in Helper::ALL {
            self.drafts.helpers.resume(helper);
        }
    }

    /// Marks running programs of an agent for a fresh start once they are idle, so that a secret
    /// entered or removed for the agent counts without a restart of mia.
    fn refresh_agent(&mut self, agent: &AgentId) {
        let sessions: Vec<_> = self
            .ledger
            .workbench()
            .sessions
            .iter()
            .filter(|session| session.agent.agent == *agent)
            .map(|session| session.id)
            .collect();
        for session in sessions {
            if let Some(program) = self.programs.get_mut(&session) {
                program.outdated = true;
                self.stirred = true;
            }
        }
    }

    pub fn store_variable(
        &mut self,
        agent: AgentId,
        name: String,
        secret: Secret,
        answer: Sender<()>,
    ) {
        if self.quitting {
            let _ = answer.try_send(Err(Refused::Quitting));
            return;
        }
        let keyring = self.keyring.clone();
        let place = Place::variable(&agent, &name);
        self.in_background(
            move || keyring.store(&place, &secret),
            move |core, stored| {
                if stored.is_ok() {
                    core.refresh_agent(&agent);
                    core.resume_helpers();
                }
                let _ = answer.try_send(stored.map_err(Refused::Keyring));
            },
        );
    }

    pub fn delete_variable(&mut self, agent: AgentId, name: String, answer: Sender<()>) {
        if self.quitting {
            let _ = answer.try_send(Err(Refused::Quitting));
            return;
        }
        let keyring = self.keyring.clone();
        let place = Place::variable(&agent, &name);
        self.in_background(
            move || keyring.delete(&place),
            move |core, deleted| {
                if deleted.is_ok() {
                    core.refresh_agent(&agent);
                    core.resume_helpers();
                }
                let _ = answer.try_send(deleted.map_err(Refused::Keyring));
            },
        );
    }

    pub fn store_key(
        &mut self,
        provider: Provider,
        key: Secret,
        answer: Sender<Result<(), CallError>>,
    ) {
        if self.quitting {
            let _ = answer.try_send(Err(Refused::Quitting));
            return;
        }
        let prepared =
            sendable_key(&key).and_then(|key| Ok((key, provider.key_address()?.to_owned())));
        let (key, address) = match prepared {
            Ok(prepared) => prepared,
            Err(error) => {
                let _ = answer.try_send(Ok(Err(error)));
                return;
            }
        };
        let keyring = self.keyring.clone();
        let place = Place::key(provider.id, &provider.name).at(&address);
        self.in_background(
            move || {
                keyring
                    .store(&place, &key)
                    .map_err(|error| CallError::Keyring(error.0))
            },
            move |core, stored| {
                if stored.is_ok() {
                    core.resume_helpers();
                }
                let _ = answer.try_send(Ok(stored));
            },
        );
    }

    pub fn delete_key(&mut self, provider: Provider, answer: Sender<Result<(), CallError>>) {
        if self.quitting {
            let _ = answer.try_send(Err(Refused::Quitting));
            return;
        }
        let keyring = self.keyring.clone();
        let place = Place::key(provider.id, &provider.name);
        self.in_background(
            move || {
                keyring
                    .delete(&place)
                    .map_err(|error| CallError::Keyring(error.0))
            },
            move |core, deleted| {
                if deleted.is_ok() {
                    core.resume_helpers();
                }
                let _ = answer.try_send(Ok(deleted));
            },
        );
    }

    pub fn check_key(&mut self, provider: Provider, answer: Sender<Result<(), CallError>>) {
        if self.quitting {
            let _ = answer.try_send(Err(Refused::Quitting));
            return;
        }
        let keys = self.keys();
        self.in_background(
            move || provider.check_key(&keys),
            move |_, checked| {
                let _ = answer.try_send(Ok(checked));
            },
        );
    }

    pub fn list_models(
        &mut self,
        provider: Provider,
        cancel: Cancel,
        answer: Sender<Result<Vec<Model>, CallError>>,
    ) {
        self.call_provider(cancel, answer, move |keys, cancel| {
            provider.list_models(keys, cancel)
        });
    }

    pub fn test_model(
        &mut self,
        provider: Provider,
        model: Model,
        options: BTreeMap<String, OptionValue>,
        cancel: Cancel,
        answer: Sender<Result<Duration, CallError>>,
    ) {
        self.call_provider(cancel, answer, move |keys, cancel| {
            provider.test(&model, &options, keys, cancel)
        });
    }

    fn call_provider<T: Send + 'static>(
        &mut self,
        cancel: Cancel,
        answer: Sender<Result<T, CallError>>,
        work: impl FnOnce(&EngineKeys, &Cancel) -> Result<T, CallError> + Send + 'static,
    ) {
        if self.quitting {
            let _ = answer.try_send(Err(Refused::Quitting));
            return;
        }
        let id: InputId = new_id();
        self.drafts.open.insert(id, cancel.clone());
        let keys = self.keys();
        self.in_background(
            move || work(&keys, &cancel),
            move |core, outcome| {
                core.drafts.open.remove(&id);
                let _ = answer.try_send(Ok(outcome));
            },
        );
    }
}
