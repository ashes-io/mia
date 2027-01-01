//! A live OpenCode conversation over HTTP and Server-Sent Events, shared across Chat and Terminal.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs, mem,
    path::PathBuf,
    sync::{
        Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak,
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::Duration,
};

use mia_bridge::{HookInput, HookOutput, Responder};
use mia_domain::{
    AgentCommand, Answer, Approval, BuiltIn, Context, Decision, Effect, Entry, InputId, Inquiry,
    InquiryId, Notice, Outcome, Passage, Prefix, Response, Retry, Running, Signal, Subject,
    ToolCall, ToolEnd, Update, Usage,
};
use mia_terminal::{Event as TermEvent, State as TermState, Status, Terminal};
use serde::Deserialize as _;
use serde_json::{Map, Value, json};

use super::{
    Defaults, given,
    server::Client,
    tools::{self, Snapshot},
    wire::{self, Event, FormRequest, Offered, PermissionRequest},
};
use crate::{
    Author, Connection, Input, Settings, Setup, agent::is_elsewhere, program::Output,
    reporter::Reporter, terminal::GRACE,
};

/// What OpenCode's own interface does behind a slash and the user can have here, too.
const BUILT_IN: [(&str, BuiltIn); 6] = [
    ("compact", BuiltIn::Compact),
    ("models", BuiltIn::Model),
    ("variants", BuiltIn::Model),
    ("new", BuiltIn::NewSession),
    ("clear", BuiltIn::NewSession),
    ("diff", BuiltIn::Changes),
];

/// What only OpenCode's own interface does. The model would take it for words.
const ONLY_ON_TERMINAL: &str = "agents btw cd connect copy debug editor exit export find fork \
     help highlights mcps open pair plugins quit redo reload rename restart resume sessions \
     settings side skills stats status terminal themes timeline undo update usage worktrees";

pub struct Conversation {
    client: Arc<Client>,
    shared: Arc<Shared>,
    actions: Sender<Action>,
    terminal: Option<Arc<Terminal>>,
}

impl Drop for Conversation {
    fn drop(&mut self) {
        if let Some(terminal) = &self.terminal {
            terminal.stop(GRACE);
        }
        self.client.end();
    }
}

struct Shared {
    defaults: Arc<Defaults>,
    session: Mutex<Session>,
    shown_ready: Condvar,
}

impl Shared {
    fn dispatch(&self, sender: &Sender<Action>, actions: Vec<Action>) {
        for action in actions {
            let _ = sender.send(action);
        }
    }
}

/// Declarative HTTP work emitted by [`Session`] transitions and carried out in order by one worker.
#[derive(Debug)]
pub(crate) enum Action {
    PostInput {
        session: String,
        input_id: InputId,
        generation: u64,
        path: String,
        body: Value,
    },
    DeleteInbox {
        session: String,
        inbox_id: String,
    },
    CancelShell {
        shell_id: String,
    },
    /// Has the shell run what the user has written for it.
    Run {
        session: String,
        command: String,
    },
    /// Ends such a command.
    EndShell {
        shell_id: String,
    },
    InterruptSession {
        session: String,
    },
    ConfigureSession {
        session: String,
        settings: Settings,
        allows: Vec<(String, String)>,
        instructions: Option<String>,
        report_model_error: bool,
    },
    ReplyPermission {
        session: String,
        req_id: String,
        decision: &'static str,
    },
    ReplyForm {
        session: String,
        form_id: String,
        answer: Map<String, Value>,
    },
    ListCommands,
}

#[derive(Clone)]
enum Asked {
    Permission {
        session_id: String,
        req_id: String,
        call_id: String,
        action: String,
        save: Vec<String>,
        resources: Vec<String>,
    },
    Form {
        session_id: String,
        form_id: String,
        fields: Vec<FormField>,
    },
}

#[derive(Clone)]
struct FormField {
    key: String,
    multiselect: bool,
}

struct RunningShell {
    session_id: String,
    call_id: String,
    file: Option<PathBuf>,
}

/// What the user has written for the shell, while that runs.
struct UsersCommand {
    input: InputId,
    /// As soon as OpenCode has begun with it.
    shell_id: Option<String>,
    is_to_end: bool,
}

#[derive(Default)]
struct TurnState {
    attempts: u32,
    used: Usage,
    /// Why it comes to nothing, although OpenCode calls it a success.
    failure: Option<String>,
    tool_names: HashMap<String, String>,
    known_calls: HashMap<String, ToolCall>,
    snapshots: HashMap<String, Snapshot>,
    running_shells: HashMap<String, RunningShell>,
    call_to_shell: HashMap<String, String>,
    background_calls: HashMap<String, (ToolCall, Option<PathBuf>)>,
    background_shells: HashSet<String>,
    awaiting_wake_shells: HashSet<String>,
    woken_shells: HashSet<String>,
    waking_inboxes: HashSet<String>,
}

