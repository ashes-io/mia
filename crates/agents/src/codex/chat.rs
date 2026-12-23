//! A conversation with Codex through its server.

use std::{
    collections::HashMap,
    mem,
    process::Command,
    slice,
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
    thread,
};

use mia_bridge::{HookInput, HookOutput, Responder};
use mia_domain::{
    Answer, Approval, Context, Decision, Effect, Entry, InputId, Inquiry, InquiryId, Notice,
    Outcome, Passage, Response, Retry, Running, Signal, Subject, ToolCall, ToolKind, Update, Usage,
};
use serde_json::{Value, json};

use super::{
    Defaults, context,
    items::{self, Item, MIA},
    server::{Server, request},
    settings, thread_options,
    wire::{self, Limits, Message, News, Request, Tokens, TurnStatus},
};
use crate::{
    Author, Connection, Input, OpenError, Settings, Setup,
    program::{Program, Said},
    reporter::Reporter,
};

pub struct Chat {
    program: Arc<Program>,
    shared: Arc<Shared>,
    thread: String,
    defaults: Defaults,
    /// What the model is told by mia, beside its instructions.
    context: Value,
}

struct Shared {
    reporter: Reporter,
    asked: Mutex<HashMap<InquiryId, Asked>>,
    /// What was sent, but is not known to have reached the model, and is not the user's. Codex
    /// passes such a text on without the id it had.
    mail: Mutex<Vec<(InputId, String)>>,
}

/// Something that Codex waits for.
struct Asked {
    request: Value,
    answers: Answers,
}

enum Answers {
    /// What to say for each approval on offer.
    Approvals(Vec<(String, Value)>),
    /// The ids of the questions.
    Questions(Vec<String>),
}

impl Chat {
    pub fn open(command: Command, setup: Setup, reporter: Reporter) -> Result<Self, OpenError> {
        let mut server = Server::start(command)?;
        let defaults = Defaults::ask(&mut server, setup.folder.path())?;
        let mut options = thread_options(&setup);
        let method = match &setup.resume {
            Some(thread) => {
                // The thread is all that can be wrong about this request.
                let known = server.ask("thread/read", json!({"threadId": thread}));
                known.map_err(|error| match error {
                    OpenError::Refused(_) => OpenError::ConversationLost,
                    error => error,
                })?;
                options["threadId"] = json!(thread);
                options["excludeTurns"] = json!(true);
                "thread/resume"
            }
            None => "thread/start",
        };
        let opened = server.ask(method, options)?;
        let thread = opened["thread"]["id"].as_str().unwrap_or_default();
        let settings = settings(thread, &defaults, &setup.settings);
        server.ask("thread/settings/update", settings)?;

        let Server {
            program,
            output,
            news,
        } = server;
        let chat = Self {
            program: Arc::new(program),
            shared: Arc::new(Shared {
                reporter,
                asked: Mutex::default(),
                mail: Mutex::default(),
            }),
            thread: thread.into(),
            defaults,
            context: context(&setup.instructions),
        };
        let mut reader = Reader {
            program: Arc::downgrade(&chat.program),
            shared: chat.shared.clone(),
            thread: chat.thread.clone(),
            model: opened["model"].as_str().unwrap_or_default().into(),
            turn: None,
            attempts: 0,
            totals: HashMap::new(),
            used: Usage::default(),
            limits: Limits::default(),
            processes: HashMap::new(),
            elsewhere: HashMap::new(),
        };
        news.into_iter().for_each(|message| reader.read(message));
        reader.tell(Update::Signal(Signal::Ready));
        thread::spawn(move || {
            let crash = loop {
                match output.next() {
                    // Lines of a kind that is not known are of no use to mia.
                    Said::Line(line) => {
                        let _ = serde_json::from_str(&line).map(|message| reader.read(message));
                    }
                    Said::End(crash) => break crash,
                }
            };
            if let Some(crash) = crash {
                reader.tell(Update::Entry(Entry::Notice(Notice::Crashed(crash))));
            }
            reader.tell(Update::Signal(Signal::Exited));
        });
        Ok(chat)
    }

    fn request(&self, method: &str, params: Value) {
        self.program.send(&request(method, params));
    }
}

impl Connection for Chat {
    /// Codex takes this up in the running turn, or else starts one.
    fn send(&self, input: Input) {
        let Input { id, text, author } = input;
        let mut params = json!({"threadId": self.thread, "additionalContext": self.context});
        match author {
            Author::User => {
                params["clientUserMessageId"] = json!(id);
                params["input"] = json!([{"type": "text", "text": text, "text_elements": []}]);
            }
            Author::Other => {
                params["input"] = json!([]);
                params["toolOutput"] = json!({
                    "namespace": MIA,
                    "name": "message",
                    "kind": "delegation",
                    "output": text,
                });
                lock(&self.shared.mail).push((id, text));
            }
        }
        self.request("turn/start", params);
    }

    fn interrupt(&self) {
        lock(&self.shared.mail).clear();
        // Without a turn's id it stops whichever is running, or about to.
        let params = json!({"threadId": self.thread, "turnId": ""});
        self.request("turn/interrupt", params);
    }

