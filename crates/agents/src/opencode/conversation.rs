//! A live OpenCode conversation over HTTP and Server-Sent Events, shared across Chat and Terminal.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs, mem,
    path::PathBuf,
    sync::{
        Arc, Condvar, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::Duration,
};

use mia_bridge::{HookInput, HookOutput, Responder};
use mia_domain::{
    Answer, Approval, Context, Decision, Effect, Entry, InputId, Inquiry, InquiryId, Notice,
    Outcome, Passage, Response, Retry, Running, Signal, Subject, ToolCall, ToolEnd, Update, Usage,
};
use mia_terminal::{Event, State as TermState, Status, Terminal};
use serde_json::{Map, Value, json};

use super::{
    Defaults, apply_instructions, model_ref, permission_rules,
    server::Client,
    tools::{self, Snapshot},
};
use crate::{Author, Connection, Input, Settings, Setup, program::Said, reporter::Reporter};

const GRACE: Duration = Duration::from_secs(5);

pub struct Conversation {
    client: Arc<Client>,
    shared: Arc<Shared>,
    orders: Sender<Order>,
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
    reporter: Reporter,
    defaults: Defaults,
    instructions: String,
    folder: PathBuf,
    interrupt_gen: AtomicU64,
    sending: Mutex<()>,
    shown: (Mutex<bool>, Condvar),
    state: Mutex<SessionState>,
    asked: Mutex<HashMap<InquiryId, Asked>>,
}

struct SessionState {
    session: String,
    settings: Settings,
    session_allows: Vec<(String, String)>,
    waiting_mail: VecDeque<Input>,
    by_inbox: HashMap<String, InputId>,
    early_delivered: HashSet<String>,
    undelivered: HashSet<String>,
    denied_calls: HashSet<String>,
    executing: bool,
    background_shells: HashSet<String>,
    cancelled_shells: HashSet<String>,
    waking_inboxes: HashSet<String>,
}

enum Order {
    Send { input: Input, generation: u64 },
    FlushMail,
    Interrupt { generation: u64 },
    Answer { asked: Asked, response: Response },
    Change(Settings),
    AdoptSession(String),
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

pub(crate) struct Opened {
    pub client: Client,
    pub events: Receiver<Said>,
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
        let settings = setup.settings;
        let instructions = setup.instructions;
        let folder = setup.folder.path().to_owned();
        let client = Arc::new(client);
        let shared = Arc::new(Shared {
            reporter,
            defaults,
            instructions,
            folder,
            interrupt_gen: AtomicU64::new(0),
            sending: Mutex::new(()),
            shown: (Mutex::new(false), Condvar::new()),
            state: Mutex::new(SessionState {
                session: session.clone(),
                settings,
                session_allows: Vec::new(),
                waiting_mail: VecDeque::new(),
                by_inbox: HashMap::new(),
                early_delivered: HashSet::new(),
                undelivered: HashSet::new(),
                denied_calls: HashSet::new(),
                executing: false,
                background_shells: HashSet::new(),
                cancelled_shells: HashSet::new(),
                waking_inboxes: HashSet::new(),
            }),
            asked: Mutex::new(HashMap::new()),
        });

        let is_terminal = terminal.is_some();
        let (orders_tx, orders_rx) = mpsc::channel::<Order>();
        spawn_worker(
            Arc::downgrade(&client),
            shared.clone(),
            is_terminal,
            orders_rx,
        );
        match &terminal {
            None => shared.reporter.tell(Update::Signal(Signal::Ready)),
            Some(term) => follow_terminal(term.clone(), shared.clone(), Arc::downgrade(&client)),
        }

        let reader_terminal = terminal.clone();
        let reader_orders = orders_tx.clone();
        let reader_shared = shared.clone();
        let reader_client = Arc::downgrade(&client);
        thread::spawn(move || {
            let mut reader = Reader {
                client: reader_client,
                shared: reader_shared,
                orders: reader_orders,
                is_terminal,
                model: String::new(),
                attempts: 0,
                used: Usage::default(),
                tool_names: HashMap::new(),
                known_calls: HashMap::new(),
                snapshots: HashMap::new(),
                running_shells: HashMap::new(),
                call_to_shell: HashMap::new(),
                background_calls: HashMap::new(),
                subagent_sessions: HashSet::new(),
            };
            let crash = loop {
                match events.recv() {
                    Ok(Said::Line(line)) => {
                        if let Ok(event) = serde_json::from_str::<Value>(&line) {
                            reader.hear(event);
                        }
                    }
                    Ok(Said::End(crash)) => break crash,
                    Err(_) => break None,
                }
            };
            if let Some(term) = reader_terminal {
                term.stop(GRACE);
                term.wait();
            }
            if let Some(crash) = crash {
                reader
                    .shared
                    .reporter
                    .tell(Update::Entry(Entry::Notice(Notice::Crashed(crash))));
            }
            reader.shared.reporter.tell(Update::Signal(Signal::Exited));
        });

        Self {
            client,
            shared,
            orders: orders_tx,
            terminal,
        }
    }
}

