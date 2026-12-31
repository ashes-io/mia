use std::{path::PathBuf, sync::Arc};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    AgentChoice, AutomationId, Bot, BotFile, BotId, ChainId, Hurdle, InputId, InquiryId, ItemError,
    ItemId, KeyringError, Leftover, Loss, MemoryId, MemoryKind, MemoryScope, MemoryTier, MessageId,
    MissionId, MissionLimits, Mode, Named, NoPicture, Obstacle, PageId, Party, PermissionMode,
    Permit, Picture, PictureId, Plan, ProjectId, Response, ScriptError, Selection, SessionId,
    Setup, Snapshot, Space, Team, Terms, Words, any_path,
};

/// What the user wants mia to do. Looking around is not among it: which session is on screen
/// changes nothing that mia knows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Command {
    Session(SessionCommand),
    Bot(BotCommand),
    Item(ItemCommand),
    /// Does something with what a worker has changed. It is answered when that is done, which can
    /// take a while, and not before the worker's job is over.
    Changes {
        worker: SessionId,
        deed: Deed,
    },
    Chain(ChainCommand),
    Mission(MissionCommand),
    /// The user says something on the board of a mission. Whoever is named in it hears it as the
    /// user's own words.
    Post {
        mission: MissionId,
        words: Words,
        names: Vec<Named>,
        answers: Option<MessageId>,
    },
    Proposal(ProposalCommand),
    Message(MessageCommand),
    Project(ProjectCommand),
    Automation(AutomationCommand),
    Memory(MemoryCommand),
    /// Keeps a named part of the settings.
    Set {
        name: String,
        value: Value,
    },
    /// Keeps a picture of the user's own, so that they or a bot can have it, or that they can show
    /// it with their next words. It goes when mia starts again and nobody has it.
    KeepPicture {
        /// A new one, because what a picture shows never changes.
        id: PictureId,
        picture: Picture,
    },
    /// Tries once more to open mia's data, which could not be used before.
    Retry,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SessionCommand {
    /// Opens a session of the user's own, with no bot.
    Start(NewSession),
    /// The user speaks. What is said while the agent works waits for its turn to end, unless it
    /// is to `steer` that turn. What is said during a known limit waits for the end of that.
    Say {
        session: SessionId,
        words: Words,
        steer: bool,
    },
    /// Has a prompt of the queue go now, whatever state it is in and also during a known limit.
    /// While the agent works, this steers its turn.
    SendNow {
        session: SessionId,
        prompt: InputId,
    },
    /// Takes a prompt out of the queue.
    TakeBack {
        session: SessionId,
        prompt: InputId,
    },
    /// Ends the turn, but not the program.
    Interrupt(SessionId),
    /// Ends the program. The session can be resumed.
    Stop(SessionId),
    /// Starts the program again. An agent that was interrupted goes on with its work.
    Resume(SessionId),
    /// Starts the program with a new conversation, for an agent that no longer has the old one.
    /// The transcript stays.
    BeginAnew(SessionId),
    SwitchMode {
        session: SessionId,
        mode: Mode,
    },
    /// Answers something the agent asks in the middle of its turn.
    Answer {
        session: SessionId,
        inquiry: InquiryId,
        response: Response,
    },
    /// Lets the agent do something in the browser that it has asked for, or not. It hears of that
    /// once it is idle.
    Permit {
        session: SessionId,
        permit: Permit,
        allowed: bool,
    },
    /// Gives a page that the user has control of back to its agent, who hears of it if it has
    /// waited for that.
    HandBack {
        session: SessionId,
        page: PageId,
    },
    /// Changes how the agent goes on, at the latest from its next turn. In Terminal mode its
    /// program starts again for that once the agent is idle.
    Change {
        session: SessionId,
        selection: Selection,
        permission: PermissionMode,
    },
    /// Gives a session another title. A worker keeps its own, because that is how others address
    /// it.
    Rename {
        session: SessionId,
        title: String,
    },
    /// Hides a session from active views without deleting its transcript, or brings it back.
    Archive {
        session: SessionId,
        archived: bool,
    },
    /// Ends the program, and forgets the session with its transcript. In place of an unarchived
    /// manual Home the bot gets an empty one.
    Delete(SessionId),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NewSession {
    /// A new one, so that whoever opens the session knows it at once.
    pub id: SessionId,
    pub project: ProjectId,
    pub agent: AgentChoice,
    /// `None` follows the mode chosen for the agent.
    pub mode: Option<Mode>,
    pub permission: PermissionMode,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum BotCommand {
    Create {
        bot: Bot,
        identity: String,
    },
    /// Replaces what is known about a bot.
    Edit(Bot),
    /// Replaces the text of a file, or creates it. `seen` is the text that this one was made from.
    /// If the file no longer holds that, it stays as it is.
    Write {
        space: Space,
        file: BotFile,
        seen: Option<String>,
        text: String,
    },
    Pause {
        bot: BotId,
        paused: bool,
    },
    /// Like `Pause`, for one of its spaces.
    PauseIn {
        space: Space,
        paused: bool,
    },
    /// Takes a bot into a project: it has a space there from now on.
    Join {
        bot: BotId,
        project: ProjectId,
    },
    /// Takes a bot out of a project. Its sessions, automations and missions there are forgotten,
    /// and its open items canceled. What it has noted there stays on the disk.
    Leave {
        bot: BotId,
        project: ProjectId,
    },
    /// Forgets a bot with its sessions, automations and missions. Its folders stay as they are.
    Delete(BotId),
    /// The user speaks to a bot, in its Home of this space.
    Tell {
        space: Space,
        words: Words,
    },
    /// Opens a new concurrent Home session for an existing bot in `space`, sharing only Identity
    /// and Memory with any sibling sessions in that space.
    StartSession {
        id: SessionId,
        space: Space,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ItemCommand {
    /// Notes down some work for a bot, which hears of it only once it is to begin.
    Create(NewItem),
    /// Tells the owner of an item to take it on.
    Begin(ItemId),
    /// The user's decision on an item that needs one: a suggested answer or their own words.
    Answer {
        item: ItemId,
        words: Words,
    },
    Finish(ItemId),
    Cancel(ItemId),
    /// Takes a closed item up again.
    Reopen(ItemId),
}

/// What the user can do with a worker's changes. Those with a [`Snapshot`] commit first what is
/// not committed yet, and fail with [`Hurdle::Changed`] if the user has not seen that.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Deed {
    Commit {
        seen: Snapshot,
        message: String,
    },
    /// Merges them into their target. If all is committed, the message is for the commit that
    /// joins both, should there be one.
    Merge {
        seen: Snapshot,
        message: String,
    },
    /// Pushes them, and opens a pull request unless there is one.
    Propose {
        seen: Snapshot,
        message: String,
        title: String,
        text: String,
    },
    PutOff,
    /// Removes the worktree with its branch. Fails with [`Hurdle::Changed`] if by now more would
    /// be lost than the user has agreed to.
    Discard(Loss),
    /// Has the worker go on with them, and report again. While it is at work it reads this next.
    SendBack(String),
    /// Sends comments on single files of a mission back to whoever built each part, or to the lead
    /// if that one is gone. The mission takes up work again, and what changes is judged again.
    Revise(Vec<FileNote>),
    /// Tells the bot what the user thinks of them. It has the first word again.
    Discuss(String),
}

/// What the user has written at lines of one file in a review.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileNote {
    #[serde(with = "any_path")]
    pub file: PathBuf,
    pub text: String,
}

/// What the user does about a mission.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum MissionCommand {
    /// Lets a mission go on that has stopped, with fresh counts.
    Continue(MissionId),
    /// Interrupts all members. Nobody begins anything until the user lets the mission go on.
    Stop(MissionId),
    /// Ends a mission. What was joined to its branch waits for a decision like the work of a
    /// worker.
    Cancel(MissionId),
    /// Members who join from now on are of this team.
    SetTeam(MissionId, Team),
    /// Changes how far a mission goes before it asks the user.
    SetLimits(MissionId, MissionLimits),
    /// Lets its members do so much without asking, those who are at work as well as those to come.
    SetPermission(MissionId, PermissionMode),
    /// Gives the work of a member to another agent. A fresh member goes on with it, in the same
    /// worktree. The model and options alone can be changed in the member's session.
    Reassign {
        member: SessionId,
        runs: AgentChoice,
    },
}

/// What the user does about a mission that a bot has proposed. Nobody else begins it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ProposalCommand {
    /// Begins the mission with exactly this, whether the user has changed any of it or not. The
    /// goal stays the same item.
    Begin {
        proposal: MissionId,
        title: String,
        done_means: String,
        terms: Box<Terms>,
    },
    /// The user does not want it like that. The bot hears so, with their words if there are any.
    Dismiss { proposal: MissionId, words: Words },
}

