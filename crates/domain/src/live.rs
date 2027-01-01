use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::{Entry, InputId, Inquiry, InquiryId, Passage, PermissionMode, Signal, ToolCall};

/// What a running agent tells mia, in the order in which it happens.
#[derive(Clone, Debug, PartialEq)]
pub enum Update {
    Signal(Signal),
    /// The agent's name for the conversation, by which it can be resumed from now on. It can
    /// change while the program runs, because some agents let the user begin a new conversation.
    NativeId(String),
    /// The agent has begun to work on what it was sent under this id.
    Taken(InputId),
    /// The user has changed what the agent may do, in the agent's own interface.
    Permission(PermissionMode),
    /// Something for the transcript.
    Entry(Entry),
    /// More of what the agent is writing. The entry that follows holds all of it.
    Writing(Passage),
    /// A tool is at work. This replaces what was said before about the same call. An agent may only
    /// tell of a quick one when it is over.
    Running(Running),
    Asking(Inquiry),
    /// The agent no longer needs an answer.
    Withdrawn(InquiryId),
    /// The steps the agent says its work has. They replace those it named before.
    Steps(Vec<Step>),
    /// The model could not be reached. What the agent was writing is void.
    Retrying(Retry),
    Context(Context),
    /// What the user can have the agent do by a prefix and a name. They replace those it offered
    /// before.
    Commands(Vec<AgentCommand>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Running {
    pub call: ToolCall,
    /// What the tool has given back so far.
    pub output: String,
}

/// A part of its work, as the agent itself has divided it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    /// What there is to do, in the agent's words.
    pub text: String,
    pub state: StepState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StepState {
    Ahead,
    /// The agent is at it.
    Now,
    Done,
}

/// The agent is about to ask its model once more.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Retry {
    /// What went wrong, in the agent's words.
    pub reason: String,
    pub attempt: u32,
    /// The attempt after which the agent gives up.
    pub last: Option<u32>,
    /// How long it waits before that, if it says so.
    pub delay: Option<Duration>,
}

/// What an agent does when the user writes this name behind its prefix. It comes with the agent, or
/// from the project or the user.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentCommand {
    #[serde(default)]
    pub prefix: Prefix,
    pub name: String,
    /// What it is for, in the words of whoever has written it. Empty if they have not said.
    pub description: String,
    /// What can be written after the name.
    pub hint: Option<String>,
    #[serde(default)]
    pub built_in: Option<BuiltIn>,
}

/// What a command does that is built into the agent's own interface, where somebody else has to do
/// it for the chat. Mia says what it is for, in the user's language.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BuiltIn {
    /// The agent replaces the conversation so far by a summary, to make room.
    Compact,
    /// The agent looks for mistakes in what has changed.
    Review,
    /// The agent writes down for itself how to work in the project.
    Init,
    /// The agent goes on until it has reached something.
    Goal,
    /// The user chooses the model and its options.
    Model,
    /// The user begins another conversation.
    NewSession,
    /// The user sees what has changed.
    Changes,
}

impl BuiltIn {
    /// Whether there is a place for it in mia, and nothing for the agent to do.
    pub const fn is_mias(self) -> bool {
        matches!(self, Self::Model | Self::NewSession | Self::Changes)
    }
}

/// What stands before the name of something that an agent knows. Each agent has its own habits,
/// and the user writes as in the agent's own interface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Prefix {
    /// Only where the words begin.
    #[default]
    Slash,
    /// Anywhere.
    Dollar,
    /// Anywhere, as before a file.
    At,
}

impl Prefix {
    pub const fn char(self) -> char {
        match self {
            Self::Slash => '/',
            Self::Dollar => '$',
            Self::At => '@',
        }
    }

    /// How a name is written behind it. One with blanks in it stands in quotation marks.
    pub fn before(self, name: &str) -> String {
        let prefix = self.char();
        match name.contains(char::is_whitespace) {
            true => format!("{prefix}\"{name}\""),
            false => format!("{prefix}{name}"),
        }
    }

