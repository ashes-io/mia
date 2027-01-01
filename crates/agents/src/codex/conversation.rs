//! A conversation with Codex through its server.

use std::{
    collections::{HashMap, VecDeque},
    mem, slice,
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
};

use mia_bridge::{HookInput, HookOutput, Responder};
use mia_domain::{
    AgentCommand, Answer, Approval, BuiltIn, Context, Decision, Dialog, Effect, Entry, InputId,
    Inquiry, InquiryId, Notice, Outcome, Passage, Prefix, Response, Retry, Running, Signal,
    Subject, ToolCall, ToolEnd, ToolKind, Update, Usage,
};
use serde::Deserialize as _;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    Defaults, Thread,
    interface::Interface,
    items::{self, Item, MIA},
    server::{Client, Server, request},
    wire::{self, Limits, Message, News, Request, Tokens, TurnStatus},
};
use crate::{Author, Connection, Input, Settings, describe, reporter::Reporter, terminal::GRACE};

/// What Codex's own interface does behind a slash and the user can have here, too.
const BUILT_IN: [(&str, BuiltIn); 9] = [
    ("compact", BuiltIn::Compact),
    ("review", BuiltIn::Review),
    ("init", BuiltIn::Init),
    ("goal", BuiltIn::Goal),
    ("model", BuiltIn::Model),
    ("fast", BuiltIn::Model),
    ("new", BuiltIn::NewSession),
    ("clear", BuiltIn::NewSession),
    ("diff", BuiltIn::Changes),
];

/// What the model is told when the user wants to have the project described for it.
const INIT: &str = "Write a file `AGENTS.md` at the root of this repository, for the agents that \
     will work in it. If there is one already, improve it instead of beginning anew. Look at the \
     repository first. Then say, in well under 400 words and only as far as it is true here: how \
     it is laid out, how to build, run and test it, how its code is written and named, and what \
     its commits and pull requests look like.";

pub struct Conversation {
    client: Arc<Client>,
    shared: Arc<Shared>,
    defaults: Defaults,
    skills: Vec<wire::Skill>,
}

struct Shared {
    reporter: Reporter,
    /// What goes along with everything that is sent to the model.
    context: Value,
    asked: Mutex<HashMap<InquiryId, Asked>>,
    state: Mutex<State>,
}

/// What goes on in the conversation, as far as mia has heard.
#[derive(Default)]
struct State {
    /// The id of the thread. In Codex's own interface the user can go to another one.
    thread: String,
    /// The turn that is running.
    turn: Option<String>,
    /// What Codex calls that turn when it is to stop it. A review has another name for that.
    stopped_as: String,
    /// The user has stopped it. What fails from then on has failed because of that.
    is_stopped: bool,
    /// The last request of mia's that is to start a turn, until one has started.
    starting: Option<Value>,
    /// The last request to stop a turn, until Codex has answered it, and which turn that is.
    stopping: Option<(Value, String)>,
    /// What is not the user's, and waits until no turn is running. Codex would take it at any
    /// time, but it cannot be told for which turn it is meant. If the user stopped that turn while
    /// it was on its way, it would begin another one.
    waiting: VecDeque<(InputId, String)>,
    /// The one of these that is on its way to the model. Codex says that it has arrived, but not
    /// under any id of mia's, so there is never a second one.
    sent: Option<Sent>,
    commands: Vec<Ordered>,
}

impl State {
    fn take_command(&mut self, request: &Value) -> Option<Ordered> {
        let index = self.commands.iter().position(|it| it.request == *request);
        index.map(|index| self.commands.remove(index))
    }

    fn take_accepted(&mut self) -> Option<Sent> {
        (self.turn.is_some() && self.stopping.is_none())
            .then(|| self.sent.take_if(|sent| sent.is_accepted()))
            .flatten()
    }
}

/// A command of the user's for which Codex has a request.
struct Ordered {
    id: InputId,
    /// The request, until Codex has answered it.
    request: Value,
    /// Whether the agent is at work once Codex has accepted it.
    begins_turn: bool,
}

struct Sent {
    id: InputId,
    /// The request that adds the items to the thread, until Codex has accepted it.
    inject: Option<Value>,
    /// The request that starts a turn for them, until Codex has answered it.
    start: Option<Value>,
}

