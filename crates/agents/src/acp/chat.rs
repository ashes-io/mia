//! A conversation with an agent over the protocol.

use std::{
    collections::{HashMap, VecDeque},
    mem,
    process::Command,
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
};

use mia_bridge::{HookInput, HookOutput, Responder};
use mia_domain::{
    AgentCommand, Context, Effect, Entry, Inquiry, InquiryId, Notice, Outcome, Passage,
    PermissionMode, Picture, Prefix, Response, Running, Signal, Subject, ToolEnd, Update, Usage,
};
use serde::Deserialize as _;
use serde_json::{Value, json};

use super::{Form, MODE, Quirks, greeting::Greeting, options::Options, tools, wire::*};
use crate::{
    Author, Connection, Input, OpenError, Settings, Setup, describe, program::Program,
    reporter::Reporter,
};

pub struct Chat {
    shared: Arc<Shared>,
    /// Dropping it is what ends the program.
    _program: Arc<Program>,
}

/// What the connection and the thread that listens to the agent have in common.
struct Shared {
    program: Weak<Program>,
    reporter: Arc<Reporter>,
    quirks: Box<dyn Quirks>,
    /// The agent's name for the conversation.
    session: String,
    /// The agent can go on with the conversation in another program.
    can_resume: bool,
    takes_pictures: bool,
    state: Mutex<State>,
}

struct State {
    /// The number of the last request.
    count: u64,
    turn: Option<Turn>,
    /// The protocol does not say what becomes of a prompt during a turn, so it waits.
    waiting: VecDeque<Input>,
    /// Goes along with the first prompt, if there is no other way to tell the agent.
    instructions: Option<String>,
    settings: Settings,
    options: Options,
    /// The request for a change of the options that is not answered yet.
    changing: Option<u64>,
    /// What the agent waits for.
    asked: HashMap<InquiryId, Asked>,
    /// The calls of this turn, also those that are over.
    tools: HashMap<String, Call>,
    /// The message that the agent is writing.
    message: Option<String>,
    /// The names of the commands that the agent has. Empty before it has said them.
    commands: Vec<String>,
}

/// From a prompt until the agent has answered it, or the last one if it has taken more of them.
struct Turn {
    request: u64,
    takes_more: bool,
    is_canceled: bool,
    /// Why it has failed, if the agent declares that in a way of its own.
    failure: Option<String>,
    usage: Option<Usage>,
    /// It is there to compact the conversation, and the agent will not say when that is done.
    compacts: bool,
}

#[derive(Default)]
struct Call {
    tool: Tool,
    /// The user has not allowed it.
    is_denied: bool,
    is_over: bool,
}

/// A request of the agent.
struct Asked {
    request: Value,
    matter: Matter,
}

enum Matter {
    /// To use this tool. The options are the answers to pick from.
    Permission {
        tool: String,
        options: Vec<PermissionOption>,
    },
    Form(Form),
}