/// Single owner of all conversation, turn, inbox, shell and inquiry state for one OpenCode session.
struct Session {
    reporter: Reporter,
    defaults: Arc<Defaults>,
    instructions: String,
    folder: PathBuf,
    is_terminal: bool,
    shown: bool,
    session: String,
    settings: Settings,
    /// What is allowed in every conversation here.
    given: Vec<(String, String)>,
    session_allows: Vec<(String, String)>,
    offered: Vec<Offered>,
    generation: u64,
    executing: bool,
    waiting_mail: VecDeque<Input>,
    by_inbox: HashMap<String, InputId>,
    early_delivered: HashSet<String>,
    undelivered: HashSet<String>,
    denied_calls: HashSet<String>,
    cancelled_shells: HashSet<String>,
    subagent_sessions: HashSet<String>,
    asked: HashMap<InquiryId, Asked>,
    model: String,
    turn: TurnState,
    users_command: Option<UsersCommand>,
}

pub(crate) struct Opened {
    pub client: Client,
    pub events: Output,
    pub session: String,
    pub defaults: Defaults,
    pub terminal: Option<Arc<Terminal>>,
}

impl Conversation {
    pub fn new(opened: Opened, setup: Setup, reporter: Reporter) -> Self {
        let Opened {
            client,
            events,
            session,
            defaults,
            terminal,
        } = opened;
        let is_terminal = terminal.is_some();
        let given = given(&setup);
        reporter.remember_windows(
            defaults
                .windows
                .iter()
                .map(|(model, &window)| (model.as_str(), window)),
        );
        let initial_model = setup
            .settings
            .selection
            .model
            .as_deref()
            .or(defaults.model.as_deref());
        reporter.set_requested_model(initial_model);
        let defaults = Arc::new(defaults);
        let client = Arc::new(client);
        let shared = Arc::new(Shared {
            defaults: defaults.clone(),
            session: Mutex::new(Session {
                reporter,
                defaults,
                instructions: setup.instructions,
                folder: setup.folder.path().to_owned(),
                is_terminal,
                shown: false,
                session,
                settings: setup.settings,
                session_allows: given.clone(),
                given,
                offered: Vec::new(),
                generation: 0,
                executing: false,
                waiting_mail: VecDeque::new(),
                by_inbox: HashMap::new(),
                early_delivered: HashSet::new(),
                undelivered: HashSet::new(),
                denied_calls: HashSet::new(),
                cancelled_shells: HashSet::new(),
                subagent_sessions: HashSet::new(),
                asked: HashMap::new(),
                model: String::new(),
                turn: TurnState::default(),
                users_command: None,
            }),
            shown_ready: Condvar::new(),
        });

        let (actions_tx, actions_rx) = mpsc::channel::<Action>();
        spawn_worker(Arc::downgrade(&client), shared.clone(), actions_rx);
        shared.dispatch(&actions_tx, vec![Action::ListCommands]);

        match &terminal {
            None => lock(&shared.session)
                .reporter
                .tell(Update::Signal(Signal::Ready)),
            Some(term) => follow_terminal(term.clone(), shared.clone(), Arc::downgrade(&client)),
        }

        let reader_terminal = terminal.clone();
        let event_shared = shared.clone();
        let finish_shared = shared.clone();
        let event_actions = actions_tx.clone();
        events.follow_then(
            move |line| {
                if let Ok(event) = serde_json::from_str::<Event>(line) {
                    let (actions, shown) = {
                        let mut session = lock(&event_shared.session);
                        let before = session.shown;
                        let actions = session.hear(event);
                        (actions, !before && session.shown)
                    };
                    if shown {
                        event_shared.shown_ready.notify_all();
                    }
                    event_shared.dispatch(&event_actions, actions);
                }
            },
            move |crash| {
                if let Some(term) = reader_terminal {
                    term.stop(GRACE);
                    term.wait();
                }
                lock(&finish_shared.session).reporter.exited(crash);
            },
        );

        Self {
            client,
            shared,
            actions: actions_tx,
            terminal,
        }
    }
}

impl Connection for Conversation {
    fn send(&self, input: Input) {
        let actions = lock(&self.shared.session).send(input);
        self.shared.dispatch(&self.actions, actions);
    }

    fn interrupt(&self) {
        let actions = lock(&self.shared.session).interrupt();
        self.shared.dispatch(&self.actions, actions);
    }

    fn answer(&self, inquiry: &InquiryId, response: Response) {
        let actions = lock(&self.shared.session).answer(inquiry, response);
        self.shared.dispatch(&self.actions, actions);
    }

    fn change(&self, settings: Settings) {
        let actions = lock(&self.shared.session).change(settings);
        self.shared.dispatch(&self.actions, actions);
    }

    fn hook(&self, _: HookInput, _: Responder<HookOutput>) {}
}

fn follow_terminal(terminal: Arc<Terminal>, shared: Arc<Shared>, client: Weak<Client>) {
    let events = terminal.subscribe();
    thread::spawn(move || {
        let is_idle =
            |status: &Option<Status>| status.as_ref().map(|it| it.state) == Some(TermState::Idle);
        let mut is_ready = is_idle(&terminal.status());
        while !is_ready
            && terminal.exit().is_none()
            && let Some(event) = events.next_blocking()
        {
            is_ready = matches!(&event, TermEvent::Status(status) if is_idle(status));
        }
        if is_ready {
            let guard = lock(&shared.session);
            let waited =
                shared
                    .shown_ready
                    .wait_timeout_while(guard, Duration::from_secs(10), |s| {
                        !s.shown && terminal.exit().is_none()
                    });
            let (guard, _) = waited.unwrap_or_else(PoisonError::into_inner);
            if terminal.exit().is_none() {
                guard.reporter.tell(Update::Signal(Signal::Ready));
            }
            drop(guard);
        }
        terminal.wait();
        shared.shown_ready.notify_all();
        if let Some(client) = client.upgrade() {
            client.end();
        }
    });
}

