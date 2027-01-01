use std::{
    collections::HashSet,
    mem,
    path::{MAIN_SEPARATOR, Path},
    sync::{LazyLock, Mutex, MutexGuard, PoisonError},
};

use mia_domain::{
    AgentId, ChangeKind, Crash, Entry, InputId, Inquiry, InquiryId, Live, Mode, Notice, Outcome,
    Passage, Response, Retry, Running, Signal, Subject, ToolCall, ToolEnd, ToolKind, Update, Usage,
};

use crate::{OpenError, Setup, Updates, catalog::ContextWindows, complaint::in_words};

/// Passes on what an adapter has to say, and puts it into the form that all agents share. An
/// adapter tells what its agent said, as far as the agent said it; whatever follows from that is
/// added here:
///
/// - The passage being written is finished before anything else goes into the transcript, and
///   when the turn ends. Blank ones are left out, and so are empty lines at the beginning.
/// - An inquiry raises its signal. When it is closed, the next open one does, or else the agent
///   is working again, or idle if it asked outside of a turn.
/// - What is still open when a turn ends is closed: inquiries are withdrawn, and tools canceled. If
///   the agent finished the turn all the same, it has left them running on purpose.
/// - A turn that ends has an [`Entry::Ended`], also if the program was killed.
/// - Nothing is said twice in a row, and nothing after [`Signal::Exited`].
/// - A conversation is open only once at any time.
/// - The use of mia's own tools is left out, because mia records what was done. Only a call that
///   failed is told.
/// - A file is named as seen from the folder the agent works in, and one of its project by the
///   project's name. Commands stay as they are, letter by letter.
/// - What a tool printed has plain line endings, and is left out where the call was denied or its
///   file changes say it all.
/// - Why a turn failed is told in words, also if the agent passes on the JSON of a service.
/// - In a terminal, what the agent shows there itself is left out: the transcript, and the work
///   that goes on. Only an [`Entry::Ended`] that tells the usage is passed on.
pub struct Reporter(Mutex<State>);

struct State {
    agent: AgentId,
    mode: Mode,
    conversation: Option<Conversation>,
    updates: Updates,
    /// How the paths of files near to the agent begin, and what stands for that.
    near: Vec<(String, String)>,
    live: Live,
    windows: ContextWindows,
    /// The last one passed on.
    signal: Option<Signal>,
    /// What applies while the agent neither works nor asks. At first it gets ready then.
    idle: Signal,
    /// The transcript does not say yet how the agent's present work ended.
    busy: bool,
}

impl Reporter {
    pub fn new(
        agent: &AgentId,
        mode: Mode,
        setup: &Setup,
        updates: Updates,
    ) -> Result<Self, OpenError> {
        let conversation = setup
            .resume
            .as_deref()
            .map(|id| Conversation::claim(agent, id))
            .transpose()?;
        Ok(Self(Mutex::new(State {
            agent: agent.clone(),
            mode,
            conversation,
            updates,
            near: near(setup),
            live: Live::default(),
            windows: ContextWindows::default(),
            signal: None,
            idle: Signal::Starting,
            busy: false,
        })))
    }

    pub fn tell(&self, update: Update) {
        self.state().tell(update);
    }

    /// What the agent writes next is a passage of its own.
    pub fn finish_passage(&self) {
        self.state().finish_passage();
    }

    /// Closes an inquiry that the user has answered. False if it was not open or does not take
    /// this answer.
    pub fn answer(&self, id: &InquiryId, response: Response) -> bool {
        let mut state = self.state();
        let mut inquiries = state.live.inquiries.iter();
        let Some(inquiry) = inquiries.find(|inquiry| inquiry.id == *id).cloned() else {
            return false;
        };
        if !takes_response(&inquiry.subject, &response) {
            return false;
        }
        let closed = match state.mode {
            Mode::Chat => Update::Entry(Entry::Answered { inquiry, response }),
            // This entry would be left out.
            Mode::Terminal => Update::Withdrawn(inquiry.id),
        };
        state.pass_on(closed);
        state.go_on();
        true
    }

    /// What is known about a tool call that is not over yet.
    pub fn running(&self, id: &str) -> Option<ToolCall> {
        self.state().running(id).map(|running| running.call)
    }

    /// A tool that is running has printed more.
    pub fn printed(&self, id: &str, more: &str) {
        let mut state = self.state();
        if let Some(mut running) = state.running(id) {
            running.output.push_str(&more.replace("\r\n", "\n"));
            state.pass_on(Update::Running(running));
        }
    }

