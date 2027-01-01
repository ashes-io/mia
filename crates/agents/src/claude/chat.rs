//! Claude Code without its own interface: JSON lines in both directions.

use std::{
    collections::HashMap,
    process::Command,
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
    time::{Duration, Instant},
};

use jiff::Timestamp;
use mia_bridge::{HookInput, HookOutput, Responder};
use mia_domain::{
    AgentCommand, Approval, BuiltIn, Context, Effect, Entry, Inquiry, InquiryId, Notice, Outcome,
    Passage, PermissionMode, Picture, Prefix, Response, Retry, Running, Signal, Subject, Update,
    Usage,
};
use serde::Deserialize as _;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{permission_mode, steps::Steps, tools, wire::*};
use crate::{
    Author, Connection, Input, Leash, OpenError, Settings,
    program::{CLIENT, Output, PATIENCE, Program, Said},
    reporter::Reporter,
    shell::Printed,
};

const ALLOW: &str = "allow";
const ALLOW_FOR_SESSION: &str = "allow_for_session";
const DENY: &str = "deny";

/// Starts the command, and waits until Claude Code has introduced itself.
pub fn start(mut command: Command, leash: &Leash) -> Result<(Program, Output, Value), OpenError> {
    const GREETING: &str = "greeting";
    // Claude Code passes the name on to its provider.
    command.env("CLAUDE_CODE_ENTRYPOINT", CLIENT);
    let (program, output) = Program::start(command, leash)?;
    program.send(&control_request(GREETING, json!({"subtype": "initialize"})));
    let end = Instant::now() + PATIENCE;
    loop {
        match output.next_until(end).ok_or(OpenError::TimedOut)? {
            Said::Line(line) => match serde_json::from_str(&line) {
                Ok(Line::ControlResponse { response }) if response.request_id == GREETING => {
                    return match response.error {
                        Some(error) => Err(OpenError::Refused(error)),
                        None => Ok((program, output, response.response)),
                    };
                }
                // Before anything was asked, a result can only be a failure.
                Ok(Line::Result(result)) => {
                    return Err(match result.startup_failure_reason.as_deref() {
                        Some("resume_target_not_found") => OpenError::ConversationLost,
                        _ => OpenError::Refused(result.complaint()),
                    });
                }
                _ => {}
            },
            Said::End(crash) => return Err(OpenError::Crashed(crash.unwrap_or_default())),
        }
    }
}

/// What has its own place in mia, or is of no use without Claude Code's own interface.
const NOT_OFFERED: [&str; 10] = [
    "__remote-workflow",
    "agents",
    "color",
    "effort",
    "fast",
    "focus",
    "heapdump",
    "model",
    "rename",
    "workflow-launch-exec",
];

/// What only its own interface has, and mia too.
const BUILT_IN: [(&str, BuiltIn); 4] = [
    ("model", BuiltIn::Model),
    ("effort", BuiltIn::Model),
    ("fast", BuiltIn::Model),
    ("diff", BuiltIn::Changes),
];

fn commands(greeting: Value) -> Vec<AgentCommand> {
    let greeting = Greeting::deserialize(greeting).unwrap_or_default();
    let offered = greeting.commands.into_iter();
    let offered = offered.filter(|command| !NOT_OFFERED.contains(&&*command.name));
    let commands = offered.map(|command| AgentCommand {
        prefix: Prefix::Slash,
        name: command.name,
        description: command.menu_description.unwrap_or(command.description),
        hint: Some(command.argument_hint).filter(|hint| !hint.is_empty()),
        built_in: None,
    });
    let built_in = BUILT_IN.map(|(name, built_in)| AgentCommand::built_in(name, built_in));
    let subagents = greeting.agents.into_iter().map(|agent| AgentCommand {
        prefix: Prefix::At,
        // By this, and not by the name alone, Claude Code knows that no file is meant.
        name: format!("{} (agent)", agent.name),
        description: agent.description,
        hint: None,
        built_in: None,
    });
    commands.chain(built_in).chain(subagents).collect()
}

pub struct Chat {
    program: Arc<Program>,
    reporter: Arc<Reporter>,
    requests: Arc<Mutex<Requests>>,
    settings: Mutex<Settings>,
}

