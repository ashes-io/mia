//! What mia is about: bots, sessions, items and messages, and the rules they follow.
//!
//! Nothing here touches files, the network or a clock. Callers pass in the time and new
//! identifiers, so every rule can be checked with plain values.

mod active;
mod agent;
pub mod any_path;
mod automation;
mod board;
mod bot;
mod brief;
mod cancel;
mod chain;
mod command;
mod conversation;
mod duty;
mod everybody;
mod evidence;
mod formation;
mod gate;
mod github;
mod id;
mod inquiry;
mod item;
mod live;
mod mailbox;
mod memory;
mod message;
mod milestone;
mod mission;
mod mission_landing;
mod model;
mod notices;
mod outline;
mod page;
mod panel;
mod part;
mod picture;
mod portrait;
mod presence;
mod progress;
mod proposal;
mod queue;
mod remote;
mod review;
pub mod review_notes;
pub mod rows;
mod schedule;
mod secret;
mod session;
mod session_look;
mod settings;
mod setup;
mod shared_list;
mod sign;
mod space;
mod team;
mod template;
mod transcript;
mod trouble;
mod user;
mod wanted;
mod words;
mod work_kind;
mod workbench;
mod workflow;
mod worktree;

pub use active::{Active, Tally};
pub use agent::{AgentTile, Capabilities, Installation, Profile, TileColor, Version};
pub use automation::{
    Automation, Failure, Plan, Planner, Precheck, Run, RunIn, RunResult, Setback, Wake, Watch,
};
pub use board::{Board, Hush, Named, NewPost, NotPosted, OnBoard, Post, Speaker};
pub use bot::{
    AgentChoice, AgentId, Bot, BotFile, CustomAgent, Mode, PermissionMode, Project, TrustedFolder,
    Written,
};
pub use brief::{Brief, Requirement};
pub use cancel::Cancel;
pub use chain::{Admission, Cause, Chain, Limit, Limits, Refusal, Word};
pub use command::{
    AutomationCommand, BotCommand, ChainCommand, Command, Deed, FileNote, ItemCommand,
    MemoryCommand, MessageCommand, MissionCommand, NewItem, NewSession, ProjectCommand,
    ProposalCommand, Refused, SessionCommand,
};
pub use conversation::{Conversation, Said};
pub use duty::{CustomDuty, Duty, Manner};
pub use everybody::{Everybody, One};
pub use evidence::Evidence;
pub use formation::{Arrangement, Formation, Leads, NeedsApproval, TalksWith};
pub use gate::{
    Fault, FaultPlace, Finding, Gate, GateError, HandedIn, Judge, Judgement, NextJudge, Round,
    Stage,
};
pub use github::{Checks, Detail, EventKind, GitHubEvent, PullRequest, PullRequestState, Reviewed};
pub use id::{
    AutomationId, BotId, ChainId, DeviceId, DutyId, InputId, ItemId, MemoryId, MissionId,
    PictureId, ProjectId, ProviderId, SessionId, TeamId,
};
pub use inquiry::{Approval, Effect, Inquiry, InquiryId, Response, Subject};
pub use item::{Answer, Decided, Decision, Item, ItemError, ItemState, Past};
pub use live::{
    Activity, AgentCommand, BuiltIn, Context, Live, Prefix, Retry, Running, Step, StepState, Update,
};
pub use mailbox::{Hold, MailStep, Receiver};
pub use memory::{
    LONG_TERM_SOFT_MAX_BYTES, LONG_TERM_SOFT_MAX_ITEMS, MAX_MEMORY_BYTES, MAX_TTL_DAYS,
    MemoryActorKind, MemoryActorScope, MemoryBudget, MemoryDraft, MemoryEdit, MemoryError,
    MemoryExcerpt, MemoryFilter, MemoryHit, MemoryKind, MemoryMutationOutcome, MemoryOutcome,
    MemoryQuery, MemoryReadScope, MemoryRecord, MemoryScope, MemorySource, MemoryStatus,
    MemoryTier, MemoryTrust, MemoryWriteGrant, MemoryWriteScope, PROMOTION_MIN_ACCESSES,
    PROMOTION_MIN_SESSIONS, SHORT_TERM_MAX_BYTES, SHORT_TERM_MAX_ITEMS, apply_memory_edit,
    canonical_content, default_importance, excerpt_memory, is_valid_topic, normalize_fragment,
    salience_score, scope_prior,
};
pub use message::{Delivery, DeliveryError, Kind, Message, MessageId, NoReport, Party, Verdict};
pub use milestone::{Course, Scope};
pub use mission::{
    Ending, Halt, Member, Mission, MissionLimit, MissionLimits, MissionSettings, MissionState,
    Standstill, Terms, Used,
};
pub use mission_landing::{JudgedBy, MissionReport, PartOutcome, PartStanding, RequirementOutcome};
pub use model::{
    Choice, ModelSpec, OptionError, OptionKind, OptionSpec, OptionValue, Selection, options_of,
};
pub use notices::NoticeSettings;
pub use outline::{Outline, Thing};
pub use page::{PageId, PageNews, PageRequest, PageRequests, Permit, Until, Wish};
pub use panel::Panel;
pub use part::{Part, PartError};
pub use picture::{NoPicture, Picture, PictureKind};
pub use portrait::{Animal, Character, Gender, Person, Portrait};
pub use presence::Presence;
pub use progress::Progress;
pub use proposal::{Proposal, WishedMission};
pub use queue::{Prompt, PromptState, Queue};
pub use remote::{
    ClientEnvironments, ConnectError, EnvironmentTarget, FolderEntry, FolderListing, PairedDevice,
    PairingOffer, RemoteChange, RemoteLine, RemoteStatus, RemoteTls,
};
pub use review::{
    ChangedFile, Changes, Commit, Content, Extent, Fate, FileKind, Hurdle, Landing, LandingState,
    Leftover, Loss, Review, Snapshot, Standing,
};
pub use schedule::{Cron, CronError, Due, Schedule, Weekly};
pub use secret::{KeyringError, Secret};
pub use session::{
    Dialog, Obstacle, Outcome, Role, Session, SessionInstructions, SessionState, Signal, Spent,
    title_of, with_workers,
};
pub use session_look::SessionLook;
pub use settings::{AgentPreferences, AgentSettings, BrowserSettings, Variable};
pub use setup::Setup;
pub use shared_list::SharedList;
pub use sign::Sign;
pub use space::{Contents, Space};
pub use team::{
    AgentNow, Appointment, Chosen, InCommon, PassedOver, Staff, Team, TeamEntry, TeamRow, Who,
    WhyNot,
};
pub use template::{
    BUILTIN_TEMPLATES, BotTemplate, BuiltinTemplate, TemplateSettings, builtin_template,
};
pub use transcript::{
    Act, ChangeKind, Crash, Entry, Event, FileChange, Hunk, Line, Notice, Nudge, PageAct, Passage,
    Position, ToolCall, ToolEnd, ToolKind, Usage, count_lines,
};
pub use trouble::{DataError, Trouble};
pub use user::UserSettings;
pub use wanted::Wanted;
pub use words::Words;
pub use work_kind::WorkKind;
pub use workbench::{Matter, Need, Overview, UnderWay, Work, Workbench};
pub use workflow::{
    CallState, KeptWorkflow, ScriptCall, ScriptError, ScriptFault, ScriptJob, ScriptLine,
    ScriptPosition, Workflow, coerce_to_schema,
};
pub use worktree::{CommitId, Worktree};
