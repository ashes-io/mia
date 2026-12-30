use std::{collections::BTreeSet, path::PathBuf, sync::LazyLock};

use jiff::{Timestamp, civil::DateTime, tz::TimeZone};
use mia_domain::{
    Answer, Cron, Decision, EventKind, Formation, MemoryEdit, MemoryKind, MemoryReadScope,
    MemoryTier, MemoryWriteScope, MessageId, Requirement, Role, Schedule, coerce_to_schema,
};
use schemars::{
    JsonSchema, Schema, SchemaGenerator, generate::SchemaSettings, json_schema,
    transform::RecursiveTransform,
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};

use crate::PageCall;

/// What an agent can ask of mia, one variant for each tool.
///
/// This is also what the model is told: the comments of the variants and their fields are the
/// descriptions it reads, so they are written for it. Names of projects, bots, workers and
/// automations are as the agent wrote them, and need not exist.
#[derive(Clone, Debug, PartialEq, Deserialize, JsonSchema)]
#[serde(
    tag = "name",
    content = "arguments",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum Call {
    /// See the projects, the other bots, your workers, the open items and your automations, with
    /// the names and numbers that the other tools take.
    Overview {},

    /// Send a message to another bot or to one of your workers. This returns at once; a reply
    /// arrives later as a new message.
    SendMessage {
        /// The name of the bot or worker, as in `overview`.
        to: String,
        /// `question` wakes the receiver and gets you a reply. `note` wakes nobody and is read
        /// with the receiver's next turn.
        kind: SendKind,
        /// The receiver sees only this, not your conversation, so say all it needs.
        text: String,
        /// The number of the item this is about.
        #[serde(default)]
        #[schemars(with = "u32")]
        item: Option<u32>,
    },

    /// Send a message to the bot that gave you this job, without ending the job. This returns at
    /// once; a reply arrives later as a new message.
    MessageBot {
        /// `question` wakes the bot and gets you a reply. `note` does not wake it and is read
        /// with its next turn.
        kind: SendKind,
        /// The bot sees only this, not your conversation, so say all it needs.
        text: String,
    },

    /// Say something to everybody in your mission, on its board. This returns at once; an answer
    /// that names you arrives later as a new message.
    Post(NewPost),

    /// Read the board of your mission: what was said there, and the jobs and reports. Give `by` or
    /// `around`, or neither to get what is new to you.
    ReadBoard(#[schemars(with = "ReadingArguments")] Reading),

    /// Answer a question that you got from another bot or worker.
    Reply {
        /// The `id` in the tag around the question.
        #[schemars(with = "u64")]
        message: MessageId,
        text: String,
    },

    /// Read what the one who sent you a message was told, has said and has done for the same
    /// matter: from the word of the user or the message that it follows from up to now. You see
    /// nothing of what else they do. Only for when the message leaves something open that you need.
    ReadSender {
        /// The `id` in the tag around the message.
        #[schemars(with = "u64")]
        message: MessageId,
    },

    /// Give one of your items to another bot. The bot is woken, and the item is its job from
    /// then on.
    HandOver {
        /// The number of the item.
        item: u32,
        /// The name of the bot, as in `overview`.
        to: String,
        /// What the bot has to know: what has been done, what is left, and where to look.
        text: String,
    },

    /// Give a job to a new worker, which does it in a git worktree of its own. This returns at
    /// once; the worker's report arrives later as a new message.
    StartWorker {
        /// The name of the project, as in `overview`.
        project: String,
        /// The whole job: what to do, what must be true when it is done, and what to leave alone.
        /// The worker knows nothing else.
        task: String,
        /// The number of the item the job belongs to.
        #[serde(default)]
        #[schemars(with = "u32")]
        item: Option<u32>,
        /// Optional template id (e.g. 'frontend-engineer', 'bug-hunter', 'security-auditor', or a
        /// custom template id from <templates>) to generate this bot from.
        #[serde(default)]
        #[schemars(with = "String")]
        template: Option<String>,
    },

    /// Read what one of your workers has said and done lately. Do not use this to wait for it:
    /// its report comes by itself.
    ReadWorker {
        /// The name of the worker, as in `overview`.
        worker: String,
    },

    /// Stop one of your workers before it is done.
    StopWorker {
        /// The name of the worker, as in `overview`.
        worker: String,
    },

    /// Commit any uncommitted changes in a finished worker's worktree, merge them into its target
    /// branch, and clean up the worktree. Returns the merged commit SHA, or an obstacle if merging
    /// hits conflicts or uncommitted changes in the project checkout.
    MergeWorker {
        /// The name of the worker, as in `overview`.
        worker: String,
        /// Commit and merge message describing what changed.
        message: String,
    },

    /// Discard the worktree and changes of a finished worker whose work is not needed.
    DiscardWorker {
        /// The name of the worker, as in `overview`.
        worker: String,
    },

    /// Track a piece of work until it is done. You own the item. Returns its number.
    CreateItem {
        /// A few words that tell it apart from others.
        title: String,
        /// What must be true for it to be done.
        done_means: String,
    },

    /// Say how one of your items is going. If only the user can move it on, use `ask_user`.
    UpdateItem(#[schemars(with = "ItemUpdateArguments")] ItemUpdate),

    /// Begin a mission: several agents, each with a duty, work at one goal on a branch of its own,
    /// you lead them, and once the goal is reached mia merges all that was joined locally into the
    /// target branch, asking the user only if conflicts or local checkout obstacles stand in the
    /// way. For a goal in this project with parts that belong into one change. It costs several
    /// times as much as one worker, so give a single job to a worker. If the user has chosen a
    /// formation or has a text to approve, they see it first and may change it or want something
    /// else; you hear from them.
    BeginMission(NewMission),

    /// Add a milestone to the mission that you lead: a part of the goal that is built, joined and
    /// then judged as a whole before the next one begins. They come in the order in which you add
    /// them. Returns its number.
    AddMilestone {
        /// A few words that tell it apart from others.
        title: String,
        /// What must be true of the whole project for it to be reached.
        done_means: String,
    },

    /// Read how to write the script of a mission in the formation `workflow`, with two examples,
    /// and which duties there are for it. Do this before you write one.
    ReadAboutWorkflows {},

    /// Add a part to the mission that you lead: an item that one member can finish, and that can
    /// be checked. Returns its number.
    AddPart(NewPart),

    /// Add a member to the mission that you lead, and give it a job. This returns at once; the
    /// member's report arrives later as a new message.
    AddMember(NewMember),

    /// Give the job of a member to a fresh one, which finds the worktree as the other leaves it.
    /// The other is stopped. For when a member gets nowhere or has lost its thread.
    ReplaceMember {
        /// The name of the member, as in `overview`.
        member: String,
        /// The number of the one who is to go on, as `overview` lists those who can do the duty.
        /// Leave it out for the first of them who can work now.
        #[serde(default)]
        #[schemars(with = "u32")]
        who: Option<u32>,
        /// The whole job as it is now, with what is done already and what went wrong. The fresh
        /// member knows nothing else.
        task: String,
    },

    /// Leave the lead of the mission to a fresh member, which knows only what is in mia: what the
    /// user has agreed to, the milestones, the items and the judgements. This ends your job. For
    /// when you have lost the thread, or your context is nearly full.
    HandOverLead {
        /// What it has to know beside that: what you were about to do and why, what you have found
        /// out, and what has not worked.
        text: String,
    },

    /// End the mission that you lead. Members who are still at work are stopped. When the goal is
    /// reached, mia merges all that was joined locally into the target branch, asking the user only
    /// if conflicts or local checkout obstacles stand in the way, or if the mission ends early with
    /// unmerged work.
    EndMission {
        /// Whether the goal is reached. If so, no item of the mission may be open.
        reached: bool,
    },

    /// Say what comes of looking at the work that is in your worktree. This ends your job: do it
    /// once, as the last thing.
    Judge(NewJudgement),

    /// Ask the user for something only they can decide. This returns at once; the answer arrives
    /// later, so go on with other work or end your turn.
    AskUser(#[schemars(with = "UserQuestionArguments")] UserQuestion),

    /// Wake yourself at set times, or when something happens on GitHub. An automation of yours
    /// with the same name is replaced. Give exactly one of `cron`, `at` and `github`.
    SetAutomation(#[schemars(with = "NewAutomationArguments")] NewAutomation),

    /// Delete one of your automations.
    DeleteAutomation {
        /// Its name, as in `overview`.
        name: String,
    },

    /// End your job and tell your bot how it went. Do this once, as the last thing, also if you
    /// failed.
    Report(Report),

    /// Read shared memory notes across authorized scopes (`bot`, `project`, `role`, `global`,
    /// `general`, `session`, or `all`). Workers may read `global`, `role`, and `project` only.
    ReadMemory {
        /// Which memory scope to read: `bot`, `project`, `role`, `global`, `general`, `session`,
        /// or `all`.
        #[serde(default)]
        #[schemars(schema_with = "memory_read_scope_schema")]
        scope: Option<MemoryReadScope>,
        /// Optional temporal tier filter: `short_term` or `long_term`. Omit for both.
        #[serde(default)]
        #[schemars(schema_with = "memory_tier_schema")]
        tier: Option<MemoryTier>,
        /// Optional topic name (without `.md`).
        #[serde(default)]
        #[schemars(with = "String")]
        topic: Option<String>,
    },

    /// Search memory across authorized scopes using offline bilingual hybrid lexical and vector
    /// retrieval. Workers may search `global`, `role`, and `project` only.
    SearchMemory {
        /// Natural-language, keyword, or code-symbol query.
        query: String,
        /// Optional scope filter: `bot`, `project`, `role`, `global`, `general`, `session`, or
        /// `all`.
        #[serde(default)]
        #[schemars(schema_with = "memory_read_scope_schema")]
        scope: Option<MemoryReadScope>,
        /// Optional temporal tier filter: `short_term` or `long_term`.
        #[serde(default)]
        #[schemars(schema_with = "memory_tier_schema")]
        tier: Option<MemoryTier>,
        /// Optional cognitive kind filter: `semantic`, `procedural`, or `episodic`.
        #[serde(default)]
        #[schemars(schema_with = "memory_kind_schema")]
        kind: Option<MemoryKind>,
        /// Maximum number of ranked hits to return (default 8, max 25).
        #[serde(default)]
        #[schemars(with = "usize")]
        limit: Option<usize>,
    },

    /// Safely update dedicated tiered memory with atomic deduplication, slot-key supersession,
    /// and anti-poisoning checks. Use `project` for repo-wide facts, `role` or `role_global` for
    /// position checklists, `bot` for personal continuity, and `session` for temporary working
    /// notes.
    Remember {
        /// Which memory scope to update: `bot`, `project`, `role`, `role_global`, or `session`.
        #[schemars(schema_with = "memory_write_scope_schema")]
        scope: MemoryWriteScope,
        /// Optional topic name. Omit for main memory.
        #[serde(default)]
        #[schemars(with = "String")]
        topic: Option<String>,
        /// How to apply the edit: `append`, `upsert`, `replace`, or `remove`.
        #[schemars(schema_with = "memory_edit_schema")]
        mode: MemoryEdit,
        /// The text to record or replace with. Omit when `mode` is `remove`.
        #[serde(default, deserialize_with = "null_as_empty")]
        text: String,
        /// Optional temporal tier: `long_term` (default) or `short_term`.
        #[serde(default)]
        #[schemars(schema_with = "memory_tier_schema")]
        tier: Option<MemoryTier>,
        /// Optional cognitive kind: `semantic` (default), `procedural`, or `episodic`.
        #[serde(default)]
        #[schemars(schema_with = "memory_kind_schema")]
        kind: Option<MemoryKind>,
        /// Optional stable slot key (e.g. `test_gate`) so updating it atomically supersedes the
        /// prior record with the same key.
        #[serde(default)]
        #[schemars(with = "String")]
        key: Option<String>,
        /// Optional short tag (`m:<8hex>`) or UUID of the record to `replace` or `remove`.
        #[serde(default)]
        #[schemars(with = "String")]
        target_id: Option<String>,
        /// Exact text to match when `mode` is `remove` or for a targeted `replace`.
        #[serde(default)]
        #[schemars(with = "String")]
        target: Option<String>,
        /// Optional expiration in days (1–90) for `short_term` records.
        #[serde(default)]
        #[schemars(with = "u32")]
        ttl_days: Option<u32>,
        /// Optional code paths or symbols grounding this fact so future turns can verify freshness.
        #[serde(default, deserialize_with = "null_as_vec")]
        citations: Vec<String>,
    },

    /// Atomically promote a memory entry from short-term to long-term and/or across scopes (such
    /// as `session` -> `project` or `bot` -> `role`).
    PromoteMemory {
        /// Record ID or short tag (`m:<8hex>`) to promote.
        id: String,
        /// Destination temporal tier: `long_term` (default) or `short_term`.
        #[serde(default)]
        #[schemars(schema_with = "memory_tier_schema")]
        target_tier: Option<MemoryTier>,
        /// Optional destination scope: `bot`, `project`, `role`, `role_global`, or `session`.
        #[serde(default)]
        #[schemars(schema_with = "memory_write_scope_schema")]
        target_scope: Option<MemoryWriteScope>,
        /// Optional destination topic name.
        #[serde(default)]
        #[schemars(with = "String")]
        topic: Option<String>,
        /// Optional destination cognitive kind: `semantic`, `procedural`, or `episodic`.
        #[serde(default)]
        #[schemars(schema_with = "memory_kind_schema")]
        kind: Option<MemoryKind>,
    },

    /// One of the tools for the browser.
    #[serde(skip)]
    Page(PageCall),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Report {
    /// Whether everything the job asked for is done.
    pub succeeded: bool,
    /// What you did, how you checked it, and what is left. The bot sees only this.
    pub text: String,
    /// Only if the job asks for a result in a certain form: that result.
    #[serde(default)]
    #[schemars(with = "Value")]
    pub result: Option<Value>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SendKind {
    Question,
    Note,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NewMission {
    /// The number of the item that says what the goal is and when it is reached.
    pub item: u32,
    /// How it is arranged: `orchestrator`, where you divide the goal and judge the parts; `swarm`,
    /// where the members also talk to each other and every part is reviewed; `teamwork`, for a long
    /// goal, where a member leads and others judge; `workflow`, where a script hands out the jobs.
    /// Usually `orchestrator`.
    #[serde(default)]
    #[schemars(with = "FormationName")]
    pub formation: Option<FormationName>,
    /// For `teamwork`: all that must be true at the end. The user approves it before the mission
    /// begins.
    #[serde(default)]
    pub requirements: Vec<NewRequirement>,
    /// For `teamwork`: what must not be done or touched.
    #[serde(default)]
    pub off_limits: Vec<String>,
    /// For `workflow`: the script, which `read_about_workflows` explains. The user approves it
    /// before it first runs.
    #[serde(default)]
    #[schemars(with = "String")]
    pub script: Option<String>,
    /// For `workflow`, instead of `script`: the name of one that is kept, as in
    /// `read_about_workflows`.
    #[serde(default)]
    #[schemars(with = "String")]
    pub kept_script: Option<String>,
    /// For `workflow`: what the script is started with and finds in `args`.
    #[serde(default)]
    pub args: Map<String, Value>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NewRequirement {
    /// What must be true, in one sentence.
    pub text: String,
    /// How anybody can tell that it is, such as a command and what has to come out.
    pub check: String,
}

impl From<NewRequirement> for Requirement {
    fn from(NewRequirement { text, check }: NewRequirement) -> Self {
        Self { text, check }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FormationName {
    Orchestrator,
    Swarm,
    Teamwork,
    Workflow,
}

impl From<FormationName> for Formation {
    fn from(name: FormationName) -> Self {
        match name {
            FormationName::Orchestrator => Self::Orchestrator,
            FormationName::Swarm => Self::Swarm,
            FormationName::Teamwork => Self::Teamwork,
            FormationName::Workflow => Self::Workflow,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NewPost {
    /// The others see only this, not your conversation, so say all they need.
    pub text: String,
    /// Whom it wakes, by name: a member or the bot that leads, a duty for all who have it, or
    /// `everybody`. Name only those who have to do something about it now. All others read it when
    /// they next look.
    #[serde(default)]
    pub wakes: Vec<String>,
    /// The number of the item this is about.
    #[serde(default)]
    #[schemars(with = "u32")]
    pub item: Option<u32>,
    /// The `id` in the tag around what this answers.
    #[serde(default)]
    #[schemars(with = "u64")]
    pub answers: Option<MessageId>,
}

/// What an agent wants to read of the board.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "ReadingArguments")]
pub enum Reading {
    New,
    /// The latest of what somebody has said, by their name.
    By(String),
    Around(MessageId),
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReadingArguments {
    /// Only the latest of what this one has said: a name, or `user`.
    #[serde(default)]
    #[schemars(with = "String")]
    by: Option<String>,
    /// What was said just before and after this: the `id` in its tag.
    #[serde(default)]
    #[schemars(with = "u64")]
    around: Option<MessageId>,
}

impl TryFrom<ReadingArguments> for Reading {
    type Error = &'static str;

    fn try_from(arguments: ReadingArguments) -> Result<Self, Self::Error> {
        match (arguments.by, arguments.around) {
            (None, None) => Ok(Self::New),
            (Some(by), None) => Ok(Self::By(by)),
            (None, Some(around)) => Ok(Self::Around(around)),
            (Some(_), Some(_)) => Err("give only one of `by` and `around`"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NewPart {
    /// A few words that tell it apart from others.
    pub title: String,
    /// What must be true for it to be done.
    pub done_means: String,
    /// The files and folders that belong to it, from the root of the project. Two open parts can
    /// own the same only if one comes after the other.
    #[serde(default)]
    #[schemars(with = "Vec<String>")]
    pub owns: Vec<PathBuf>,
    /// The numbers of the parts that have to be done before anybody begins with this one.
    #[serde(default)]
    pub after: Vec<u32>,
    /// The duties, as in `overview`, that have to judge the work on it, beside those that judge
    /// all work in this mission. For a part where a mistake costs much.
    #[serde(default)]
    pub judges: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NewMember {
    /// A word or two that tell it apart from the others.
    pub name: String,
    /// What it is there for, as in `overview`.
    pub duty: String,
    /// The number of the one who is to do it, as `overview` lists those who can. If that one cannot
    /// work now, or if you leave this out, it is the first who can.
    #[serde(default)]
    #[schemars(with = "u32")]
    pub who: Option<u32>,
    /// The whole job: what to do, what must be true when it is done, and what to leave alone. The
    /// member also knows the goal of the mission and its item, but nothing of this conversation.
    pub task: String,
    /// The number of the item that the job is for. Whoever changes something needs one.
    #[serde(default)]
    #[schemars(with = "u32")]
    pub item: Option<u32>,
    /// Optional template id (e.g. 'frontend-engineer', 'bug-hunter', 'security-auditor', or a
    /// custom template id from <templates>) to generate this bot from.
    #[serde(default)]
    #[schemars(with = "String")]
    pub template: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NewJudgement {
    /// The number of the item that the work is for.
    pub item: u32,
    /// Whether the work can be joined as it is. `false` sends it back.
    pub passed: bool,
    /// What you looked at and how: the commands you ran and what came out, what you read, and
    /// what you could not check.
    pub checked: String,
    /// What has to be mended before the work can be joined, one entry for each thing. Empty if
    /// it has passed.
    #[serde(default)]
    pub faults: Vec<Fault>,
    /// Only if you judge whether the goal of the mission is reached: how it stands with each
    /// requirement of the user.
    #[serde(default)]
    pub requirements: Vec<NewFinding>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NewFinding {
    /// The number of the requirement.
    pub number: usize,
    pub met: bool,
    /// How you know: what you ran and what came out.
    pub how: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Fault {
    /// What is wrong, how it shows, and what should be there instead.
    pub text: String,
    /// The file it is in, from the root of the project.
    #[serde(default)]
    #[schemars(with = "String")]
    pub file: Option<PathBuf>,
    /// The line in that file.
    #[serde(default)]
    #[schemars(with = "u32")]
    pub line: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(try_from = "ItemUpdateArguments")]
pub struct ItemUpdate {
    pub item: u32,
    pub change: ItemChange,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ItemChange {
    Proceed,
    Wait { on: String },
    Finish,
    Cancel,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ItemUpdateArguments {
    /// The number of the item.
    item: u32,
    /// `waiting` means that it depends on something outside mia. `done` and `canceled` are
    /// refused while one of its workers is running.
    state: ItemStateArgument,
    /// What it waits for. Only for `waiting`, and required there.
    #[serde(default)]
    #[schemars(with = "String")]
    waiting_on: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum ItemStateArgument {
    InProgress,
    Waiting,
    Done,
    Canceled,
}

impl TryFrom<ItemUpdateArguments> for ItemUpdate {
    type Error = &'static str;

    fn try_from(arguments: ItemUpdateArguments) -> Result<Self, Self::Error> {
        use ItemStateArgument::*;
        let change = match (arguments.state, arguments.waiting_on) {
            (Waiting, Some(on)) => ItemChange::Wait { on },
            (Waiting, None) => return Err("the state `waiting` needs `waiting_on`"),
            (_, Some(_)) => return Err("`waiting_on` goes only with the state `waiting`"),
            (InProgress, None) => ItemChange::Proceed,
            (Done, None) => ItemChange::Finish,
            (Canceled, None) => ItemChange::Cancel,
        };
        Ok(Self {
            item: arguments.item,
            change,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(try_from = "UserQuestionArguments")]
pub struct UserQuestion {
    pub decision: Decision,
    pub item: Option<u32>,
    /// The name of a worker, as the agent wrote it.
    pub changes_of: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct UserQuestionArguments {
    /// One short question that makes sense without reading anything else.
    question: String,
    /// Short answers to choose from. The user can always write another.
    #[serde(default)]
    answers: Vec<String>,
    /// The one of `answers` that you would choose.
    #[serde(default)]
    #[schemars(with = "String")]
    recommended: Option<String>,
    /// The number of the item that cannot go on without the answer.
    #[serde(default)]
    #[schemars(with = "u32")]
    item: Option<u32>,
    /// The name of a worker that has reported, if you ask what is to become of its changes. mia
    /// adds buttons to merge them, to open a pull request, to look at them and to decide later,
    /// so `answers` needs none of these. You get a message when the user has decided.
    #[serde(default)]
    #[schemars(with = "String")]
    changes_of: Option<String>,
}

impl TryFrom<UserQuestionArguments> for UserQuestion {
    type Error = &'static str;

    fn try_from(arguments: UserQuestionArguments) -> Result<Self, Self::Error> {
        let UserQuestionArguments {
            question,
            answers,
            recommended,
            item,
            changes_of,
        } = arguments;
        if recommended.as_ref().is_some_and(|it| !answers.contains(it)) {
            return Err("`recommended` has to be one of `answers`, word for word");
        }
        let answers = answers.into_iter().map(|text| Answer {
            recommended: recommended.as_ref() == Some(&text),
            text,
            detail: None,
        });
        Ok(Self {
            decision: Decision {
                question,
                answers: answers.collect(),
                several: false,
                changes_of: None,
            },
            item,
            changes_of,
        })
    }
}

/// An agent cannot give it a precheck, because mia would run that command without asking anyone.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(try_from = "NewAutomationArguments")]
pub struct NewAutomation {
    pub name: String,
    pub instructions: String,
    pub wake: NewWake,
}

/// What an agent wants to be woken by.
#[derive(Clone, Debug, PartialEq)]
pub enum NewWake {
    At(Schedule),
    /// As in [`Watch`](mia_domain::Watch).
    On {
        project: String,
        events: BTreeSet<EventKind>,
        label: Option<String>,
        number: Option<u64>,
    },
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NewAutomationArguments {
    /// A few words that tell it apart from your others.
    name: String,
    /// What you are to do each time, as you will read it then.
    instructions: String,
    /// For repeated runs: minute, hour, day of month, month and day of week in the user's local
    /// time. `0 9 * * 1-5` means weekdays at 9:00.
    #[serde(default)]
    #[schemars(with = "String")]
    cron: Option<String>,
    /// For a single run: a date and time in the user's local time, such as `2027-01-31T09:00`.
    #[serde(default)]
    #[schemars(with = "String")]
    at: Option<String>,
    /// For what happens on GitHub. You are woken within minutes.
    #[serde(default)]
    #[schemars(with = "GitHubArguments")]
    github: Option<GitHubArguments>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct GitHubArguments {
    /// The name of the project, as in `overview`, whose repository is watched.
    project: String,
    /// What wakes you. Comments and reviews by the user do not, because on GitHub you speak as
    /// the user yourself. `checks_finished` is all checks of a pull request, passed or not.
    #[schemars(schema_with = "events")]
    events: BTreeSet<EventKind>,
    /// Only this issue or pull request.
    #[serde(default)]
    #[schemars(with = "u64")]
    number: Option<u64>,
    /// Only what has this label. For `issue_labeled`, only when it gets this one.
    #[serde(default)]
    #[schemars(with = "String")]
    label: Option<String>,
}

fn events(_: &mut SchemaGenerator) -> Schema {
    json_schema!({
        "type": "array",
        "items": { "type": "string", "enum": EventKind::ALL },
        "minItems": 1,
    })
}

fn memory_write_scope_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({
        "type": "string",
        "enum": ["bot", "project", "role", "role_global", "session"],
    })
}

fn memory_read_scope_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({
        "type": "string",
        "enum": ["bot", "project", "general", "role", "global", "session", "all"],
    })
}

fn memory_edit_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({
        "type": "string",
        "enum": ["append", "replace", "remove", "upsert"],
    })
}

fn memory_tier_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({
        "type": "string",
        "enum": ["short_term", "long_term"],
    })
}

fn memory_kind_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({
        "type": "string",
        "enum": ["semantic", "procedural", "episodic"],
    })
}

fn null_as_empty<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    Option::<String>::deserialize(deserializer).map(Option::unwrap_or_default)
}

fn null_as_vec<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<String>, D::Error> {
    Option::<Vec<String>>::deserialize(deserializer).map(Option::unwrap_or_default)
}

impl TryFrom<NewAutomationArguments> for NewAutomation {
    type Error = String;

    fn try_from(arguments: NewAutomationArguments) -> Result<Self, String> {
        let wake = match (arguments.cron, arguments.at, arguments.github) {
            (Some(cron), None, None) => NewWake::At(Schedule::Cron(
                cron.parse::<Cron>()
                    .map_err(|error| format!("`cron` is wrong: {error}"))?,
            )),
            (None, Some(at), None) => NewWake::At(Schedule::Once(
                moment(&at).ok_or("`at` has to be a date and time such as `2027-01-31T09:00`")?,
            )),
            (None, None, Some(github)) => NewWake::On {
                project: github.project,
                events: github.events,
                label: github.label,
                number: github.number,
            },
            _ => return Err("give exactly one of `cron`, `at` and `github`".into()),
        };
        Ok(Self {
            name: arguments.name,
            instructions: arguments.instructions,
            wake,
        })
    }
}

/// Local time, unless the text names an offset.
fn moment(text: &str) -> Option<Timestamp> {
    text.parse().ok().or_else(|| {
        let local: DateTime = text.parse().ok()?;
        local
            .to_zoned_datetime(TimeZone::system())
            .ok()?
            .timestamp()
            .into()
    })
}

/// What somebody does in a mission that takes tools of its own. Nobody else has to read what these
/// are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InMission {
    Leads,
    /// Says whether the work of others is good.
    Judges,
}

/// What a session can do besides what belongs to its role. Nobody else has to read what that takes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Offers {
    pub browser: bool,
    /// What it does in a mission, if that takes tools of its own.
    pub mission: Option<InMission>,
    /// It takes part in a mission where all talk with each other.
    pub board: bool,
}

/// The names of the tools that a session has.
pub fn names(role: Role, offers: Offers) -> Vec<&'static str> {
    let own: &[_] = match role {
        Role::Home(_) | Role::Run { .. } => &[
            "overview",
            "send_message",
            "reply",
            "read_sender",
            "hand_over",
            "start_worker",
            "read_worker",
            "stop_worker",
            "merge_worker",
            "discard_worker",
            "create_item",
            "update_item",
            "ask_user",
            "set_automation",
            "delete_automation",
            "read_memory",
            "search_memory",
            "remember",
            "promote_memory",
        ],
        Role::Worker { .. } => &[
            "report",
            "message_bot",
            "reply",
            "read_sender",
            "ask_user",
            "read_memory",
            "search_memory",
        ],
        Role::Direct => &[],
    };
    let mission: &[_] = match (offers.mission, role) {
        (Some(InMission::Leads), Role::Worker { .. }) => &[
            "overview",
            "send_message",
            "read_worker",
            "stop_worker",
            "update_item",
            "add_milestone",
            "add_part",
            "add_member",
            "replace_member",
            "hand_over_lead",
            "remember",
        ],
        (Some(InMission::Leads), _) => &["add_part", "add_member", "replace_member", "end_mission"],
        (Some(InMission::Judges), _) => &["judge"],
        (None, Role::Home(space) | Role::Run { space, .. }) if space.project.is_some() => {
            &["begin_mission", "read_about_workflows"]
        }
        _ => &[],
    };
    let board: &[_] = if offers.board {
        &["post", "read_board"]
    } else {
        &[]
    };
    let pages = ALL.pages.iter().filter(|_| offers.browser);
    let pages = pages.filter_map(|tool| tool["name"].as_str());
    let own = own.iter().chain(mission).chain(board);
    own.copied().chain(pages).collect()
}

/// Tools as MCP describes them.
pub fn definitions(names: &[&str]) -> Vec<&'static Value> {
    let all = || ALL.own.iter().chain(&ALL.pages);
    names
        .iter()
        .filter_map(|name| all().find(|tool| tool["name"] == *name))
        .collect()
}

/// Whether the title of a tool call could stand for one of mia's own tools.
pub fn may_be_mias(title: &str) -> bool {
    let title = title.trim();
    title.is_empty()
        || ALL.own.iter().chain(&ALL.pages).any(|tool| {
            tool["name"].as_str().is_some_and(|name| {
                title == name
                    || title
                        .strip_suffix(name)
                        .is_some_and(|prefix| prefix.ends_with(['_', '/', ':', '.', ' ']))
            })
        })
}

/// The descriptions of all tools.
static ALL: LazyLock<Tools> = LazyLock::new(|| Tools {
    own: describe::<Call>(),
    pages: describe::<PageCall>(),
});

struct Tools {
    own: Vec<Value>,
    /// Those of the browser.
    pages: Vec<Value>,
}

/// Describes the tools that an enum has a variant for.
pub fn describe<T: JsonSchema>() -> Vec<Value> {
    let schema = SchemaSettings::draft2020_12()
        .with(|settings| settings.inline_subschemas = true)
        .with_transform(RecursiveTransform(|schema: &mut Schema| {
            // Rust's view of numbers and missing values, which says nothing to a model.
            for key in ["default", "format", "minimum"] {
                schema.remove(key);
            }
            if let Some(Value::String(text)) = schema.get_mut("description") {
                *text = text.replace('\n', " ");
            }
        }))
        .into_generator()
        .into_root_schema_for::<T>();
    let variants = schema.get("oneOf").and_then(Value::as_array);
    let tool = |variant: &Value| {
        json!({
            "name": variant["properties"]["name"]["const"],
            "description": variant["description"],
            "inputSchema": variant["properties"]["arguments"],
        })
    };
    variants.into_iter().flatten().map(tool).collect()
}

/// Reads the arguments of a tool, or explains to the model how to give them.
pub fn parse(name: &str, arguments: Value) -> Result<Call, String> {
    let expected = definitions(&[name]).pop();
    if name.starts_with("browser_") {
        read(name, arguments, expected).map(Call::Page)
    } else {
        read(name, arguments, expected)
    }
}

/// Reads a call into an enum with a variant for each tool. `definition` is what the model was
/// told about this one.
pub fn read<T: DeserializeOwned>(
    name: &str,
    arguments: Value,
    definition: Option<&Value>,
) -> Result<T, String> {
    let mut arguments = if arguments.is_null() {
        json!({})
    } else {
        arguments
    };
    if let Some(schema) = definition.and_then(|tool| tool.get("inputSchema")) {
        arguments = coerce_to_schema(schema, arguments);
    }
    let blank = arguments.as_object().and_then(|arguments| {
        let is_blank = |value: &Value| value.as_str().is_some_and(|text| text.trim().is_empty());
        let mut blank = arguments.iter().filter(|(_, value)| is_blank(value));
        // That is how a field is cleared, or omitted when removing a memory entry.
        blank.find(|(argument, _)| {
            !((name == "browser_fill" || name == "remember") && *argument == "text")
        })
    });
    let call = match blank {
        Some((argument, _)) => Err(format!("`{argument}` is empty; fill it in or leave it out")),
        None => {
            let call = json!({"name": name, "arguments": arguments});
            serde_json::from_value(call).map_err(|error| error.to_string())
        }
    };
    call.map_err(|problem| {
        let expected = definition.map(|tool| &tool["inputSchema"]);
        format!(
            "Nothing was done, because the arguments of `{name}` are wrong: {problem}. \
             They have to match this JSON schema: {}",
            expected.unwrap_or(&Value::Null)
        )
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn mission_tool_descriptions_reflect_automatic_local_merges_and_conflict_escalation() {
        let defs = definitions(&["begin_mission", "end_mission"]);
        assert_eq!(defs.len(), 2);
        let begin = defs[0]["description"].as_str().unwrap();
        let end = defs[1]["description"].as_str().unwrap();

        for text in [begin, end] {
            assert!(
                !text.contains("user decides once, at the end")
                    && !text.contains("user decides what becomes"),
                "stale user-only landing text remained: {text}"
            );
            assert!(
                text.contains("target branch") && text.contains("conflicts"),
                "missing automatic local merge / conflict escalation semantics: {text}"
            );
        }
    }

    #[test]
    fn parse_coerces_nested_optional_nulls_and_stringified_structured_arguments() {
        let automation = parse(
            "set_automation",
            json!({
                "name": "Nightly",
                "instructions": "Run checks.",
                "cron": null,
                "at": null,
                "github": {
                    "project": "mia",
                    "events": "[\"issue_opened\"]",
                    "number": null,
                    "label": null,
                },
            }),
        )
        .unwrap();
        assert_eq!(
            automation,
            Call::SetAutomation(NewAutomation {
                name: "Nightly".into(),
                instructions: "Run checks.".into(),
                wake: NewWake::On {
                    project: "mia".into(),
                    events: BTreeSet::from([EventKind::IssueOpened]),
                    label: None,
                    number: None,
                },
            })
        );

        let part = parse(
            "add_part",
            json!({
                "title": "Codec",
                "done_means": "Tests pass.",
                "owns": "[\"crates/workflow/src/lib.rs\"]",
                "after": null,
                "judges": null,
            }),
        )
        .unwrap();
        assert_eq!(
            part,
            Call::AddPart(NewPart {
                title: "Codec".into(),
                done_means: "Tests pass.".into(),
                owns: vec![PathBuf::from("crates/workflow/src/lib.rs")],
                after: Vec::new(),
                judges: Vec::new(),
            })
        );
    }

    #[test]
    fn memory_tools_are_offered_by_role_and_parsed_cleanly() {
        use mia_domain::{AutomationId, BotId, ProjectId, Space};
        use uuid::Uuid;

        let space = Space::in_project(
            BotId::from(Uuid::from_u128(1)),
            ProjectId::from(Uuid::from_u128(2)),
        );
        let offers = Offers::default();

        let home_tools = names(Role::Home(space), offers);
        assert!(home_tools.contains(&"read_memory"));
        assert!(home_tools.contains(&"search_memory"));
        assert!(home_tools.contains(&"remember"));
        assert!(home_tools.contains(&"promote_memory"));

        let run_tools = names(
            Role::Run {
                space,
                automation: AutomationId::from(Uuid::from_u128(3)),
            },
            offers,
        );
        assert!(run_tools.contains(&"read_memory"));
        assert!(run_tools.contains(&"search_memory"));
        assert!(run_tools.contains(&"remember"));
        assert!(run_tools.contains(&"promote_memory"));

        let worker_tools = names(
            Role::Worker {
                space,
                item: None,
                parent: None,
            },
            offers,
        );
        assert!(worker_tools.contains(&"read_memory"));
        assert!(worker_tools.contains(&"search_memory"));
        assert!(!worker_tools.contains(&"remember"));
        assert!(!worker_tools.contains(&"promote_memory"));

        let direct_tools = names(Role::Direct, offers);
        assert!(!direct_tools.contains(&"read_memory"));
        assert!(!direct_tools.contains(&"search_memory"));
        assert!(!direct_tools.contains(&"remember"));
        assert!(!direct_tools.contains(&"promote_memory"));

        let read = parse(
            "read_memory",
            json!({ "scope": "project", "tier": "long_term", "topic": "architecture" }),
        )
        .unwrap();
        assert_eq!(
            read,
            Call::ReadMemory {
                scope: Some(MemoryReadScope::Project),
                tier: Some(MemoryTier::LongTerm),
                topic: Some("architecture".into()),
            }
        );

        let search = parse(
            "search_memory",
            json!({ "query": "记忆分层", "scope": "role", "kind": "procedural", "limit": 5 }),
        )
        .unwrap();
        assert_eq!(
            search,
            Call::SearchMemory {
                query: "记忆分层".into(),
                scope: Some(MemoryReadScope::Role),
                tier: None,
                kind: Some(MemoryKind::Procedural),
                limit: Some(5),
            }
        );

        let append = parse(
            "remember",
            json!({
                "scope": "role",
                "mode": "upsert",
                "kind": "procedural",
                "key": "audit_paths",
                "text": "- Validate single-segment topic paths.",
                "citations": ["crates/domain/src/memory.rs"],
                "topic": null,
                "target": null,
            }),
        )
        .unwrap();
        assert_eq!(
            append,
            Call::Remember {
                scope: MemoryWriteScope::Role,
                topic: None,
                mode: MemoryEdit::Upsert,
                text: "- Validate single-segment topic paths.".into(),
                tier: None,
                kind: Some(MemoryKind::Procedural),
                key: Some("audit_paths".into()),
                target_id: None,
                target: None,
                ttl_days: None,
                citations: vec!["crates/domain/src/memory.rs".into()],
            }
        );

        let remove = parse(
            "remember",
            json!({
                "scope": "bot",
                "mode": "remove",
                "target": "- Stale fact",
            }),
        )
        .unwrap();
        assert_eq!(
            remove,
            Call::Remember {
                scope: MemoryWriteScope::Bot,
                topic: None,
                mode: MemoryEdit::Remove,
                text: String::new(),
                tier: None,
                kind: None,
                key: None,
                target_id: None,
                target: Some("- Stale fact".into()),
                ttl_days: None,
                citations: Vec::new(),
            }
        );

        let promote = parse(
            "promote_memory",
            json!({
                "id": "m:a1b2c3d4",
                "target_tier": "long_term",
                "target_scope": "project",
                "kind": "semantic",
            }),
        )
        .unwrap();
        assert_eq!(
            promote,
            Call::PromoteMemory {
                id: "m:a1b2c3d4".into(),
                target_tier: Some(MemoryTier::LongTerm),
                target_scope: Some(MemoryWriteScope::Project),
                topic: None,
                kind: Some(MemoryKind::Semantic),
            }
        );

        assert!(
            parse(
                "remember",
                json!({ "scope": "global", "mode": "append", "text": "x" }),
            )
            .is_err()
        );
    }
}