fn follow_terminal(terminal: Arc<Terminal>, shared: Arc<Shared>, client: std::sync::Weak<Client>) {
    let events = terminal.subscribe();
    thread::spawn(move || {
        let is_idle =
            |status: &Option<Status>| status.as_ref().map(|it| it.state) == Some(TermState::Idle);
        let mut is_ready = is_idle(&terminal.status());
        while !is_ready
            && terminal.exit().is_none()
            && let Some(event) = events.next_blocking()
        {
            is_ready = matches!(&event, Event::Status(status) if is_idle(status));
        }
        if is_ready {
            let (shown_lock, shown_cvar) = &shared.shown;
            let guard = lock(shown_lock);
            let _ = shown_cvar.wait_timeout_while(guard, Duration::from_secs(10), |shown| {
                !*shown && terminal.exit().is_none()
            });
            if terminal.exit().is_none() {
                shared.reporter.tell(Update::Signal(Signal::Ready));
            }
        }
        terminal.wait();
        shared.shown.1.notify_all();
        if let Some(client) = client.upgrade() {
            client.end();
        }
    });
}

fn post_synthetic(client: &Client, shared: &Shared, session: &str, input: Input, generation: u64) {
    let framed = format!(
        "The following is a message from Mia or another bot, not from the user:\n\n{}",
        input.text
    );
    let body = json!({
        "text": framed,
        "agentTurn": true,
        "delivery": "steer",
    });
    match client.ask(
        "POST",
        &format!("/api/session/{session}/synthetic"),
        Some(&body),
    ) {
        Ok(reply) => record_inbox(client, shared, session, input.id, generation, &reply),
        Err(error) => {
            shared
                .reporter
                .tell(Update::Entry(Entry::Notice(Notice::Remark(
                    error.to_string(),
                ))));
        }
    }
}

fn record_inbox(
    client: &Client,
    shared: &Shared,
    session: &str,
    input_id: InputId,
    generation: u64,
    reply: &Value,
) {
    let inbox_id = reply["data"]["id"]
        .as_str()
        .or_else(|| reply["data"]["inboxID"].as_str())
        .map(str::to_owned);
    if let Some(inbox_id) = inbox_id {
        if generation < shared.interrupt_gen.load(Ordering::Acquire) {
            let _ = client.call(
                "DELETE",
                &format!("/api/session/{session}/inbox/{inbox_id}"),
                None,
            );
            return;
        }
        let mut state = lock(&shared.state);
        if state.early_delivered.remove(&inbox_id) {
            drop(state);
            shared.reporter.tell(Update::Taken(input_id));
        } else {
            state.by_inbox.insert(inbox_id.clone(), input_id);
            state.undelivered.insert(inbox_id);
        }
    } else {
        shared.reporter.tell(Update::Taken(input_id));
    }
}