impl Chat {
    pub fn open(
        command: Command,
        setup: Setup,
        quirks: Box<dyn Quirks>,
        reporter: Reporter,
    ) -> Result<Self, OpenError> {
        let (mut greeting, agent) = Greeting::begin(command, &setup.leash)?;
        let mut params = json!({"cwd": setup.folder.path()});
        let mut instructions = Some(setup.instructions).filter(|text| !text.is_empty());
        if agent.session_capabilities.system_prompt.is_some()
            && let Some(text) = instructions.take()
        {
            params["systemPrompt"] = json!({"mode": "append", "content": [block(&text)]});
        }
        let can_load = agent.load_session;
        let can_resume = agent.session_capabilities.resume.is_some();
        let (id, session) = match setup.resume {
            None => {
                let session = greeting.request_session("session/new", params, &setup.mia)??;
                let id = session["sessionId"].as_str();
                let id = id.ok_or_else(|| OpenError::Refused("It names no session.".into()))?;
                (id.to_owned(), session)
            }
            Some(id) => {
                params["sessionId"] = json!(id);
                let mut session = Err(OpenError::ConversationLost);
                if can_resume {
                    session = greeting
                        .request_session("session/resume", params.clone(), &setup.mia)?
                        .map_err(OpenError::from);
                }
                // This one also tells the whole conversation once more, which mia has already.
                if can_load && session.is_err() {
                    session = greeting
                        .request_session("session/load", params, &setup.mia)?
                        .map_err(OpenError::from);
                }
                (id, session?)
            }
        };

        let program = Arc::new(greeting.program);
        let reporter = Arc::new(reporter);
        let mut state = State {
            count: greeting.count,
            turn: None,
            waiting: VecDeque::new(),
            instructions,
            settings: Settings::default(),
            options: Options::new(&session["configOptions"]),
            changing: None,
            asked: HashMap::new(),
            tools: HashMap::new(),
            message: None,
            commands: Vec::new(),
        };
        if let Some(mode) = quirks.mode(state.settings.permission) {
            state.options.set(MODE, mode);
        }
        let initial_model = setup
            .settings
            .selection
            .model
            .clone()
            .or_else(|| Some(state.options.model()).filter(|it| !it.is_empty()));
        reporter.set_requested_model(initial_model.as_deref());
        let shared = Arc::new(Shared {
            program: Arc::downgrade(&program),
            reporter: reporter.clone(),
            quirks,
            session: id,
            can_resume: can_load || can_resume,
            takes_pictures: agent.prompt_capabilities.image,
            state: Mutex::new(state),
        });
        reporter.tell(Update::Signal(Signal::Ready));
        // What is sent waits until the agent has taken these over.
        shared.change(setup.settings);
        let reader = shared.clone();
        greeting.output.follow(reporter, move |line| {
            // Lines of a kind that is not known are of no use to mia.
            if let Ok(message) = serde_json::from_str(line) {
                reader.read(message);
            }
        });
        Ok(Self {
            shared,
            _program: program,
        })
    }

    pub fn reporter(&self) -> Arc<Reporter> {
        self.shared.reporter.clone()
    }

    /// Offers `deliver` what waits for the end of the turn, for agents that can take it earlier in
    /// a way of their own. It says whether the agent has taken all of it.
    pub fn hand_over(&self, deliver: impl FnOnce(&VecDeque<Input>) -> bool) {
        let mut state = self.shared.state();
        if deliver(&state.waiting) {
            for input in mem::take(&mut state.waiting) {
                self.shared.tell(Update::Taken(input.id));
            }
        }
    }

    /// Says whether the agent takes a prompt now although a turn goes on, which the protocol does
    /// not promise. It has to answer the one before it then, and go on with the turn.
    pub fn take_more(&self, takes_more: bool) {
        let mut state = self.shared.state();
        if let Some(turn) = &mut state.turn {
            turn.takes_more = takes_more;
            self.shared.go_on(&mut state);
        }
    }

    /// Gives the agent what the user has written, unless that is a command that it does not have,
    /// for an agent whose own interface refuses these. Its model would only wonder about them.
    pub fn send_if_known(&self, input: Input) {
        let named = AgentCommand::read(&input.text).filter(|_| input.author == Author::User);
        if let Some((name, _)) = named {
            let commands = self.shared.state().commands.clone();
            if !commands.is_empty() && !commands.iter().any(|it| it == name) {
                return self.shared.reporter.knows_no_such_command(input.id, name);
            }
        }
        self.send(input);
    }

    /// What the agent may do without asking.
    pub fn permission(&self) -> PermissionMode {
        self.shared.state().settings.permission
    }

    /// The agent has declared in a way of its own that the present turn has failed. What it
    /// writes about that is left out.
    pub fn fail(&self, reason: String) {
        if let Some(turn) = &mut self.shared.state().turn {
            turn.failure = Some(reason);
        }
    }
}

impl Connection for Chat {
    fn send(&self, input: Input) {
        let mut state = self.shared.state();
        state.waiting.push_back(input);
        self.shared.go_on(&mut state);
    }

    fn interrupt(&self) {
        let shared = &self.shared;
        let mut state = shared.state();
        state.waiting.clear();
        if let Some(turn) = &mut state.turn {
            turn.is_canceled = true;
            shared.send(&notification(
                "session/cancel",
                &json!({"sessionId": shared.session}),
            ));
        }
        for (id, asked) in mem::take(&mut state.asked) {
            shared.send(&answer(&asked.request, &asked.matter.dismissal()));
            shared.tell(Update::Withdrawn(id));
        }
    }

    fn answer(&self, inquiry: &InquiryId, response: Response) {
        self.shared.answer(inquiry, response);
    }

