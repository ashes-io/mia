//! What the window needs from the rest of mia.

use std::{collections::BTreeMap, path::Path, rc::Rc};

use gpui_kit::{App, Task, WeakEntity};
use mia_domain::{
    AgentId, AgentSettings, AutomationId, BotFile, BotId, Command, Installation, ModelSpec,
    Obstacle, Profile, Refused, Run, SessionId,
};

use crate::{Browser, Closeup};

/// The mia behind the window. The window shows what it is told through
/// [`MainWindow::show`](crate::MainWindow::show) and asks for the rest here.
pub trait Host: 'static {
    /// Does what the user wants done. What comes of it is shown like any other change.
    fn send(&self, command: Command, cx: &mut App) -> Task<Result<(), Refused>>;

    /// Lets a closeup [hear](Closeup::hear) how things are in a session, and then whatever is new
    /// there, until the task is dropped.
    fn watch(&self, session: SessionId, closeup: WeakEntity<Closeup>, cx: &mut App) -> Task<()>;

    /// Where mia keeps its data.
    fn folder(&self) -> &Path;

    /// Every agent mia can run with these settings, whether the user has it or not.
    fn agents(&self, settings: &AgentSettings) -> Vec<Profile>;

    /// Looks where the user has an agent. It takes a moment, because its program is run for that.
    fn find(&self, agent: &AgentId, cx: &mut App) -> Task<Result<Installation, Obstacle>>;

    /// The models that an agent offers, the one it uses by itself first. The agent is started for
    /// that, which can take seconds.
    fn models(&self, agent: &AgentId, cx: &mut App) -> Task<Result<Vec<ModelSpec>, Refused>>;

    /// What came of an automation: its last runs, up to `limit`, the newest first.
    fn runs(
        &self,
        automation: AutomationId,
        limit: u32,
        cx: &mut App,
    ) -> Task<Result<Vec<Run>, Refused>>;

    /// What is in the files of a bot now. The bot changes them at any time, and nobody says so.
    fn files(&self, bot: BotId, cx: &mut App) -> Task<Result<BTreeMap<BotFile, String>, Refused>>;

    /// The browser that agents and the user see pages with.
    fn browser(&self) -> Rc<dyn Browser>;
}