impl Sent {
    fn is_accepted(&self) -> bool {
        self.inject.is_none() && self.start.is_none()
    }
}

/// Something that Codex waits for.
struct Asked {
    request: Value,
    inquiry: Inquiry,
    answers: Answers,
}

enum Answers {
    /// What to say for each approval on offer.
    Approvals(Vec<(String, Value)>),
    /// The ids of the questions.
    Questions(Vec<String>),
    /// Only Codex's own interface takes the answer.
    Elsewhere,
}

impl Answers {
    /// What to say, if this is a response to what was asked.
    fn result(&self, response: &Response) -> Option<Value> {
        match (self, response) {
            (Self::Approvals(approvals), Response::Approval(chosen)) => {
                let mut approvals = approvals.iter();
                approvals.find_map(|(id, result)| (id == chosen).then(|| result.clone()))
            }
            (Self::Questions(questions), Response::Answers(answers)) => {
                let answers = questions.iter().zip(answers);
                let answers: serde_json::Map<_, _> = answers
                    .map(|(question, answers)| (question.clone(), json!({"answers": answers})))
                    .collect();
                Some(json!({"answers": answers}))
            }
            _ => None,
        }
    }
}

impl Conversation {
    /// Goes on with a thread that is open on the server. If Codex's own interface shows it too,
    /// both end together.
    pub fn new(
        server: Server,
        thread: Thread,
        context: Value,
        interface: Option<Interface>,
        reporter: Reporter,
    ) -> Self {
        let Server {
            client,
            output,
            news,
        } = server;
        let initial_model = if thread.model.is_empty() {
            &thread.defaults.model
        } else {
            &thread.model
        };
        reporter.set_requested_model(Some(initial_model));
        let conversation = Self {
            client: Arc::new(client),
            shared: Arc::new(Shared {
                reporter,
                context,
                asked: Mutex::default(),
                state: Mutex::new(State {
                    thread: thread.id,
                    ..State::default()
                }),
            }),
            defaults: thread.defaults,
            skills: thread.skills,
        };
        conversation.offer_commands();
        let mut reader = Reader {
            client: Arc::downgrade(&conversation.client),
            shared: conversation.shared.clone(),
            interface,
            model: thread.model,
            attempts: 0,
            totals: HashMap::new(),
            used: Usage::default(),
            limits: Limits::default(),
            processes: HashMap::new(),
            elsewhere: HashMap::new(),
        };
        news.into_iter().for_each(|message| reader.read(message));
        match &reader.interface {
            None => reader.tell(Update::Signal(Signal::Ready)),
            Some(interface) => {
                let shared = conversation.shared.clone();
                let client = reader.client.clone();
                interface.follow(
                    move || shared.reporter.tell(Update::Signal(Signal::Ready)),
                    move || {
                        if let Some(client) = client.upgrade() {
                            client.end();
                        }
                    },
                );
            }
        }
        let terminal = reader.interface.as_ref().map(|it| it.terminal.clone());
        let shared = conversation.shared.clone();
        output.follow_then(
            move |line| {
                // Lines of a kind that is not known are of no use to mia.
                if let Ok(message) = serde_json::from_str(line) {
                    reader.read(message);
                }
            },
            move |crash| {
                if let Some(terminal) = terminal {
                    terminal.stop(GRACE);
                    terminal.wait();
                }
                shared.reporter.exited(crash);
            },
        );
        conversation
    }

    fn offer_commands(&self) {
        let built_in = BUILT_IN.iter();
        let built_in = built_in.map(|(name, built_in)| AgentCommand::built_in(name, *built_in));
        let skills = self.skills.iter().map(|skill| AgentCommand {
            prefix: Prefix::Dollar,
            name: skill.name.clone(),
            description: (skill.short_description.as_ref())
                .unwrap_or(&skill.description)
                .clone(),
            hint: None,
            built_in: None,
        });
        let commands = built_in.chain(skills).collect();
        self.shared.reporter.tell(Update::Commands(commands));
    }

