//! What agents can do through the tools mia gives them.
//!
//! Whatever comes back is read by a model. It says what happened, what follows from it and, if
//! nothing was done, why and how to do it right.

use std::fmt::Write as _;

use mia_bridge::{Call, ToolResult};
use mia_domain::{Act, BotId, Entry, Event, ItemState, SessionId};

use crate::{
    automations,
    core::Core,
    workers::{describe, workers_of},
};

/// What was done, for the transcript, and what the model is told of it. Or else why nothing was
/// done, which only the model is told.
pub type Told = Result<(Act, String), String>;

/// How many workers whose job is over are still listed.
const FINISHED_WORKERS: usize = 10;

impl Core {
    pub fn call(&mut self, session: SessionId, call: Call) -> ToolResult {
        match self.carry_out(session, call) {
            Ok((act, text)) => {
                self.record(session, Event::new(self.now(), Entry::Act(act)));
                ToolResult::ok(text)
            }
            Err(text) => ToolResult::error(text),
        }
    }

    fn carry_out(&mut self, session: SessionId, call: Call) -> Told {
        let known = self.known(session).map_err(|_| "This session is over.")?;
        let bot = known.bot().ok_or("This session has no bot.")?;
        match call {
            Call::Overview {} => Ok((Act::LookedAround, self.overview(bot))),
            Call::StartWorker {
                project,
                task,
                item,
            } => self.start_worker(session, bot, &project, task, item),
            Call::ReadWorker { worker } => self.read_worker(bot, &worker),
            Call::StopWorker { worker } => self.stop_worker(bot, &worker),
            Call::Report { succeeded, text } => self.report(session, succeeded, text),
            Call::CreateItem { title, done_means } => self.create_item(bot, title, done_means),
            Call::UpdateItem(update) => self.update_item(bot, update),
            Call::AskUser(question) => self.ask_user(session, question),
            Call::SendMessage {
                to,
                kind,
                text,
                item,
            } => self.send_message(session, &to, kind, text, item),
            Call::MessageBot { kind, text } => self.message_bot(session, kind, text),
            Call::Reply { message, text } => self.reply(session, message, text),
            Call::ReadSender { message } => self.read_sender(session, message),
            Call::HandOver { item, to, text } => self.hand_over(session, bot, item, &to, text),
            Call::SetAutomation(new) => self.set_automation(bot, new),
            Call::DeleteAutomation { name } => self.drop_automation(bot, &name),
            Call::Page(_) => unreachable!("the browser has answered it"),
        }
    }

    /// Everything a bot can refer to in other tools, by the names and numbers they take.
    fn overview(&self, bot: BotId) -> String {
        let workbench = self.ledger.workbench();
        let projects = workbench.projects.iter().map(|project| {
            let trust = if project.trusted {
                ""
            } else {
                " (the user has not trusted it, so no worker can start there)"
            };
            format!("{}: {}{trust}", project.name, project.path.display())
        });
        let others = workbench.bots.iter().filter(|other| other.id != bot);
        let others = others.map(|other| {
            let paused = if other.paused { " (paused)" } else { "" };
            format!("{}: {}{paused}", other.name, other.job)
        });
        let (open, over): (Vec<_>, Vec<_>) =
            workers_of(workbench, bot).partition(|worker| worker.has_open_job());
        let over = over.iter().rev().take(FINISHED_WORKERS);
        let workers = open.iter().chain(over).map(|worker| {
            let item = worker.item().and_then(|item| workbench.item(item));
            let item = item.map_or(String::new(), |item| format!(", on #{}", item.number));
            format!("{}: {}{item}", worker.title, describe(worker))
        });
        let items = workbench.items.iter();
        let items = items.filter(|item| item.owner == bot && !item.is_closed());
        let items = items.map(|item| {
            let (number, title) = (item.number, &item.title);
            let (state, done) = (in_words(item.state()), &item.done_means);
            format!("#{number} {title}: {state}. Done means: {done}")
        });
        let automations = workbench.automations.iter();
        let automations = automations.filter(|automation| automation.bot == bot);
        let automations = automations.map(automations::describe);

        let mut text = String::new();
        section(&mut text, "Projects", projects);
        section(&mut text, "Other bots", others);
        section(&mut text, "Your workers", workers);
        section(&mut text, "Your open items", items);
        section(&mut text, "Your automations", automations);
        text
    }
}

fn section(text: &mut String, title: &str, lines: impl Iterator<Item = String>) {
    let _ = writeln!(text, "{title}:");
    let before = text.len();
    for line in lines {
        let _ = writeln!(text, "- {line}");
    }
    if text.len() == before {
        text.push_str("- none\n");
    }
    text.push('\n');
}

pub fn in_words(state: &ItemState) -> String {
    match state {
        ItemState::Planned => "planned".into(),
        ItemState::InProgress => "in progress".into(),
        ItemState::Waiting { on } => format!("waiting for {on}"),
        ItemState::NeedsYou(decision) => {
            format!("waiting for the user to answer \"{}\"", decision.question)
        }
        ItemState::Done => "done".into(),
        ItemState::Canceled => "canceled".into(),
    }
}