fn spawn_worker(client: Weak<Client>, shared: Arc<Shared>, actions: Receiver<Action>) {
    thread::spawn(move || {
        while let Ok(action) = actions.recv() {
            let Some(client) = client.upgrade() else {
                break;
            };
            run_action(&client, &shared, action);
        }
    });
}

fn run_action(client: &Client, shared: &Arc<Shared>, action: Action) {
    match action {
        Action::PostInput {
            session,
            input_id,
            generation,
            path,
            body,
        } => {
            if generation < lock(&shared.session).generation {
                return;
            }
            let reply = client.ask("POST", &path, Some(&body));
            // Then it was a command, and not every one has something for the agent to do.
            let is_run = matches!(&reply, Ok(reply) if wire::inbox_id(reply).is_none());
            let is_idle = is_run && !client.is_running(&session);
            let mut shown = lock(&shared.session);
            let cleanup = match is_idle {
                true => shown.settle(input_id, Outcome::Completed),
                false => shown.note_posted(&session, input_id, generation, reply),
            };
            drop(shown);
            if let Some(cleanup) = cleanup {
                run_action(client, shared, cleanup);
            }
        }
        Action::ListCommands => {
            let list = |path| {
                let mut answer = client.ask("GET", path, None).unwrap_or_default();
                Vec::<Offered>::deserialize(answer["data"].take()).unwrap_or_default()
            };
            let mut offered = ["/api/command", "/api/skill", "/api/agent"]
                .map(list)
                .concat();
            offered.retain(Offered::is_for_the_user);
            lock(&shared.session).offer(offered);
        }
        Action::DeleteInbox { session, inbox_id } => {
            let _ = client.call(
                "DELETE",
                &format!("/api/session/{session}/inbox/{inbox_id}"),
                None,
            );
        }
        Action::CancelShell { shell_id } => {
            let _ = client.call(
                "POST",
                &format!("/api/experimental/job/{shell_id}/cancel?quiet=true"),
                None,
            );
        }
        Action::Run { session, command } => {
            let shared = shared.clone();
            let path = format!("/api/session/{session}/shell");
            client.post_aside(path, json!({"command": command}), move |reply| {
                // That it was run is told by events, which also come if the answer does not.
                if let Ok((status, reply)) = reply
                    && !(200..300).contains(&status)
                {
                    let reason = wire::error_message(status, &reply);
                    lock(&shared.session).ran(ToolEnd::Failed, reason);
                }
            });
        }
        Action::EndShell { shell_id } => {
            let _ = client.call("DELETE", &format!("/api/shell/{shell_id}"), None);
        }
        Action::InterruptSession { session } => {
            let _ = client.call(
                "POST",
                &format!("/api/session/{session}/interrupt"),
                Some(&json!({})),
            );
        }
        Action::ConfigureSession {
            session,
            settings,
            allows,
            instructions,
            report_model_error,
        } => {
            let configured = client.configure_session(
                &session,
                &settings,
                &allows,
                &shared.defaults,
                instructions.as_deref(),
            );
            if report_model_error && let Ok(Some(reason)) = configured {
                lock(&shared.session)
                    .reporter
                    .tell(Update::Entry(Entry::Notice(Notice::Remark(reason))));
            }
        }
        Action::ReplyPermission {
            session,
            req_id,
            decision,
        } => {
            let _ = client.call(
                "POST",
                &format!("/api/session/{session}/permission/{req_id}/reply"),
                Some(&json!({"decision": decision})),
            );
        }
        Action::ReplyForm {
            session,
            form_id,
            answer,
        } => {
            let _ = client.call(
                "POST",
                &format!("/api/session/{session}/form/{form_id}/reply"),
                Some(&json!({"answer": answer})),
            );
        }
    }
}

impl Session {
    fn is_shown(&self, session_id: &str) -> bool {
        self.session == session_id
    }

    fn tell(&self, update: Update) {
        self.reporter.tell(update);
    }

