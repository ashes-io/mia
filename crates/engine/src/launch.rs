//! What an agent needs to start, and how it is started. All of that is slow, so it happens on
//! threads of its own.

use std::{io, path::PathBuf, sync::Arc};

use mia_agents::{
    Agent, Cli, CliError, Connection, Leash, Mia, OpenError, Settings, Setup, Updates, View,
};
use mia_bridge::{Bridge, Offers};
use mia_domain::{
    AgentId, AgentPreferences, AgentSettings, Cancel, Installation, MemoryId, Mode, ModelSpec,
    Obstacle, Project, Refused, Role, Session, SessionId, SessionInstructions, TrustedFolder,
    Variable, Worktree,
};
use mia_git::Git;
use mia_keyring::{Keyring, Place};
use mia_memory::StartupMemoryContext;
use mia_terminal::{Palette, Size, Terminal};

use crate::{
    core::Core,
    instructions::{self, Who},
};

/// Takes the answer to a question that somebody has asked the engine.
pub type Sender<T> = async_channel::Sender<Result<T, Refused>>;

/// Everything an agent needs to start, so that it can do so on another thread.
pub struct Launch {
    pub leash: Leash,
    git: Git,
    agent: Arc<dyn Agent>,
    installation: AgentPreferences,
    keyring: Arc<dyn Keyring>,
    folder: TrustedFolder,
    /// The project that a session in a folder of its bot is about.
    project: Option<TrustedFolder>,
    /// A worker's own copy of `folder`, once it is planned.
    worktree: Option<Worktree>,
    /// Where all worktrees are.
    worktrees: PathBuf,
    who: Option<Who>,
    session: SessionId,
    role: Role,
    pub instructions: String,
    pub injected_memory_ids: Vec<MemoryId>,
    pub tools: Vec<String>,
    mode: Mode,
    private: PathBuf,
    resume: Option<String>,
    pub settings: Settings,
    /// Whether it gets the tools for the browser.
    browser: bool,
    bridge: Arc<Bridge>,
    program: PathBuf,
}

impl Launch {
    /// Chooses a worktree for a worker with this job.
    pub fn plan(mut self, job: &str) -> Result<(Self, Worktree), Obstacle> {
        let mission = self.who.as_ref().and_then(|who| who.membership.as_ref());
        let planned = match mission.map(|member| &member.mission.worktree) {
            Some(mission) => {
                let made = self.git.ensure_branch(mission);
                made.and_then(|()| self.git.plan_member(mission, self.session, job))
            }
            None => (self.git).plan(&self.folder, self.session, job, &self.worktrees),
        };
        let worktree = planned.map_err(no_worktree)?;
        self.worktree = Some(worktree.clone());
        Ok((self, worktree))
    }

    pub fn open(
        self,
        updates: Updates,
        show: &dyn Fn(Arc<Terminal>),
    ) -> Result<Box<dyn Connection>, Obstacle> {
        let folder = match &self.worktree {
            Some(worktree) => {
                let made = self.git.ensure(worktree);
                made.and_then(|()| self.git.bring_ignored(&self.folder, worktree))
                    .map_err(no_worktree)?;
                TrustedFolder::made_by_mia(&worktree.folder)
            }
            None => self.folder,
        };
        let cli = find(&*self.agent, self.installation, &*self.keyring)?;
        if self.leash.cancel.is_canceled() {
            return Err(Obstacle::Failed("nobody wants it any more".into()));
        }
        mia_store::create_folder(&self.private).map_err(failed)?;
        let access = self.bridge.grant(self.session, self.role);
        self.bridge.offer_browser(self.session, self.browser);
        if let Some(does) = self.who.as_ref().and_then(Who::in_mission) {
            self.bridge.offer_mission(self.session, does);
        }
        if self.who.as_ref().is_some_and(|who| who.has_board) {
            self.bridge.offer_board(self.session);
        }
        let setup = Setup {
            instructions: self.instructions,
            folder,
            project: self.project,
            private: self.private,
            resume: self.resume,
            settings: self.settings,
            mia: Mia {
                program: self.program,
                access,
            },
            leash: self.leash,
        };
        let start = |command: mia_terminal::Command| {
            // Whoever shows the terminal gives it their own size and colours.
            let terminal = Terminal::spawn(&command, Size::default(), Palette::dark())?;
            let terminal = Arc::new(terminal);
            show(terminal.clone());
            Ok(terminal)
        };
        let view = match self.mode {
            Mode::Chat => View::Chat,
            Mode::Terminal => View::Terminal(&start),
        };
        let opened = self.agent.open(&cli, setup, view, updates);
        opened.map_err(obstacle)
    }
}