fn spawn_worker(
    client: std::sync::Weak<Client>,
    shared: Arc<Shared>,
    is_terminal: bool,
    orders: Receiver<Order>,
) {
    thread::spawn(move || {
        while let Ok(order) = orders.recv() {
            let Some(client) = client.upgrade() else {
                break;
            };
            match order {
                Order::Send { input, generation } => {
                    let _sending = lock(&shared.sending);
                    if generation < shared.interrupt_gen.load(Ordering::Acquire) {
                        continue;
                    }
                    match input.author {
                        Author::User => {
                            let session = lock(&shared.state).session.clone();
                            let files: Vec<Value> = input
                                .pictures
                                .iter()
                                .map(|path| {
                                    let name = path
                                        .file_name()
                                        .map(|n| n.to_string_lossy().into_owned())
                                        .unwrap_or_else(|| "image.png".into());
                                    json!({
                                        "uri": format!("file://{}", path.display()),
                                        "name": name,
                                    })
                                })
                                .collect();
                            let mut body = json!({
                                "text": input.text,
                                "delivery": "steer",
                            });
                            if !files.is_empty() {
                                body["files"] = Value::Array(files);
                            }
                            match client.ask(
                                "POST",
                                &format!("/api/session/{session}/prompt"),
                                Some(&body),
                            ) {
                                Ok(reply) => {
                                    record_inbox(
                                        &client, &shared, &session, input.id, generation, &reply,
                                    );
                                }
                                Err(error) => {
                                    shared.reporter.tell(Update::Entry(Entry::Notice(
                                        Notice::Remark(error.to_string()),
                                    )));
                                }
                            }
                        }
                        Author::Other => {
                            let immediate = {
                                let mut state = lock(&shared.state);
                                if is_terminal && state.executing {
                                    state.waiting_mail.push_back(input);
                                    None
                                } else {
                                    Some((state.session.clone(), input))
                                }
                            };
                            if let Some((session, input)) = immediate {
                                post_synthetic(&client, &shared, &session, input, generation);
                            }
                        }
                    }
                }
                Order::FlushMail => {
                    let _sending = lock(&shared.sending);
                    let generation = shared.interrupt_gen.load(Ordering::Acquire);
                    let (session, pending): (String, Vec<Input>) = {
                        let mut state = lock(&shared.state);
                        if state.executing {
                            continue;
                        }
                        (
                            state.session.clone(),
                            state.waiting_mail.drain(..).collect(),
                        )
                    };
                    for input in pending {
                        if generation < shared.interrupt_gen.load(Ordering::Acquire) {
                            break;
                        }
                        post_synthetic(&client, &shared, &session, input, generation);
                    }
                }
                Order::Interrupt { generation } => {
                    let _ = generation;
                    let _sending = lock(&shared.sending);
                    let (session, undelivered, bg_shells, waking_only) = {
                        let mut state = lock(&shared.state);
                        state.waiting_mail.clear();
                        let mut undelivered: Vec<String> = state.undelivered.drain().collect();
                        for id in &undelivered {
                            state.by_inbox.remove(id);
                        }
                        let waking: Vec<String> = state.waking_inboxes.drain().collect();
                        let has_waking = !waking.is_empty();
                        undelivered.extend(waking);
                        let bg_shells: Vec<String> = state.background_shells.drain().collect();
                        for shell_id in &bg_shells {
                            state.cancelled_shells.insert(shell_id.clone());
                        }
                        let waking_only = !state.executing && bg_shells.is_empty() && has_waking;
                        (state.session.clone(), undelivered, bg_shells, waking_only)
                    };
                    for inbox_id in undelivered {
                        let _ = client.call(
                            "DELETE",
                            &format!("/api/session/{session}/inbox/{inbox_id}"),
                            None,
                        );
                    }
                    for shell_id in &bg_shells {
                        let _ = client.call(
                            "POST",
                            &format!("/api/experimental/job/{shell_id}/cancel?quiet=true"),
                            None,
                        );
                    }
                    let _ = client.call(
                        "POST",
                        &format!("/api/session/{session}/interrupt"),
                        Some(&json!({})),
                    );
                    if waking_only {
                        shared
                            .reporter
                            .tell(Update::Signal(Signal::Ended(Outcome::Interrupted)));
                    }
                }
                Order::Answer { asked, response } => match (asked, response) {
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
                    ) => {
                        let decision = match choice.as_str() {
                            "session" => {
                                let patterns = if !save.is_empty() {
                                    save
                                } else if !resources.is_empty() {
                                    resources
                                } else {
                                    vec!["*".into()]
                                };
                                let rules = {
                                    let mut state = lock(&shared.state);
                                    for pattern in patterns {
                                        state.session_allows.push((action.clone(), pattern));
                                    }
                                    permission_rules(
                                        state.settings.permission,
                                        &state.session_allows,
                                    )
                                };
                                let _ = client.call(
                                    "PATCH",
                                    &format!("/api/session/{session_id}"),
                                    Some(&json!({"permissions": rules})),
                                );
                                "once"
                            }
                            "reject" => {
                                lock(&shared.state).denied_calls.insert(call_id);
                                "reject"
                            }
                            _ => "once",
                        };
                        let _ = client.call(
                            "POST",
                            &format!("/api/session/{session_id}/permission/{req_id}/reply"),
                            Some(&json!({"decision": decision})),
                        );
                    }
                    (
                        Asked::Form {
                            session_id,
                            form_id,
                            fields,
                        },
                        Response::Answers(answers),
                    ) => {
                        let mut map = Map::new();
                        for (field, chosen) in fields.iter().zip(answers) {
                            let val = if field.multiselect {
                                json!(chosen)
                            } else {
                                json!(chosen.into_iter().next().unwrap_or_default())
                            };
                            map.insert(field.key.clone(), val);
                        }
                        let _ = client.call(
                            "POST",
                            &format!("/api/session/{session_id}/form/{form_id}/reply"),
                            Some(&json!({"answer": map})),
                        );
                    }
                    _ => {}
                },
                Order::Change(settings) => {
                    let (session, rules) = {
                        let mut state = lock(&shared.state);
                        state.settings = settings.clone();
                        let rules = permission_rules(settings.permission, &state.session_allows);
                        (state.session.clone(), rules)
                    };
                    let _ = client.call(
                        "PATCH",
                        &format!("/api/session/{session}"),
                        Some(&json!({"permissions": rules})),
                    );
                    if let Some(model) = model_ref(&shared.defaults, &settings.selection) {
                        let (status, body) = client
                            .call(
                                "POST",
                                &format!("/api/session/{session}/model"),
                                Some(&json!({"model": model})),
                            )
                            .unwrap_or((500, Value::Null));
                        if !(200..300).contains(&status) {
                            let reason = super::server::error_message(status, &body);
                            shared
                                .reporter
                                .tell(Update::Entry(Entry::Notice(Notice::Remark(reason))));
                        }
                    }
                }
                Order::AdoptSession(new_session) => {
                    let (settings, rules) = {
                        let mut state = lock(&shared.state);
                        state.session = new_session.clone();
                        state.session_allows.clear();
                        state.waiting_mail.clear();
                        state.by_inbox.clear();
                        state.early_delivered.clear();
                        state.undelivered.clear();
                        state.denied_calls.clear();
                        state.executing = false;
                        state.background_shells.clear();
                        state.cancelled_shells.clear();
                        state.waking_inboxes.clear();
                        let rules = permission_rules(state.settings.permission, &[]);
                        (state.settings.clone(), rules)
                    };
                    let _ = client.call(
                        "PATCH",
                        &format!("/api/session/{new_session}"),
                        Some(&json!({"permissions": rules})),
                    );
                    if let Some(model) = model_ref(&shared.defaults, &settings.selection) {
                        let _ = client.call(
                            "POST",
                            &format!("/api/session/{new_session}/model"),
                            Some(&json!({"model": model})),
                        );
                    }
                    let _ = apply_instructions(&client, &new_session, &shared.instructions);
                    shared.reporter.tell(Update::NativeId(new_session));
                    shared.reporter.tell(Update::Signal(Signal::Ready));
                }
            }
        }
    });
}

