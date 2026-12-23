//! What the window has found out about the agents.

use std::{collections::HashMap, hash::Hash, rc::Rc};

use gpui_kit::{Context, Task};
use mia_domain::{AgentId, Installation, ModelSpec, Obstacle, Profile, Refused};

use crate::Host;

/// The agents that mia can run, where the user has them and which models they offer. To find out
/// takes seconds, so it happens once, and only for what somebody wants to see.
pub struct Agents {
    host: Rc<dyn Host>,
    profiles: Vec<Profile>,
    installations: Answers<AgentId, Result<Installation, Obstacle>>,
    models: Answers<AgentId, Result<Vec<ModelSpec>, Refused>>,
}

type Answers<K, T> = HashMap<K, Answer<T>>;

enum Answer<T> {
    /// It is given up when nobody waits for it any more.
    Awaited {
        _task: Task<()>,
    },
    Given(T),
}

impl Agents {
    pub fn new(host: Rc<dyn Host>) -> Self {
        Self {
            profiles: host.agents(),
            host,
            installations: HashMap::new(),
            models: HashMap::new(),
        }
    }

    /// All there are, whether the user has them or not.
    pub fn profiles(&self) -> &[Profile] {
        &self.profiles
    }

    pub fn profile(&self, agent: &AgentId) -> Option<&Profile> {
        self.profiles.iter().find(|profile| profile.id == *agent)
    }

    /// Where the user has the agent, or why it cannot be used. `None` until that is known.
    pub fn installation(
        &mut self,
        agent: &AgentId,
        cx: &mut Context<Self>,
    ) -> Option<&Result<Installation, Obstacle>> {
        let host = self.host.clone();
        ask(
            &mut self.installations,
            agent,
            |cx| host.find(agent, cx),
            |agents| &mut agents.installations,
            cx,
        )
    }

    /// The models of the agent, the one it uses by itself first. `None` until they are known.
    pub fn models(
        &mut self,
        agent: &AgentId,
        cx: &mut Context<Self>,
    ) -> Option<&Result<Vec<ModelSpec>, Refused>> {
        let host = self.host.clone();
        ask(
            &mut self.models,
            agent,
            |cx| host.models(agent, cx),
            |agents| &mut agents.models,
            cx,
        )
    }

    /// Finds out anew, because the user has changed something.
    pub fn look_again(&mut self, cx: &mut Context<Self>) {
        self.profiles = self.host.agents();
        self.installations.clear();
        self.models.clear();
        cx.notify();
    }
}

/// What is known, or `None` after the question has been asked for the first time.
fn ask<'a, K: Clone + Eq + Hash + 'static, T: 'static>(
    answers: &'a mut Answers<K, T>,
    about: &K,
    question: impl FnOnce(&mut Context<Agents>) -> Task<T>,
    place: fn(&mut Agents) -> &mut Answers<K, T>,
    cx: &mut Context<Agents>,
) -> Option<&'a T> {
    let answer = answers.entry(about.clone()).or_insert_with(|| {
        let answer = question(cx);
        let about = about.clone();
        let task = cx.spawn(async move |agents, cx| {
            let answer = answer.await;
            agents
                .update(cx, |agents, cx| {
                    place(agents).insert(about, Answer::Given(answer));
                    cx.notify();
                })
                .ok();
        });
        Answer::Awaited { _task: task }
    });
    match answer {
        Answer::Awaited { .. } => None,
        Answer::Given(answer) => Some(answer),
    }
}
