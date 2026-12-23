//! Pi without its own interface: JSON lines in both directions.

use std::{
    collections::{HashMap, HashSet},
    mem,
    process::Command,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant},
};

use mia_bridge::{HookInput, HookOutput, Responder};
use mia_domain::{
    Answer, Approval, Context, Decision, Effect, Entry, Inquiry, InquiryId, Notice, Outcome,
    Passage, Response, Retry, Running, Signal, Subject, ToolEnd, Update, Usage,
};
use serde_json::{Value, json};

use super::{THINKING, outbox, outbox::Outbox, permission_mode, split, tools, wire::*};
use crate::{
    Author, Connection, Input, OpenError, Settings,
    program::{Output, Program, Said},
    reporter::Reporter,
};

/// How long Pi may take to get ready.
const PATIENCE: Duration = Duration::from_secs(60);

// These are also the words of mia's extension.
const ALLOW: &str = "allow";
const ALLOW_FOR_SESSION: &str = "allow_for_session";
const DENY: &str = "deny";

/// How Pi's own interface puts the two answers to a yes-or-no question.
const YES: &str = "Yes";
const NO: &str = "No";

/// Waits for a report of mia's extension. Without the extension Pi would do everything unasked.
fn wait_for<T>(output: &Output, wanted: impl Fn(Report) -> Option<T>) -> Result<T, OpenError> {
    let end = Instant::now() + PATIENCE;
    loop {
        match output.next_until(end).ok_or(OpenError::TimedOut)? {
            Said::Line(line) => {
                let report = serde_json::from_str(&line).ok().and_then(Line::report);
                if let Some(found) = report.and_then(&wanted) {
                    return Ok(found);
                }
            }
            Said::End(crash) => return Err(OpenError::Crashed(crash.unwrap_or_default())),
        }
    }
}

/// Starts the command, and asks for the models.
pub fn models(command: Command) -> Result<Vec<Model>, OpenError> {
    let (program, output) = Program::start(command)?;
    program.send(&outbox::order(&json!({"type": "models"})));
    wait_for(&output, |report| match report {
        Report::Models { models } => Some(models),
        _ => None,
    })
}

pub struct Chat {
    program: Arc<Program>,
    reporter: Arc<Reporter>,
    outbox: Arc<Mutex<Outbox>>,
    asked: Arc<Mutex<HashMap<InquiryId, Asker>>>,
    settings: Mutex<Settings>,
}

/// Who waits for the answer to an inquiry.
enum Asker {
    /// mia's extension.
    Mia,
    /// Another extension, by the dialog it wanted to show.
    Dialog(UiRequest),
}