    /// The names behind it wherever it begins a word, without the mark that ends a sentence.
    pub fn names_in(self, words: &str) -> Vec<&str> {
        let is_end = |char: char| ".,;:!?)，。；：！？）、".contains(char);
        let begins = words.match_indices(self.char()).filter(|(at, prefix)| {
            let before = words[..*at].chars().next_back();
            !before.is_some_and(|it| it.is_ascii_alphanumeric() || it == '_' || prefix.contains(it))
        });
        let names = begins.filter_map(|(at, prefix)| {
            let name = &words[at + prefix.len()..];
            match name.strip_prefix('"') {
                Some(name) => name.split_once('"').map(|(name, _)| name),
                None => Some(
                    name.split(char::is_whitespace)
                        .next()?
                        .trim_end_matches(is_end),
                ),
            }
        });
        names.filter(|name| !name.is_empty()).collect()
    }
}

impl AgentCommand {
    /// One that is built into the agent's own interface.
    pub fn built_in(name: &str, built_in: BuiltIn) -> Self {
        Self {
            prefix: Prefix::Slash,
            name: name.into(),
            description: String::new(),
            hint: None,
            built_in: Some(built_in),
        }
    }

    /// What the user writes for it.
    pub fn written(&self) -> String {
        self.prefix.before(&self.name)
    }

    /// The name behind a slash in what the user says, and what follows it. `None` if these words
    /// cannot be meant for a command.
    pub fn read(words: &str) -> Option<(&str, &str)> {
        let words = words.strip_prefix('/')?;
        let (name, rest) = words.split_once(char::is_whitespace).unwrap_or((words, ""));
        (!name.is_empty() && !name.contains('/')).then_some((name, rest))
    }
}

/// How full the model's memory of the conversation is, in tokens.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Context {
    /// The model that answered last, by its full name.
    pub model: String,
    pub used: u64,
    pub window: Option<u64>,
}

impl Context {
    /// Whether it is time to have somebody else go on, as far as the agent says how much there is
    /// room for.
    pub fn is_nearly_full(&self) -> bool {
        self.window
            .is_some_and(|window| self.used >= window / 4 * 3)
    }
}

/// What is going on in a session at this moment. It is shown below the transcript, and never
/// stored.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Live {
    pub writing: Option<Passage>,
    pub running: Vec<Running>,
    /// What the user has to answer, oldest first.
    pub inquiries: Vec<Inquiry>,
    pub retrying: Option<Retry>,
    /// The steps of the present turn. Empty if the agent has not named any.
    pub steps: Vec<Step>,
    pub context: Option<Context>,
    pub commands: Vec<AgentCommand>,
}

/// What an agent is doing right now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Activity<'a> {
    Thinking,
    Writing,
    /// The tool that began last, if several are at work.
    Using(&'a ToolCall),
}

