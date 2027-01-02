use std::ops::AddAssign;

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};
use similar::{ChangeTag, TextDiff};

use crate::{
    AutomationId, BotFile, ChainId, Fate, GitHubEvent, Inquiry, ItemId, ItemState, MessageId,
    MissionId, Outcome, PageNews, Party, Response, SessionId, Words,
};

/// Something that happened in a session, as its transcript keeps it. A transcript only grows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub at: Timestamp,
    /// How long it took until then, where that is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub took: Option<SignedDuration>,
    /// The chain that a bot or worker was at work for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chain: Option<ChainId>,
    pub entry: Entry,
}

impl Event {
    pub fn new(at: Timestamp, entry: Entry) -> Self {
        Self {
            at,
            took: None,
            chain: None,
            entry,
        }
    }
}

/// A place in a session's transcript, by the number under which an event is stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Position(pub i64);

/// Every entry makes sense by itself. What is still going on is not an entry yet; see
/// [`Live`](crate::Live).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Entry {
    User(Words),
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
    Act(Act),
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

/// What an agent has done with one of mia's own tools. mia knows that by itself, so all that is
/// named here can be looked up and opened.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Act {
    /// Read what there is to work with.
    LookedAround,
    /// Read what somebody else has said and done.
    Read(Party),
    /// Sent a message, which may also be a job, an item handed over or a report.
    Sent(MessageId),
    Created(ItemId),
    /// Brought an item into this state. It may be in another by now.
    Moved(ItemId, ItemState),
    Stopped(SessionId),
    /// Merged or discarded the changes of a worker.
    Settled(SessionId, Fate),
    /// Proposed a mission for this item. It may have begun by now, or was dismissed.
    Proposed(MissionId, ItemId),
    /// Said this on the board of a mission.
    Posted(MissionId, MessageId),
    ReadBoard(MissionId),
    /// Began this mission.
    Began(MissionId),
    /// Ended the mission that it leads.
    Ended(MissionId),
    Planned(AutomationId),
    /// Gave up an automation, which had this name.
    Unplanned(String),
    /// Updated a shared memory file.
    Noted(BotFile),
    Page(PageAct),
}

/// What an agent has done with one of its pages in the browser.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PageAct {
    /// Opened this address.
    Opened(String),
    /// Read what a page shows or says, or waited until it did.
    Read,
    /// Clicked, typed, scrolled or answered a dialog.
    Used,
    RanScript,
    /// Gave files with these names to a page.
    Uploaded(Vec<String>),
    /// Gave a page to the user.
    HandedOver,
    Closed,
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
    /// Asks something of mia. What was done is an [`Act`], so only a call that failed is told.
    Mia,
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

/// How many lines were added and removed.
pub fn count_lines(changes: &[FileChange]) -> (usize, usize) {
    let lines = changes
        .iter()
        .flat_map(|change| &change.hunks)
        .flat_map(|hunk| &hunk.lines);
    lines.fold((0, 0), |(added, removed), line| match line {
        Line::Added(_) => (added + 1, removed),
        Line::Removed(_) => (added, removed + 1),
        Line::Same(_) => (added, removed),
    })
}

/// How many unchanged lines are shown around a change.
const CONTEXT: usize = 3;

impl Hunk {
    /// What was done to one text to get another, with a few lines around each change.
    pub fn between(before: &str, after: &str) -> Vec<Self> {
        let diff = TextDiff::from_lines(before, after);
        let groups = diff.grouped_ops(CONTEXT);
        let hunk = |group: &Vec<similar::DiffOp>| {
            let first = group.first()?;
            let line = |change: similar::Change<&str>| {
                let text = change.value().trim_end_matches(['\n', '\r']).to_owned();
                match change.tag() {
                    ChangeTag::Equal => Line::Same(text),
                    ChangeTag::Insert => Line::Added(text),
                    ChangeTag::Delete => Line::Removed(text),
                }
            };
            let number = |index: usize| u32::try_from(index + 1).unwrap_or(u32::MAX);
            Some(Self {
                start: Some((
                    number(first.old_range().start),
                    number(first.new_range().start),
                )),
                lines: group
                    .iter()
                    .flat_map(|op| diff.iter_changes(op))
                    .map(line)
                    .collect(),
            })
        };
        groups.iter().filter_map(hunk).collect()
    }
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
    /// The user wanted a command by this name that the chat does not have. The agent never heard
    /// of it.
    NoSuchCommand(String),
    /// The user wanted to know or to drop the goal that the agent pursues. There is none now.
    NoGoal,
    Crashed(Crash),
    /// mia itself had something to say to the agent.
    Nudged(Nudge),
    /// The conversation went on in the agent's own interface. Little of what is said there gets
    /// into the transcript.
    OnTerminal,
}

/// What mia says to an agent by itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Nudge {
    /// Go on with the work that was cut off when the program ended.
    GoOn,
    /// The job is not over before there is a report.
    ReportMissing,
    /// Someone waits for the answer to this question.
    ReplyMissing(MessageId),
    /// Everybody in the mission that it leads is silent, and the goal is not reached.
    Silence,
    /// Its memory of the conversation is nearly full, and somebody else could lead the mission.
    ContextFull,
    /// What has come of what it needed the user for in the browser.
    Pages(Vec<PageNews>),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hunks_show_a_change_with_the_lines_around_it() {
        let before = "1\n2\n3\n4\n5\n6\n7\n8\n9\n";
        let after = "1\n2\n3\n4\nfive\n6\n7\n8\n9";
        let same = |text: &str| Line::Same(text.into());
        assert_eq!(
            Hunk::between(before, after),
            [Hunk {
                start: Some((2, 2)),
                lines: vec![
                    same("2"),
                    same("3"),
                    same("4"),
                    Line::Removed("5".into()),
                    Line::Added("five".into()),
                    same("6"),
                    same("7"),
                    same("8"),
                    Line::Removed("9".into()),
                    Line::Added("9".into()),
                ],
            }]
        );
        assert_eq!(Hunk::between("same\n", "same\n"), []);
    }
}