/// What Claude Code has asked and waits for.
type Requests = HashMap<InquiryId, PermissionRequest>;

impl Chat {
    pub fn open(
        command: Command,
        settings: Settings,
        leash: &Leash,
        reporter: Reporter,
    ) -> Result<Self, OpenError> {
        let (program, output, greeting) = start(command, leash)?;
        reporter.set_requested_model(settings.selection.model.as_deref());
        reporter.tell(Update::Commands(commands(greeting)));
        reporter.tell(Update::Signal(Signal::Ready));
        let chat = Self {
            program: Arc::new(program),
            reporter: Arc::new(reporter),
            requests: Arc::default(),
            settings: Mutex::new(settings),
        };
        let mut reader = Reader {
            program: Arc::downgrade(&chat.program),
            reporter: chat.reporter.clone(),
            requests: chat.requests.clone(),
            init_model: String::new(),
            model: String::new(),
            tokens: Tokens::default(),
            steps: Steps::default(),
            limit_ends: None,
            outcome: Outcome::Completed,
        };
        output.follow(chat.reporter.clone(), move |line| {
            // Lines of a kind that is not known are of no use to mia.
            if let Ok(line) = serde_json::from_str(line) {
                reader.read(line);
            }
        });
        Ok(chat)
    }

    pub fn reporter(&self) -> Arc<Reporter> {
        self.reporter.clone()
    }

    fn request(&self, request: Value) {
        let id = Uuid::new_v4().to_string();
        self.program.send(&control_request(&id, request));
    }
}

/// What Claude Code's own interface tells the model when the user has run a command there. The
/// model answers to that.
pub fn told(line: &str, printed: &Printed) -> Option<String> {
    let plain = |text: &str| {
        let text = text.trim_end().replace('&', "&amp;");
        text.replace('<', "&lt;").replace('>', "&gt;")
    };
    let [line, output, errors] = [line, &printed.output, &printed.errors].map(plain);
    Some(format!(
        "<bash-input>{line}</bash-input>\n<bash-stdout>{output}</bash-stdout>\
         <bash-stderr>{errors}</bash-stderr>"
    ))
}

impl Connection for Chat {
    fn send(&self, input: Input) {
        let (id, author) = (input.id, input.author);
        let mut message = json!({
            "type": "user",
            "uuid": id,
            "message": {"role": "user", "content": content(input)},
            "parent_tool_use_id": null,
        });
        match author {
            Author::User => message["origin"] = json!({"kind": "human"}),
            // The model is told that this is no user input, and a slash is no command.
            Author::Other => {
                message["isSynthetic"] = json!(true);
                message["client_composed"] = json!(true);
            }
        }
        self.program.send(&message);
    }

    fn interrupt(&self) {
        self.request(json!({"subtype": "interrupt", "cancel_queued": true}));
    }

    fn answer(&self, inquiry: &InquiryId, response: Response) {
        if !self.reporter.answer(inquiry, response.clone()) {
            return;
        }
        let request = lock(&self.requests).remove(inquiry);
        let Some(request) = request else { return };
        let is_question = request.tool_name == tools::ASK_USER;
        let answer = match &response {
            Response::Answers(answers) if is_question => {
                let input = tools::answered(request.input, answers);
                json!({"behavior": "allow", "updatedInput": input})
            }
            Response::Approval(id) if id == ALLOW => json!({"behavior": "allow"}),
            Response::Approval(id) if id == ALLOW_FOR_SESSION => {
                let lasting = lasting(&request);
                if lasting.iter().any(lets_edit_freely) {
                    let freely = PermissionMode::AcceptEdits;
                    lock(&self.settings).permission = freely;
                    self.reporter.tell(Update::Permission(freely));
                }
                json!({"behavior": "allow", "updatedPermissions": lasting})
            }
            _ => json!({"behavior": "deny", "message": "The user denied this."}),
        };
        self.program.send(&json!({
            "type": "control_response",
            "response": {"subtype": "success", "request_id": inquiry, "response": answer},
        }));
    }

