use std::{io, path::Path, path::PathBuf, sync::Arc};

use mia_bridge::{HookInput, HookOutput, Responder};
use mia_domain::{
    AgentId, Crash, InputId, InquiryId, Mode, ModelSpec, PermissionMode, Response, Selection,
    TrustedFolder, Update,
};
use mia_terminal::{Command, Terminal};

use crate::{Cli, Version};

/// An agent CLI as the rest of mia sees it. Everything peculiar to one CLI stays behind this.
pub trait Agent: Send + Sync {
    fn profile(&self) -> Profile;

    /// Asks the CLI for the models it offers and the options each of them takes. The first is
    /// the one it uses when none is chosen. Options a model has in common with others have the
    /// same id, so a selection can move along from model to model.
    ///
    /// This starts the CLI in `folder`, an empty one of mia's own, and waits for it.
    fn models(&self, cli: &Cli, folder: &Path) -> Result<Vec<ModelSpec>, OpenError>;

    /// Starts the agent for a new conversation or to go on with an old one, and waits until it
    /// is ready, which can take seconds.
    ///
    /// `updates` is called from other threads, already before this returns, with one update at a
    /// time. It must not block or use the connection: it only hands the update on. The last one
    /// is [`Signal::Exited`](mia_domain::Signal::Exited), and always comes if this succeeds.
    fn open(
        &self,
        cli: &Cli,
        setup: Setup,
        view: View,
        updates: Updates,
    ) -> Result<Box<dyn Connection>, OpenError>;
}

pub type Updates = Box<dyn Fn(Update) + Send + Sync>;

/// A running agent. It works the same whichever mode the session has.
///
/// None of the methods waits for the agent. What comes of them arrives as updates. After the
/// agent has exited they do nothing. Dropping the connection ends the agent's program, politely
/// at first; until `Signal::Exited` arrives, the conversation cannot be opened again.
pub trait Connection: Send + Sync {
    /// Gives the agent something to read as soon as it can: at once if it is idle, otherwise
    /// during its turn or right after it. `Update::Taken` tells when it has begun with it.
    ///
    /// On a terminal it may have to wait for the end of the turn, and the user's words also until
    /// the user has sent what is half-typed there.
    fn send(&self, input: Input);

    /// Stops the turn. Whatever was sent but not yet taken is dropped, as it is when the user
    /// stops the turn on the terminal.
    fn interrupt(&self);

    /// Answers an inquiry. An answer to one that is no longer open changes nothing.
    fn answer(&self, inquiry: &InquiryId, response: Response);

    /// Changes the settings, at the latest for the next turn. Without
    /// [`Capabilities::takes_settings`] this does nothing.
    fn change(&self, settings: Settings);

    /// Passes on what one of the agent's hooks told the bridge, whether it waits or not. The
    /// adapter has set these hooks up, so it knows them apart and what each is to be answered.
    fn hook(&self, input: HookInput, responder: Responder<HookOutput>);
}

/// What there is to know about an agent before it runs.
#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub id: AgentId,
    pub name: String,
    /// The name of its program.
    pub program: String,
    /// The oldest version that works.
    pub needs: Version,
    pub chat: Option<Capabilities>,
    pub terminal: Option<Capabilities>,
}

impl Profile {
    /// `None` if the agent does not have the mode.
    pub fn capabilities(&self, mode: Mode) -> Option<&Capabilities> {
        match mode {
            Mode::Chat => self.chat.as_ref(),
            Mode::Terminal => self.terminal.as_ref(),
        }
    }
}

/// What an agent can do in one mode.
#[derive(Clone, Debug, PartialEq)]
pub struct Capabilities {
    pub permissions: Vec<PermissionMode>,
    /// Input reaches the agent without disturbing what the user has typed but not sent.
    pub keeps_drafts: bool,
    /// New settings count without starting the agent again.
    pub takes_settings: bool,
    /// The agent says how many tokens it used.
    pub reports_usage: bool,
    /// mia's tools are there from the first turn, and not only from the second.
    pub tools_from_the_start: bool,
}

/// What an agent starts with. An agent that resumes needs all of it again.
#[derive(Clone, Debug)]
pub struct Setup {
    /// Where the agent works. It runs hooks and servers that it finds there.
    pub folder: TrustedFolder,
    /// A folder for this session alone, in which the adapter keeps files for the agent.
    pub private: PathBuf,
    /// The conversation to go on with, by the name from `Update::NativeId`.
    pub resume: Option<String>,
    pub settings: Settings,
    /// Added to what the agent is told by its maker. Empty if there is nothing to add.
    pub instructions: String,
    pub mia: Mia,
}

/// What can be changed while the agent runs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings {
    pub selection: Selection,
    pub permission: PermissionMode,
}

/// How the agent's programs reach mia.
#[derive(Clone, Debug)]
pub struct Mia {
    /// The program that has the commands `mcp` and `hook`.
    pub program: PathBuf,
    /// The variables from [`Bridge::grant`](mia_bridge::Bridge::grant).
    pub access: [(&'static str, String); 2],
}

/// Where a session is shown.
pub enum View<'a> {
    /// In mia's own view, which draws the updates.
    Chat,
    /// In the agent's own interface. The function starts a program on a terminal, to which the
    /// adapter then listens. A hook that reports before `open` has returned has to wait until then.
    Terminal(&'a dyn Fn(Command) -> io::Result<Arc<Terminal>>),
}

/// Something for the agent to read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Input {
    pub id: InputId,
    pub text: String,
    pub author: Author,
}

/// Whose words an input holds. The agent is told, if it can make the difference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Author {
    User,
    /// Mail, or anything else that must not count as the user's word.
    Other,
}

/// Why an agent could not be started.
#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    #[error("the agent has no such mode")]
    NoSuchMode,
    #[error("the conversation is still open")]
    StillOpen,
    /// On a terminal this may not be known yet. Then the agent exits without having been ready.
    #[error("the agent no longer has this conversation")]
    ConversationLost,
    /// In the agent's words.
    #[error("{0}")]
    Refused(String),
    #[error("the agent ended while it was starting: {}", .0.words)]
    Crashed(Crash),
    #[error("the agent did not get ready in time")]
    TimedOut,
    #[error("the agent could not be started: {0}")]
    Io(#[from] io::Error),
}