    /// What the user has written for the shell begins to run. Returns the call as which it is
    /// shown, by the name of the input.
    pub fn runs(&self, id: InputId, line: &str) -> ToolCall {
        let call = ToolCall {
            id: id.to_string(),
            kind: ToolKind::Run,
            title: line.into(),
            input: String::new(),
            changes: Vec::new(),
        };
        let mut state = self.state();
        state.tell(Update::Signal(Signal::Working));
        state.tell(Update::Taken(id));
        state.tell(Update::Running(Running {
            call: call.clone(),
            output: String::new(),
        }));
        call
    }

    /// The user wants a command that only the agent's own interface has, if any. So that is all
    /// there is to it.
    pub fn knows_no_such_command(&self, id: InputId, name: &str) {
        let mut state = self.state();
        let was_busy = state.busy;
        state.tell(Update::Signal(Signal::Working));
        state.tell(Update::Taken(id));
        state.tell(Update::Entry(Entry::Notice(Notice::NoSuchCommand(
            name.into(),
        ))));
        if !was_busy {
            state.tell(Update::Signal(Signal::Ended(Outcome::Completed)));
        }
    }

    /// The program is gone, and has crashed if `crash` says so.
    pub fn exited(&self, crash: Option<Crash>) {
        let mut state = self.state();
        if let Some(crash) = crash {
            state.tell(Update::Entry(Entry::Notice(Notice::Crashed(crash))));
        }
        state.tell(Update::Signal(Signal::Exited));
    }

    /// Records the model configured or requested for the session before any proxy rewrites it.
    pub fn set_requested_model(&self, model: Option<&str>) {
        self.state().windows.set_requested(model);
    }

    /// Clears the requested model after the agent fell back to a different one.
    pub fn clear_requested_model_after_fallback(&self) {
        self.state().windows.clear_requested_after_fallback();
    }

    /// Records the model name reported on the present reply stream.
    pub fn set_reply_model(&self, model: Option<&str>) {
        self.state().windows.set_reply(model);
    }

    /// Records known context windows by model ID from a catalog or cumulative session usage.
    pub fn remember_windows<I, S>(&self, windows: I)
    where
        I: IntoIterator<Item = (S, u64)>,
        S: AsRef<str>,
    {
        self.state().windows.remember(windows);
    }