    fn change(&self, settings: Settings) {
        let mut current = lock(&self.settings);
        if settings.selection.model != current.selection.model {
            self.reporter
                .set_requested_model(settings.selection.model.as_deref());
            self.request(json!({"subtype": "set_model", "model": settings.selection.model}));
        }
        let (old, new) = (&current.selection.options, &settings.selection.options);
        if old != new {
            let dropped = old.keys().map(|option| (option.clone(), Value::Null));
            let chosen = new.iter().map(|(id, value)| (id.clone(), json!(value)));
            let options: serde_json::Map<_, _> = dropped.chain(chosen).collect();
            self.request(json!({"subtype": "apply_flag_settings", "settings": options}));
        }
        if settings.permission != current.permission {
            let mode = permission_mode(settings.permission);
            self.request(json!({"subtype": "set_permission_mode", "mode": mode}));
        }
        *current = settings;
    }

    /// It has no hooks of mia's in this mode.
    fn hook(&self, _: HookInput, _: Responder<HookOutput>) {}
}

/// Turns what Claude Code writes into updates.
struct Reader {
    /// Not held on to, because dropping it is what ends the program.
    program: Weak<Program>,
    reporter: Arc<Reporter>,
    requests: Arc<Mutex<Requests>>,
    /// What Claude Code chose for the turn, before any proxy rewrites the reply's model name.
    init_model: String,
    /// Who writes the present answer, and what that has used.
    model: String,
    tokens: Tokens,
    steps: Steps,
    /// Known while the user's subscription is used up.
    limit_ends: Option<Timestamp>,
    /// How the last turn ended.
    outcome: Outcome,
}

impl Reader {
    fn read(&mut self, line: Line) {
        match line {
            Line::System(system) => self.system(system),
            Line::CommandLifecycle {
                command_uuid,
                state: Lifecycle::Started,
            } => self.tell(Update::Taken(command_uuid)),
            Line::StreamEvent {
                event,
                parent_tool_use_id: None,
            } => self.stream(event),
            Line::Assistant {
                message,
                parent_tool_use_id: None,
                is_api_error_message: false,
            } => message.content.into_iter().for_each(|it| self.block(it)),
            Line::User(results) if results.parent_tool_use_id.is_none() => self.results(results),
            Line::Result(result) => self.end(result),
            Line::RateLimitEvent { rate_limit_info } => {
                let RateLimit { status, resets_at } = rate_limit_info;
                self.limit_ends = resets_at
                    .filter(|_| status == LimitStatus::Rejected)
                    .and_then(|at| Timestamp::from_second(at).ok());
            }
            Line::ControlRequest {
                request_id,
                request: ControlRequest::CanUseTool(request),
            } => self.ask(InquiryId(request_id), request),
            Line::ControlRequest { request_id, .. } => {
                if let Some(program) = self.program.upgrade() {
                    program.send(&json!({
                        "type": "control_response",
                        "response": {
                            "subtype": "error",
                            "request_id": request_id,
                            "error": "Mia does not support this",
                        },
                    }));
                }
            }
            Line::ControlCancelRequest { request_id } => {
                let id = InquiryId(request_id);
                lock(&self.requests).remove(&id);
                self.tell(Update::Withdrawn(id));
            }
            Line::ControlResponse { response } => {
                if let Some(error) = response.error {
                    self.remark(error);
                }
            }
            // The rest is what subagents do, which their tool call sums up, and news without use.
            _ => {}
        }
    }

    fn system(&mut self, system: System) {
        match system {
            System::Init { session_id, model } => {
                self.init_model = model;
                if !self.init_model.is_empty() {
                    self.reporter.set_requested_model(Some(&self.init_model));
                }
                self.tell(Update::NativeId(session_id));
            }
            System::SessionStateChanged { state } => match state {
                SessionState::Running => self.tell(Update::Signal(Signal::Working)),
                SessionState::Idle => {
                    self.tell(Update::Signal(Signal::Ended(self.outcome.clone())));
                }
                // The request that comes with it says more.
                SessionState::RequiresAction => {}
            },
            System::ApiRetry {
                attempt,
                max_retries,
                retry_delay_ms,
                error_status,
                error,
            } => self.tell(Update::Retrying(Retry {
                reason: error_status.map_or(error.clone(), |status| format!("{error} ({status})")),
                attempt,
                last: Some(max_retries),
                delay: Some(Duration::from_millis(retry_delay_ms)),
            })),
            System::CompactBoundary => self.tell(Update::Entry(Entry::Notice(Notice::Compacted))),
            System::ModelRefusalFallback { content } => {
                self.init_model.clear();
                self.reporter.clear_requested_model_after_fallback();
                self.remark(content);
            }
            System::ModelRefusalNoFallback { content }
            | System::Informational {
                content,
                level: Level::Higher,
            } => self.remark(content),
            System::Informational { .. } | System::Other => {}
        }
    }