    fn change(&self, settings: Settings) {
        self.shared.change(settings);
    }

    /// The protocol has no hooks.
    fn hook(&self, _: HookInput, _: Responder<HookOutput>) {}

    fn marks_own_tools(&self) -> bool {
        false
    }
}

impl Shared {
    fn answer(&self, inquiry: &InquiryId, response: Response) {
        let mut state = self.state();
        if !self.reporter.answer(inquiry, response.clone()) {
            return;
        }
        let Some(asked) = state.asked.remove(inquiry) else {
            return;
        };
        let result = match (&asked.matter, response) {
            (Matter::Permission { tool, options }, Response::Approval(id)) => {
                let chosen = options.iter().find(|option| option.option_id == id);
                if chosen.is_some_and(|option| option.effect() == Effect::Deny)
                    && let Some(call) = state.tools.get_mut(tool)
                {
                    call.is_denied = true;
                }
                selected(&id)
            }
            (Matter::Form(form), Response::Answers(answers)) => {
                let content = form.content(&answers);
                if content.is_empty() {
                    json!({"action": "decline"})
                } else {
                    json!({"action": "accept", "content": content})
                }
            }
            (matter, _) => matter.dismissal(),
        };
        self.send(&answer(&asked.request, &result));
    }

    fn change(&self, settings: Settings) {
        let mut state = self.state();
        let requested = settings
            .selection
            .model
            .clone()
            .or_else(|| Some(state.options.model()).filter(|it| !it.is_empty()));
        self.reporter.set_requested_model(requested.as_deref());
        let old = mem::replace(&mut state.settings, settings.clone());
        if old.permission != settings.permission
            && let Some(mode) = self.quirks.mode(settings.permission)
        {
            state.options.set(MODE, mode);
        }
        state.options.choose(&old.selection, &settings.selection);
        self.go_on(&mut state);
    }

    /// Tells the agent what it does not know yet: first how to work, one change after the other,
    /// and then what to do.
    fn go_on(&self, state: &mut State) {
        if state.changing.is_some() {
            return;
        }
        if let Some(change) = state.options.next_change() {
            state.changing = Some(self.request(state, "session/set_config_option", change));
            return;
        }
        if state.turn.as_ref().is_some_and(|turn| !turn.takes_more) {
            return;
        }
        let Some(input) = state.waiting.pop_front() else {
            return;
        };
        self.tell(Update::Signal(Signal::Working));
        self.tell(Update::Taken(input.id));
        if self.can_resume {
            self.tell(Update::NativeId(self.session.clone()));
        }
        let input = match self.takes_pictures {
            true => input,
            false => input.with_paths(),
        };
        let (text, pictures) = input.read();
        let command = AgentCommand::read(&text).map(|(name, _)| name);
        let compacts = command.is_some() && command == self.quirks.compacts_by();
        let texts = [state.instructions.take(), Some(text)];
        let texts = texts.iter().flatten().filter(|text| !text.is_empty());
        let mut prompt: Vec<_> = texts.map(|text| block(text)).collect();
        prompt.extend(pictures.iter().map(picture));
        let request = self.request(state, "session/prompt", json!({"prompt": prompt}));
        state.turn = Some(Turn {
            request,
            takes_more: false,
            is_canceled: false,
            failure: None,
            usage: state.turn.take().and_then(|turn| turn.usage),
            compacts,
        });
    }

    /// Asks the agent for something in this session. Returns the number of the request.
    fn request(&self, state: &mut State, method: &str, mut params: Value) -> u64 {
        state.count += 1;
        params["sessionId"] = json!(self.session);
        self.send(&request(state.count, method, &params));
        state.count
    }

    fn read(&self, message: Message) {
        let mut state = self.state();
        let state = &mut *state;
        match (message.method.as_deref(), message.id) {
            (Some(method), Some(id)) => self.asked(state, method, id, &message.params),
            (Some("session/update"), None) => {
                if let Ok(update) = SessionUpdate::deserialize(&message.params["update"]) {
                    self.update(state, update);
                }
            }
            (Some("$/cancel_request"), None) => {
                self.withdrawn(state, &message.params["requestId"]);
            }
            (None, Some(id)) => {
                let result = message.error.map_or(Ok(message.result), Err);
                self.answered(state, &id, result);
            }
            _ => {}
        }
    }