/// What the user does about a conversation among bots and workers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ChainCommand {
    /// Lets a chain go on that has reached a limit, with fresh counts.
    Continue(ChainId),
    /// Interrupts all who work in a chain, ends the jobs that were given in it, and takes back
    /// what is not delivered.
    Stop(ChainId),
    /// The user says something to one of those who take part. The chain goes on with it, whatever
    /// has kept it from that.
    Say {
        chain: ChainId,
        to: Party,
        words: Words,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum MessageCommand {
    /// Gives an agent once more what it may or may not have got.
    SendAgain(Vec<MessageId>),
    /// Takes back what is not delivered.
    TakeBack(Vec<MessageId>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NewItem {
    /// A new one, so that whoever creates the item knows it at once.
    pub id: ItemId,
    pub owner: Space,
    pub title: String,
    pub done_means: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ProjectCommand {
    Add(PathBuf),
    /// Sessions in a project that is no longer trusted are stopped.
    Trust {
        project: ProjectId,
        trusted: bool,
    },
    /// Whether pages of its sessions, from the next one on, are opened where logins stay.
    KeepLogins {
        project: ProjectId,
        keep: bool,
    },
    /// Forgets a project, which all bots leave first. Its folder stays as it is.
    Remove(ProjectId),
    /// Removes what a deleted worker has left, if no more is lost than the user has seen.
    Clear {
        project: ProjectId,
        leftover: Arc<Leftover>,
    },
    /// The user speaks directly in a trusted project's unified room; Mia automatically ensures a
    /// coordinator bot and Home session exist for the project and dispatches or routes `words`.
    Say {
        project: ProjectId,
        words: Words,
    },
    /// Opens a brand-new isolated task session with `id` in a trusted project, auto-generating a
    /// dedicated bot from templates (or opening a new concurrent line on an `@`-mentioned bot).
    StartSession {
        id: SessionId,
        project: ProjectId,
        words: Words,
        /// How the new bot is run. `None` follows its template. A bot that is there already keeps
        /// its agent.
        #[serde(default)]
        setup: Option<Setup>,
    },
    /// Replaces a project's shared memory file (or one of its topics), or creates it.
    WriteMemory {
        project: ProjectId,
        #[serde(default)]
        tier: MemoryTier,
        topic: Option<String>,
        seen: Option<String>,
        text: String,
    },
}

/// Structured user operations against the dedicated memory store.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum MemoryCommand {
    /// Creates or upserts a memory entry.
    Upsert {
        scope: MemoryScope,
        #[serde(default)]
        tier: MemoryTier,
        #[serde(default)]
        kind: MemoryKind,
        #[serde(default)]
        topic: Option<String>,
        #[serde(default)]
        slot_key: Option<String>,
        content: String,
        #[serde(default)]
        citations: Vec<String>,
        #[serde(default)]
        ttl_days: Option<u32>,
        #[serde(default)]
        pinned: bool,
    },
    /// Replaces an existing memory entry by superseding it atomically.
    Update {
        id: MemoryId,
        content: String,
        #[serde(default)]
        citations: Option<Vec<String>>,
    },
    /// Removes a memory entry.
    Remove { id: MemoryId },
    /// Atomically promotes a memory entry to a higher tier or broader scope.
    Promote {
        id: MemoryId,
        #[serde(default)]
        target_tier: Option<MemoryTier>,
        #[serde(default)]
        target_scope: Option<MemoryScope>,
        #[serde(default)]
        topic: Option<String>,
        #[serde(default)]
        kind: Option<MemoryKind>,
    },
    /// Pins or unpins a memory entry against eviction and ranking decay.
    Pin { id: MemoryId, pinned: bool },
    /// Purges ephemeral working memory owned by a session.
    PurgeSession { session: SessionId },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum AutomationCommand {
    Create {
        /// A new one, so that whoever opens the automation knows it at once.
        id: AutomationId,
        space: Space,
        plan: Plan,
    },
    /// Like `Create`, for the bot that leads in a trusted project. If there is none yet, it comes
    /// to be.
    CreateIn {
        id: AutomationId,
        project: ProjectId,
        plan: Plan,
    },
    Edit {
        automation: AutomationId,
        plan: Plan,
    },
    /// A paused automation runs only by hand. What it has begun, it ends.
    Pause {
        automation: AutomationId,
        paused: bool,
    },
    /// Begins a run now, without asking the precheck.
    RunNow(AutomationId),
    /// Forgets an automation with its history. The sessions it has opened stay.
    Delete(AutomationId),
}

impl From<SessionCommand> for Command {
    fn from(command: SessionCommand) -> Self {
        Self::Session(command)
    }
}

impl From<BotCommand> for Command {
    fn from(command: BotCommand) -> Self {
        Self::Bot(command)
    }
}

impl From<ItemCommand> for Command {
    fn from(command: ItemCommand) -> Self {
        Self::Item(command)
    }
}

impl From<ChainCommand> for Command {
    fn from(command: ChainCommand) -> Self {
        Self::Chain(command)
    }
}

impl From<MissionCommand> for Command {
    fn from(command: MissionCommand) -> Self {
        Self::Mission(command)
    }
}

impl From<ProposalCommand> for Command {
    fn from(command: ProposalCommand) -> Self {
        Self::Proposal(command)
    }
}

impl From<MessageCommand> for Command {
    fn from(command: MessageCommand) -> Self {
        Self::Message(command)
    }
}

impl From<ProjectCommand> for Command {
    fn from(command: ProjectCommand) -> Self {
        Self::Project(command)
    }
}

impl From<AutomationCommand> for Command {
    fn from(command: AutomationCommand) -> Self {
        Self::Automation(command)
    }
}

impl From<MemoryCommand> for Command {
    fn from(command: MemoryCommand) -> Self {
        Self::Memory(command)
    }
}

/// Why a command was not carried out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum Refused {
    #[error("this no longer exists")]
    Gone,
    #[error("there is nothing in it")]
    Empty,
    #[error("another one has this name")]
    NameTaken,
    #[error("others address it by its name")]
    NameInUse,
    #[error("a picture is no longer there")]
    PictureGone,
    #[error(transparent)]
    Picture(#[from] NoPicture),
    #[error("the bot is paused")]
    BotPaused,
    #[error("someone else has changed it meanwhile")]
    Changed,
    #[error("the file cannot be written: {0}")]
    NotWritten(String),
    /// The agent has to be idle for this.
    #[error("the agent is at work")]
    AtWork,
    #[error("the agent has no such permission mode")]
    NoSuchPermission,
    #[error("the agent cannot be started like this: {0}")]
    Agent(#[from] Obstacle),
    #[error("the keyring cannot be used: {0}")]
    Keyring(#[from] KeyringError),
    #[error("secrets go to another computer only over a paired and encrypted connection")]
    NotEncrypted,
    #[error(transparent)]
    Item(#[from] ItemError),
    #[error(transparent)]
    Landing(#[from] Hurdle),
    #[error("the script cannot be run: {0}")]
    Script(ScriptError),
    /// Whoever leads the mission decides on it, until that is over.
    #[error("it belongs to a mission that goes on")]
    InMission,
    #[error("others have to judge the work first")]
    NotJudged,
    #[error("this time never comes")]
    NeverDue,
    #[error("the message is delivered already")]
    Delivered,
    #[error("this is no folder")]
    NotAFolder,
    /// It could not be saved.
    #[error("the path of the folder is not valid text")]
    NameNotText,
    #[error("the setting is wrong: {0}")]
    WrongSetting(String),
    /// Unlike after the others, mia keeps the change and goes on trying to save it. Until it can,
    /// nothing is done about it.
    #[error("mia cannot save anything at the moment: {0}")]
    NotSaved(String),
    #[error("what mia has stored cannot be read: {0}")]
    Unreadable(String),
    #[error("mia is about to end")]
    Quitting,
    /// Nothing was done.
    #[error("mia's service cannot be reached")]
    OutOfReach,
    /// The service was asked, and gone before it answered.
    #[error("nobody knows whether this was done, because mia's service ended meanwhile")]
    Unknown,
}