    /// Does what the user has written behind a slash, which Codex leaves to whoever shows the
    /// conversation. Returns what it has to do if that is an ordinary turn.
    fn command(&self, id: InputId, name: &str, rest: &str) -> Option<&'static str> {
        let built_in = BUILT_IN.iter().find(|(known, _)| *known == name);
        let goal = |more| ("thread/goal/set", more, true);
        let (method, params, begins_turn) =
            match (built_in.map(|(_, built_in)| built_in), rest.trim()) {
                (Some(BuiltIn::Init), _) => return Some(INIT),
                (Some(BuiltIn::Compact), _) => ("thread/compact/start", json!({}), true),
                (Some(BuiltIn::Review), what) => {
                    let target = match what {
                        "" => json!({"type": "uncommittedChanges"}),
                        what => json!({"type": "custom", "instructions": what}),
                    };
                    ("review/start", json!({"target": target}), true)
                }
                (Some(BuiltIn::Goal), "") => ("thread/goal/get", json!({}), false),
                (Some(BuiltIn::Goal), "clear") => ("thread/goal/clear", json!({}), false),
                (Some(BuiltIn::Goal), "pause") => {
                    ("thread/goal/set", json!({"status": "paused"}), false)
                }
                (Some(BuiltIn::Goal), "resume") => goal(json!({"status": "active"})),
                (Some(BuiltIn::Goal), what) => goal(json!({"objective": what, "status": "active"})),
                _ => {
                    self.shared.reporter.knows_no_such_command(id, name);
                    return None;
                }
            };
        self.order(id, method, params, begins_turn);
        None
    }

    /// Has Codex do something for which there is a request.
    fn order(&self, id: InputId, method: &str, mut params: Value, begins_turn: bool) {
        let mut state = lock(&self.shared.state);
        params["threadId"] = json!(state.thread);
        let request = request(method, params);
        if begins_turn && state.turn.is_none() {
            state.starting = Some(request["id"].clone());
        }
        state.commands.push(Ordered {
            id,
            request: request["id"].clone(),
            begins_turn,
        });
        self.client.send(&request);
    }

    fn thread(&self) -> String {
        lock(&self.shared.state).thread.clone()
    }
}

impl Shared {
    /// The request that gives the model something. Codex takes it up in the running turn, or else
    /// starts one.
    fn start_turn(&self, state: &mut State, mut params: Value) -> Value {
        params["threadId"] = json!(state.thread);
        params["additionalContext"] = self.context.clone();
        let request = request("turn/start", params);
        if state.turn.is_none() {
            state.starting = Some(request["id"].clone());
        }
        request
    }

    /// Sends the next of what waits, if it is time.
    fn send_waiting(&self, client: &Client) {
        let mut state = lock(&self.state);
        if state.turn.is_some() || state.starting.is_some() || state.sent.is_some() {
            return;
        }
        let Some((id, text)) = state.waiting.pop_front() else {
            return;
        };
        let call_id = format!("call_{}", Uuid::new_v4().simple());
        let items = json!([
            {
                "type": "function_call",
                "call_id": call_id,
                "name": "message",
                "namespace": MIA,
                "arguments": "{}",
            },
            {
                "type": "function_call_output",
                "call_id": call_id,
                "output": text,
            },
        ]);
        let inject = request(
            "thread/inject_items",
            json!({"threadId": state.thread, "items": items}),
        );
        client.send(&inject);
        let start = self.start_turn(&mut state, json!({"input": []}));
        client.send(&start);
        state.sent = Some(Sent {
            id,
            inject: Some(inject["id"].clone()),
            start: Some(start["id"].clone()),
        });
    }
}

impl Connection for Conversation {
    fn send(&self, input: Input) {
        let Input {
            id,
            text,
            pictures,
            author,
            for_shell,
        } = input;
        if for_shell {
            return self.order(id, "thread/shellCommand", json!({"command": text}), true);
        }
        match author {
            Author::User => {
                let text = match AgentCommand::read(&text) {
                    Some((name, rest)) => match self.command(id, name, rest) {
                        Some(task) => task.to_owned(),
                        None => return,
                    },
                    None => text,
                };
                let pictures = pictures.iter();
                let mut parts: Vec<_> = pictures
                    .map(|file| json!({"type": "localImage", "path": file}))
                    .collect();
                let named = Prefix::Dollar.names_in(&text);
                for wire::Skill { name, path, .. } in &self.skills {
                    if named.contains(&&**name) {
                        parts.push(json!({"type": "skill", "name": name, "path": path}));
                    }
                }
                if !text.is_empty() {
                    parts.push(json!({"type": "text", "text": text, "text_elements": []}));
                }
                let input = json!({"clientUserMessageId": id, "input": parts});
                let mut state = lock(&self.shared.state);
                let request = self.shared.start_turn(&mut state, input);
                self.client.send(&request);
            }
            Author::Other => {
                lock(&self.shared.state).waiting.push_back((id, text));
                self.shared.send_waiting(&self.client);
            }
        }
    }