    fn stream(&mut self, event: StreamEvent) {
        match event {
            StreamEvent::MessageStart { message } => {
                self.reporter.set_reply_model(Some(&message.model));
                self.model = if self.init_model.is_empty() {
                    message.model
                } else {
                    self.init_model.clone()
                };
                self.tokens = message.usage;
            }
            StreamEvent::ContentBlockDelta { delta } => match delta {
                Delta::Text { text } => self.tell(Update::Writing(Passage::Text(text))),
                Delta::Thinking { thinking } => {
                    self.tell(Update::Writing(Passage::Reasoning(thinking)));
                }
                Delta::Other => {}
            },
            StreamEvent::MessageDelta { usage } => {
                self.tokens.output_tokens = usage.output_tokens;
                self.context();
            }
            StreamEvent::Other => {}
        }
    }

    fn context(&self) {
        let Tokens {
            input_tokens,
            cache_creation_input_tokens,
            cache_read_input_tokens,
            output_tokens,
        } = self.tokens;
        let read = input_tokens + cache_creation_input_tokens + cache_read_input_tokens;
        self.tell(Update::Context(Context {
            model: self.model.clone(),
            used: read + output_tokens,
            window: None,
        }));
    }

    fn block(&mut self, block: Block) {
        let update = match block {
            Block::Text { text } => Update::Entry(Entry::Passage(Passage::Text(text))),
            Block::Thinking { thinking } => {
                Update::Entry(Entry::Passage(Passage::Reasoning(thinking)))
            }
            // The question itself is shown, not that a tool asks it.
            Block::ToolUse { name, .. } if name == tools::ASK_USER => return,
            // The steps are shown, not the tools that keep them.
            Block::ToolUse { id, name, input } if self.steps.begin(&id, &name, &input) => return,
            Block::ToolUse { id, name, input } => Update::Running(Running {
                call: tools::call(id, &name, &input),
                output: String::new(),
            }),
            Block::Other => return,
        };
        self.tell(update);
    }

    fn results(&mut self, results: ToolResults) {
        // Text is what Claude Code itself adds to the conversation.
        let blocks = Vec::<UserBlock>::deserialize(&results.message.content);
        for block in blocks.unwrap_or_default() {
            let UserBlock::ToolResult {
                tool_use_id: id,
                content,
                is_error,
            } = block
            else {
                continue;
            };
            if let Some(steps) = self.steps.finish(&id, is_error, &results.tool_use_result) {
                self.tell(Update::Steps(steps));
            }
            let Some(mut call) = self.reporter.running(&id) else {
                continue;
            };
            let end = tools::end(
                is_error,
                results.tool_result_meta.iter().find(|meta| meta.id == id),
            );
            let done = tools::done(&results.tool_use_result);
            if let Some(done) = done {
                call.changes = vec![done];
            }
            let output = tools::output(end, &content, &results.tool_use_result);
            self.tell(Update::Entry(Entry::Tool { call, end, output }));
        }
    }

    fn ask(&self, id: InquiryId, request: PermissionRequest) {
        let subject = if request.tool_name == tools::ASK_USER {
            Subject::Decisions(tools::questions(&request.input))
        } else {
            Subject::Tool {
                call: tools::call(
                    request.tool_use_id.clone(),
                    &request.tool_name,
                    &request.input,
                ),
                reason: request.decision_reason.clone(),
                approvals: approvals(&request),
            }
        };
        lock(&self.requests).insert(id.clone(), request);
        self.tell(Update::Asking(Inquiry { id, subject }));
    }