    fn answered(&self, state: &mut State, id: &Value, result: Result<Value, Refusal>) {
        if state.changing.is_some_and(|request| *id == request) {
            state.changing = None;
            match result {
                Ok(result) => state.options.update(&result["configOptions"]),
                Err(refusal) => self.remark(refusal.words()),
            }
        } else if let Some(turn) = &mut state.turn {
            if let Some(more) = result.as_ref().ok().and_then(|it| self.quirks.usage(it)) {
                *turn.usage.get_or_insert_default() += more;
            }
            if let Some(turn) = state.turn.take_if(|turn| *id == turn.request) {
                self.end(state, turn, result);
            }
        }
        self.go_on(state);
    }

    fn end(&self, state: &mut State, turn: Turn, result: Result<Value, Refusal>) {
        let failed = |reason| Outcome::Failed {
            reason,
            retry_at: None,
        };
        let outcome = match (&result, turn.failure) {
            (_, Some(reason)) if !turn.is_canceled => failed(reason),
            (Ok(result), _) => match result["stopReason"].as_str().unwrap_or_default() {
                "end_turn" => Outcome::Completed,
                "cancelled" => Outcome::Interrupted,
                // It has reached a limit, or does not want to.
                reason => failed(reason.replace('_', " ")),
            },
            (Err(refusal), _) if turn.is_canceled || refusal.code == Refusal::CANCELED => {
                Outcome::Interrupted
            }
            (Err(refusal), _) => failed(refusal.words()),
        };
        state.asked.clear();
        state.tools.clear();
        state.message = None;
        if turn.compacts && outcome == Outcome::Completed {
            self.tell(Update::Entry(Entry::Notice(Notice::Compacted)));
        }
        self.tell(Update::Entry(Entry::Ended {
            outcome: outcome.clone(),
            usage: turn.usage,
        }));
        self.tell(Update::Signal(Signal::Ended(outcome)));
    }

    fn update(&self, state: &mut State, update: SessionUpdate) {
        match update {
            SessionUpdate::AgentMessageChunk(chunk) => self.write(state, chunk, Passage::Text),
            SessionUpdate::AgentThoughtChunk(chunk) => self.write(state, chunk, Passage::Reasoning),
            SessionUpdate::ToolCall(news) | SessionUpdate::ToolCallUpdate(news) => {
                self.tool(state, news);
            }
            SessionUpdate::Plan { entries } => {
                if let Some(steps) = describe::steps(&entries, "content") {
                    self.tell(Update::Steps(steps));
                }
            }
            SessionUpdate::UsageUpdate { used, size } => self.tell(Update::Context(Context {
                model: state.options.model(),
                used,
                window: (size > 0).then_some(size),
            })),
            SessionUpdate::ConfigOptionUpdate { config_options } => {
                state.options.update(&config_options);
            }
            SessionUpdate::AvailableCommandsUpdate { available_commands } => {
                let names = available_commands.iter().map(|it| it.name.clone());
                state.commands = names.collect();
                let built_in = self.quirks.built_in().iter();
                let built_in =
                    built_in.map(|(name, built_in)| AgentCommand::built_in(name, *built_in));
                let commands = available_commands.into_iter().map(|command| AgentCommand {
                    prefix: Prefix::Slash,
                    name: command.name,
                    description: command.description,
                    hint: command.input.map(|input| input.hint),
                    built_in: None,
                });
                self.tell(Update::Commands(commands.chain(built_in).collect()));
            }
            SessionUpdate::Notice { title, description } => {
                let words = [Some(title), description].into_iter().flatten();
                self.remark(words.collect::<Vec<_>>().join("\n\n"));
            }
            SessionUpdate::CompactionUpdate { status, error } => match (status, error) {
                (Status::Completed, _) => {
                    self.tell(Update::Entry(Entry::Notice(Notice::Compacted)))
                }
                (Status::Failed, Some(error)) => self.remark(error),
                _ => {}
            },
            SessionUpdate::Other => {}
        }
    }

    fn write(&self, state: &mut State, chunk: Chunk, passage: fn(String) -> Passage) {
        let has_failed = |turn: &Turn| turn.failure.is_some();
        let Block::Text { text } = chunk.content else {
            return;
        };
        if state.turn.as_ref().is_some_and(has_failed) {
            return;
        }
        if chunk.message_id.is_some() && chunk.message_id != state.message {
            self.reporter.finish_passage();
            state.message = chunk.message_id;
        }
        self.tell(Update::Writing(passage(text)));
    }

