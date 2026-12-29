//! Secret environment variables of agents, kept in the system keyring.

use mia_domain::{AgentId, Refused, Secret};
use mia_keyring::Place;
use mia_models::Helper;

use crate::{core::Core, launch::Sender};

impl Core {
    /// Lets paused helpers try again, because a secret or an agent setting has changed.
    pub fn resume_helpers(&self) {
        for helper in Helper::ALL {
            self.drafts.helpers.resume(helper);
        }
    }

    /// Marks running programs of an agent for a fresh start once they are idle, so that a secret
    /// entered or removed for the agent counts without a restart of Mia.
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
}
