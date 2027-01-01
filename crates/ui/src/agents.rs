//! What the window has found out about the agents.

use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
    time::Duration,
};

use gpui_kit::{App, Context, Task};
use mia_domain::{AgentId, AgentSettings, Installation, ModelSpec, Obstacle, Profile, Refused};

use crate::Host;

/// The agents that mia can run, where the user has them and which models they offer. To find out
/// takes seconds, so it happens once, and only for what somebody wants to see.
pub struct Agents {
    host: Rc<dyn Host>,
    settings: AgentSettings,
    profiles: Vec<Profile>,
    installations: Answers<Result<Installation, Obstacle>>,
    models: Answers<Result<Vec<ModelSpec>, Refused>>,
    /// Those that are started in another way now. The user may still be typing, so the first
    /// question about them waits.
    changed: HashSet<AgentId>,
}

type Answers<T> = HashMap<AgentId, Answer<T>>;

/// A change is complete when nothing more has come for so long. Every question starts a program.
const PATIENCE: Duration = Duration::from_millis(800);

enum Answer<T> {
    /// It is given up when nobody waits for it any more.
    Awaited {
        _task: Task<()>,
    },
    Given(T),
}

impl Agents {
    pub fn new(host: Rc<dyn Host>, settings: AgentSettings) -> Self {
        Self {
            profiles: host.agents(&settings),
            host,
            settings,
            installations: HashMap::new(),
            models: HashMap::new(),
            changed: HashSet::new(),
        }
    }

    /// Takes in how the user runs the agents now. One that is started in another way than before
    /// may be another one, so that nothing is known about it any more.
    pub fn heed(&mut self, settings: AgentSettings, cx: &mut Context<Self>) {
        let old = std::mem::replace(&mut self.settings, settings);
        if old == self.settings {
            return;
        }
        self.profiles = self.host.agents(&self.settings);
        for Profile { id, .. } in &self.profiles {
            if start(&old, id) != start(&self.settings, id) {
                self.installations.remove(id);
                self.models.remove(id);
                self.changed.insert(id.clone());
            }
        }
        cx.notify();
    }

    /// All there are, whether the user has them or not, and even if they have blocked them.
    pub fn all(&self) -> &[Profile] {
        &self.profiles
    }

    /// Those to choose from, whether the user has them or not.
    pub fn offered(&self) -> impl Iterator<Item = &Profile> {
        let is_offered = |it: &&Profile| !self.settings.is_blocked(&it.id);
        self.profiles.iter().filter(is_offered)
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
        static BLOCKED: Result<Installation, Obstacle> = Err(Obstacle::Blocked);
        if self.settings.is_blocked(agent) {
            return Some(&BLOCKED);
        }
        self.ask(
            agent,
            |host, agent, cx| host.find(agent, cx),
            |agents| &mut agents.installations,
            cx,
        )
    }

    /// Whether it is known that the agent cannot be used.
    pub fn is_missing(&mut self, agent: &AgentId, cx: &mut Context<Self>) -> bool {
        matches!(self.installation(agent, cx), Some(Err(_)))
    }

    /// The models of the agent, the one it uses by itself first. `None` until they are known.
    pub fn models(
        &mut self,
        agent: &AgentId,
        cx: &mut Context<Self>,
    ) -> Option<&Result<Vec<ModelSpec>, Refused>> {
        static BLOCKED: Result<Vec<ModelSpec>, Refused> = Err(Refused::Agent(Obstacle::Blocked));
        if self.settings.is_blocked(agent) {
            return Some(&BLOCKED);
        }
        self.ask(
            agent,
            |host, agent, cx| host.models(agent, cx),
            |agents| &mut agents.models,
            cx,
        )
    }

    /// Finds out anew, because the user has changed something.
    pub fn look_again(&mut self, cx: &mut Context<Self>) {
        self.profiles = self.host.agents(&self.settings);
        self.installations.clear();
        self.models.clear();
        self.changed.clear();
        cx.notify();
    }

    /// Finds out anew about one agent at once, because a secret variable of its own was entered or
    /// removed.
    pub fn refresh(&mut self, agent: &AgentId, cx: &mut Context<Self>) {
        self.installations.remove(agent);
        self.models.remove(agent);
        self.changed.remove(agent);
        cx.notify();
    }

    /// What is known, or `None` after the question has been asked for the first time.
    fn ask<T: 'static>(
        &mut self,
        agent: &AgentId,
        question: fn(&dyn Host, &AgentId, &mut App) -> Task<T>,
        place: fn(&mut Self) -> &mut Answers<T>,
        cx: &mut Context<Self>,
    ) -> Option<&T> {
        if !place(self).contains_key(agent) {
            let patience = self.changed.remove(agent).then_some(PATIENCE);
            let (host, id) = (self.host.clone(), agent.clone());
            let task = cx.spawn(async move |agents, cx| {
                if let Some(patience) = patience {
                    cx.background_executor().timer(patience).await;
                }
                let answer = cx.update(|cx| question(&*host, &id, cx)).await;
                agents
                    .update(cx, |agents, cx| {
                        place(agents).insert(id, Answer::Given(answer));
                        cx.notify();
                    })
                    .ok();
            });
            place(self).insert(agent.clone(), Answer::Awaited { _task: task });
        }
        match place(self).get(agent)? {
            Answer::Awaited { .. } => None,
            Answer::Given(answer) => Some(answer),
        }
    }
}

/// What decides which program an agent is.
fn start<'a>(settings: &'a AgentSettings, agent: &AgentId) -> impl PartialEq + use<'a> {
    let custom = settings.custom.iter().find(|it| it.id == *agent);
    let command = custom.map(|it| (&it.program, &it.arguments, it.mode));
    let preferences = settings.agents.get(agent);
    (
        command,
        settings.is_blocked(agent),
        preferences.and_then(|it| it.program.as_ref()),
        // To have no variables is the same as to have no preferences.
        preferences
            .map(|it| &it.environment)
            .filter(|it| !it.is_empty()),
    )
}