impl Connection for Conversation {
    fn send(&self, input: Input) {
        let generation = self.shared.interrupt_gen.load(Ordering::Acquire);
        let _ = self.orders.send(Order::Send { input, generation });
    }

    fn interrupt(&self) {
        let generation = self.shared.interrupt_gen.fetch_add(1, Ordering::AcqRel) + 1;
        let _ = self.orders.send(Order::Interrupt { generation });
    }

    fn answer(&self, inquiry: &InquiryId, response: Response) {
        let compatible = {
            let asked = lock(&self.shared.asked);
            matches!(
                (asked.get(inquiry), &response),
                (Some(Asked::Permission { .. }), Response::Approval(_))
                    | (Some(Asked::Form { .. }), Response::Answers(_))
            )
        };
        if !compatible {
            return;
        }
        let Some(asked) = lock(&self.shared.asked).remove(inquiry) else {
            return;
        };
        if self.shared.reporter.answer(inquiry, response.clone()) {
            let _ = self.orders.send(Order::Answer { asked, response });
        }
    }

    fn change(&self, settings: Settings) {
        let _ = self.orders.send(Order::Change(settings));
    }

    fn hook(&self, _: HookInput, _: Responder<HookOutput>) {}
}

struct Reader {
    client: std::sync::Weak<Client>,
    shared: Arc<Shared>,
    orders: Sender<Order>,
    is_terminal: bool,
    model: String,
    attempts: u32,
    used: Usage,
    tool_names: HashMap<String, String>,
    known_calls: HashMap<String, ToolCall>,
    snapshots: HashMap<String, Snapshot>,
    running_shells: HashMap<String, RunningShell>,
    call_to_shell: HashMap<String, String>,
    background_calls: HashMap<String, (ToolCall, Option<PathBuf>)>,
    subagent_sessions: HashSet<String>,
}

impl Reader {
    fn is_shown(&self, session_id: &str) -> bool {
        lock(&self.shared.state).session == session_id
    }

    fn tell(&self, update: Update) {
        self.shared.reporter.tell(update);
    }