    /// Codex may get to this late, when that turn is over and another one runs. So it is told which
    /// one is meant.
    fn interrupt(&self) {
        let mut state = lock(&self.shared.state);
        let turn = match &state.turn {
            Some(_) => state.stopped_as.clone(),
            // Codex takes this for the turn that is about to start.
            None if state.starting.is_some() => String::new(),
            None => return,
        };
        if state.stopping.as_ref().is_some_and(|(_, it)| *it == turn) {
            return;
        }
        let params = json!({"threadId": state.thread, "turnId": turn});
        let request = request("turn/interrupt", params);
        self.client.send(&request);
        state.stopping = Some((request["id"].clone(), turn));
        state.is_stopped = true;
    }

    fn answer(&self, inquiry: &InquiryId, response: Response) {
        let mut asked = lock(&self.shared.asked);
        let Some(Asked {
            request, answers, ..
        }) = asked.get(inquiry)
        else {
            return;
        };
        if let Some(result) = answers.result(&response)
            && self.shared.reporter.answer(inquiry, response)
        {
            self.client.send(&json!({"id": request, "result": result}));
            asked.remove(inquiry);
        }
    }

    fn change(&self, settings: Settings) {
        let requested = settings
            .selection
            .model
            .as_deref()
            .unwrap_or(&self.defaults.model);
        self.shared.reporter.set_requested_model(Some(requested));
        let params = super::settings(&self.thread(), &self.defaults, &settings);
        self.client.send(&request("thread/settings/update", params));
    }

    /// It has no hooks of mia's.
    fn hook(&self, _: HookInput, _: Responder<HookOutput>) {}
}

/// Turns what the server says into updates.
struct Reader {
    /// Not held on to, because dropping it is what ends the server.
    client: Weak<Client>,
    shared: Arc<Shared>,
    /// Codex's own interface, if the user works in it.
    interface: Option<Interface>,
    model: String,
    /// How often the present request to the model has failed.
    attempts: u32,
    /// What each thread has used in all its life. Codex gives threads of their own to subagents.
    totals: HashMap<String, Tokens>,
    /// What the present turn has used.
    used: Usage,
    limits: Limits,
    /// The processes of commands that run in the present turn, by the ids of the calls.
    processes: HashMap<String, String>,
    /// The changes that subagents are making.
    elsewhere: HashMap<String, ToolCall>,
}

impl Reader {
    fn read(&mut self, message: Message) {
        match message {
            Message::News(news) => self.hear(news),
            Message::Request { id, request } => match request {
                Some(request) => self.ask(id, request),
                // Codex's own interface got it as well.
                None if self.interface.is_some() => {}
                None => self.send(&refusal(id)),
            },
            Message::Answer { id, result } => match result {
                Ok(result) => self.accepted(&id, result),
                Err(refusal) => self.refused(&id, refusal.message),
            },
        }
    }

    /// Codex has said whether it does what the user wants. If no turn comes of that, this is the
    /// end of it.
    fn answered(&self, command: &Ordered, answer: Result<&Value, String>) {
        let is_in_turn = lock(&self.shared.state).turn.is_some();
        self.tell(Update::Signal(Signal::Working));
        self.tell(Update::Taken(command.id));
        let outcome = match answer {
            Ok(_) if command.begins_turn => return,
            Ok(result) => {
                let goal = ["objective", "status"].map(|it| result["goal"][it].as_str());
                match goal {
                    [Some(objective), Some(status)] => {
                        self.remark(format!("{objective} ({status})"));
                    }
                    _ => self.tell(Update::Entry(Entry::Notice(Notice::NoGoal))),
                }
                Outcome::Completed
            }
            Err(reason) if is_in_turn => return self.remark(reason),
            Err(reason) => Outcome::Failed {
                reason,
                retry_at: None,
            },
        };
        if !is_in_turn {
            self.tell(Update::Signal(Signal::Ended(outcome)));
        }
    }