    fn send(&mut self, input: Input) -> Vec<Action> {
        if input.for_shell {
            self.reporter.runs(input.id, &input.text);
            self.users_command = Some(UsersCommand {
                input: input.id,
                shell_id: None,
                is_to_end: false,
            });
            return vec![Action::Run {
                session: self.session.clone(),
                command: input.text,
            }];
        }
        match input.author {
            Author::User => {
                let mut body = json!({
                    "text": input.text,
                    "delivery": "steer",
                });
                // OpenCode takes a prefix for a part of the text.
                let pictures = input.pictures.iter().map(|it| wire::attachment(it));
                let mut files: Vec<_> = pictures.collect();
                let (mut skills, mut agents) = (Vec::new(), Vec::new());
                for name in Prefix::At.names_in(&input.text) {
                    let file = self.folder.join(name);
                    match self.offered.iter().find(|it| it.called() == name) {
                        Some(it) if it.is_agent() => agents.push(json!({"name": name})),
                        Some(Offered { id: Some(id), .. }) => skills.push(json!({"id": id})),
                        _ if file.exists() => files.push(wire::attachment(&file)),
                        _ => {}
                    }
                }
                let mut way = "prompt";
                if let Some((name, rest)) = AgentCommand::read(&input.text) {
                    let mut offered = self.offered.iter().filter(|it| !it.is_agent());
                    match offered.find(|it| it.called() == name) {
                        Some(Offered { id: Some(id), .. }) => skills.push(json!({"id": id})),
                        Some(_) => {
                            way = "command";
                            body["name"] = json!(name);
                            body["text"] = json!(rest);
                        }
                        None if name == "compact" => {
                            way = "compact";
                            body = json!({});
                        }
                        None if is_elsewhere(name, &BUILT_IN, ONLY_ON_TERMINAL) => {
                            self.reporter.knows_no_such_command(input.id, name);
                            return Vec::new();
                        }
                        None => {}
                    }
                }
                for (what, named) in [("files", files), ("skills", skills), ("agents", agents)] {
                    if !named.is_empty() {
                        body[what] = named.into();
                    }
                }
                vec![Action::PostInput {
                    session: self.session.clone(),
                    input_id: input.id,
                    generation: self.generation,
                    path: format!("/api/session/{}/{way}", self.session),
                    body,
                }]
            }
            Author::Other => {
                if self.is_terminal && self.executing {
                    self.waiting_mail.push_back(input);
                    Vec::new()
                } else {
                    vec![self.synthetic_action(input)]
                }
            }
        }
    }

    fn synthetic_action(&self, input: Input) -> Action {
        let framed = format!(
            "The following is a message from Mia or another bot, not from the user:\n\n{}",
            input.text
        );
        Action::PostInput {
            session: self.session.clone(),
            input_id: input.id,
            generation: self.generation,
            path: format!("/api/session/{}/synthetic", self.session),
            body: json!({
                "text": framed,
                "agentTurn": true,
                "delivery": "steer",
            }),
        }
    }

    fn flush_mail(&mut self) -> Vec<Action> {
        if self.executing {
            return Vec::new();
        }
        let pending: Vec<Input> = self.waiting_mail.drain(..).collect();
        pending
            .into_iter()
            .map(|input| self.synthetic_action(input))
            .collect()
    }

    fn offer(&mut self, offered: Vec<Offered>) {
        let commands = offered.iter().flat_map(|it| {
            let prefixes: &[Prefix] = match (&it.id, it.is_agent()) {
                (None, _) => &[Prefix::Slash],
                (Some(_), false) => &[Prefix::Slash, Prefix::At],
                (Some(_), true) => &[Prefix::At],
            };
            prefixes.iter().map(|&prefix| AgentCommand {
                prefix,
                name: it.called().to_owned(),
                description: it.description.clone().unwrap_or_default(),
                hint: None,
                built_in: None,
            })
        });
        let built_in = BUILT_IN.map(|(name, built_in)| AgentCommand::built_in(name, built_in));
        self.tell(Update::Commands(commands.chain(built_in).collect()));
        self.offered = offered;
    }

    /// Nothing more comes of this input.
    fn settle(&mut self, input_id: InputId, outcome: Outcome) -> Option<Action> {
        if !self.executing {
            self.tell(Update::Signal(Signal::Working));
            self.tell(Update::Taken(input_id));
            self.finish_turn(outcome, None);
            return None;
        }
        self.tell(Update::Taken(input_id));
        if let Outcome::Failed { reason, .. } = outcome {
            self.tell(Update::Entry(Entry::Notice(Notice::Remark(reason))));
        }
        None
    }

    fn note_posted(
        &mut self,
        session: &str,
        input_id: InputId,
        generation: u64,
        reply: Result<Value, crate::OpenError>,
    ) -> Option<Action> {
        let reply = match reply {
            Ok(reply) => reply,
            Err(error) => {
                let reason = error.to_string();
                let retry_at = None;
                return self.settle(input_id, Outcome::Failed { reason, retry_at });
            }
        };
        let Some(inbox_id) = wire::inbox_id(&reply) else {
            self.tell(Update::Taken(input_id));
            return None;
        };
        if generation < self.generation || self.session != session {
            return Some(Action::DeleteInbox {
                session: session.to_owned(),
                inbox_id,
            });
        }
        if self.early_delivered.remove(&inbox_id) {
            self.tell(Update::Taken(input_id));
        } else {
            self.by_inbox.insert(inbox_id.clone(), input_id);
            self.undelivered.insert(inbox_id);
        }
        None
    }

    /// What the user has written for the shell has ended.
    fn ran(&mut self, end: ToolEnd, output: String) {
        let Some(command) = self.users_command.take() else {
            return;
        };
        if let Some(call) = self.reporter.running(&command.input.to_string()) {
            self.tell(Update::Entry(Entry::Tool { call, end, output }));
        }
        if !self.executing {
            let outcome = match end {
                ToolEnd::Canceled => Outcome::Interrupted,
                _ => Outcome::Completed,
            };
            self.finish_turn(outcome, None);
        }
    }

