use std::ops::AddAssign;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::{GitHubEvent, Inquiry, MessageId, Outcome, Response};

/// Something that happened in a session, as its transcript keeps it. A transcript only grows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub at: Timestamp,
    pub entry: Entry,
}

/// Every entry makes sense by itself. What is still going on is not an entry yet; see
/// [`Live`](crate::Live).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Entry {
    /// The user's own words.
    User(String),
    /// Messages that were delivered together.
    Messages(Vec<MessageId>),
    /// An automation has woken the bot.
    Woken {
        /// Its name.
        automation: String,
        instructions: String,
        events: Vec<GitHubEvent>,
    },
    /// What the agent wrote.
    Passage(Passage),
    /// A tool call that is over.
    Tool {
        call: ToolCall,
        end: ToolEnd,
        /// What the tool gave back. Empty if nothing did, or if `call.changes` says it all.
        output: String,
    },
    /// The user has answered the agent.
    Answered {
        inquiry: Inquiry,
        response: Response,
    },
    Notice(Notice),
    /// The agent is done with what it was given last.
    Ended {
        outcome: Outcome,
        /// What that took, if the agent says so.
        usage: Option<Usage>,
    },
}

/// Text in Markdown.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Passage {
    /// Said to the user.
    Text(String),
    /// Thought on the way there.
    Reasoning(String),
}

/// A tool at work. Any tool can be shown by its title, input and output; the kind only adds an
/// icon.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    /// The agent's name for this one call.
    pub id: String,
    pub kind: ToolKind,
    /// What it is about: the command, file, address or query, or else the name of the tool.
    pub title: String,
    /// All that the tool was given, one named value after the other.
    pub input: String,
    /// What it does to files, as far as that is known: first the plan, in the end what was done.
    #[serde(default)]
    pub changes: Vec<FileChange>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolKind {
    Read,
    /// Creates, changes, moves or deletes files.
    Edit,
    Search,
    /// Runs a command.
    Run,
    Fetch,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToolEnd {
    Succeeded,
    Failed,
    /// It never ran, because the user or a rule did not allow it.
    Denied,
    /// It was cut off, and may have done a part of its work.
    Canceled,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileChange {
    pub path: String,
    pub kind: ChangeKind,
    pub hunks: Vec<Hunk>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChangeKind {
    Created,
    Edited,
    Deleted,
    Moved { from: String },
}

/// Lines of a file that belong together, before and after a change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hunk {
    /// The number of its first line before and after, where that is known.
    pub start: Option<(u32, u32)>,
    pub lines: Vec<Line>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Line {
    Same(String),
    Added(String),
    Removed(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Notice {
    /// The agent replaced the conversation so far by a summary, to make room.
    Compacted,
    /// Something the agent wants the user to know, in its own words.
    Remark(String),
    Crashed(Crash),
    /// mia itself had something to say to the agent.
    Nudged(Nudge),
}

/// What mia says to an agent by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Nudge {
    /// Go on with the work that was cut off when the program ended.
    GoOn,
    /// The job is not over before there is a report.
    ReportMissing,
}

/// How a program ended that was not asked to.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Crash {
    /// `None` if it was killed.
    pub code: Option<i32>,
    /// The last it had to say, if anything.
    pub words: String,
}

/// Tokens. None is counted twice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    /// Read by the model, without what came from its cache.
    pub input: u64,
    pub cached: u64,
    /// Written by the model, its reasoning included.
    pub output: u64,
}

impl AddAssign for Usage {
    fn add_assign(&mut self, more: Self) {
        self.input += more.input;
        self.cached += more.cached;
        self.output += more.output;
    }
}