    fn refused(&self, request: &Value, reason: String) {
        let mut state = lock(&self.shared.state);
        if let Some(command) = state.take_command(request) {
            state.starting.take_if(|it| it == request);
            drop(state);
            self.answered(&command, Err(reason));
            return self.send_waiting();
        }
        // Then the turn was over already, as it should be.
        let was_to_stop = state.stopping.take_if(|(it, _)| it == request).is_some();
        state.starting.take_if(|it| it == request);
        // Another turn started first and took the injected items, leaving `turn/start` empty.
        let absorbed = state.turn.is_some()
            && state
                .sent
                .as_ref()
                .is_some_and(|sent| sent.inject.is_none() && sent.start.as_ref() == Some(request));
        let taken = if absorbed {
            state.sent.take().filter(|_| state.stopping.is_none())
        } else {
            state.sent.take_if(|sent| {
                sent.inject.as_ref() == Some(request) || sent.start.as_ref() == Some(request)
            });
            None
        };
        drop(state);
        if let Some(sent) = taken {
            self.tell(Update::Taken(sent.id));
        } else if !was_to_stop && !absorbed {
            self.remark(reason);
        }
        self.send_waiting();
    }

    fn accepted(&mut self, request: &Value, result: Value) {
        let mut state = lock(&self.shared.state);
        if let Some(command) = state.take_command(request) {
            drop(state);
            return self.answered(&command, Ok(&result));
        }
        state.stopping.take_if(|(it, _)| it == request);
        if let Some(sent) = &mut state.sent {
            sent.inject.take_if(|it| *it == *request);
            sent.start.take_if(|it| *it == *request);
        }
        let taken = state.take_accepted();
        let is_shown = result["thread"]["id"] == state.thread;
        drop(state);
        if let Some(sent) = taken {
            self.tell(Update::Taken(sent.id));
        }
        // This is the thread that the user went to, with its own settings.
        if is_shown && let Ok(settings) = wire::Settings::deserialize(result) {
            self.set(settings);
        }
    }

    fn hear(&mut self, news: News) {
        match news {
            News::TurnStarted { thread_id, turn } if self.is_shown(&thread_id) => {
                let mut state = lock(&self.shared.state);
                state.stopped_as.clone_from(&turn.id);
                state.is_stopped = false;
                state.turn = Some(turn.root_turn_id.unwrap_or(turn.id));
                state.starting = None;
                let taken = state.take_accepted();
                drop(state);
                self.attempts = 0;
                self.tell(Update::NativeId(thread_id));
                self.tell(Update::Signal(Signal::Working));
                if let Some(sent) = taken {
                    self.tell(Update::Taken(sent.id));
                }
            }
            News::TurnCompleted { thread_id, turn } if self.is_shown(&thread_id) => {
                self.end(&thread_id, turn);
            }
            News::ItemStarted { turn_id, item } => {
                let Some(Item::Tool(tool)) = items::read(item) else {
                    return;
                };
                if self.is_now(&turn_id) {
                    if let Some(process) = tool.process {
                        self.processes.insert(tool.call.id.clone(), process);
                    }
                    self.tell(Update::Running(Running {
                        call: tool.call,
                        output: String::new(),
                    }));
                } else if !tool.call.changes.is_empty() {
                    self.elsewhere.insert(tool.call.id.clone(), tool.call);
                }
            }
            News::ItemCompleted { turn_id, item } => {
                if let Some(item) = items::read(item) {
                    self.done(&turn_id, item);
                }
            }
            News::Text { turn_id, delta } if self.is_now(&turn_id) => {
                self.tell(Update::Writing(Passage::Text(delta)));
            }
            News::ReasoningPart {
                turn_id,
                summary_index: 1..,
            } if self.is_now(&turn_id) => {
                self.tell(Update::Writing(Passage::Reasoning(items::PARAGRAPH.into())));
            }
            News::Reasoning { turn_id, delta } if self.is_now(&turn_id) => {
                self.tell(Update::Writing(Passage::Reasoning(delta)));
            }
            News::Plan { turn_id, plan } if self.is_now(&turn_id) => {
                if let Some(steps) = describe::steps(&plan, "step") {
                    self.tell(Update::Steps(steps));
                }
            }
            News::Output { item_id, delta } => self.shared.reporter.printed(&item_id, &delta),
            News::Usage {
                thread_id,
                turn_id,
                token_usage,
            } => self.count(thread_id, &turn_id, token_usage),
            News::Limits { rate_limits } => self.limits = rate_limits,
            News::Settings {
                thread_id,
                thread_settings,
            } if self.is_shown(&thread_id) => self.set(thread_settings),
            News::Rerouted {
                thread_id,
                to_model,
            } if self.is_shown(&thread_id) => self.model = to_model,
            News::ThreadStarted { thread } => self.began(thread),
            News::Goal { thread_id } => self.opened(thread_id),
            News::Error {
                turn_id,
                error,
                will_retry: true,
            } if self.is_now(&turn_id) => {
                self.attempts += 1;
                self.tell(Update::Retrying(Retry {
                    reason: error.additional_details.unwrap_or(error.message),
                    attempt: self.attempts,
                    last: None,
                    delay: None,
                }));
            }
            News::Resolved { request_id } => {
                let id = inquiry_id(&request_id);
                lock(&self.shared.asked).remove(&id);
                self.tell(Update::Withdrawn(id));
            }
            News::Warning { message } => self.remark(message),
            News::ConfigWarning { summary, details } => {
                let words: Vec<_> = [Some(summary), details].into_iter().flatten().collect();
                self.remark(words.join("\n"));
            }
            // This is about another thread, or something that is over.
            _ => {}
        }
    }