impl Chat {
    pub fn open(
        command: Command,
        is_resumed: bool,
        settings: Settings,
        reporter: Reporter,
    ) -> Result<Self, OpenError> {
        let (program, output) = Program::start(command)?;
        let (session, is_new) = wait_for(&output, |report| match report {
            Report::Session { id, is_new } => Some((id, is_new)),
            _ => None,
        })?;
        if is_resumed && is_new {
            return Err(OpenError::ConversationLost);
        }
        reporter.tell(Update::Signal(Signal::Ready));
        let program = Arc::new(program);
        let chat = Self {
            outbox: Arc::new(Mutex::new(Outbox::new(Arc::downgrade(&program)))),
            program,
            reporter: Arc::new(reporter),
            asked: Arc::default(),
            settings: Mutex::new(settings),
        };
        let mut reader = Reader {
            reporter: chat.reporter.clone(),
            outbox: chat.outbox.clone(),
            asked: chat.asked.clone(),
            session,
            is_working: false,
            denied: HashSet::new(),
            outcome: Outcome::Completed,
            usage: Usage::default(),
        };
        thread::spawn(move || {
            let crash = loop {
                match output.next() {
                    // Lines of a kind that is not known are of no use to mia.
                    Said::Line(line) => {
                        let _ = serde_json::from_str(&line).map(|line| reader.read(line));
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
}

impl Connection for Chat {
    fn send(&self, input: Input) {
        lock(&self.outbox).give(input);
    }

    fn interrupt(&self) {
        lock(&self.outbox).stop();
        // An extension can also ask outside of a turn, where Pi stops nothing.
        let asked: Vec<_> = lock(&self.asked).drain().collect();
        for (id, asker) in asked {
            if let Asker::Dialog(_) = asker {
                self.program.send(&dismissal(&id));
                self.reporter.tell(Update::Withdrawn(id));
            }
        }
    }

    fn answer(&self, inquiry: &InquiryId, response: Response) {
        let asker = lock(&self.asked).remove(inquiry);
        let Some(asker) = asker else { return };
        if !self.reporter.answer(inquiry, response.clone()) {
            return;
        }
        let answer = match response {
            Response::Approval(id) => id,
            Response::Answers(answers) => answers.concat().join(", "),
        };
        self.program.send(&match asker {
            Asker::Mia => {
                outbox::order(&json!({"type": "answer", "id": inquiry, "answer": answer}))
            }
            Asker::Dialog(dialog) => dialog_response(inquiry, &dialog, answer),
        });
    }

    fn change(&self, settings: Settings) {
        let mut current = lock(&self.settings);
        let mut outbox = lock(&self.outbox);
        if settings.permission != current.permission {
            let mode = permission_mode(settings.permission);
            outbox.order(json!({"type": "permission", "permission": mode}));
        }
        if settings.selection != current.selection {
            let (provider, model) = settings.selection.model.as_deref().and_then(split).unzip();
            outbox.order(json!({
                "type": "selection",
                "provider": provider,
                "model": model,
                "thinking": settings.selection.options.get(THINKING),
            }));
        }
        *current = settings;
    }

    /// It has no hooks of mia's in this mode.
    fn hook(&self, _: HookInput, _: Responder<HookOutput>) {}
}

/// Turns what Pi writes into updates.
struct Reader {
    reporter: Arc<Reporter>,
    outbox: Arc<Mutex<Outbox>>,
    asked: Arc<Mutex<HashMap<InquiryId, Asker>>>,
    /// Pi's name for the conversation, under which it is kept from its first message on.
    session: String,
    /// Between the start of a turn and the end of all that follows by itself.
    is_working: bool,
    /// The calls the user did not let run.
    denied: HashSet<String>,
    /// How the turn ends if it ends now, and what it has used.
    outcome: Outcome,
    usage: Usage,
}

impl Reader {
    fn read(&mut self, line: Line) {
        match line {
            Line::Response {
                id: Some(id),
                error,
                data,
            } => self.response(&id, error, &data),
            Line::AgentStart => {
                self.is_working = true;
                self.tell(Update::Signal(Signal::Working));
            }
            Line::AgentSettled { aborted } => {
                if aborted {
                    self.outcome = Outcome::Interrupted;
                }
                self.end();
            }
            Line::MessageStart { message } => {
                let id = match message {
                    Message::User => None,
                    Message::Custom {
                        custom_type,
                        details,
                    } if custom_type == "mia" => {
                        match serde_json::from_value(details["id"].clone()) {
                            Ok(id) => Some(id),
                            Err(_) => return,
                        }
                    }
                    _ => return,
                };
                let begun = lock(&self.outbox).begun(id);
                if let Some(id) = begun {
                    self.tell(Update::Taken(id));
                }
            }
            Line::MessageUpdate {
                assistant_message_event,
            } => match assistant_message_event {
                Delta::Text { delta } => self.tell(Update::Writing(Passage::Text(delta))),
                Delta::Thinking { delta } => {
                    self.tell(Update::Writing(Passage::Reasoning(delta)));
                }
                Delta::Other => {}
            },
            Line::MessageEnd { message } => self.message(message),
            Line::ToolExecutionStart {
                tool_call_id,
                tool_name,
                args,
            } => {
                // The question itself is shown, not that a tool asks it.
                if tool_name != tools::QUESTION {
                    self.tell(Update::Running(Running {
                        call: tools::call(tool_call_id, &tool_name, &args),
                        output: String::new(),
                    }));
                }
            }
            Line::ToolExecutionUpdate {
                tool_call_id,
                partial_result,
            } => {
                if let Some(call) = self.reporter.running(&tool_call_id) {
                    let output = tools::output(&partial_result);
                    self.tell(Update::Running(Running { call, output }));
                }
            }
            Line::ToolExecutionEnd {
                tool_call_id,
                result,
                is_error,
            } => self.tool(&tool_call_id, &result, is_error),
            Line::AutoRetryStart {
                attempt,
                max_attempts,
                delay_ms,
                error_message,
            } => self.tell(Update::Retrying(Retry {
                reason: error_message,
                attempt,
                last: Some(max_attempts),
                delay: Some(Duration::from_millis(delay_ms)),
            })),
            Line::CompactionEnd {
                result,
                error_message,
            } => {
                if let Some(compaction) = result {
                    self.use_up(compaction.usage);
                    self.tell(Update::Entry(Entry::Notice(Notice::Compacted)));
                }
                if let Some(error) = error_message {
                    self.remark(error);
                }
            }
            Line::ExtensionUiRequest { id, request } => self.dialog(InquiryId(id), request),
            Line::ExtensionError { error } => self.remark(error),
            Line::Response { id: None, .. } | Line::Other => {}
        }
    }

    fn response(&mut self, id: &str, error: Option<String>, data: &Value) {
        let input = lock(&self.outbox).answered(id);
        let Some(input) = input else {
            if let Some(error) = error {
                self.remark(error);
            }
            return;
        };
        // Mail goes in through a command, and announces itself when Pi begins with it.
        let is_command = input.author == Author::User && data["disposition"] == "handled";
        if error.is_none() && !is_command {
            return;
        }
        // That is all there is: a command of an extension has run, or Pi could not take it in.
        lock(&self.outbox).begun(Some(input.id));
        self.tell(Update::Signal(Signal::Working));
        self.tell(Update::Taken(input.id));
        match error {
            Some(error) if self.is_working => self.remark(error),
            Some(reason) => {
                self.outcome = Outcome::Failed {
                    reason,
                    retry_at: None,
                }
            }
            None => {}
        }
        if !self.is_working {
            self.end();
        }
    }

    fn message(&mut self, message: Message) {
        match message {
            Message::User => {}
            Message::Assistant {
                usage,
                stop_reason,
                error_message,
            } => {
                self.use_up(usage);
                self.outcome = if stop_reason == "error" {
                    Outcome::Failed {
                        reason: error_message.unwrap_or_default(),
                        retry_at: None,
                    }
                } else {
                    Outcome::Completed
                };
            }
            Message::Custom { .. } | Message::Other => return,
        }
        // Only now is there a conversation to go on with.
        self.tell(Update::NativeId(self.session.clone()));
    }

    fn tool(&mut self, id: &str, result: &ToolResult, is_error: bool) {
        let Some(mut call) = self.reporter.running(id) else {
            return;
        };
        let end = if !is_error {
            tools::done(&mut call, result);
            ToolEnd::Succeeded
        } else if self.denied.remove(id) {
            ToolEnd::Denied
        } else if lock(&self.outbox).is_stopping() {
            ToolEnd::Canceled
        } else {
            ToolEnd::Failed
        };
        let output = if end == ToolEnd::Succeeded && !call.changes.is_empty() {
            String::new()
        } else {
            tools::output(result)
        };
        self.tell(Update::Entry(Entry::Tool { call, end, output }));
    }

    fn dialog(&mut self, id: InquiryId, request: UiRequest) {
        let answer = |text: &String| Answer {
            text: text.clone(),
            ..Answer::default()
        };
        let (question, answers) = match &request {
            UiRequest::Select { title, options } => {
                (title.clone(), options.iter().map(answer).collect())
            }
            UiRequest::Confirm { title, message } => {
                let answers = [YES, NO].map(|text| answer(&text.into()));
                (format!("{title}\n\n{message}"), answers.into())
            }
            UiRequest::Input { title } => (title.clone(), Vec::new()),
            // The text that is there can be taken as it is.
            UiRequest::Editor { title, prefill } => {
                (title.clone(), prefill.iter().map(answer).collect())
            }
            UiRequest::Notify { message } => return self.remark(message.clone()),
            UiRequest::SetStatus { .. } => {
                if let Some(report) = request.report() {
                    self.report(report);
                }
                return;
            }
            UiRequest::Other => return,
        };
        let decision = Decision {
            question,
            answers,
            several: false,
        };
        self.ask(
            id,
            Asker::Dialog(request),
            Subject::Decisions(vec![decision]),
        );
    }

    fn report(&mut self, report: Report) {
        match report {
            Report::Session { id, .. } => self.session = id,
            Report::Creates { id } => {
                if let Some(mut call) = self.reporter.running(&id) {
                    tools::creates(&mut call);
                    let output = String::new();
                    self.tell(Update::Running(Running { call, output }));
                }
            }
            Report::Approval {
                id,
                tool,
                input,
                scope,
            } => {
                let call = self.reporter.running(&id);
                let subject = Subject::Tool {
                    call: call.unwrap_or_else(|| tools::call(id.clone(), &tool, &input)),
                    reason: None,
                    approvals: approvals(scope),
                };
                self.ask(InquiryId(id), Asker::Mia, subject);
            }
            Report::Denied { id } => {
                self.denied.insert(id);
            }
            Report::Question {
                id,
                question,
                answers,
            } => {
                let answer = |choice: Choice| Answer {
                    text: choice.text,
                    detail: choice.detail,
                    recommended: false,
                };
                let decision = Decision {
                    question,
                    answers: answers.into_iter().map(answer).collect(),
                    several: false,
                };
                let subject = Subject::Decisions(vec![decision]);
                self.ask(InquiryId(id), Asker::Mia, subject);
            }
            Report::DialogsClosed => {
                let mut closed = Vec::new();
                lock(&self.asked).retain(|id, asker| {
                    let stays = matches!(asker, Asker::Mia);
                    if !stays {
                        closed.push(id.clone());
                    }
                    stays
                });
                for id in closed {
                    self.tell(Update::Withdrawn(id));
                }
            }
            Report::Context {
                model,
                used,
                window,
            } => self.tell(Update::Context(Context {
                model,
                used,
                window,
            })),
            Report::Models { .. } => {}
        }
    }

    fn ask(&self, id: InquiryId, asker: Asker, subject: Subject) {
        lock(&self.asked).insert(id.clone(), asker);
        self.tell(Update::Asking(Inquiry { id, subject }));
    }

    fn use_up(&mut self, tokens: Tokens) {
        self.usage.input += tokens.input + tokens.cache_write;
        self.usage.cached += tokens.cache_read;
        self.usage.output += tokens.output;
    }

    fn end(&mut self) {
        self.is_working = false;
        self.denied.clear();
        lock(&self.asked).clear();
        let outcome = mem::replace(&mut self.outcome, Outcome::Completed);
        let usage = mem::take(&mut self.usage);
        self.tell(Update::Entry(Entry::Ended {
            outcome: outcome.clone(),
            usage: Some(usage),
        }));
        self.tell(Update::Signal(Signal::Ended(outcome)));
    }

    fn remark(&self, words: String) {
        self.tell(Update::Entry(Entry::Notice(Notice::Remark(words))));
    }

    fn tell(&self, update: Update) {
        self.reporter.tell(update);
    }
}

fn approvals(scope: String) -> Vec<Approval> {
    let approval = |id: &str, effect, scope| Approval {
        id: id.into(),
        effect,
        scope,
    };
    vec![
        approval(ALLOW, Effect::AllowOnce, None),
        approval(ALLOW_FOR_SESSION, Effect::AllowForSession, Some(scope)),
        approval(DENY, Effect::Deny, None),
    ]
}

fn dialog_response(id: &InquiryId, dialog: &UiRequest, answer: String) -> Value {
    let mut response = json!({"type": "extension_ui_response", "id": id});
    match dialog {
        UiRequest::Confirm { .. } => response["confirmed"] = json!(answer == YES),
        // The extension expects one of its own words.
        UiRequest::Select { options, .. } if !options.contains(&answer) => return dismissal(id),
        _ => response["value"] = json!(answer),
    }
    response
}

fn dismissal(id: &InquiryId) -> Value {
    json!({"type": "extension_ui_response", "id": id, "cancelled": true})
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