    fn interrupt(&mut self) -> Vec<Action> {
        let (mut actions, waking_only) = self.abort_active_turn();
        if let Some(command) = &mut self.users_command {
            command.is_to_end = true;
            let shell_id = command.shell_id.clone();
            actions.extend(shell_id.map(|shell_id| Action::EndShell { shell_id }));
        }
        actions.push(Action::InterruptSession {
            session: self.session.clone(),
        });
        if waking_only {
            self.tell(Update::Signal(Signal::Ended(Outcome::Interrupted)));
        }
        actions
    }

    /// Purges queued mail, undelivered/waking inboxes and active background shells in one step.
    fn abort_active_turn(&mut self) -> (Vec<Action>, bool) {
        self.generation += 1;
        self.waiting_mail.clear();
        let mut inbox_ids: Vec<String> = self.undelivered.drain().collect();
        for id in &inbox_ids {
            self.by_inbox.remove(id);
        }
        let waking: Vec<String> = self.turn.waking_inboxes.drain().collect();
        let has_waking = !waking.is_empty();
        inbox_ids.extend(waking);

        let awaiting_wake: Vec<String> = self.turn.awaiting_wake_shells.drain().collect();
        let has_awaiting_wake = !awaiting_wake.is_empty();
        for shell_id in awaiting_wake {
            self.cancelled_shells.insert(shell_id);
        }
        self.turn.woken_shells.clear();

        let bg_shells: Vec<String> = self.turn.background_shells.drain().collect();
        for shell_id in &bg_shells {
            self.cancelled_shells.insert(shell_id.clone());
        }
        let waking_only =
            !self.executing && bg_shells.is_empty() && (has_waking || has_awaiting_wake);

        let mut actions = Vec::with_capacity(inbox_ids.len() + bg_shells.len());
        for inbox_id in inbox_ids {
            actions.push(Action::DeleteInbox {
                session: self.session.clone(),
                inbox_id,
            });
        }
        for shell_id in bg_shells {
            actions.push(Action::CancelShell { shell_id });
        }
        (actions, waking_only)
    }

    fn answer(&mut self, inquiry: &InquiryId, response: Response) -> Vec<Action> {
        if !self.reporter.answer(inquiry, response.clone()) {
            return Vec::new();
        }
        let Some(asked) = self.asked.remove(inquiry) else {
            return Vec::new();
        };
        match (asked, response) {
            (
                Asked::Permission {
                    session_id,
                    req_id,
                    call_id,
                    action,
                    save,
                    resources,
                },
                Response::Approval(choice),
            ) => match choice.as_str() {
                "session" => {
                    let patterns = if !save.is_empty() {
                        save
                    } else if !resources.is_empty() {
                        resources
                    } else {
                        vec!["*".into()]
                    };
                    for pattern in patterns {
                        self.session_allows.push((action.clone(), pattern));
                    }
                    vec![
                        Action::ConfigureSession {
                            session: session_id.clone(),
                            settings: self.settings.clone(),
                            allows: self.session_allows.clone(),
                            instructions: None,
                            report_model_error: false,
                        },
                        Action::ReplyPermission {
                            session: session_id,
                            req_id,
                            decision: "once",
                        },
                    ]
                }
                "reject" => {
                    self.denied_calls.insert(call_id);
                    vec![Action::ReplyPermission {
                        session: session_id,
                        req_id,
                        decision: "reject",
                    }]
                }
                "once" => vec![Action::ReplyPermission {
                    session: session_id,
                    req_id,
                    decision: "once",
                }],
                _ => Vec::new(),
            },
            (
                Asked::Form {
                    session_id,
                    form_id,
                    fields,
                },
                Response::Answers(answers),
            ) => {
                let mut answer = Map::new();
                for (field, chosen) in fields.iter().zip(answers) {
                    let value = if field.multiselect {
                        json!(chosen)
                    } else {
                        json!(chosen.into_iter().next().unwrap_or_default())
                    };
                    answer.insert(field.key.clone(), value);
                }
                vec![Action::ReplyForm {
                    session: session_id,
                    form_id,
                    answer,
                }]
            }
            _ => Vec::new(),
        }
    }

    fn change(&mut self, settings: Settings) -> Vec<Action> {
        let requested = settings
            .selection
            .model
            .as_deref()
            .or(self.defaults.model.as_deref());
        self.reporter.set_requested_model(requested);
        self.settings = settings.clone();
        vec![Action::ConfigureSession {
            session: self.session.clone(),
            settings,
            allows: self.session_allows.clone(),
            instructions: None,
            report_model_error: true,
        }]
    }

    fn adopt_session(&mut self, new_session: String) -> Vec<Action> {
        let open_inquiries: Vec<InquiryId> = self.asked.drain().map(|(id, _)| id).collect();
        for id in open_inquiries {
            self.tell(Update::Withdrawn(id));
        }
        self.turn = TurnState::default();
        self.session = new_session.clone();
        self.session_allows.clone_from(&self.given);
        self.waiting_mail.clear();
        self.by_inbox.clear();
        self.early_delivered.clear();
        self.undelivered.clear();
        self.denied_calls.clear();
        self.executing = false;
        self.cancelled_shells.clear();
        self.tell(Update::NativeId(new_session.clone()));
        self.tell(Update::Signal(Signal::Ready));
        vec![Action::ConfigureSession {
            session: new_session,
            settings: self.settings.clone(),
            allows: Vec::new(),
            instructions: Some(self.instructions.clone()),
            report_model_error: false,
        }]
    }