    fn set(&mut self, settings: wire::Settings) {
        self.model.clone_from(&settings.model);
        if let Some(interface) = &mut self.interface
            && let Some(permission) = interface.set(settings)
        {
            self.tell(Update::Permission(permission));
        }
    }

    /// There is a new thread. In Codex's own interface that may be where the user goes on.
    fn began(&mut self, new: wire::Thread) {
        let is_shown = self.is_shown(&new.id);
        let Some(interface) = &mut self.interface else {
            return;
        };
        if !is_shown && interface.shows(&new) {
            let requests = interface.prepare(&new);
            requests.iter().for_each(|request| self.send(request));
            self.go_to(new.id);
        }
    }

    /// Somebody has opened a thread that was there before.
    fn opened(&mut self, thread: String) {
        let interface = self.interface.as_ref();
        if !self.is_shown(&thread) && interface.is_some_and(|it| !it.is_hidden(&thread)) {
            self.go_to(thread);
        }
    }

    fn go_to(&mut self, thread: String) {
        // From now on mia hears what happens there.
        let params = json!({"threadId": thread, "excludeTurns": true});
        self.send(&request("thread/resume", params));
        *lock(&self.shared.state) = State {
            thread,
            ..State::default()
        };
        self.tell(Update::Signal(Signal::Ready));
    }

    /// Whether this is the thread that the user sees.
    fn is_shown(&self, thread: &str) -> bool {
        lock(&self.shared.state).thread == thread
    }

    fn is_now(&self, turn: &str) -> bool {
        lock(&self.shared.state).turn.as_deref() == Some(turn)
    }

    fn done(&mut self, turn: &str, item: Item) {
        if !self.is_now(turn) {
            if let Item::Tool(tool) = item {
                self.elsewhere.remove(&tool.call.id);
            }
            return;
        }
        let update = match item {
            Item::Read(id) => Update::Taken(id),
            Item::Said(passage) => Update::Entry(Entry::Passage(passage)),
            Item::Compacted => Update::Entry(Entry::Notice(Notice::Compacted)),
            Item::Tool(tool) => {
                self.processes.remove(&tool.call.id);
                let end = match tool.end {
                    ToolEnd::Failed if lock(&self.shared.state).is_stopped => ToolEnd::Canceled,
                    end => end,
                };
                Update::Entry(Entry::Tool {
                    call: tool.call,
                    end,
                    output: tool.output,
                })
            }
        };
        self.tell(update);
    }