impl Core {
    /// Gathers what the agent of a session needs to start.
    pub fn launch(&self, session: &Session) -> Result<Launch, Obstacle> {
        let id = &session.agent.agent;
        let (agent, profile) = self
            .agent(id)
            .ok_or_else(|| Obstacle::UnknownAgent(id.0.clone()))?;
        if profile.capabilities(session.mode).is_none() {
            return Err(Obstacle::NoSuchMode);
        }
        let mut agents: AgentSettings = self.setting(AgentSettings::NAME);
        let leash = Leash::default();
        let who = self.who(session).map_err(failed)?;
        let browser = self.has_browser(session);
        let instructions = instructions::of(session.role, who.as_ref(), browser, self.language())
            .map_err(|error| Obstacle::Failed(error.to_string()))?;
        let injected_memory_ids = who
            .as_ref()
            .map(|who| who.injected_memory_ids.clone())
            .unwrap_or_default();
        let tools = session_tools(session.role, who.as_ref(), browser);
        Ok(Launch {
            git: self.git(leash.cancel.clone()),
            leash,
            worktree: session.worktree.clone(),
            worktrees: self.worktrees.root().to_owned(),
            agent,
            installation: agents.agents.remove(id).unwrap_or_default(),
            keyring: self.keyring.clone(),
            folder: self.folder(session)?,
            project: match session.role {
                Role::Home(space) | Role::Run { space, .. } => space
                    .project
                    .and_then(|project| self.ledger.workbench().project(project))
                    .and_then(Project::folder),
                Role::Direct | Role::Worker { .. } => None,
            },
            who,
            session: session.id,
            role: session.role,
            instructions,
            injected_memory_ids,
            tools,
            mode: session.mode,
            private: self.private.join(session.id.to_string()),
            resume: session.native_id.clone(),
            settings: self.settings_for(session),
            browser,
            bridge: self.bridge.clone(),
            program: self.program.clone(),
        })
    }

    /// The exact startup instructions and Mia tools of a session, as launched when its program
    /// runs now, or assembled from current state when idle.
    pub fn instructions(&self, id: SessionId) -> Result<SessionInstructions, Refused> {
        let session = self.ledger.workbench().session(id).ok_or(Refused::Gone)?;
        if let Some(program) = self.programs.get(&id) {
            return Ok(SessionInstructions {
                text: program.instructions.clone(),
                tools: program.tools.clone(),
            });
        }
        let who = self
            .who(session)
            .map_err(|error| Refused::Unreadable(error.to_string()))?;
        let browser = self.has_browser(session);
        let text = instructions::of(session.role, who.as_ref(), browser, self.language())
            .map_err(|error| Refused::Unreadable(error.to_string()))?;
        let tools = session_tools(session.role, who.as_ref(), browser);
        Ok(SessionInstructions { text, tools })
    }

    pub fn session_tools(&self, session: &Session, browser: bool) -> Vec<String> {
        let who = self.who(session).ok().flatten();
        session_tools(session.role, who.as_ref(), browser)
    }

    /// The bot that works or talks in a session, if there is one.
    fn who(&self, session: &Session) -> io::Result<Option<Who>> {
        let workbench = self.ledger.workbench();
        let Some(space) = session.space() else {
            return Ok(None);
        };
        let Some(bot) = workbench.bot(space.bot) else {
            return Ok(None);
        };
        // A bot of the user that takes part in the mission of another one does so as itself.
        let mission = workbench.mission_of(session.id);
        let member = mission.and_then(|mission| mission.member(session.id));
        let own = member.and_then(|member| workbench.bot(member.appointment.bot?));
        let bot = own.unwrap_or(bot);
        let space = space.of(bot.id);
        let project = space
            .project
            .and_then(|project| workbench.project(project))
            .cloned();
        let leads = workbench.mission_led_from(session).is_some();
        let template_identity = if session.is_worker() {
            session
                .template
                .as_deref()
                .and_then(|id| self.template_by_id(id))
                .map(|tpl| (tpl.position, tpl.job, tpl.identity))
        } else {
            None
        };
        let templates_catalog = (matches!(session.role, Role::Home(_) | Role::Run { .. }) || leads)
            .then(|| self.describe_templates());
        let assembled = match self.memory_actor_for(session) {
            Some(actor) => self
                .memory
                .assemble_startup(
                    &StartupMemoryContext {
                        actor,
                        worker_mode: session.is_worker(),
                        include_working: !session.is_worker() || session.native_id.is_some(),
                    },
                    self.now(),
                )
                .map_err(|error| io::Error::other(error.to_string()))?,
            None => Default::default(),
        };
        Ok(Some(Who {
            bot: bot.clone(),
            folder: self.ledger.space_folder(space)?,
            project,
            memory_text: assembled.text,
            injected_memory_ids: assembled.injected_ids,
            membership: self.membership(session),
            leads,
            has_board: !matches!(session.role, Role::Run { .. })
                && self.at_board(session.id).is_ok(),
            is_beside_mission: matches!(session.role, Role::Home(_) | Role::Run { .. })
                && workbench
                    .mission_of_session(session.id)
                    .is_some_and(|mission| mission.workflow.is_none()),
            template_identity,
            templates_catalog,
        }))
    }

    /// How the agent of a session is to be set.
    pub fn settings_for(&self, session: &Session) -> Settings {
        let agents: AgentSettings = self.setting(AgentSettings::NAME);
        Settings {
            selection: agents.selection(&session.agent),
            permission: session.permission,
        }
    }

