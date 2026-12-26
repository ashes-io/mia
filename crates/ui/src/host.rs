//! What the window needs from the rest of mia.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use gpui_kit::{App, Task, WeakEntity};
use jiff::{SignedDuration, Timestamp};
use mia_domain::{
    AgentId, AgentSettings, AutomationId, BotFile, Cancel, ChangedFile, Command, FolderListing,
    Installation, KeptWorkflow, Loss, ModelSpec, Obstacle, OptionValue, Picture, PictureId,
    Profile, Refused, RemoteChange, RemoteLine, RemoteStatus, Review, Run, Secret, SessionId,
    SessionInstructions, Space, Written,
};
use mia_models::{CallError, Draft, Helper, Model, Provider};

use crate::{Browser, Closeup};

/// Hears what a session has changed, or why nobody can say.
pub type TellReview = Box<dyn Fn(Result<Review, Refused>, &mut App)>;

/// The mia behind the window. The window shows what it is told through
/// [`MainWindow::show`](crate::MainWindow::show) and asks for the rest here.
pub trait Host: 'static {
    /// Does what the user wants done. What comes of it is shown like any other change.
    fn send(&self, command: Command, cx: &mut App) -> Task<Result<(), Refused>>;

    /// Ends mia with everything it runs, and the window with it.
    fn quit(&self, cx: &mut App);

    /// Lets a closeup [hear](Closeup::hear) how things are in a session, and then whatever is new
    /// there, until the task is dropped.
    fn watch(&self, session: SessionId, closeup: WeakEntity<Closeup>, cx: &mut App) -> Task<()>;

    /// Tells what a session has changed in its worktree, and again whenever that is something
    /// else, until the task is dropped.
    fn follow_review(&self, session: SessionId, tell: TellReview, cx: &mut App) -> Task<()>;

    /// All lines of a changed file as the one hunk of a unified diff, as they were when the
    /// review was told the last time.
    fn compare(
        &self,
        session: SessionId,
        file: &ChangedFile,
        cx: &mut App,
    ) -> Task<Result<String, Refused>>;

    /// What would be lost if the changes of a session were discarded.
    fn loss(&self, session: SessionId, cx: &mut App) -> Task<Result<Loss, Refused>>;

    /// Has a helper write about the changes of a session: a commit message for what is not
    /// committed, or the title and text of a pull request. It is written in the language of the
    /// interface, and can take a while.
    fn draft_about_changes(
        &self,
        session: SessionId,
        helper: Helper,
        cx: &mut App,
    ) -> Task<Result<Draft, Refused>>;

    /// Where mia keeps its data.
    fn folder(&self) -> &Path;

    /// Keeps a picture with a session, so that the user can show it to the agent there. Tells
    /// where its file is for the agent.
    fn keep_picture(
        &self,
        session: SessionId,
        id: PictureId,
        picture: Picture,
        cx: &mut App,
    ) -> Task<Result<PathBuf, Refused>>;

    /// A picture that was kept with a session or, without one, one of the user's own.
    fn picture(
        &self,
        session: Option<SessionId>,
        id: PictureId,
        cx: &mut App,
    ) -> Task<Result<Picture, Refused>>;

    /// Whether other programs can see and use the window, which it then says.
    fn is_debugged(&self) -> bool {
        false
    }

    /// Whether the service runs on the same machine as this window.
    fn is_here(&self) -> bool {
        true
    }

    /// How far ahead of this window's clock the service's clock is.
    fn clock_offset(&self) -> SignedDuration {
        SignedDuration::ZERO
    }

    /// Current time on the service's timeline, counted with this window's clock.
    fn now(&self) -> Timestamp {
        Timestamp::now() + self.clock_offset()
    }

    /// Which other computer this window shows, if it is not on the same machine.
    fn remote_line(&self) -> Option<RemoteLine> {
        None
    }

    /// How many things from the user wait for a lost connection to come back.
    fn waiting_to_send(&self) -> usize {
        0
    }

    /// How access from other computers stands on the service right now.
    fn remote_status(&self, _cx: &mut App) -> Task<Result<RemoteStatus, Refused>> {
        Task::ready(Ok(RemoteStatus::default()))
    }

    /// Changes access from other computers on the service.
    fn change_remote(
        &self,
        _change: RemoteChange,
        _cx: &mut App,
    ) -> Task<Result<RemoteStatus, Refused>> {
        Task::ready(Err(Refused::OutOfReach))
    }

    /// Pairs this computer with another computer's service and switches the window to it.
    fn connect_device(
        &self,
        _device_name: &str,
        _code: &str,
        _cx: &mut App,
    ) -> Task<Result<RemoteLine, String>> {
        Task::ready(Err("not supported here".into()))
    }

    /// Forgets the paired service on this computer and goes back to working locally.
    fn disconnect_device(&self, _cx: &mut App) -> Task<Result<(), Refused>> {
        Task::ready(Ok(()))
    }

    /// Lists folders and executable programs on the service's machine (`~` = service home).
    fn list_folder(
        &self,
        path: Option<PathBuf>,
        _cx: &mut App,
    ) -> Task<Result<FolderListing, Refused>> {
        let dir = path.unwrap_or_else(|| PathBuf::from("/"));
        Task::ready(Ok(FolderListing {
            parent: dir.parent().filter(|p| *p != dir).map(Path::to_owned),
            path: dir,
            entries: Vec::new(),
        }))
    }

    /// Uploads a file from another computer to `session` (or the shared staging folder when
    /// `None`) on the service and returns its path there.
    fn keep_file(
        &self,
        _session: Option<SessionId>,
        _name: String,
        _content: Vec<u8>,
        _cx: &mut App,
    ) -> Task<Result<PathBuf, Refused>> {
        Task::ready(Err(Refused::OutOfReach))
    }

    /// Whether mia's service starts when the user logs in to their desktop. The desktop decides
    /// that, too. `None` if this mia is not the one that can.
    fn starts_at_login(&self) -> Option<bool>;

    fn start_at_login(&self, starts: bool) -> Result<(), Refused>;

    /// Every agent mia can run with these settings, whether the user has it or not.
    fn agents(&self, settings: &AgentSettings) -> Vec<Profile>;

    /// Looks where the user has an agent. It takes a moment, because its program is run for that.
    fn find(&self, agent: &AgentId, cx: &mut App) -> Task<Result<Installation, Obstacle>>;

    /// The models that an agent offers, the one it uses by itself first. The agent is started for
    /// that, which can take seconds.
    fn models(&self, agent: &AgentId, cx: &mut App) -> Task<Result<Vec<ModelSpec>, Refused>>;

    /// Puts the value of a secret environment variable for an agent into the service's keyring.
    fn store_variable(
        &self,
        agent: &AgentId,
        name: &str,
        secret: Secret,
        cx: &mut App,
    ) -> Task<Result<(), Refused>>;

    /// Removes the value of a secret environment variable for an agent from the service's keyring.
    fn delete_variable(
        &self,
        agent: &AgentId,
        name: &str,
        cx: &mut App,
    ) -> Task<Result<(), Refused>>;

    /// Puts the key of a provider at its present address into the service's keyring.
    fn store_key(
        &self,
        provider: &Provider,
        key: Secret,
        cx: &mut App,
    ) -> Task<Result<(), CallError>>;

    /// Removes whatever key was stored for a provider from the service's keyring.
    fn delete_key(&self, provider: &Provider, cx: &mut App) -> Task<Result<(), CallError>>;

    /// Whether there is a key where the provider's settings say, or none is needed.
    fn check_key(&self, provider: &Provider, cx: &mut App) -> Task<Result<(), CallError>>;

    /// Asks a provider for the models it offers.
    fn list_models(
        &self,
        provider: &Provider,
        cancel: Cancel,
        cx: &mut App,
    ) -> Task<Result<Vec<Model>, CallError>>;

    /// Tries a model of a provider with one short call, and says how long the answer took.
    fn test_model(
        &self,
        provider: &Provider,
        model: &Model,
        options: &BTreeMap<String, OptionValue>,
        cancel: Cancel,
        cx: &mut App,
    ) -> Task<Result<Duration, CallError>>;

    /// What came of an automation: its last runs, up to `limit`, the newest first.
    fn runs(
        &self,
        automation: AutomationId,
        limit: u32,
        cx: &mut App,
    ) -> Task<Result<Vec<Run>, Refused>>;

    /// What is in the files of a bot now, as seen from one of its spaces. The bot changes them at
    /// any time, and nobody says so.
    fn files(
        &self,
        space: Space,
        cx: &mut App,
    ) -> Task<Result<BTreeMap<BotFile, Written>, Refused>>;

    /// The exact startup instructions and Mia tools of a session.
    fn instructions(
        &self,
        _session: SessionId,
        _cx: &mut App,
    ) -> Task<Result<SessionInstructions, Refused>> {
        Task::ready(Ok(SessionInstructions::default()))
    }

    /// The workflow scripts kept for a bot in this space, project scripts and shared ones.
    fn workflows(&self, _space: Space, _cx: &mut App) -> Task<Result<Vec<KeptWorkflow>, Refused>> {
        Task::ready(Ok(Vec::new()))
    }

    /// Saves a workflow script in `.mia/workflows` of the space's project, or for all projects.
    fn keep_workflow(
        &self,
        _space: Space,
        _name: String,
        _script: String,
        _cx: &mut App,
    ) -> Task<Result<(), Refused>> {
        Task::ready(Ok(()))
    }

    /// The browser that agents and the user see pages with.
    fn browser(&self) -> Rc<dyn Browser>;
}