    fn count(&mut self, thread: String, turn: &str, usage: wire::Usage) {
        let is_mine = self.is_shown(&thread);
        let before = self.totals.insert(thread, usage.total).unwrap_or_default();
        if !is_mine || self.is_now(turn) {
            let more =
                |field: fn(&Tokens) -> u64| field(&usage.total).saturating_sub(field(&before));
            let cached = more(|tokens| tokens.cached_input_tokens);
            self.used.input += more(|tokens| tokens.input_tokens).saturating_sub(cached);
            self.used.cached += cached;
            self.used.output += more(|tokens| tokens.output_tokens);
        }
        if is_mine {
            // The model has answered.
            self.attempts = 0;
            self.tell(Update::Context(Context {
                model: self.model.clone(),
                used: usage.last.total_tokens,
                window: usage.model_context_window,
            }));
        }
    }

    fn end(&mut self, thread: &str, turn: wire::Turn) {
        let outcome = match turn.status {
            TurnStatus::Interrupted => Outcome::Interrupted,
            TurnStatus::Failed => {
                let error = turn.error.unwrap_or_default();
                let is_limited = error.codex_error_info == "usageLimitExceeded";
                Outcome::Failed {
                    reason: error.message,
                    retry_at: is_limited.then(|| self.limits.end()).flatten(),
                }
            }
            TurnStatus::Completed | TurnStatus::InProgress => Outcome::Completed,
        };
        let was_stopped = outcome == Outcome::Interrupted;
        let mut state = lock(&self.shared.state);
        state.turn = None;
        if was_stopped {
            state.waiting.clear();
        }
        // Whatever this turn had accepted and not passed on, it never will.
        state.sent.take_if(|sent| was_stopped || sent.is_accepted());
        drop(state);
        // Codex lets commands and subagents go on, and its own interface shows them. Elsewhere the
        // user wants an end to all of it.
        let stops_all = was_stopped && self.interface.is_none();
        for (_, process) in mem::take(&mut self.processes) {
            if stops_all {
                let params = json!({"threadId": thread, "processId": process});
                self.send(&request("thread/backgroundTerminals/terminate", params));
            }
        }
        let usage = Some(mem::take(&mut self.used));
        self.tell(Update::Entry(Entry::Ended {
            outcome: outcome.clone(),
            usage,
        }));
        self.tell(Update::Signal(Signal::Ended(outcome)));
        // What subagents wait for is no part of the agent's turn.
        let asked = mem::take(&mut *lock(&self.shared.asked));
        for asked in asked.into_values() {
            if stops_all {
                self.send(&refusal(asked.request));
            } else {
                self.open(asked);
            }
        }
        self.send_waiting();
    }

    fn open(&self, asked: Asked) {
        let inquiry = asked.inquiry.clone();
        lock(&self.shared.asked).insert(inquiry.id.clone(), asked);
        self.tell(Update::Asking(inquiry));
    }

    fn ask(&self, request_id: Value, request: Request) {
        let id = inquiry_id(&request_id);
        let (subject, answers) = match request {
            Request::Command(request) => {
                let call = match request.network_approval_context {
                    Some(network) => ToolCall {
                        id: request.item_id,
                        kind: ToolKind::Fetch,
                        title: network.host,
                        input: String::new(),
                        changes: Vec::new(),
                    },
                    None => request.command.call(request.item_id),
                };
                let decisions = request.available_decisions.iter();
                let decisions = decisions.filter_map(Value::as_str).collect();
                approve(call, request.reason, decisions)
            }
            Request::FileChange { item_id, reason } => {
                let call = self.shared.reporter.running(&item_id);
                match call.or_else(|| self.elsewhere.get(&item_id).cloned()) {
                    Some(call) => approve(call, reason, vec![ACCEPT, ACCEPT_FOR_SESSION]),
                    None if self.interface.is_some() => elsewhere(Dialog::Approval, reason),
                    None => return self.send(&refusal(request_id)),
                }
            }
            Request::Elicitation {
                server_name,
                message,
                meta,
            } if meta["codex_approval_kind"] == "mcp_tool_call" => {
                let tool = meta["tool_name"].as_str().unwrap_or_default();
                let call = items::mcp_call(id.0.clone(), &server_name, tool, &meta["tool_params"]);
                // How long an approval can last: a word, or a list of them.
                let offers = &meta["persist"];
                let offers = offers.as_array().map_or(slice::from_ref(offers), |all| all);
                let for_session = offers.iter().any(|offer| offer == "session");
                approve_tool(call, message, for_session)
            }
            Request::Elicitation { message, .. } if self.interface.is_some() => {
                elsewhere(Dialog::Question, message)
            }
            Request::Elicitation { .. } => {
                return self.send(&json!({"id": request_id, "result": {"action": "decline"}}));
            }
            Request::Questions { questions } => {
                let ids = questions.iter().map(|question| question.id.clone());
                let ids = Answers::Questions(ids.collect());
                (Subject::Decisions(decisions(questions)), ids)
            }
        };
        self.open(Asked {
            request: request_id,
            inquiry: Inquiry { id, subject },
            answers,
        });
    }