    fn hear(&mut self, event: Event) -> Vec<Action> {
        match event {
            Event::SessionChanged {
                session_id: Some(sid),
                has_parent: true,
            } => {
                self.subagent_sessions.insert(sid);
            }
            Event::SessionShown { session_id } if self.is_terminal => {
                if !self.subagent_sessions.contains(&session_id) {
                    self.shown = true;
                    if !self.is_shown(&session_id) {
                        return self.adopt_session(session_id);
                    }
                }
            }
            Event::InboxEnqueued {
                session_id,
                inbox_id: Some(inbox_id),
                background_shell: Some(shell_id),
            } if self.is_shown(&session_id) => {
                if self.cancelled_shells.contains(&shell_id) {
                    return vec![Action::DeleteInbox {
                        session: session_id,
                        inbox_id,
                    }];
                }
                if !self.turn.awaiting_wake_shells.remove(&shell_id) {
                    self.turn.woken_shells.insert(shell_id);
                }
                self.turn.waking_inboxes.insert(inbox_id);
            }
            Event::InboxDelivered {
                session_id,
                inbox_id: Some(inbox_id),
            } if self.is_shown(&session_id) => {
                self.turn.waking_inboxes.remove(&inbox_id);
                self.undelivered.remove(&inbox_id);
                if let Some(input_id) = self.by_inbox.remove(&inbox_id) {
                    self.tell(Update::Taken(input_id));
                } else {
                    self.early_delivered.insert(inbox_id);
                }
            }
            Event::CommandsChanged => return vec![Action::ListCommands],
            Event::ExecutionStarted { session_id } if self.is_shown(&session_id) => {
                self.executing = true;
                self.turn.attempts = 0;
                self.tell(Update::NativeId(session_id));
                self.tell(Update::Signal(Signal::Working));
            }
            Event::StepStarted {
                session_id,
                model: Some(model),
            } if self.is_shown(&session_id) => {
                self.model = model;
            }
            Event::StepFirstToken { session_id } if self.is_shown(&session_id) => {
                self.turn.attempts = 0;
            }
            Event::TextDelta { session_id, delta }
                if self.is_shown(&session_id) && !delta.is_empty() =>
            {
                self.tell(Update::Writing(Passage::Text(delta)));
            }
            Event::ReasoningDelta { session_id, delta }
                if self.is_shown(&session_id) && !delta.is_empty() =>
            {
                self.tell(Update::Writing(Passage::Reasoning(delta)));
            }
            Event::ToolInputStarted {
                session_id,
                id,
                name,
            } if self.is_shown(&session_id) => {
                self.turn.tool_names.insert(id, name);
            }
            Event::ToolCalled {
                session_id,
                id,
                tool,
                input,
            } if self.is_shown(&session_id) => {
                let name = self
                    .turn
                    .tool_names
                    .get(&id)
                    .cloned()
                    .or(tool)
                    .unwrap_or_default();
                if let Some(steps) = tools::steps(&name, &input) {
                    self.tell(Update::Steps(steps));
                }
                if tools::is_hidden(&name) {
                    return Vec::new();
                }
                let (call, snapshot) = tools::call(
                    id.clone(),
                    &name,
                    &input,
                    &self.folder,
                    &self.defaults.mcp_servers,
                );
                if let Some(snapshot) = snapshot {
                    self.turn.snapshots.insert(id.clone(), snapshot);
                }
                self.turn.known_calls.insert(id, call.clone());
                self.tell(Update::Running(Running {
                    call,
                    output: String::new(),
                }));
            }
            Event::ToolProgress {
                session_id,
                id,
                shell_id,
                delta,
                output,
            } if self.is_shown(&session_id) => {
                if let Some(shell_id) = shell_id {
                    self.turn.call_to_shell.insert(id.clone(), shell_id);
                }
                if let Some(delta) = delta {
                    self.reporter.printed(&id, &delta);
                } else if let Some(output) = output
                    && let Some(call) = self.reporter.running(&id)
                {
                    self.tell(Update::Running(Running { call, output }));
                }
            }
            Event::ShellCreated {
                shell_id,
                session_id,
                call_id,
                file,
            } if self.is_shown(&session_id) => {
                if !call_id.is_empty() {
                    self.turn
                        .call_to_shell
                        .insert(call_id.clone(), shell_id.clone());
                }
                self.turn.running_shells.insert(
                    shell_id,
                    RunningShell {
                        session_id,
                        call_id,
                        file,
                    },
                );
            }
            Event::ShellOutput { shell_id, delta } => {
                let call_id = self
                    .turn
                    .running_shells
                    .get(&shell_id)
                    .map(|it| it.call_id.clone())
                    .or_else(|| {
                        self.turn
                            .background_calls
                            .get(&shell_id)
                            .map(|(call, _)| call.id.clone())
                    });
                if let Some(call_id) = call_id {
                    self.reporter.printed(&call_id, &delta);
                }
            }
            Event::ShellExited {
                shell_id,
                succeeded,
            } => {
                let running = self.turn.running_shells.remove(&shell_id);
                self.turn.background_shells.remove(&shell_id);
                let was_cancelled = self.cancelled_shells.contains(&shell_id);
                if let Some((call, file)) = self.turn.background_calls.remove(&shell_id) {
                    if was_cancelled {
                        self.turn.woken_shells.remove(&shell_id);
                        if !self.executing && self.turn.background_calls.is_empty() {
                            let usage = self.take_nonzero_usage();
                            self.turn = TurnState::default();
                            self.finish_turn(Outcome::Interrupted, usage);
                        }
                        return Vec::new();
                    }
                    if !self.turn.woken_shells.remove(&shell_id) {
                        self.turn.awaiting_wake_shells.insert(shell_id);
                    }
                    let end = if succeeded {
                        ToolEnd::Succeeded
                    } else {
                        ToolEnd::Failed
                    };
                    let output = file
                        .or_else(|| running.and_then(|it| it.file))
                        .and_then(|path| fs::read_to_string(path).ok())
                        .unwrap_or_default();
                    self.tell(Update::Entry(Entry::Tool { call, end, output }));
                }
            }
            Event::UsersShellStarted {
                session_id,
                shell_id,
            } if self.is_shown(&session_id) => {
                if let Some(command) = &mut self.users_command {
                    command.shell_id = Some(shell_id.clone());
                    if command.is_to_end {
                        return vec![Action::EndShell { shell_id }];
                    }
                }
            }
            Event::UsersShellEnded {
                shell_id,
                end,
                output,
            } => {
                let runs = self.users_command.as_ref();
                if runs.is_some_and(|it| it.shell_id.as_ref() == Some(&shell_id)) {
                    self.ran(end, output);
                }
            }
            Event::ToolSuccess {
                session_id,
                id,
                content,
                metadata,
            } if self.is_shown(&session_id) => {
                let name = self.turn.tool_names.remove(&id).unwrap_or_default();
                let snapshot = self.turn.snapshots.remove(&id);
                let known = self
                    .reporter
                    .running(&id)
                    .or_else(|| self.turn.known_calls.remove(&id));
                self.turn.known_calls.remove(&id);
                if tools::is_hidden(&name) {
                    return Vec::new();
                }
                let Some(mut call) = known else {
                    return Vec::new();
                };
                if let Some(shell_id) = self.turn.call_to_shell.remove(&id)
                    && let Some(running) = self.turn.running_shells.get(&shell_id)
                    && running.session_id == session_id
                {
                    if self.cancelled_shells.contains(&shell_id) {
                        return vec![Action::CancelShell { shell_id }];
                    }
                    let file = running.file.clone();
                    self.turn.background_shells.insert(shell_id.clone());
                    self.turn.background_calls.insert(shell_id, (call, file));
                    return Vec::new();
                }
                let (end, output) = tools::finish_success(&mut call, snapshot, &content, &metadata);
                self.tell(Update::Entry(Entry::Tool { call, end, output }));
            }
            Event::ToolFailed {
                session_id,
                id,
                reason,
                permission_error,
            } if self.is_shown(&session_id) => {
                let name = self.turn.tool_names.remove(&id).unwrap_or_default();
                self.turn.snapshots.remove(&id);
                self.turn.call_to_shell.remove(&id);
                let known = self
                    .reporter
                    .running(&id)
                    .or_else(|| self.turn.known_calls.remove(&id));
                self.turn.known_calls.remove(&id);
                let was_denied = self.denied_calls.remove(&id);
                if tools::is_hidden(&name) {
                    return Vec::new();
                }
                let Some(call) = known else {
                    return Vec::new();
                };
                let lower = reason.to_ascii_lowercase();
                let is_denied = was_denied
                    || permission_error
                    || lower.contains("rejected permission")
                    || lower.contains("permission denied");
                let is_canceled = !is_denied
                    && (lower.contains("aborted")
                        || lower.contains("interrupted")
                        || lower.contains("cancelled")
                        || lower.contains("canceled"));
                let end = if is_denied {
                    ToolEnd::Denied
                } else if is_canceled {
                    ToolEnd::Canceled
                } else {
                    ToolEnd::Failed
                };
                self.tell(Update::Entry(Entry::Tool {
                    call,
                    end,
                    output: reason,
                }));
            }
            Event::PermissionAsked(PermissionRequest {
                session_id,
                req_id,
                call_id,
                action,
                resources,
                save,
            }) if self.is_shown(&session_id) => {
                let call = self
                    .reporter
                    .running(&call_id)
                    .or_else(|| self.turn.known_calls.get(&call_id).cloned())
                    .unwrap_or_else(|| {
                        tools::fallback_call(
                            call_id.clone(),
                            &action,
                            &resources,
                            &self.defaults.mcp_servers,
                        )
                    });
                let scope = (!save.is_empty()).then(|| save.join(", "));
                let approvals = vec![
                    Approval {
                        id: "once".into(),
                        effect: Effect::AllowOnce,
                        scope: None,
                    },
                    Approval {
                        id: "session".into(),
                        effect: Effect::AllowForSession,
                        scope,
                    },
                    Approval {
                        id: "reject".into(),
                        effect: Effect::Deny,
                        scope: None,
                    },
                ];
                let id = InquiryId(req_id.clone());
                self.asked.insert(
                    id.clone(),
                    Asked::Permission {
                        session_id,
                        req_id,
                        call_id,
                        action,
                        save,
                        resources,
                    },
                );
                self.tell(Update::Asking(Inquiry {
                    id,
                    subject: Subject::Tool {
                        call,
                        reason: None,
                        approvals,
                    },
                }));
            }
            Event::PermissionReplied { req_id, rejected } => {
                let id = InquiryId(req_id);
                let removed = self.asked.remove(&id);
                if rejected && let Some(Asked::Permission { call_id, .. }) = removed {
                    self.denied_calls.insert(call_id);
                }
                self.tell(Update::Withdrawn(id));
            }
            Event::FormCreated(FormRequest {
                session_id,
                form_id,
                fields: raw_fields,
            }) if self.is_shown(&session_id) => {
                let mut decisions = Vec::with_capacity(raw_fields.len());
                let mut fields = Vec::with_capacity(raw_fields.len());
                for field in raw_fields {
                    let answers = field
                        .options
                        .into_iter()
                        .map(|opt| Answer {
                            text: opt.text,
                            detail: opt.detail,
                            recommended: false,
                        })
                        .collect();
                    decisions.push(Decision {
                        question: field.question,
                        answers,
                        several: field.multiselect,
                        changes_of: None,
                    });
                    fields.push(FormField {
                        key: field.key,
                        multiselect: field.multiselect,
                    });
                }
                let id = InquiryId(form_id.clone());
                self.asked.insert(
                    id.clone(),
                    Asked::Form {
                        session_id,
                        form_id,
                        fields,
                    },
                );
                self.tell(Update::Asking(Inquiry {
                    id,
                    subject: Subject::Decisions(decisions),
                }));
            }
            Event::FormClosed { form_id } => {
                let id = InquiryId(form_id);
                self.asked.remove(&id);
                self.tell(Update::Withdrawn(id));
            }
            Event::StepEnded {
                session_id,
                input,
                cached,
                output,
                total,
            } if self.is_shown(&session_id) => {
                self.turn.attempts = 0;
                self.turn.used.input += input;
                self.turn.used.cached += cached;
                self.turn.used.output += output;
                let model = if self.model.is_empty() {
                    self.settings
                        .selection
                        .model
                        .clone()
                        .or_else(|| self.defaults.model.clone())
                        .unwrap_or_default()
                } else {
                    self.model.clone()
                };
                self.tell(Update::Context(Context {
                    model,
                    used: total,
                    window: None,
                }));
            }
            Event::RetryScheduled { session_id, reason } if self.is_shown(&session_id) => {
                self.turn.attempts += 1;
                self.tell(Update::Retrying(Retry {
                    reason,
                    attempt: self.turn.attempts,
                    last: None,
                    delay: None,
                }));
            }
            Event::Compacted { session_id } if self.is_shown(&session_id) => {
                self.tell(Update::Entry(Entry::Notice(Notice::Compacted)));
            }
            Event::NotCompacted {
                session_id,
                is_wanted,
                reason,
            } if self.is_shown(&session_id) => match is_wanted {
                true => self.turn.failure = Some(reason),
                false => self.tell(Update::Entry(Entry::Notice(Notice::Remark(reason)))),
            },
            Event::ExecutionSucceeded { session_id } if self.is_shown(&session_id) => {
                self.executing = false;
                let waiting_on_background = !self.turn.background_calls.is_empty()
                    || !self.turn.awaiting_wake_shells.is_empty()
                    || !self.turn.waking_inboxes.is_empty();
                let actions = self.flush_mail();
                if waiting_on_background {
                    return actions;
                }
                let turn = mem::take(&mut self.turn);
                let failed = |reason| Outcome::Failed {
                    reason,
                    retry_at: None,
                };
                let outcome = turn.failure.map_or(Outcome::Completed, failed);
                self.finish_turn(outcome, Some(turn.used));
                return actions;
            }
            Event::ExecutionInterrupted { session_id } if self.is_shown(&session_id) => {
                self.executing = false;
                let (actions, _) = self.abort_active_turn();
                let usage = self.take_nonzero_usage();
                self.turn = TurnState::default();
                self.finish_turn(Outcome::Interrupted, usage);
                return actions;
            }
            Event::ExecutionFailed { session_id, reason } if self.is_shown(&session_id) => {
                self.executing = false;
                let usage = self.take_nonzero_usage();
                self.turn = TurnState::default();
                self.finish_turn(
                    Outcome::Failed {
                        reason,
                        retry_at: None,
                    },
                    usage,
                );
                return self.flush_mail();
            }
            _ => {}
        }
        Vec::new()
    }

    fn take_nonzero_usage(&mut self) -> Option<Usage> {
        let usage = mem::take(&mut self.turn.used);
        (usage != Usage::default()).then_some(usage)
    }

    fn finish_turn(&mut self, outcome: Outcome, usage: Option<Usage>) {
        self.asked.clear();
        self.tell(Update::Entry(Entry::Ended {
            outcome: outcome.clone(),
            usage,
        }));
        self.tell(Update::Signal(Signal::Ended(outcome)));
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
