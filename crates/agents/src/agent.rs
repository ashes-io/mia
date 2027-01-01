use std::{
    fs, io, mem,
    path::{Path, PathBuf},
    sync::Arc,
};

use mia_bridge::{HookInput, HookOutput, Responder};
use mia_domain::{
    BuiltIn, Cancel, Crash, InputId, InquiryId, ModelSpec, PermissionMode, Picture, Profile,
    Response, Selection, TrustedFolder, Update,
};
use mia_terminal::{Command, Terminal};

use crate::{Cli, Tap};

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

    /// Whether the adapter marks calls to mia's own tools by [`ToolKind::Mia`](mia_domain::ToolKind::Mia).
    /// Plain ACP does not say from which server a tool comes.
    fn marks_own_tools(&self) -> bool {
        true
    }
}

/// What an agent starts with. An agent that resumes needs all of it again.
#[derive(Clone)]
pub struct Setup {
    /// Where the agent works. It runs hooks and servers that it finds there.
    pub folder: TrustedFolder,
    /// The project that the session is about, if it works in a folder outside of it. The agent
    /// reads there without asking.
    pub project: Option<TrustedFolder>,
    /// A folder for this session alone, in which the adapter keeps files for the agent.
    pub private: PathBuf,
    /// The conversation to go on with, by the name from `Update::NativeId`.
    pub resume: Option<String>,
    pub settings: Settings,
    /// Added to what the agent is told by its maker. Empty if there is nothing to add.
    pub instructions: String,
    pub mia: Mia,
    pub leash: Leash,
}

/// How mia holds on to an agent.
#[derive(Clone, Default)]
pub struct Leash {
    /// Ends the agent, also while it still starts. `open` fails then.
    pub cancel: Cancel,
    /// Hears what mia and the agent's program say to each other.
    pub tap: Tap,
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
    /// The program that has the commands `mcp`, `hook` and `keep`.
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
    /// The files of the pictures that belong to it. There are none for an agent without
    /// [`Capabilities::takes_pictures`](mia_domain::Capabilities::takes_pictures).
    pub pictures: Vec<PathBuf>,
    pub author: Author,
    /// The user has written the text for the shell, which is to run it. Only an agent that
    /// [`runs_commands`](mia_domain::Capabilities::runs_commands) gets such a thing.
    pub for_shell: bool,
}

impl Input {
    /// One without pictures.
    pub fn new(id: InputId, text: String, author: Author) -> Self {
        Self {
            id,
            text,
            pictures: Vec::new(),
            author,
            for_shell: false,
        }
    }

    /// Says below the text where the pictures are, and leaves them out otherwise. An agent can look
    /// at the files with its own tools.
    pub fn with_paths(mut self) -> Self {
        for picture in mem::take(&mut self.pictures) {
            self.name(&picture);
        }
        self
    }

    /// The text and the content of the pictures. One that cannot be read is named in the text.
    pub(crate) fn read(mut self) -> (String, Vec<Picture>) {
        let mut pictures = Vec::new();
        for file in mem::take(&mut self.pictures) {
            match fs::read(&file).ok().and_then(Picture::new) {
                Some(picture) => pictures.push(picture),
                None => self.name(&file),
            }
        }
        (self.text, pictures)
    }

    fn name(&mut self, file: &Path) {
        if !self.text.is_empty() {
            self.text.push('\n');
        }
        self.text += &file.to_string_lossy();
    }
}

/// Whose words an input holds. The agent is told, if it can make the difference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Author {
    User,
    /// Mail, or anything else that must not count as the user's word.
    Other,
}

/// Whether a command by this name is no matter for the agent, because mia has a place for it or it
/// is one of those, with blanks between them, that only the agent's own interface has.
pub(crate) fn is_elsewhere(
    name: &str,
    built_in: &[(&str, BuiltIn)],
    only_on_terminal: &str,
) -> bool {
    let mut built_in = built_in.iter();
    built_in.any(|(known, built_in)| *known == name && built_in.is_mias())
        || only_on_terminal.split_whitespace().any(|it| it == name)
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