    fn hear(&mut self, event: Value) {
        let event = if event["payload"].is_object() {
            &event["payload"]
        } else {
            &event
        };
        let Some(kind) = event["type"].as_str() else {
            return;
        };
        let data = if event["data"].is_object() {
            &event["data"]
        } else {
            &event["properties"]
        };

        match kind {
            "session.created" | "session.updated" => {
                let sid = data["sessionID"]
                    .as_str()
                    .or_else(|| data["session"]["id"].as_str())
                    .or_else(|| data["id"].as_str());
                let has_parent =
                    !data["parentID"].is_null() || !data["session"]["parentID"].is_null();
                if has_parent && let Some(sid) = sid {
                    self.subagent_sessions.insert(sid.to_owned());
                }
            }
            "session.metadata.updated" if self.is_terminal => {
                let sid = data["sessionID"]
                    .as_str()
                    .or_else(|| data["session"]["id"].as_str());
                let shown = !data["metadata"]["mia_shown"].is_null()
                    || !data["session"]["metadata"]["mia_shown"].is_null();
                if let Some(sid) = sid
                    && shown
                    && !self.subagent_sessions.contains(sid)
                {
                    if self.is_shown(sid) {
                        *lock(&self.shared.shown.0) = true;
                        self.shared.shown.1.notify_all();
                    } else {
                        self.reset_turn();
                        lock(&self.shared.asked).clear();
                        let _ = self.orders.send(Order::AdoptSession(sid.to_owned()));
                    }
                }
            }
            "session.inbox.enqueued" => {
                let Some(sid) = data["sessionID"].as_str() else {
                    return;
                };
                if !self.is_shown(sid) {
                    return;
                }
                if data["item"]["type"].as_str() == Some("synthetic")
                    && let Some(text) = data["item"]["payload"]["text"].as_str()
                    && text.starts_with("<background-result ")
                    && let Some(inbox_id) = data["inboxID"].as_str()
                {
                    let cancelled = background_shell_id(text)
                        .is_some_and(|sh| lock(&self.shared.state).cancelled_shells.contains(sh));
                    if cancelled {
                        if let Some(client) = self.client.upgrade() {
                            let _ = client.call(
                                "DELETE",
                                &format!("/api/session/{sid}/inbox/{inbox_id}"),
                                None,
                            );
                        }
                    } else {
                        lock(&self.shared.state)
                            .waking_inboxes
                            .insert(inbox_id.to_owned());
                    }
                }
            }
            "session.inbox.delivered" => {
                let Some(sid) = data["sessionID"].as_str() else {
                    return;
                };
                if !self.is_shown(sid) {
                    return;
                }
                if let Some(inbox_id) = data["inboxID"].as_str() {
                    let mut state = lock(&self.shared.state);
                    state.waking_inboxes.remove(inbox_id);
                    state.undelivered.remove(inbox_id);
                    if let Some(input_id) = state.by_inbox.remove(inbox_id) {
                        drop(state);
                        self.tell(Update::Taken(input_id));
                    } else {
                        state.early_delivered.insert(inbox_id.to_owned());
                    }
                }
            }
            "session.execution.started" => {
                let Some(sid) = data["sessionID"].as_str() else {
                    return;
                };
                if !self.is_shown(sid) {
                    return;
                }
                lock(&self.shared.state).executing = true;
                self.attempts = 0;
                self.tell(Update::NativeId(sid.to_owned()));
                self.tell(Update::Signal(Signal::Working));
            }
            "session.step.started" => {
                let Some(sid) = data["sessionID"].as_str() else {
                    return;
                };
                if !self.is_shown(sid) {
                    return;
                }
                let provider = data["model"]["providerID"].as_str();
                let model = data["model"]["id"].as_str();
                if let (Some(provider), Some(model)) = (provider, model) {
                    self.model = format!("{provider}/{model}");
                }
            }
            "session.step.first-token" => {
                if data["sessionID"].as_str().is_some_and(|s| self.is_shown(s)) {
                    self.attempts = 0;
                }
            }
            "session.text.delta" => {
                let Some(sid) = data["sessionID"].as_str() else {
                    return;
                };
                if self.is_shown(sid)
                    && let Some(delta) = data["delta"].as_str()
                    && !delta.is_empty()
                {
                    self.tell(Update::Writing(Passage::Text(delta.to_owned())));
                }
            }
            "session.reasoning.delta" => {
                let Some(sid) = data["sessionID"].as_str() else {
                    return;
                };
                if self.is_shown(sid)
                    && let Some(delta) = data["delta"].as_str()
                    && !delta.is_empty()
                {
                    self.tell(Update::Writing(Passage::Reasoning(delta.to_owned())));
                }
            }
            "session.tool.input.started" => {
                let Some(sid) = data["sessionID"].as_str() else {
                    return;
                };
                if self.is_shown(sid)
                    && let (Some(id), Some(name)) = (data["id"].as_str(), data["name"].as_str())
                {
                    self.tool_names.insert(id.to_owned(), name.to_owned());
                }
            }
            "session.tool.called" => {
                let Some(sid) = data["sessionID"].as_str() else {
                    return;
                };
                if !self.is_shown(sid) {
                    return;
                }
                let Some(call_id) = data["id"].as_str() else {
                    return;
                };
                let name = self
                    .tool_names
                    .get(call_id)
                    .cloned()
                    .or_else(|| data["tool"].as_str().map(str::to_owned))
                    .unwrap_or_default();
                let input = &data["input"];
                if let Some(steps) = tools::steps(&name, input) {
                    self.tell(Update::Steps(steps));
                }
                if tools::is_hidden(&name) {
                    return;
                }
                let (call, snapshot) = tools::call(
                    call_id.to_owned(),
                    &name,
                    input,
                    &self.shared.folder,
                    &self.shared.defaults.mcp_servers,
                );
                if let Some(snapshot) = snapshot {
                    self.snapshots.insert(call_id.to_owned(), snapshot);
                }
                self.known_calls.insert(call_id.to_owned(), call.clone());
                self.tell(Update::Running(Running {
                    call,
                    output: String::new(),
                }));
            }
            "session.tool.progress" => {
                let Some(sid) = data["sessionID"].as_str() else {
                    return;
                };
                if !self.is_shown(sid) {
                    return;
                }
                let Some(call_id) = data["id"].as_str() else {
                    return;
                };
                if let Some(shell_id) = data["metadata"]["shellID"].as_str() {
                    self.call_to_shell
                        .insert(call_id.to_owned(), shell_id.to_owned());
                }
                if let Some(delta) = data["delta"].as_str() {
                    self.shared.reporter.printed(call_id, delta);
                } else if let Some(output) = data["metadata"]["output"].as_str()
                    && let Some(call) = self.shared.reporter.running(call_id)
                {
                    self.tell(Update::Running(Running {
                        call,
                        output: output.replace("\r\n", "\n"),
                    }));
                }
            }
            "shell.created" => {
                let info = &data["info"];
                let Some(shell_id) = info["id"].as_str() else {
                    return;
                };
                let Some(sid) = info["metadata"]["sessionID"].as_str() else {
                    return;
                };
                if !self.is_shown(sid) {
                    return;
                }
                let call_id = info["metadata"]["callID"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                let file = info["file"].as_str().map(PathBuf::from);
                if !call_id.is_empty() {
                    self.call_to_shell
                        .insert(call_id.clone(), shell_id.to_owned());
                }
                self.running_shells.insert(
                    shell_id.to_owned(),
                    RunningShell {
                        session_id: sid.to_owned(),
                        call_id,
                        file,
                    },
                );
            }
            "shell.output" => {
                let Some(shell_id) = data["id"].as_str().or_else(|| data["shellID"].as_str())
                else {
                    return;
                };
                let call_id = self
                    .running_shells
                    .get(shell_id)
                    .map(|it| it.call_id.clone())
                    .or_else(|| {
                        self.background_calls
                            .get(shell_id)
                            .map(|(c, _)| c.id.clone())
                    });
                if let (Some(call_id), Some(delta)) = (call_id, data["delta"].as_str()) {
                    self.shared.reporter.printed(&call_id, delta);
                }
            }
            "shell.exited" => {
                let Some(shell_id) = data["id"].as_str().or_else(|| data["shellID"].as_str())
                else {
                    return;
                };
                let running = self.running_shells.remove(shell_id);
                let (was_cancelled, executing) = {
                    let mut state = lock(&self.shared.state);
                    state.background_shells.remove(shell_id);
                    let cancelled = state.cancelled_shells.remove(shell_id);
                    (cancelled, state.executing)
                };
                if let Some((call, file)) = self.background_calls.remove(shell_id) {
                    if was_cancelled {
                        if !executing && self.background_calls.is_empty() {
                            let usage = self.take_nonzero_usage();
                            self.reset_turn();
                            self.finish_turn(Outcome::Interrupted, usage);
                        }
                        return;
                    }
                    let exit = data["exit"].as_i64().unwrap_or(0);
                    let status_failed = data["status"]
                        .as_str()
                        .is_some_and(|s| matches!(s, "killed" | "error" | "cancelled"));
                    let end = if exit == 0 && !status_failed {
                        ToolEnd::Succeeded
                    } else {
                        ToolEnd::Failed
                    };
                    let output = file
                        .or_else(|| running.and_then(|it| it.file))
                        .and_then(|path| fs::read_to_string(path).ok())
                        .unwrap_or_default()
                        .replace("\r\n", "\n")
                        .trim_end()
                        .to_owned();
                    self.tell(Update::Entry(Entry::Tool { call, end, output }));
                }
            }
            "session.tool.success" => {
                let Some(sid) = data["sessionID"].as_str() else {
                    return;
                };
                if !self.is_shown(sid) {
                    return;
                }
                let Some(call_id) = data["id"].as_str() else {
                    return;
                };
                let name = self.tool_names.remove(call_id).unwrap_or_default();
                let snapshot = self.snapshots.remove(call_id);
                let known = self
                    .shared
                    .reporter
                    .running(call_id)
                    .or_else(|| self.known_calls.remove(call_id));
                self.known_calls.remove(call_id);
                if tools::is_hidden(&name) {
                    return;
                }
                let Some(mut call) = known else {
                    return;
                };
                if let Some(shell_id) = self.call_to_shell.remove(call_id)
                    && let Some(running) = self.running_shells.get(&shell_id)
                    && running.session_id == sid
                {
                    let file = running.file.clone();
                    let cancelled = {
                        let mut state = lock(&self.shared.state);
                        if state.cancelled_shells.contains(&shell_id) {
                            true
                        } else {
                            state.background_shells.insert(shell_id.clone());
                            false
                        }
                    };
                    if cancelled {
                        if let Some(client) = self.client.upgrade() {
                            let _ = client.call(
                                "POST",
                                &format!("/api/experimental/job/{shell_id}/cancel?quiet=true"),
                                None,
                            );
                        }
                    } else {
                        self.background_calls.insert(shell_id, (call, file));
                    }
                    return;
                }
                let (end, output) =
                    tools::finish_success(&mut call, snapshot, &data["content"], &data["metadata"]);
                self.tell(Update::Entry(Entry::Tool { call, end, output }));
            }
            "session.tool.failed" => {
                let Some(sid) = data["sessionID"].as_str() else {
                    return;
                };
                if !self.is_shown(sid) {
                    return;
                }
                let Some(call_id) = data["id"].as_str() else {
                    return;
                };
                let name = self.tool_names.remove(call_id).unwrap_or_default();
                self.snapshots.remove(call_id);
                self.call_to_shell.remove(call_id);
                let known = self
                    .shared
                    .reporter
                    .running(call_id)
                    .or_else(|| self.known_calls.remove(call_id));
                self.known_calls.remove(call_id);
                let was_denied = lock(&self.shared.state).denied_calls.remove(call_id);
                if tools::is_hidden(&name) {
                    return;
                }
                let Some(call) = known else {
                    return;
                };
                let reason = tools::error_text(&data["error"]);
                let lower = reason.to_ascii_lowercase();
                let is_denied = was_denied
                    || lower.contains("rejected permission")
                    || lower.contains("permission denied")
                    || data["error"]["name"]
                        .as_str()
                        .is_some_and(|n| n.contains("Permission"));
                let is_canceled = !is_denied
                    && (lower.contains("aborted")
                        || lower.contains("interrupted")
                        || lower.contains("cancelled")
                        || lower.contains("canceled"));
                let (end, output) = if is_denied {
                    (ToolEnd::Denied, String::new())
                } else if is_canceled {
                    (ToolEnd::Canceled, reason)
                } else {
                    (ToolEnd::Failed, reason)
                };
                self.tell(Update::Entry(Entry::Tool { call, end, output }));
            }
            "permission.asked" => {
                let Some(sid) = data["sessionID"].as_str() else {
                    return;
                };
                if !self.is_shown(sid) {
                    return;
                }
                let Some(req_id) = data["id"].as_str() else {
                    return;
                };
                let call_id = data["source"]["id"]
                    .as_str()
                    .or_else(|| data["toolCallID"].as_str())
                    .unwrap_or(req_id)
                    .to_owned();
                let action = data["action"].as_str().unwrap_or_default().to_owned();
                let strings = |val: &Value| -> Vec<String> {
                    val.as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect()
                };
                let resources = strings(&data["resources"]);
                let save = strings(&data["save"]);
                let call = self
                    .shared
                    .reporter
                    .running(&call_id)
                    .or_else(|| self.known_calls.get(&call_id).cloned())
                    .unwrap_or_else(|| {
                        tools::fallback_call(
                            call_id.clone(),
                            &action,
                            &resources,
                            &self.shared.defaults.mcp_servers,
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
                let id = InquiryId(req_id.to_owned());
                lock(&self.shared.asked).insert(
                    id.clone(),
                    Asked::Permission {
                        session_id: sid.to_owned(),
                        req_id: req_id.to_owned(),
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
            "permission.replied" => {
                let Some(req_id) = data["requestID"].as_str().or_else(|| data["id"].as_str())
                else {
                    return;
                };
                let id = InquiryId(req_id.to_owned());
                let removed = lock(&self.shared.asked).remove(&id);
                if data["reply"].as_str() == Some("reject")
                    && let Some(Asked::Permission { call_id, .. }) = removed
                {
                    lock(&self.shared.state).denied_calls.insert(call_id);
                }
                self.tell(Update::Withdrawn(id));
            }
            "form.created" => {
                let form = if data["form"].is_object() {
                    &data["form"]
                } else {
                    data
                };
                let Some(sid) = form["sessionID"].as_str() else {
                    return;
                };
                if !self.is_shown(sid) {
                    return;
                }
                let Some(form_id) = form["id"].as_str() else {
                    return;
                };
                let raw_fields = form["fields"].as_array().cloned().unwrap_or_default();
                let mut decisions = Vec::with_capacity(raw_fields.len());
                let mut fields = Vec::with_capacity(raw_fields.len());
                for field in raw_fields {
                    let key = field["key"].as_str().unwrap_or("q0").to_owned();
                    let multiselect = field["type"].as_str() == Some("multiselect");
                    let question = field["description"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .or_else(|| field["title"].as_str())
                        .unwrap_or_default()
                        .to_owned();
                    let answers = field["options"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|opt| Answer {
                            text: opt["label"]
                                .as_str()
                                .or_else(|| opt["value"].as_str())
                                .unwrap_or_default()
                                .to_owned(),
                            detail: opt["description"]
                                .as_str()
                                .filter(|s| !s.is_empty())
                                .map(str::to_owned),
                            recommended: false,
                        })
                        .collect();
                    decisions.push(Decision {
                        question,
                        answers,
                        several: multiselect,
                        changes_of: None,
                    });
                    fields.push(FormField { key, multiselect });
                }
                let id = InquiryId(form_id.to_owned());
                lock(&self.shared.asked).insert(
                    id.clone(),
                    Asked::Form {
                        session_id: sid.to_owned(),
                        form_id: form_id.to_owned(),
                        fields,
                    },
                );
                self.tell(Update::Asking(Inquiry {
                    id,
                    subject: Subject::Decisions(decisions),
                }));
            }
            "form.replied" | "form.cancelled" => {
                let Some(form_id) = data["formID"]
                    .as_str()
                    .or_else(|| data["form"]["id"].as_str())
                    .or_else(|| data["id"].as_str())
                else {
                    return;
                };
                let id = InquiryId(form_id.to_owned());
                lock(&self.shared.asked).remove(&id);
                self.tell(Update::Withdrawn(id));
            }
            "session.step.ended" => {
                let Some(sid) = data["sessionID"].as_str() else {
                    return;
                };
                if !self.is_shown(sid) {
                    return;
                }
                self.attempts = 0;
                let tokens = &data["tokens"];
                let input = tokens["input"].as_u64().unwrap_or(0)
                    + tokens["cache"]["write"].as_u64().unwrap_or(0);
                let cached = tokens["cache"]["read"].as_u64().unwrap_or(0);
                let output = tokens["output"].as_u64().unwrap_or(0)
                    + tokens["reasoning"].as_u64().unwrap_or(0);
                self.used.input += input;
                self.used.cached += cached;
                self.used.output += output;
                let step_total = tokens["total"]
                    .as_u64()
                    .filter(|&n| n > 0)
                    .unwrap_or(input + cached + output);
                let model = if self.model.is_empty() {
                    self.shared.defaults.model.clone().unwrap_or_default()
                } else {
                    self.model.clone()
                };
                let window = self.shared.defaults.windows.get(&model).copied();
                self.tell(Update::Context(Context {
                    model,
                    used: step_total,
                    window,
                }));
            }
            "session.retry.scheduled" => {
                let Some(sid) = data["sessionID"].as_str() else {
                    return;
                };
                if !self.is_shown(sid) {
                    return;
                }
                self.attempts += 1;
                let reason = tools::error_text(&data["error"]);
                let reason = if reason.is_empty() {
                    "Retrying request".into()
                } else {
                    reason
                };
                self.tell(Update::Retrying(Retry {
                    reason,
                    attempt: self.attempts,
                    last: None,
                    delay: None,
                }));
            }
            "session.compaction.ended" | "session.compacted" => {
                if data["sessionID"].as_str().is_some_and(|s| self.is_shown(s)) {
                    self.tell(Update::Entry(Entry::Notice(Notice::Compacted)));
                }
            }
            "session.execution.succeeded" => {
                let Some(sid) = data["sessionID"].as_str() else {
                    return;
                };
                if !self.is_shown(sid) {
                    return;
                }
                let has_waking = {
                    let mut state = lock(&self.shared.state);
                    state.executing = false;
                    !state.waking_inboxes.is_empty()
                };
                let _ = self.orders.send(Order::FlushMail);
                if !self.background_calls.is_empty() || has_waking {
                    return;
                }
                let usage = Some(mem::take(&mut self.used));
                self.finish_turn(Outcome::Completed, usage);
            }
            "session.execution.interrupted" => {
                let Some(sid) = data["sessionID"].as_str() else {
                    return;
                };
                if !self.is_shown(sid) {
                    return;
                }
                self.shared.interrupt_gen.fetch_add(1, Ordering::AcqRel);
                let _sending = lock(&self.shared.sending);
                let (inbox_ids, bg_shells) = {
                    let mut state = lock(&self.shared.state);
                    state.executing = false;
                    state.waiting_mail.clear();
                    let mut ids: Vec<String> = state.undelivered.drain().collect();
                    for id in &ids {
                        state.by_inbox.remove(id);
                    }
                    ids.extend(state.waking_inboxes.drain());
                    let bg: Vec<String> = state.background_shells.drain().collect();
                    for sh in &bg {
                        state.cancelled_shells.insert(sh.clone());
                    }
                    (ids, bg)
                };
                if let Some(client) = self.client.upgrade() {
                    for inbox_id in inbox_ids {
                        let _ = client.call(
                            "DELETE",
                            &format!("/api/session/{sid}/inbox/{inbox_id}"),
                            None,
                        );
                    }
                    for shell_id in bg_shells {
                        let _ = client.call(
                            "POST",
                            &format!("/api/experimental/job/{shell_id}/cancel?quiet=true"),
                            None,
                        );
                    }
                }
                drop(_sending);
                let usage = self.take_nonzero_usage();
                self.reset_turn();
                self.finish_turn(Outcome::Interrupted, usage);
            }
            "session.execution.failed" => {
                let Some(sid) = data["sessionID"].as_str() else {
                    return;
                };
                if !self.is_shown(sid) {
                    return;
                }
                lock(&self.shared.state).executing = false;
                let reason = tools::error_text(&data["error"]);
                let usage = self.take_nonzero_usage();
                self.reset_turn();
                self.finish_turn(
                    Outcome::Failed {
                        reason,
                        retry_at: None,
                    },
                    usage,
                );
                let _ = self.orders.send(Order::FlushMail);
            }
            _ => {}
        }
    }

    fn take_nonzero_usage(&mut self) -> Option<Usage> {
        let usage = mem::take(&mut self.used);
        (usage != Usage::default()).then_some(usage)
    }

    fn reset_turn(&mut self) {
        self.attempts = 0;
        self.used = Usage::default();
        self.tool_names.clear();
        self.known_calls.clear();
        self.snapshots.clear();
        self.running_shells.clear();
        self.call_to_shell.clear();
        self.background_calls.clear();
        let mut state = lock(&self.shared.state);
        state.background_shells.clear();
        state.waking_inboxes.clear();
    }

    fn finish_turn(&mut self, outcome: Outcome, usage: Option<Usage>) {
        lock(&self.shared.asked).clear();
        self.tell(Update::Entry(Entry::Ended {
            outcome: outcome.clone(),
            usage,
        }));
        self.tell(Update::Signal(Signal::Ended(outcome)));
    }
}

fn background_shell_id(text: &str) -> Option<&str> {
    let header = text.strip_prefix("<background-result ")?.lines().next()?;
    let rest = header.split("id=\"").nth(1)?;
    rest.split('"').next()
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