    fn remark(&self, words: String) {
        self.tell(Update::Entry(Entry::Notice(Notice::Remark(words))));
    }

    fn send(&self, message: &Value) {
        if let Some(client) = self.client.upgrade() {
            client.send(message);
        }
    }

    fn send_waiting(&self) {
        if let Some(client) = self.client.upgrade() {
            self.shared.send_waiting(&client);
        }
    }

    fn tell(&self, update: Update) {
        self.shared.reporter.tell(update);
    }
}

fn inquiry_id(request: &Value) -> InquiryId {
    InquiryId(request.to_string())
}

const ACCEPT: &str = "accept";
const ACCEPT_FOR_SESSION: &str = "acceptForSession";
const DECLINE: &str = "decline";

/// Codex offers more: to keep a rule in the user's configuration, which mia does not touch, and to
/// stop the turn, for which there is another way.
fn approve(call: ToolCall, reason: Option<String>, decisions: Vec<&str>) -> (Subject, Answers) {
    let decisions = decisions.into_iter().filter_map(|decision| match decision {
        ACCEPT => Some((ACCEPT, Effect::AllowOnce)),
        ACCEPT_FOR_SESSION => Some((ACCEPT_FOR_SESSION, Effect::AllowForSession)),
        _ => None,
    });
    let decisions = decisions.chain([(DECLINE, Effect::Deny)]);
    subject(
        call,
        reason,
        decisions.map(|(id, effect)| (id, effect, json!({"decision": id}))),
    )
}

/// Approvals of tools from MCP servers take another form.
fn approve_tool(call: ToolCall, reason: Option<String>, for_session: bool) -> (Subject, Answers) {
    let accept = json!({"action": ACCEPT, "content": {}});
    let mut keep = accept.clone();
    keep["_meta"] = json!({"persist": "session"});
    let keep = (ACCEPT_FOR_SESSION, Effect::AllowForSession, keep);
    let decline = json!({"action": DECLINE});
    let approvals = [(ACCEPT, Effect::AllowOnce, accept)]
        .into_iter()
        .chain(for_session.then_some(keep))
        .chain([(DECLINE, Effect::Deny, decline)]);
    subject(call, reason, approvals)
}

fn subject(
    call: ToolCall,
    reason: Option<String>,
    approvals: impl Iterator<Item = (&'static str, Effect, Value)>,
) -> (Subject, Answers) {
    let (approvals, results) = approvals
        .map(|(id, effect, result)| {
            let approval = Approval {
                id: id.into(),
                effect,
                scope: None,
            };
            (approval, (id.to_owned(), result))
        })
        .unzip();
    let subject = Subject::Tool {
        call,
        reason,
        approvals,
    };
    (subject, Answers::Approvals(results))
}

/// Something that mia cannot show as it is.
fn elsewhere(dialog: Dialog, words: Option<String>) -> (Subject, Answers) {
    (Subject::Elsewhere { dialog, words }, Answers::Elsewhere)
}

fn decisions(questions: Vec<wire::Question>) -> Vec<Decision> {
    let answer = |choice: wire::Choice| Answer {
        text: choice.label,
        detail: Some(choice.description),
        recommended: false,
    };
    let decision = |question: wire::Question| Decision {
        question: question.question,
        answers: question
            .options
            .unwrap_or_default()
            .into_iter()
            .map(answer)
            .collect(),
        several: false,
        changes_of: None,
    };
    questions.into_iter().map(decision).collect()
}

/// Codex takes any error for a no.
fn refusal(request: Value) -> Value {
    json!({"id": request, "error": {"code": -32601, "message": "Mia does not support this"}})
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