    /// The user's git, for work that ends when it is canceled.
    pub fn git(&self, cancel: Cancel) -> Git {
        Git::new(self.environment.clone(), cancel)
    }

    /// Where the agent of a session works, unless it is a worker: that has a worktree of this
    /// folder. Only a project that the user trusts has one.
    pub fn folder(&self, session: &Session) -> Result<TrustedFolder, Obstacle> {
        match session.role {
            Role::Home(space) | Role::Run { space, .. } => {
                let folder = self.ledger.space_folder(space).map_err(failed)?;
                Ok(TrustedFolder::made_by_mia(folder.path()))
            }
            Role::Direct | Role::Worker { .. } => {
                let project = session
                    .project
                    .and_then(|project| self.ledger.workbench().project(project))
                    .ok_or(Obstacle::NoProject)?;
                project.folder().ok_or(Obstacle::NotTrusted)
            }
        }
    }

    /// Asks an agent for its models.
    pub fn ask_for_models(&mut self, id: &AgentId, answer: Sender<Vec<ModelSpec>>) {
        let folder = self.private.join("nobody");
        self.with_agent(id, answer, move |agent, cli| {
            mia_store::create_folder(&folder).map_err(failed)?;
            agent.models(&cli, &folder).map_err(obstacle)
        });
    }

    pub fn find_agent(&mut self, id: &AgentId, answer: Sender<Installation>) {
        self.with_agent(id, answer, |_, cli| {
            Ok(Installation {
                program: cli.program,
                version: cli.version,
            })
        });
    }

    /// Finds the user's installation of an agent, and has something done with it.
    fn with_agent<T: Send + 'static>(
        &mut self,
        id: &AgentId,
        answer: Sender<T>,
        work: impl FnOnce(&dyn Agent, Cli) -> Result<T, Obstacle> + Send + 'static,
    ) {
        let Some((agent, _)) = self.agent(id) else {
            let _ = answer.try_send(Err(Obstacle::UnknownAgent(id.0.clone()).into()));
            return;
        };
        let mut agents: AgentSettings = self.setting(AgentSettings::NAME);
        let installation = agents.agents.remove(id).unwrap_or_default();
        let keyring = self.keyring.clone();
        let work = move || work(&*agent, find(&*agent, installation, &*keyring)?);
        self.in_background(work, move |_, outcome| {
            let _ = answer.try_send(outcome.map_err(Refused::Agent));
        });
    }
}

pub fn obstacle(error: OpenError) -> Obstacle {
    match error {
        OpenError::NoSuchMode => Obstacle::NoSuchMode,
        OpenError::ConversationLost => Obstacle::ConversationLost,
        OpenError::Refused(words) => Obstacle::Refused(words),
        OpenError::Crashed(crash) => Obstacle::Crashed(crash),
        OpenError::TimedOut => Obstacle::TimedOut,
        OpenError::StillOpen | OpenError::Io(_) => Obstacle::Failed(error.to_string()),
    }
}

/// Finds the user's installation of an agent. This runs its program, after the system may have
/// asked the user to unlock the keyring.
pub fn find(
    agent: &dyn Agent,
    installation: AgentPreferences,
    keyring: &dyn Keyring,
) -> Result<Cli, Obstacle> {
    let AgentPreferences {
        blocked,
        program,
        environment,
        ..
    } = installation;
    if blocked {
        return Err(Obstacle::Blocked);
    }
    let profile = agent.profile();
    let value = |(name, variable): (String, Variable)| match variable {
        Variable::Text(text) => Ok((name, text)),
        Variable::Secret => {
            let secret = keyring.find(&Place::variable(&profile.id, &name));
            let secret = secret.map_err(|error| Obstacle::NoKeyring(error.0))?;
            match secret {
                Some(secret) => Ok((name, secret.expose().to_owned())),
                None => Err(Obstacle::NoSecret(name)),
            }
        }
    };
    let environment: Result<Vec<_>, Obstacle> = environment.into_iter().map(value).collect();
    let cli = Cli::find(&profile, program.as_deref(), environment?);
    cli.map_err(|error| match error {
        CliError::Missing(program) => Obstacle::NotInstalled(program),
        CliError::Broken { program, reason } => Obstacle::Broken {
            program: program.display().to_string(),
            reason,
        },
        CliError::TooOld {
            program,
            found,
            needed,
        } => Obstacle::TooOld {
            program: program.display().to_string(),
            found: found.to_string(),
            needed: needed.to_string(),
        },
    })
}

fn no_worktree(error: mia_git::Error) -> Obstacle {
    Obstacle::NoWorktree(error.to_string())
}

fn failed(error: io::Error) -> Obstacle {
    Obstacle::Failed(error.to_string())
}

pub fn session_tools(role: Role, who: Option<&Who>, browser: bool) -> Vec<String> {
    let offers = Offers {
        browser,
        mission: who.and_then(Who::in_mission),
        board: who.is_some_and(|who| who.has_board),
    };
    mia_bridge::names(role, offers)
        .into_iter()
        .map(str::to_owned)
        .collect()
}