    fn tool(&self, state: &mut State, news: Tool) {
        let is_canceled = state.turn.as_ref().is_some_and(|turn| turn.is_canceled);
        let call = state.tools.entry(news.tool_call_id.clone()).or_default();
        call.tool.update(news);
        let mut tool = call.tool.clone();
        if call.is_over || !self.quirks.tool(&mut tool) {
            return;
        }
        let end = match tool.status {
            Some(Status::Completed) => Some(ToolEnd::Succeeded),
            Some(Status::Failed) if call.is_denied => Some(ToolEnd::Denied),
            Some(Status::Failed) if is_canceled => Some(ToolEnd::Canceled),
            Some(Status::Failed) => Some(ToolEnd::Failed),
            Some(Status::Open) | None => None,
        };
        call.is_over = end.is_some();
        let call = tools::call(&tool);
        let output = tools::output(&tool);
        self.tell(match end {
            Some(end) => Update::Entry(Entry::Tool { call, end, output }),
            None => Update::Running(Running { call, output }),
        });
    }

    fn asked(&self, state: &mut State, method: &str, request: Value, params: &Value) {
        let is_canceled = state.turn.as_ref().is_some_and(|turn| turn.is_canceled);
        let (matter, subject) = match method {
            "session/request_permission" => {
                let Ok(PermissionRequest { tool_call, options }) =
                    PermissionRequest::deserialize(params)
                else {
                    return self.send(&invalid(&request));
                };
                if state.settings.permission == PermissionMode::FullAccess
                    && !is_canceled
                    && let Some(id) = tools::allowance(&options)
                {
                    return self.send(&answer(&request, &selected(id)));
                }
                let tool = tool_call.tool_call_id.clone();
                let call = state.tools.entry(tool.clone()).or_default();
                call.tool.update(tool_call);
                let mut described = call.tool.clone();
                self.quirks.tool(&mut described);
                let subject = Subject::Tool {
                    call: tools::call(&described),
                    reason: None,
                    approvals: tools::approvals(&options),
                };
                (Matter::Permission { tool, options }, subject)
            }
            "elicitation/create" if params["mode"] == "form" => {
                let mut form = Form::read(params);
                self.quirks.form(&mut form);
                if form.fields.is_empty() {
                    return self.send(&invalid(&request));
                }
                let subject = Subject::Decisions(form.decisions());
                (Matter::Form(form), subject)
            }
            "elicitation/create" => return self.send(&invalid(&request)),
            _ => return self.send(&unsupported(&request)),
        };
        if is_canceled {
            return self.send(&answer(&request, &matter.dismissal()));
        }
        let id = InquiryId(request.to_string());
        state.asked.insert(id.clone(), Asked { request, matter });
        self.tell(Update::Asking(Inquiry { id, subject }));
    }

    /// The agent no longer waits for the answer to this request.
    fn withdrawn(&self, state: &mut State, request: &Value) {
        let id = InquiryId(request.to_string());
        if state.asked.remove(&id).is_some() {
            self.send(&refusal(request, Refusal::CANCELED, "canceled"));
            self.tell(Update::Withdrawn(id));
        }
    }

    fn remark(&self, words: String) {
        self.tell(Update::Entry(Entry::Notice(Notice::Remark(words))));
    }

    fn tell(&self, update: Update) {
        self.reporter.tell(update);
    }

    fn send(&self, message: &Value) {
        if let Some(program) = self.program.upgrade() {
            program.send(message);
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Matter {
    /// The answer of a user who does not want to go into it.
    fn dismissal(&self) -> Value {
        match self {
            Self::Permission { .. } => json!({"outcome": {"outcome": "cancelled"}}),
            Self::Form(_) => json!({"action": "cancel"}),
        }
    }
}

fn block(text: &str) -> Value {
    json!({"type": "text", "text": text})
}

fn picture(picture: &Picture) -> Value {
    json!({
        "type": "image",
        "mimeType": picture.kind().media_type(),
        "data": picture.to_base64(),
    })
}

fn selected(option: &str) -> Value {
    json!({"outcome": {"outcome": "selected", "optionId": option}})
}