    fn end(&mut self, result: TurnResult) {
        self.steps.end_turn();
        lock(&self.requests).clear();
        self.reporter.remember_windows(
            result
                .model_usage
                .iter()
                .map(|(model, usage)| (model.as_str(), usage.context_window)),
        );
        if let Some(turn_usage) = &result.model_usage_since_last_result {
            self.reporter.remember_turn_windows(
                turn_usage
                    .iter()
                    .map(|(model, usage)| (model.as_str(), usage.context_window)),
            );
        }
        if !self.model.is_empty() {
            self.context();
        }
        let usage = match &result.model_usage_since_last_result {
            Some(models) => sum(models.values()),
            None => Usage {
                input: result.usage.input_tokens + result.usage.cache_creation_input_tokens,
                cached: result.usage.cache_read_input_tokens,
                output: result.usage.output_tokens,
            },
        };
        self.outcome = match result.terminal_reason.as_deref() {
            Some("aborted_streaming" | "aborted_tools") => Outcome::Interrupted,
            _ if result.is_error => Outcome::Failed {
                retry_at: self
                    .limit_ends
                    .filter(|_| result.api_error.as_deref() == Some("usage_limit_reached")),
                reason: result.complaint(),
            },
            _ => Outcome::Completed,
        };
        self.tell(Update::Entry(Entry::Ended {
            outcome: self.outcome.clone(),
            usage: Some(usage),
        }));
    }

    fn remark(&self, words: String) {
        self.tell(Update::Entry(Entry::Notice(Notice::Remark(words))));
    }

    fn tell(&self, update: Update) {
        self.reporter.tell(update);
    }
}

/// What the user says or shows. Only a text by itself can be a command.
fn content(input: Input) -> Value {
    let (text, pictures) = input.read();
    if pictures.is_empty() {
        return json!(text);
    }
    let picture = |picture: &Picture| {
        let source = json!({
            "type": "base64",
            "media_type": picture.kind().media_type(),
            "data": picture.to_base64(),
        });
        json!({"type": "image", "source": source})
    };
    let mut blocks: Vec<_> = pictures.iter().map(picture).collect();
    if !text.is_empty() {
        blocks.push(json!({"type": "text", "text": text}));
    }
    json!(blocks)
}

fn sum<'a>(models: impl Iterator<Item = &'a ModelUsage>) -> Usage {
    models.fold(Usage::default(), |sum, model| Usage {
        input: sum.input + model.input_tokens + model.cache_creation_input_tokens,
        cached: sum.cached + model.cache_read_input_tokens,
        output: sum.output + model.output_tokens,
    })
}

fn approvals(request: &PermissionRequest) -> Vec<Approval> {
    let approval = |id: &str, effect, scope| Approval {
        id: id.into(),
        effect,
        scope,
    };
    let rules = lasting(request);
    let names: Vec<_> = rules
        .iter()
        .filter_map(|update| update["rules"].as_array())
        .flatten()
        .filter_map(|rule| {
            let tool = rule["toolName"].as_str()?;
            Some(match rule["ruleContent"].as_str() {
                None => tool.into(),
                // Of which tool it is, is said by the question.
                Some(content) if tool == request.tool_name => content.into(),
                Some(content) => format!("{tool}({content})"),
            })
        })
        // The rule by which Claude Code allows every change of a file.
        .chain(rules.iter().any(lets_edit_freely).then(|| "Edit".into()))
        .collect();
    let mut approvals = vec![approval(ALLOW, Effect::AllowOnce, None)];
    if !names.is_empty() && !request.suppress_always_allow_rule {
        let scope = Some(names.join("\n"));
        approvals.push(approval(ALLOW_FOR_SESSION, Effect::AllowForSession, scope));
    }
    approvals.push(approval(DENY, Effect::Deny, None));
    approvals
}

/// The rules that Claude Code suggests to allow more than this one call. It would keep some of
/// them in the project's settings, but mia changes no settings of the user's.
fn lasting(request: &PermissionRequest) -> Vec<Value> {
    let suggestions = request.permission_suggestions.iter();
    suggestions
        .filter(|update| {
            let allows = update["type"] == "addRules" && update["behavior"] == "allow";
            allows || lets_edit_freely(update)
        })
        .cloned()
        .map(|mut update| {
            update["destination"] = json!("session");
            update
        })
        .collect()
}

fn lets_edit_freely(update: &Value) -> bool {
    let mode = permission_mode(PermissionMode::AcceptEdits);
    update["type"] == "setMode" && update["mode"] == mode
}

fn control_request(id: &str, request: Value) -> Value {
    json!({"type": "control_request", "request_id": id, "request": request})
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
