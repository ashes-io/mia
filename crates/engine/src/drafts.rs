//! Short texts that mia has written for the user, such as a commit message. If an agent is to
//! write one, it runs once in the background, with nothing to work on but the prompt.

use std::{
    collections::HashMap,
    fs,
    path::PathBuf,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

use mia_agents::{Agent, Author, Input, Leash, Mia, Settings, Setup, View};
use mia_bridge::Bridge;
use mia_domain::{
    AgentChoice, AgentSettings, Cancel, Entry, InCommon, InputId, Mission, Outcome, PartStanding,
    Party, Passage, PermissionMode, Refused, Role, Selection, SessionId, Signal, TrustedFolder,
    Update, Worktree,
};
use mia_git::{Error, Git};
use mia_keyring::Keyring;
use mia_models::{Draft, Helper, Helpers, Job};

use crate::{
    core::{Core, all_agents, new_id},
    launch::{Sender, find, obstacle},
    worktrees::refused,
};

/// How long an agent may take for a text.
const PATIENCE: Duration = Duration::from_secs(180);

/// How long it may take to end after that.
const GRACE: Duration = Duration::from_secs(10);

/// Where the agents have their files meanwhile, beside those of the sessions.
pub const DRAFTS: &str = "drafts";

/// What is being written, and by whom.
#[derive(Default)]
pub struct Drafts {
    pub helpers: Arc<Helpers>,
    /// Stops each text that is being written.
    pub open: HashMap<InputId, Cancel>,
}

impl Core {
    pub fn draft(
        &mut self,
        helper: Helper,
        material: String,
        answer: async_channel::Sender<Result<Draft, Refused>>,
    ) {
        if self.quitting {
            let _ = answer.try_send(Err(Refused::Quitting));
            return;
        }
        let settings: mia_models::Settings = self.setting(mia_models::Settings::NAME);
        let id: InputId = new_id();
        let agents: AgentSettings = self.setting(AgentSettings::NAME);
        let writer = Writer {
            agents: all_agents(&self.agents, &agents),
            settings: agents,
            keyring: self.keyring.clone(),
            folder: self.private.join(DRAFTS).join(id.to_string()),
            bridge: self.bridge.clone(),
            program: self.program.clone(),
        };
        let cancel = Cancel::new();
        self.drafts.open.insert(id, cancel.clone());
        let (helpers, keys, now) = (self.drafts.helpers.clone(), self.keys(), self.now());
        let language = self.language();
        let write = move || {
            let job = Job {
                helper,
                material: &material,
                language,
            };
            let agent = |choice: Option<&AgentChoice>, prompt: &str, cancel: &Cancel| {
                writer.write(choice, prompt, cancel)
            };
            helpers.run(&job, &settings, &keys, &agent, &cancel, now)
        };
        self.in_background(write, move |core, draft| {
            core.drafts.open.remove(&id);
            let _ = answer.try_send(Ok(draft));
        });
    }

    /// Has a helper write about the changes of a worker.
    pub fn draft_about_changes(
        &mut self,
        worker: SessionId,
        helper: Helper,
        answer: Sender<Draft>,
    ) {
        let prefix = self
            .ledger
            .workbench()
            .landed_mission(worker)
            .cloned()
            .map(|mission| self.mission_material(&mission))
            .unwrap_or_default();
        match self.worktree_of(worker) {
            Ok(worktree) => {
                let git = self.git(Cancel::new());
                self.in_background(
                    move || material(&git, &worktree, helper),
                    move |core, material| match material {
                        Ok(material) => core.draft(helper, prefix + &material, answer),
                        Err(error) => drop(answer.try_send(Err(refused(error)))),
                    },
                );
            }
            Err(refused) => drop(answer.try_send(Err(refused))),
        }
    }

    /// What a mission set out to do, what each part came to, and how it was judged, for a helper
    /// that drafts its commit message or pull request.
    fn mission_material(&self, mission: &Mission) -> String {
        let workbench = self.ledger.workbench();
        let report = workbench.mission_report(mission);
        let custom = &mission.terms.duties;
        let mut out = String::new();
        if let Some(goal) = report.goal {
            out += &format!("Goal: #{}, {}\n", goal.number, goal.title.trim());
            if !goal.done_means.trim().is_empty() {
                out += &format!("Done when: {}\n", goal.done_means.trim());
            }
        }
        if !report.requirements.is_empty() {
            out += "\nBrief:\n";
            for entry in &report.requirements {
                let how = match entry.finding {
                    Some(finding) if finding.is_met => format!("met ({})", finding.how.trim()),
                    Some(finding) => format!("not met ({})", finding.how.trim()),
                    None => "not audited".into(),
                };
                out += &format!("- {}: {how}\n", entry.requirement.text.trim());
            }
        }
        if !report.parts.is_empty() {
            out += "\nItems:\n";
            for part in &report.parts {
                let status = match part.standing {
                    PartStanding::Joined => "done",
                    PartStanding::PutOff => "put off",
                    PartStanding::StayedOpen => "stayed open",
                };
                let mut line = format!(
                    "- #{} {} ({status})",
                    part.item.number,
                    part.item.title.trim()
                );
                if let Some(builder) = part.built_by {
                    line += &format!(", built by `{}`", self.name_of(Party::Worker(builder)));
                }
                for judge in &part.judged_by {
                    let who = self.name_of(Party::Worker(judge.session));
                    let shared = match judge.shares {
                        Some(InCommon::AgentAndModel) => ", same agent and model",
                        Some(InCommon::Agent) => ", same agent",
                        None => "",
                    };
                    line += &format!(
                        "; {} `{who}`{shared}: {}",
                        judge.duty.name(custom),
                        judge.checked.trim()
                    );
                }
                out += &line;
                out += "\n";
            }
        }
        out += "\n";
        out
    }
}

/// What a helper has to read before it writes about changes: messages of commits, and then the
/// changed lines.
fn material(git: &Git, worktree: &Worktree, helper: Helper) -> Result<String, Error> {
    let look = git.changes(worktree)?;
    let head = look.snapshot.head.as_ref().unwrap_or(&look.base);
    let (messages, since) = match helper {
        Helper::PullRequest => (git.messages(worktree, head, Some(&look.base))?, &look.base),
        _ if look.uncommitted.is_empty() => (git.messages(worktree, &look.base, None)?, &look.base),
        // Only what no commit has yet, in the style of those before.
        _ => (git.messages(worktree, head, None)?, head),
    };
    let files: Vec<_> = if since == head {
        look.uncommitted.clone()
    } else {
        look.files.iter().map(|file| file.path.clone()).collect()
    };
    Ok(messages + &git.patch(&look, since, &files)?)
}

/// Runs an agent for one reply.
struct Writer {
    agents: Vec<Arc<dyn Agent>>,
    settings: AgentSettings,
    keyring: Arc<dyn Keyring>,
    /// For this one text only.
    folder: PathBuf,
    bridge: Arc<Bridge>,
    program: PathBuf,
}

impl Writer {
    /// `None` is the user's default agent, or else the first one that is installed.
    fn write(
        &self,
        choice: Option<&AgentChoice>,
        prompt: &str,
        cancel: &Cancel,
    ) -> Result<String, String> {
        let as_usual = |agent| AgentChoice {
            agent,
            selection: Selection::default(),
        };
        let candidates = match (choice, &self.settings.default) {
            (Some(choice), _) => vec![choice.clone()],
            (None, Some(agent)) => vec![as_usual(agent.clone())],
            (None, None) => {
                let agents = self.agents.iter().map(|agent| agent.profile());
                let writers = agents.filter(|profile| profile.chat.is_some());
                writers.map(|profile| as_usual(profile.id)).collect()
            }
        };
        let mut problem = String::from("there is no agent that could write it");
        for choice in candidates {
            let mut agents = self.agents.iter();
            let Some(agent) = agents.find(|agent| agent.profile().id == choice.agent) else {
                continue;
            };
            let installation = self.settings.agents.get(&choice.agent).cloned();
            match find(&**agent, installation.unwrap_or_default(), &*self.keyring) {
                Ok(cli) => {
                    let written = self.run(&**agent, &cli, &choice, prompt, cancel);
                    let _ = fs::remove_dir_all(&self.folder);
                    return written;
                }
                Err(obstacle) => problem = obstacle.to_string(),
            }
        }
        Err(problem)
    }

    fn run(
        &self,
        agent: &dyn Agent,
        cli: &mia_agents::Cli,
        choice: &AgentChoice,
        prompt: &str,
        cancel: &Cancel,
    ) -> Result<String, String> {
        let folder = |name: &str| -> Result<PathBuf, String> {
            let folder = self.folder.join(name);
            mia_store::create_folder(&folder).map_err(|error| error.to_string())?;
            Ok(folder)
        };
        let session: SessionId = new_id();
        let setup = Setup {
            folder: TrustedFolder::made_by_mia(&folder("work")?),
            private: folder("private")?,
            resume: None,
            settings: Settings {
                selection: self.settings.selection(choice),
                permission: PermissionMode::Ask,
            },
            instructions: String::new(),
            mia: Mia {
                program: self.program.clone(),
                // Nothing that belongs to a bot is within its reach.
                access: self.bridge.grant(session, Role::Direct),
            },
            leash: Leash {
                cancel: cancel.clone(),
                ..Leash::default()
            },
        };
        let (sender, updates) = mpsc::channel();
        let hear = sender.clone();
        let opened = agent.open(
            cli,
            setup,
            View::Chat,
            Box::new(move |update| drop(hear.send(Some(update)))),
        );
        let written = opened.map_err(|error| obstacle(error).to_string());
        let written = written.and_then(|connection| {
            cancel.on_cancel(move || drop(sender.send(None)));
            connection.send(Input::new(new_id(), prompt.into(), Author::User));
            let reply = reply(&updates);
            drop(connection);
            // It is gone when it says so.
            let end = Instant::now() + GRACE;
            let exited = Update::Signal(Signal::Exited);
            while let Ok(update) =
                updates.recv_timeout(end.saturating_duration_since(Instant::now()))
                && update.as_ref() != Some(&exited)
            {}
            reply
        });
        self.bridge.revoke(session);
        written
    }
}

/// What the agent said last in its turn.
fn reply(updates: &mpsc::Receiver<Option<Update>>) -> Result<String, String> {
    let end = Instant::now() + PATIENCE;
    let mut said = String::new();
    loop {
        let update = updates.recv_timeout(end.saturating_duration_since(Instant::now()));
        match update.map_err(|_| "it took too long")? {
            None => return Err("nobody wants it any more".into()),
            Some(Update::Entry(Entry::Passage(Passage::Text(text)))) => said = text,
            Some(Update::Asking(_)) => return Err("it wanted something of the user".into()),
            Some(Update::Signal(Signal::Exited)) => return Err("its program ended".into()),
            Some(Update::Signal(Signal::Ended(outcome))) => {
                return match outcome {
                    Outcome::Completed => Ok(said),
                    Outcome::Interrupted => Err("it was interrupted".into()),
                    Outcome::Failed { reason, .. } => Err(reason),
                };
            }
            Some(_) => {}
        }
    }
}