    /// Records context windows reported for the present turn.
    pub fn remember_turn_windows<I, S>(&self, windows: I)
    where
        I: IntoIterator<Item = (S, u64)>,
        S: AsRef<str>,
    {
        self.state().windows.remember_turn(windows);
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl State {
    fn running(&self, id: &str) -> Option<Running> {
        let mut running = self.live.running.iter();
        running.find(|running| running.call.id == id).cloned()
    }

    fn tell(&mut self, mut update: Update) {
        if self.signal == Some(Signal::Exited) {
            return;
        }
        if let Some(reason) = failure(&mut update) {
            *reason = in_words(mem::take(reason));
        }
        if let Some(call) = call(&mut update) {
            self.name_files(call);
        }
        match update {
            Update::Signal(signal) => self.signal(signal),
            Update::NativeId(id) => {
                let known = self.conversation.as_ref();
                if known.is_none_or(|known| known.id() != id) {
                    // It has only just begun, or the user has chosen it in the agent's own
                    // interface, which mia cannot prevent even if it is open already.
                    self.conversation = Conversation::claim(&self.agent, &id).ok();
                    self.pass_on(Update::NativeId(id));
                }
            }
            Update::Writing(mut more) => {
                self.busy = true;
                let written = self.live.writing.as_ref();
                if written.is_none_or(|written| !is_same_kind(written, &more)) {
                    self.finish_passage();
                    let (Passage::Text(text) | Passage::Reasoning(text)) = &mut more;
                    *text = text.trim_start_matches('\n').into();
                    if text.is_empty() {
                        return;
                    }
                }
                self.pass_on(Update::Writing(more));
            }
            Update::Running(mut running) => {
                let mut known = self.live.running.iter();
                if !known.any(|known| known.call.id == running.call.id) {
                    self.finish_passage();
                }
                self.busy = true;
                running.output = running.output.replace("\r\n", "\n");
                self.pass_on(Update::Running(running));
            }
            Update::Asking(inquiry) => {
                self.finish_passage();
                self.pass_on(Update::Asking(inquiry));
                self.go_on();
            }
            Update::Withdrawn(id) => {
                if self.live.inquiries.iter().any(|inquiry| inquiry.id == id) {
                    self.pass_on(Update::Withdrawn(id));
                    self.go_on();
                }
            }
            Update::Taken(id) => {
                self.finish_passage();
                self.busy = true;
                self.pass_on(Update::Taken(id));
            }
            Update::Entry(Entry::Passage(passage)) => {
                if !is_blank(&passage) {
                    self.pass_on(Update::Entry(Entry::Passage(passage)));
                }
            }
            Update::Entry(Entry::Tool { call, end, output }) => {
                self.finish_passage();
                let output = tool_output(&call, end, output);
                self.pass_on(Update::Entry(Entry::Tool { call, end, output }));
            }
            Update::Entry(Entry::Ended { outcome, usage }) => self.end(outcome, usage),
            Update::Entry(entry) => {
                self.finish_passage();
                self.pass_on(Update::Entry(entry));
            }
            Update::Permission(_) | Update::Retrying(_) => self.pass_on(update),
            Update::Steps(steps) => {
                if self.live.steps != steps {
                    self.pass_on(Update::Steps(steps));
                }
            }
            Update::Commands(commands) => {
                if self.live.commands != commands {
                    self.pass_on(Update::Commands(commands));
                }
            }
            Update::Context(mut context) => {
                match context.window.filter(|&w| w > 0) {
                    Some(window) => {
                        context.window = Some(window);
                        self.windows.remember([(context.model.as_str(), window)]);
                    }
                    None => {
                        context.window = self.windows.resolve(&context.model);
                    }
                }
                if self.live.context.as_ref() != Some(&context) {
                    self.pass_on(Update::Context(context));
                }
            }
        }
    }

    fn name_files(&self, call: &mut ToolCall) {
        let names_files = !matches!(call.kind, ToolKind::Run | ToolKind::Fetch);
        let title = names_files.then_some(&mut call.title);
        let changed = call.changes.iter_mut().flat_map(|change| {
            let from = match &mut change.kind {
                ChangeKind::Moved { from } => Some(from),
                _ => None,
            };
            std::iter::once(&mut change.path).chain(from)
        });
        for text in title.into_iter().chain(changed) {
            for (path, name) in &self.near {
                if let Some(rest) = text.strip_prefix(path) {
                    *text = format!("{name}{rest}");
                }
                *text = text.replace(&format!(" {path}"), &format!(" {name}"));
            }
        }
    }

    fn signal(&mut self, signal: Signal) {
        match &signal {
            Signal::Working => {
                self.busy = true;
                if !self.live.inquiries.is_empty() {
                    return;
                }
            }
            Signal::Ready => {
                self.busy = false;
                self.idle = signal.clone();
            }
            Signal::Ended(outcome) => {
                if self.busy {
                    self.end(outcome.clone(), None);
                }
                self.idle = signal.clone();
            }
            Signal::Exited => {
                if self.busy {
                    self.end(Outcome::Interrupted, None);
                }
                // It may have asked without being at work.
                self.withdraw_inquiries();
                // Whoever hears that the agent has exited may open the conversation again.
                self.conversation = None;
            }
            Signal::Started => self.idle = signal.clone(),
            Signal::Starting | Signal::Asking(_) => {}
        }
        if self.signal.as_ref() != Some(&signal) {
            self.signal = Some(signal.clone());
            self.pass_on(Update::Signal(signal));
        }
    }

    /// Says what the agent does after an inquiry was opened or closed.
    fn go_on(&mut self) {
        let signal = match self.live.inquiries.first() {
            Some(inquiry) => Signal::Asking(inquiry.subject.dialog()),
            None if self.busy => Signal::Working,
            None => self.idle.clone(),
        };
        self.signal(signal);
    }

    fn finish_passage(&mut self) {
        if let Some(passage) = self.live.writing.clone()
            && !is_blank(&passage)
        {
            self.pass_on(Update::Entry(Entry::Passage(passage)));
        }
    }

    fn end(&mut self, outcome: Outcome, usage: Option<Usage>) {
        self.finish_passage();
        let end = match outcome {
            Outcome::Completed => ToolEnd::Succeeded,
            _ => ToolEnd::Canceled,
        };
        for running in self.live.running.clone() {
            let output = tool_output(&running.call, end, running.output);
            self.pass_on(Update::Entry(Entry::Tool {
                call: running.call,
                end,
                output,
            }));
        }
        self.withdraw_inquiries();
        self.busy = false;
        self.windows.end_turn();
        self.pass_on(Update::Entry(Entry::Ended { outcome, usage }));
    }

    fn withdraw_inquiries(&mut self) {
        for inquiry in self.live.inquiries.clone() {
            self.pass_on(Update::Withdrawn(inquiry.id));
        }
    }

    fn pass_on(&mut self, update: Update) {
        self.live.apply(&update);
        if is_known_to_mia(&update) {
            return;
        }
        let is_on_screen = match &update {
            Update::Entry(Entry::Ended { usage, .. }) => usage.is_none(),
            Update::Entry(_) | Update::Writing(_) | Update::Running(_) | Update::Retrying(_) => {
                true
            }
            _ => false,
        };
        if self.mode == Mode::Chat || !is_on_screen {
            (self.updates)(update);
        }
    }
}

fn tool_output(call: &ToolCall, end: ToolEnd, output: String) -> String {
    if end == ToolEnd::Denied || (end == ToolEnd::Succeeded && !call.changes.is_empty()) {
        String::new()
    } else {
        output.replace("\r\n", "\n").trim_end().to_owned()
    }
}

fn takes_response(subject: &Subject, response: &Response) -> bool {
    match (subject, response) {
        (Subject::Tool { approvals, .. }, Response::Approval(chosen)) => {
            approvals.iter().any(|approval| approval.id == *chosen)
        }
        (Subject::Decisions(decisions), Response::Answers(answers)) => {
            decisions.len() == answers.len()
        }
        _ => false,
    }
}

fn near(setup: &Setup) -> Vec<(String, String)> {
    let folder = Some((setup.folder.path(), String::new()));
    let project = setup.project.as_ref().and_then(|project| {
        let name = project.path().file_name()?.to_string_lossy();
        Some((project.path(), format!("{name}{MAIN_SEPARATOR}")))
    });
    let begins = |(path, name): (&Path, _)| (format!("{}{MAIN_SEPARATOR}", path.display()), name);
    folder.into_iter().chain(project).map(begins).collect()
}

/// The call of a tool that is told of or asked about.
fn call(update: &mut Update) -> Option<&mut ToolCall> {
    match update {
        Update::Running(Running { call, .. })
        | Update::Entry(Entry::Tool { call, .. })
        | Update::Asking(Inquiry {
            subject: Subject::Tool { call, .. },
            ..
        }) => Some(call),
        _ => None,
    }
}

/// Why something went wrong, if that is what an agent tells.
fn failure(update: &mut Update) -> Option<&mut String> {
    match update {
        Update::Signal(Signal::Ended(Outcome::Failed { reason, .. }))
        | Update::Entry(Entry::Ended {
            outcome: Outcome::Failed { reason, .. },
            ..
        })
        | Update::Retrying(Retry { reason, .. }) => Some(reason),
        _ => None,
    }
}

/// Whether it only repeats what mia has recorded when it carried out the call.
fn is_known_to_mia(update: &Update) -> bool {
    match update {
        Update::Running(running) => running.call.kind == ToolKind::Mia,
        Update::Entry(Entry::Tool { call, end, .. }) => {
            call.kind == ToolKind::Mia && *end == ToolEnd::Succeeded
        }
        _ => false,
    }
}

fn is_same_kind(one: &Passage, other: &Passage) -> bool {
    std::mem::discriminant(one) == std::mem::discriminant(other)
}

fn is_blank(passage: &Passage) -> bool {
    let (Passage::Text(text) | Passage::Reasoning(text)) = passage;
    text.trim().is_empty()
}

/// The right to have a conversation open. Two programs in the same one would each write a history
/// that lacks what the other did.
struct Conversation((AgentId, String));

static OPEN: LazyLock<Mutex<HashSet<(AgentId, String)>>> = LazyLock::new(Mutex::default);

fn open_conversations() -> MutexGuard<'static, HashSet<(AgentId, String)>> {
    OPEN.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Conversation {
    fn claim(agent: &AgentId, id: &str) -> Result<Self, OpenError> {
        let name = (agent.clone(), id.to_owned());
        if open_conversations().insert(name.clone()) {
            Ok(Self(name))
        } else {
            Err(OpenError::StillOpen)
        }
    }

    fn id(&self) -> &str {
        &self.0.1
    }
}

impl Drop for Conversation {
    fn drop(&mut self) {
        open_conversations().remove(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use std::{path::MAIN_SEPARATOR_STR, sync::Arc};

    use mia_domain::{Dialog, FileChange, InputId, TrustedFolder};
    use uuid::Uuid;

    use super::*;
    use crate::{Leash, Mia, Settings};

    struct Heard(Arc<Mutex<Vec<Update>>>);

    impl Heard {
        /// What was passed on since the last time.
        fn take(&self) -> Vec<Update> {
            std::mem::take(&mut *self.0.lock().unwrap())
        }
    }

    /// Paths as they are written on this system.
    fn native(paths: &str) -> String {
        paths.replace('/', MAIN_SEPARATOR_STR)
    }

    fn reporter(agent: &str, resume: Option<&str>) -> Result<(Reporter, Heard), OpenError> {
        reporter_in(Mode::Chat, agent, resume)
    }

    fn reporter_in(
        mode: Mode,
        agent: &str,
        resume: Option<&str>,
    ) -> Result<(Reporter, Heard), OpenError> {
        let heard = Arc::new(Mutex::new(Vec::new()));
        let hear = {
            let heard = heard.clone();
            move |update| heard.lock().unwrap().push(update)
        };
        let agent = AgentId(agent.into());
        let setup = Setup {
            folder: TrustedFolder::made_by_mia(native("/work/places/shop-1")),
            project: Some(TrustedFolder::made_by_mia(native("/work/shop"))),
            private: "/work/private".into(),
            resume: resume.map(Into::into),
            settings: Settings::default(),
            instructions: String::new(),
            mia: Mia {
                program: "mia".into(),
                access: [("A", String::new()), ("B", String::new())],
            },
            leash: Leash::default(),
        };
        let reporter = Reporter::new(&agent, mode, &setup, Box::new(hear))?;
        Ok((reporter, Heard(heard)))
    }

    fn new() -> (Reporter, Heard) {
        reporter("new", None).unwrap()
    }

    fn text(text: &str) -> Passage {
        Passage::Text(text.into())
    }

    fn entry(passage: Passage) -> Update {
        Update::Entry(Entry::Passage(passage))
    }

    fn running(id: &str) -> Running {
        let call = ToolCall {
            id: id.into(),
            kind: ToolKind::Run,
            title: "cargo test".into(),
            input: String::new(),
            changes: Vec::new(),
        };
        Running {
            call,
            output: "so far".into(),
        }
    }

    fn inquiry(id: &str) -> Inquiry {
        Inquiry {
            id: InquiryId(id.into()),
            subject: Subject::Decisions(Vec::new()),
        }
    }

    fn ended(outcome: Outcome) -> Update {
        Update::Entry(Entry::Ended {
            outcome,
            usage: None,
        })
    }

    #[test]
    fn a_passage_is_finished_by_whatever_comes_next() {
        let taken: InputId = Uuid::from_u128(1).into();
        for next in [
            Update::Writing(text("Done.")),
            Update::Running(running("a")),
            Update::Taken(taken),
            ended(Outcome::Completed),
        ] {
            let (reporter, heard) = new();
            let thought = Passage::Reasoning("Hm.".into());
            reporter.tell(Update::Writing(thought.clone()));
            reporter.tell(next.clone());
            let expected = [Update::Writing(thought.clone()), entry(thought), next];
            assert_eq!(heard.take(), expected);
        }
    }

    #[test]
    fn blank_and_void_passages_stay_out_of_the_transcript() {
        let (reporter, heard) = new();
        reporter.tell(entry(text(" \n")));
        reporter.tell(Update::Writing(text("\n")));
        reporter.tell(Update::Writing(text(" ")));
        reporter.tell(ended(Outcome::Completed));
        let expected = [Update::Writing(text(" ")), ended(Outcome::Completed)];
        assert_eq!(heard.take(), expected);
    }

    #[test]
    fn a_file_is_named_as_seen_from_where_the_agent_works() {
        let change = |path: &str, from: &str| FileChange {
            path: native(path),
            kind: ChangeKind::Moved { from: native(from) },
            hunks: Vec::new(),
        };
        let named = |kind, title: &str| {
            let (reporter, heard) = new();
            let mut told = running("a");
            told.call.kind = kind;
            told.call.title = native(title);
            told.call.changes = vec![change("/work/places/shop-1/b.rs", "/work/shop/a.rs")];
            reporter.tell(Update::Running(told));
            let [Update::Running(told)] = &heard.take()[..] else {
                panic!("one call");
            };
            assert_eq!(told.call.changes, [change("b.rs", "shop/a.rs")]);
            told.call.title.clone()
        };
        for (title, expected) in [
            ("/work/places/shop-1/src/a.rs", "src/a.rs"),
            ("Write /work/places/shop-1/a.rs", "Write a.rs"),
            (
                "/work/places/shop-1/a.rs, /work/shop/b.rs",
                "a.rs, shop/b.rs",
            ),
            ("/work/places/shop-10/a.rs", "/work/places/shop-10/a.rs"),
            ("/etc/work/shop/a.rs", "/etc/work/shop/a.rs"),
        ] {
            assert_eq!(named(ToolKind::Edit, title), native(expected));
        }
        // A command is told letter by letter.
        let command = "cat /work/places/shop-1/a.rs";
        assert_eq!(named(ToolKind::Run, command), native(command));
    }

    #[test]
    fn the_signal_follows_the_inquiries_that_are_open() {
        let (reporter, heard) = new();
        reporter.tell(Update::Asking(inquiry("a")));
        reporter.tell(Update::Asking(inquiry("b")));
        // The agent goes on with something else meanwhile.
        reporter.tell(Update::Signal(Signal::Working));
        let asking = Update::Signal(Signal::Asking(Dialog::Question));
        let expected = [
            Update::Asking(inquiry("a")),
            asking,
            Update::Asking(inquiry("b")),
        ];
        assert_eq!(heard.take(), expected);

        let response = Response::Answers(Vec::new());
        assert!(reporter.answer(&InquiryId("a".into()), response.clone()));
        assert!(!reporter.answer(&InquiryId("a".into()), response));
        assert_eq!(heard.take().len(), 1);
        reporter.tell(Update::Withdrawn(InquiryId("b".into())));
        let expected = [
            Update::Withdrawn(InquiryId("b".into())),
            Update::Signal(Signal::Working),
        ];
        assert_eq!(heard.take(), expected);
    }

    #[test]
    fn an_answer_that_does_not_fit_the_inquiry_changes_nothing() {
        let (reporter, heard) = new();
        let tool = Inquiry {
            id: InquiryId("tool".into()),
            subject: Subject::Tool {
                call: running("a").call,
                reason: None,
                approvals: vec![mia_domain::Approval {
                    id: "allow".into(),
                    effect: mia_domain::Effect::AllowOnce,
                    scope: None,
                }],
            },
        };
        let elsewhere = Inquiry {
            id: InquiryId("elsewhere".into()),
            subject: Subject::Elsewhere {
                dialog: Dialog::Approval,
                words: None,
            },
        };
        for asked in [tool.clone(), inquiry("question"), elsewhere] {
            reporter.tell(Update::Asking(asked));
        }
        heard.take();

        assert!(!reporter.answer(&tool.id, Response::Answers(Vec::new())));
        assert!(!reporter.answer(&tool.id, Response::Approval("other".into())));
        assert!(!reporter.answer(
            &InquiryId("question".into()),
            Response::Approval("allow".into()),
        ));
        assert!(!reporter.answer(
            &InquiryId("question".into()),
            Response::Answers(vec![vec!["extra".into()]]),
        ));
        assert!(!reporter.answer(
            &InquiryId("elsewhere".into()),
            Response::Approval("allow".into()),
        ));
        assert!(!reporter.answer(
            &InquiryId("elsewhere".into()),
            Response::Answers(Vec::new())
        ));
        assert_eq!(heard.take(), []);

        let allow = Response::Approval("allow".into());
        assert!(reporter.answer(&tool.id, allow.clone()));
        assert_eq!(
            heard.take(),
            [
                Update::Entry(Entry::Answered {
                    inquiry: tool,
                    response: allow,
                }),
                Update::Signal(Signal::Asking(Dialog::Question)),
            ]
        );
    }

    #[test]
    fn tool_output_is_clean_and_left_out_where_changes_or_denial_say_it_all() {
        let (reporter, heard) = new();
        let edit = ToolCall {
            id: "edit".into(),
            kind: ToolKind::Edit,
            title: "a.txt".into(),
            input: String::new(),
            changes: vec![mia_domain::FileChange {
                path: "a.txt".into(),
                kind: mia_domain::ChangeKind::Created,
                hunks: Vec::new(),
            }],
        };
        reporter.tell(Update::Entry(Entry::Tool {
            call: running("denied").call,
            end: ToolEnd::Denied,
            output: "The user denied this.\r\n".into(),
        }));
        reporter.tell(Update::Entry(Entry::Tool {
            call: edit.clone(),
            end: ToolEnd::Succeeded,
            output: "Created file a.txt\r\n".into(),
        }));
        reporter.tell(Update::Entry(Entry::Tool {
            call: edit.clone(),
            end: ToolEnd::Failed,
            output: "disk\r\nfull\r\n\n".into(),
        }));
        let tool = |call, end, output: &str| {
            Update::Entry(Entry::Tool {
                call,
                end,
                output: output.into(),
            })
        };
        assert_eq!(
            heard.take(),
            [
                tool(running("denied").call, ToolEnd::Denied, ""),
                tool(edit.clone(), ToolEnd::Succeeded, ""),
                tool(edit, ToolEnd::Failed, "disk\nfull"),
            ]
        );

        let mut run = running("stream");
        run.output = "one\r\n".into();
        reporter.tell(Update::Running(run.clone()));
        reporter.printed("stream", "two\r\n");
        reporter.tell(ended(Outcome::Completed));
        assert_eq!(
            heard.take(),
            [
                Update::Running(Running {
                    call: run.call.clone(),
                    output: "one\n".into(),
                }),
                Update::Running(Running {
                    call: run.call.clone(),
                    output: "one\ntwo\n".into(),
                }),
                tool(run.call, ToolEnd::Succeeded, "one\ntwo"),
                ended(Outcome::Completed),
            ]
        );
    }

    #[test]
    fn an_agent_that_asks_while_it_is_idle_is_idle_again_afterwards() {
        let (reporter, heard) = new();
        let ready = Update::Signal(Signal::Ready);
        reporter.tell(ready.clone());
        reporter.tell(Update::Asking(inquiry("a")));
        heard.take();
        reporter.tell(Update::Withdrawn(InquiryId("a".into())));
        let expected = [Update::Withdrawn(InquiryId("a".into())), ready];
        assert_eq!(heard.take(), expected);

        reporter.tell(Update::Asking(inquiry("b")));
        heard.take();
        reporter.tell(Update::Signal(Signal::Exited));
        let expected = [
            Update::Withdrawn(InquiryId("b".into())),
            Update::Signal(Signal::Exited),
        ];
        assert_eq!(heard.take(), expected);
    }

    #[test]
    fn an_agent_that_asks_before_it_is_ready_goes_on_getting_ready() {
        let (reporter, heard) = new();
        reporter.tell(Update::Asking(inquiry("a")));
        heard.take();
        reporter.tell(Update::Withdrawn(InquiryId("a".into())));
        let expected = [
            Update::Withdrawn(InquiryId("a".into())),
            Update::Signal(Signal::Starting),
        ];
        assert_eq!(heard.take(), expected);
    }

    #[test]
    fn what_the_agent_shows_on_its_terminal_is_left_out() {
        let (reporter, heard) = reporter_in(Mode::Terminal, "terminal", None).unwrap();
        let ended = |usage| {
            Update::Entry(Entry::Ended {
                outcome: Outcome::Completed,
                usage,
            })
        };
        let asking = Update::Signal(Signal::Asking(Dialog::Question));
        reporter.tell(Update::Writing(text("Hello.")));
        reporter.tell(Update::Running(running("a")));
        reporter.tell(Update::Asking(inquiry("b")));
        reporter.tell(ended(None));
        reporter.tell(ended(Some(Usage::default())));
        let expected = [
            Update::Asking(inquiry("b")),
            asking,
            Update::Withdrawn(InquiryId("b".into())),
            ended(Some(Usage::default())),
        ];
        assert_eq!(heard.take(), expected);
    }

    #[test]
    fn a_program_that_is_gone_leaves_nothing_open() {
        let (reporter, heard) = new();
        reporter.tell(Update::Running(running("a")));
        reporter.tell(Update::Asking(inquiry("b")));
        heard.take();
        reporter.tell(Update::Signal(Signal::Exited));
        reporter.tell(Update::Writing(text("Late.")));
        let expected = [
            Update::Entry(Entry::Tool {
                call: running("a").call,
                end: ToolEnd::Canceled,
                output: "so far".into(),
            }),
            Update::Withdrawn(InquiryId("b".into())),
            ended(Outcome::Interrupted),
            Update::Signal(Signal::Exited),
        ];
        assert_eq!(heard.take(), expected);
    }

    #[test]
    fn a_tool_of_mias_is_told_only_if_it_failed() {
        let (reporter, heard) = new();
        let of_mia = |id| {
            let running = running(id);
            let kind = ToolKind::Mia;
            Running {
                call: ToolCall {
                    kind,
                    ..running.call
                },
                ..running
            }
        };
        let over = |id, end| {
            let Running { call, output } = of_mia(id);
            Update::Entry(Entry::Tool { call, end, output })
        };
        reporter.tell(Update::Writing(text("I look around.")));
        heard.take();
        reporter.tell(Update::Running(of_mia("a")));
        reporter.tell(over("a", ToolEnd::Succeeded));
        assert_eq!(heard.take(), [entry(text("I look around."))]);
        reporter.tell(over("b", ToolEnd::Failed));
        reporter.tell(ended(Outcome::Completed));
        let expected = [over("b", ToolEnd::Failed), ended(Outcome::Completed)];
        assert_eq!(heard.take(), expected);
    }

    #[test]
    fn a_tool_that_outlives_a_completed_turn_was_not_cut_off() {
        for (outcome, end) in [
            (Outcome::Completed, ToolEnd::Succeeded),
            (Outcome::Interrupted, ToolEnd::Canceled),
        ] {
            let (reporter, heard) = new();
            reporter.tell(Update::Running(running("a")));
            reporter.tell(ended(outcome.clone()));
            let Running { call, output } = running("a");
            let over = Update::Entry(Entry::Tool { call, end, output });
            assert_eq!(heard.take()[1..], [over, ended(outcome)]);
        }
    }

    #[test]
    fn a_turn_ends_in_the_transcript_before_it_ends_as_a_signal() {
        let (reporter, heard) = new();
        let working = Update::Signal(Signal::Working);
        let idle = Update::Signal(Signal::Ended(Outcome::Completed));
        reporter.tell(working.clone());
        reporter.tell(working.clone());
        reporter.tell(idle.clone());
        reporter.tell(idle.clone());
        assert_eq!(heard.take(), [working, ended(Outcome::Completed), idle]);
    }

    #[test]
    fn a_conversation_is_free_again_once_the_agent_has_exited() {
        let name = Some("one conversation");
        let (first, heard) = reporter("free", None).unwrap();
        first.tell(Update::NativeId("one conversation".into()));
        first.tell(Update::NativeId("one conversation".into()));
        assert_eq!(heard.take().len(), 1);
        let second = reporter("free", name).err();
        assert!(matches!(second, Some(OpenError::StillOpen)));
        assert!(reporter("another agent", name).is_ok());

        first.tell(Update::Signal(Signal::Exited));
        assert!(reporter("free", name).is_ok());
    }

    #[test]
    fn context_window_resolves_through_exact_requested_and_single_entry_fallbacks() {
        let (reporter, heard) = new();
        reporter.remember_windows([
            ("anthropic/claude-sonnet-4-6", 180_000),
            ("openai/gpt-5", 200_000),
        ]);

        // Exact model ID match.
        reporter.tell(Update::Context(mia_domain::Context {
            model: "openai/gpt-5".into(),
            used: 120,
            window: None,
        }));
        assert_eq!(
            heard.take(),
            [Update::Context(mia_domain::Context {
                model: "openai/gpt-5".into(),
                used: 120,
                window: Some(200_000),
            })]
        );

        // Requested model fallback when a gateway rewrites the active model ID.
        reporter.set_requested_model(Some("anthropic/claude-sonnet-4-6"));
        reporter.tell(Update::Context(mia_domain::Context {
            model: "custom/backend-sonnet".into(),
            used: 150,
            window: None,
        }));
        assert_eq!(
            heard.take(),
            [Update::Context(mia_domain::Context {
                model: "custom/backend-sonnet".into(),
                used: 150,
                window: Some(180_000),
            })]
        );

        // Multi-model catalog with an unlisted requested model resolves via reply alias when known,
        // and does not guess ambiguously once the turn ends.
        reporter.set_requested_model(Some("custom/unlisted"));
        reporter.tell(Update::Context(mia_domain::Context {
            model: "custom/rewritten".into(),
            used: 160,
            window: None,
        }));
        assert_eq!(
            heard.take(),
            [Update::Context(mia_domain::Context {
                model: "custom/rewritten".into(),
                used: 160,
                window: None,
            })]
        );
        reporter.set_reply_model(Some("openai/gpt-5"));
        reporter.tell(Update::Context(mia_domain::Context {
            model: "custom/unlisted".into(),
            used: 160,
            window: None,
        }));
        assert_eq!(
            heard.take(),
            [Update::Context(mia_domain::Context {
                model: "custom/unlisted".into(),
                used: 160,
                window: Some(200_000),
            })]
        );
        reporter.tell(ended(Outcome::Completed));
        heard.take();
        reporter.tell(Update::Context(mia_domain::Context {
            model: "custom/unlisted".into(),
            used: 170,
            window: None,
        }));
        assert_eq!(
            heard.take(),
            [Update::Context(mia_domain::Context {
                model: "custom/unlisted".into(),
                used: 170,
                window: None,
            })]
        );

        // Single-entry catalog fallback, and refusal fallback protection until turn usage arrives.
        let (single, single_heard) = new();
        single.remember_windows([("custom/gateway", 256_000)]);
        single.set_requested_model(Some("custom/gateway"));
        single.tell(Update::Context(mia_domain::Context {
            model: "backend/v3".into(),
            used: 90,
            window: None,
        }));
        assert_eq!(
            single_heard.take(),
            [Update::Context(mia_domain::Context {
                model: "backend/v3".into(),
                used: 90,
                window: Some(256_000),
            })]
        );

        single.clear_requested_model_after_fallback();
        single.tell(Update::Context(mia_domain::Context {
            model: "fallback-model".into(),
            used: 110,
            window: None,
        }));
        assert_eq!(
            single_heard.take(),
            [Update::Context(mia_domain::Context {
                model: "fallback-model".into(),
                used: 110,
                window: None,
            })]
        );

        single.remember_turn_windows([("proxy-fallback", 128_000)]);
        single.tell(Update::Context(mia_domain::Context {
            model: "fallback-model".into(),
            used: 110,
            window: None,
        }));
        assert_eq!(
            single_heard.take(),
            [Update::Context(mia_domain::Context {
                model: "fallback-model".into(),
                used: 110,
                window: Some(128_000),
            })]
        );
    }
}