    fn answer(&self, inquiry: &InquiryId, response: Response) {
        let asked = lock(&self.shared.asked).remove(inquiry);
        let Some(Asked { request, answers }) = asked else {
            return;
        };
        if !self.shared.reporter.answer(inquiry, response.clone()) {
            return;
        }
        let result = match (answers, response) {
            (Answers::Approvals(approvals), Response::Approval(chosen)) => approvals
                .into_iter()
                .find_map(|(id, result)| (id == chosen).then_some(result)),
            (Answers::Questions(questions), Response::Answers(answers)) => {
                let answers = questions.into_iter().zip(answers);
                let answers: serde_json::Map<_, _> = answers
                    .map(|(question, answers)| (question, json!({"answers": answers})))
                    .collect();
                Some(json!({"answers": answers}))
            }
            _ => None,
        };
        match result {
            Some(result) => self.program.send(&json!({"id": request, "result": result})),
            None => self.program.send(&refusal(request)),
        }
    }

    fn change(&self, settings: Settings) {
        let params = super::settings(&self.thread, &self.defaults, &settings);
        self.request("thread/settings/update", params);
    }

    /// It has no hooks of mia's.
    fn hook(&self, _: HookInput, _: Responder<HookOutput>) {}
}

/// Turns what the server says into updates.
struct Reader {
    /// Not held on to, because dropping it is what ends the program.
    program: Weak<Program>,
    shared: Arc<Shared>,
    thread: String,
    model: String,
    /// The one that is running.
    turn: Option<String>,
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
                // Subagents can go on after the turn, when nobody waits for an answer any more.
                Some(request) if self.turn.is_some() => self.ask(id, request),
                _ => self.send(&refusal(id)),
            },
            Message::Answer { result, .. } => {
                if let Err(refusal) = result {
                    self.remark(refusal.message);
                }
            }
        }
    }

    fn hear(&mut self, news: News) {
        match news {
            News::TurnStarted { thread_id, turn } if thread_id == self.thread => {
                self.turn = Some(turn.id);
                self.attempts = 0;
                self.tell(Update::NativeId(thread_id));
                self.tell(Update::Signal(Signal::Working));
            }
            News::TurnCompleted { thread_id, turn } if thread_id == self.thread => self.end(turn),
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
            News::Output { item_id, delta, .. } => {
                if let Some(mut running) = self.shared.reporter.running(&item_id) {
                    running.output.push_str(&delta);
                    self.tell(Update::Running(running));
                }
            }
            News::Usage {
                thread_id,
                turn_id,
                token_usage,
            } => self.count(thread_id, &turn_id, token_usage),
            News::Limits { rate_limits } => self.limits = rate_limits,
            News::Settings {
                thread_id,
                thread_settings: wire::Settings { model },
            }
            | News::Rerouted {
                thread_id,
                to_model: model,
            } if thread_id == self.thread => self.model = model,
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

    fn is_now(&self, turn: &str) -> bool {
        self.turn.as_deref() == Some(turn)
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
            Item::Delivered(text) => {
                let mut mail = lock(&self.shared.mail);
                let Some(index) = mail.iter().position(|(_, sent)| *sent == text) else {
                    return;
                };
                Update::Taken(mail.remove(index).0)
            }
            Item::Said(passage) => Update::Entry(Entry::Passage(passage)),
            Item::Compacted => Update::Entry(Entry::Notice(Notice::Compacted)),
            Item::Tool(tool) => {
                self.processes.remove(&tool.call.id);
                Update::Entry(Entry::Tool {
                    call: tool.call,
                    end: tool.end,
                    output: tool.output,
                })
            }
        };
        self.tell(update);
    }

    fn count(&mut self, thread: String, turn: &str, usage: wire::Usage) {
        let is_mine = thread == self.thread;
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

    fn end(&mut self, turn: wire::Turn) {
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
        self.turn = None;
        for (_, process) in mem::take(&mut self.processes) {
            // Codex lets commands go on, but the user wants an end to all of it.
            if outcome == Outcome::Interrupted {
                let params = json!({"threadId": self.thread, "processId": process});
                self.send(&request("thread/backgroundTerminals/terminate", params));
            }
        }
        let usage = Some(mem::take(&mut self.used));
        self.tell(Update::Entry(Entry::Ended {
            outcome: outcome.clone(),
            usage,
        }));
        // Only a subagent can still wait for something, and nobody will see that any more.
        let asked = mem::take(&mut *lock(&self.shared.asked));
        for asked in asked.into_values() {
            self.send(&refusal(asked.request));
        }
        self.tell(Update::Signal(Signal::Ended(outcome)));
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
                let known = self.shared.reporter.running(&item_id);
                let call = known.map(|running| running.call);
                let Some(call) = call.or_else(|| self.elsewhere.get(&item_id).cloned()) else {
                    return self.send(&refusal(request_id));
                };
                approve(call, reason, vec![ACCEPT, ACCEPT_FOR_SESSION])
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
            Request::Elicitation { .. } => {
                return self.send(&json!({"id": request_id, "result": {"action": "decline"}}));
            }
            Request::Questions { questions } => {
                let ids = questions.iter().map(|question| question.id.clone());
                let ids = Answers::Questions(ids.collect());
                (Subject::Decisions(decisions(questions)), ids)
            }
        };
        let asked = Asked {
            request: request_id,
            answers,
        };
        lock(&self.shared.asked).insert(id.clone(), asked);
        self.tell(Update::Asking(Inquiry { id, subject }));
    }

    fn remark(&self, words: String) {
        self.tell(Update::Entry(Entry::Notice(Notice::Remark(words))));
    }

    fn send(&self, message: &Value) {
        if let Some(program) = self.program.upgrade() {
            program.send(message);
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
    };
    questions.into_iter().map(decision).collect()
}

/// Codex takes any error for a no.
fn refusal(request: Value) -> Value {
    json!({"id": request, "error": {"code": -32601, "message": "mia does not support this"}})
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