impl Live {
    /// `None` if the agent does not say what it is doing.
    pub fn activity(&self) -> Option<Activity<'_>> {
        let tool = self.running.last();
        let tool = tool.map(|running| Activity::Using(&running.call));
        tool.or_else(|| {
            self.writing.as_ref().map(|passage| match passage {
                Passage::Reasoning(_) => Activity::Thinking,
                Passage::Text(_) => Activity::Writing,
            })
        })
    }

    pub fn apply(&mut self, update: &Update) {
        match update {
            Update::Writing(more) => {
                self.retrying = None;
                match (&mut self.writing, more) {
                    (Some(Passage::Text(text)), Passage::Text(more))
                    | (Some(Passage::Reasoning(text)), Passage::Reasoning(more)) => {
                        text.push_str(more);
                    }
                    (writing, more) => *writing = Some(more.clone()),
                }
            }
            Update::Running(running) => {
                self.retrying = None;
                let known = self
                    .running
                    .iter_mut()
                    .find(|known| known.call.id == running.call.id);
                match known {
                    Some(known) => known.clone_from(running),
                    None => self.running.push(running.clone()),
                }
            }
            Update::Asking(inquiry) => self.inquiries.push(inquiry.clone()),
            Update::Withdrawn(id) => self.close(id),
            Update::Retrying(retry) => {
                self.writing = None;
                self.retrying = Some(retry.clone());
            }
            Update::Steps(steps) => self.steps.clone_from(steps),
            Update::Context(context) => self.context = Some(context.clone()),
            Update::Commands(commands) => self.commands.clone_from(commands),
            Update::Entry(entry) => match entry {
                Entry::Passage(_) => {
                    self.writing = None;
                    self.retrying = None;
                }
                Entry::Tool { call, .. } => {
                    self.running.retain(|running| running.call.id != call.id);
                }
                Entry::Answered { inquiry, .. } => self.close(&inquiry.id),
                Entry::Ended { .. } => self.end(),
                Entry::User(_)
                | Entry::Messages(_)
                | Entry::Woken { .. }
                | Entry::Act(_)
                | Entry::Notice(_) => {}
            },
            Update::Signal(Signal::Exited) => self.end(),
            Update::Signal(_) | Update::NativeId(_) | Update::Taken(_) | Update::Permission(_) => {}
        }
    }

    fn close(&mut self, id: &InquiryId) {
        self.inquiries.retain(|inquiry| inquiry.id != *id);
    }

    fn end(&mut self) {
        *self = Self {
            context: self.context.take(),
            commands: std::mem::take(&mut self.commands),
            ..Self::default()
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Outcome, Response, Subject, ToolEnd, ToolKind};

    fn text(text: &str) -> Passage {
        Passage::Text(text.into())
    }

    fn running(id: &str, output: &str) -> Running {
        let call = ToolCall {
            id: id.into(),
            kind: ToolKind::Run,
            title: "cargo test".into(),
            input: String::new(),
            changes: Vec::new(),
        };
        Running {
            call,
            output: output.into(),
        }
    }

    fn inquiry(id: &str) -> Inquiry {
        Inquiry {
            id: InquiryId(id.into()),
            subject: Subject::Decisions(Vec::new()),
        }
    }

    fn retry() -> Retry {
        Retry {
            reason: "429".into(),
            attempt: 1,
            last: None,
            delay: Some(Duration::from_secs(1)),
        }
    }

    fn after(updates: &[Update]) -> Live {
        let mut live = Live::default();
        updates.iter().for_each(|update| live.apply(update));
        live
    }

    #[test]
    fn a_passage_grows_until_its_entry_takes_over() {
        use Update::*;
        let begun = [Writing(text("Al")), Writing(text("most."))];
        assert_eq!(after(&begun).writing, Some(text("Almost.")));

        let [first, second] = begun;
        let entry = Entry(crate::Entry::Passage(text("Almost.")));
        assert_eq!(after(&[first, second, entry]), Live::default());
    }

    #[test]
    fn a_retry_voids_what_was_written_and_is_over_once_the_agent_writes_again() {
        let written = Update::Writing(text("Half a sen"));
        let mut live = after(&[written.clone(), Update::Retrying(retry())]);
        assert_eq!((&live.writing, &live.retrying), (&None, &Some(retry())));

        live.apply(&written);
        assert_eq!(live.retrying, None);
        assert_eq!(live.writing, Some(text("Half a sen")));
    }

    #[test]
    fn calls_side_by_side_are_told_apart() {
        let mut live = after(&[
            Update::Running(running("a", "")),
            Update::Running(running("b", "")),
            Update::Running(running("a", "ok")),
        ]);
        assert_eq!(live.running, [running("a", "ok"), running("b", "")]);

        live.apply(&Update::Entry(Entry::Tool {
            call: running("a", "").call,
            end: ToolEnd::Succeeded,
            output: "ok".into(),
        }));
        assert_eq!(live.running, [running("b", "")]);
    }

    #[test]
    fn what_an_agent_does_is_what_it_said_last() {
        assert_eq!(after(&[]).activity(), None);
        let thought = Update::Writing(Passage::Reasoning("Hm".into()));
        assert_eq!(after(&[thought]).activity(), Some(Activity::Thinking));
        let written = Update::Writing(text("Hello"));
        assert_eq!(after(&[written]).activity(), Some(Activity::Writing));
        let live = after(&[
            Update::Running(running("a", "")),
            Update::Running(running("b", "")),
            Update::Running(running("a", "more")),
        ]);
        let expected = running("b", "").call;
        assert_eq!(live.activity(), Some(Activity::Using(&expected)));
    }

    fn step(text: &str, state: StepState) -> Step {
        Step {
            text: text.into(),
            state,
        }
    }

    #[test]
    fn the_steps_are_those_that_were_named_last() {
        let first = vec![
            step("Read", StepState::Now),
            step("Write", StepState::Ahead),
        ];
        let second = vec![step("Read", StepState::Done), step("Test", StepState::Now)];
        let live = after(&[Update::Steps(first), Update::Steps(second.clone())]);
        assert_eq!(live.steps, second);
    }

    #[test]
    fn an_inquiry_stays_until_it_is_answered_or_withdrawn() {
        let mut live = after(&["a", "b", "c"].map(|id| Update::Asking(inquiry(id))));
        live.apply(&Update::Withdrawn(InquiryId("c".into())));
        live.apply(&Update::Entry(Entry::Answered {
            inquiry: inquiry("a"),
            response: Response::Answers(Vec::new()),
        }));
        assert_eq!(live.inquiries, [inquiry("b")]);
    }

    #[test]
    fn what_the_agent_offers_is_what_it_said_last() {
        let command = |name: &str| AgentCommand {
            prefix: Prefix::Slash,
            name: name.into(),
            description: String::new(),
            hint: None,
            built_in: None,
        };
        let live = after(&[
            Update::Commands(vec![command("tidy"), command("release")]),
            Update::Commands(vec![command("release")]),
        ]);
        assert_eq!(live.commands, [command("release")]);
    }

    #[test]
    fn words_run_a_command_if_they_begin_with_a_slash_and_its_name() {
        let read = AgentCommand::read;
        assert_eq!(read("/release"), Some(("release", "")));
        assert_eq!(read("/release 1.2 today"), Some(("release", "1.2 today")));
        assert_eq!(
            read("/skill:tidy\nonly tests"),
            Some(("skill:tidy", "only tests"))
        );
        for prose in ["Run /release", "/ release", "/", "", "/usr/bin is full"] {
            assert_eq!(read(prose), None, "{prose}");
        }
    }

    #[test]
    fn a_name_is_found_behind_its_sign_wherever_that_begins_a_word() {
        for (words, names) in [
            ("$release It is 1.2", vec!["release"]),
            ("Use $tidy, then $release.", vec!["tidy", "release"]),
            ("It costs 5$ or a$b or $", vec![]),
            ("看$tidy。", vec!["tidy"]),
        ] {
            assert_eq!(Prefix::Dollar.names_in(words), names, "{words}");
        }
        for (words, names) in [
            ("Read @docs/plan.md.", vec!["docs/plan.md"]),
            (
                "Ask @\"Explore (agent)\" about @src/",
                vec!["Explore (agent)", "src/"],
            ),
            ("lin@example.com and @\"open", vec![]),
        ] {
            assert_eq!(Prefix::At.names_in(words), names, "{words}");
        }
    }

    #[test]
    fn a_name_with_blanks_stands_in_quotation_marks() {
        assert_eq!(Prefix::At.before("the cart.md"), "@\"the cart.md\"");
        assert_eq!(Prefix::Dollar.before("release"), "$release");
    }

    #[test]
    fn only_the_context_and_the_commands_outlive_the_turn_and_the_program() {
        let context = Context {
            model: "opus".into(),
            used: 100,
            window: None,
        };
        let commands = vec![AgentCommand {
            prefix: Prefix::Slash,
            name: "release".into(),
            description: "Release a version".into(),
            hint: Some("<version>".into()),
            built_in: None,
        }];
        let ended = Update::Entry(Entry::Ended {
            outcome: Outcome::Interrupted,
            usage: None,
        });
        for end in [ended, Update::Signal(Signal::Exited)] {
            let live = after(&[
                Update::Context(context.clone()),
                Update::Commands(commands.clone()),
                Update::Running(running("a", "")),
                Update::Asking(inquiry("b")),
                Update::Writing(text("Al")),
                Update::Retrying(retry()),
                Update::Steps(vec![step("Read", StepState::Now)]),
                end,
            ]);
            let expected = Live {
                context: Some(context.clone()),
                commands: commands.clone(),
                ..Live::default()
            };
            assert_eq!(live, expected);
        }
    }
}
