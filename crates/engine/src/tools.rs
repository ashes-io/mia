//! What agents can do through the tools mia gives them.
//!
//! Whatever comes back is read by a model. It says what happened, what follows from it and, if
//! nothing was done, why and how to do it right.

use std::fmt::Write as _;

use mia_bridge::{Call, Responder, ToolResult};
use mia_domain::{Act, Entry, Event, ItemState, Party, SessionId, Space};

use crate::{
    automations,
    core::Core,
    memory::{MemoryPromotion, MemorySearchRequest, MemoryUpdate},
    workers::{describe, projects_in},
};

/// What was done, for the transcript, and what the model is told of it. Or else why nothing was
/// done, which only the model is told.
pub type Told = Result<(Act, String), String>;

/// How many workers whose job is over are still listed.
const FINISHED_WORKERS: usize = 10;

impl Core {
    pub fn call(&mut self, session: SessionId, call: Call, answer: Responder<ToolResult>) {
        match call {
            Call::BeginMission(new) => self.begin_mission(session, new, answer),
            Call::EndMission { reached } => self.end_mission(session, reached, answer),
            Call::AddMember(new) => self.add_member(session, new, answer),
            Call::ReplaceMember { member, who, task } => {
                self.replace_member(session, member, who, task, answer);
            }
            Call::MergeWorker { worker, message } => {
                self.once_at_rest(session, worker, move |core, worker| {
                    core.merge_worker(session, worker, message, answer);
                });
            }
            Call::DiscardWorker { worker } => {
                self.once_at_rest(session, worker, move |core, worker| {
                    core.discard_worker(session, worker, answer);
                });
            }
            Call::ReadAboutWorkflows {} => self.read_about_workflows(session, answer),
            Call::ReadMemory { scope, tier, topic } => {
                self.read_memory(session, scope, tier, topic, answer);
            }
            Call::SearchMemory {
                query,
                scope,
                tier,
                kind,
                limit,
            } => self.search_memory_call(
                session,
                MemorySearchRequest {
                    query,
                    scope,
                    tier,
                    kind,
                    limit,
                },
                answer,
            ),
            Call::Remember {
                scope,
                topic,
                mode,
                text,
                tier,
                kind,
                key,
                target_id,
                target,
                ttl_days,
                citations,
            } => self.remember(
                session,
                MemoryUpdate {
                    scope,
                    topic,
                    mode,
                    text,
                    tier,
                    kind,
                    key,
                    target_id,
                    target,
                    ttl_days,
                    citations,
                },
                answer,
            ),
            Call::PromoteMemory {
                id,
                target_tier,
                target_scope,
                topic,
                kind,
            } => self.promote_memory(
                session,
                MemoryPromotion {
                    id,
                    target_tier,
                    target_scope,
                    topic,
                    kind,
                },
                answer,
            ),
            Call::Report(report) if self.works_for_script(session) => {
                self.report_to_script(session, report, answer);
            }
            call => {
                let told = self.carry_out(session, call);
                self.answer_call(session, told, answer);
            }
        }
    }

    /// Tells an agent what has come of its call, once that is saved.
    pub fn answer_call(&mut self, session: SessionId, told: Told, answer: Responder<ToolResult>) {
        let result = match told {
            Ok((act, text)) => {
                if let Some(program) = self.programs.get_mut(&session) {
                    program.note_act(Some(&text));
                }
                self.record(session, Event::new(self.now(), Entry::Act(act)));
                ToolResult::ok(text)
            }
            Err(text) => ToolResult::error(text),
        };
        self.after_saving(move || {
            let _ = answer.send(result);
        });
    }

    fn carry_out(&mut self, session: SessionId, call: Call) -> Told {
        let known = self.known(session).map_err(|_| "This session is over.")?;
        let space = known.space().ok_or("This session has no bot.")?;
        match call {
            Call::Overview {} => Ok((Act::LookedAround, self.overview(session, space))),
            Call::StartWorker {
                project,
                task,
                item,
                template,
            } => self.start_worker(session, space, &project, task, item, template.as_deref()),
            Call::ReadWorker { worker } => self.read_worker(session, &worker),
            Call::StopWorker { worker } => self.stop_worker(session, &worker),
            Call::Report(report) => self.report(session, report),
            Call::CreateItem { title, done_means } => {
                self.create_item(session, space, title, done_means)
            }
            Call::UpdateItem(update) => self.update_item(session, update),
            Call::AddMilestone { title, done_means } => {
                self.add_milestone(session, title, done_means)
            }
            Call::AddPart(new) => self.add_part(session, new),
            Call::HandOverLead { text } => self.hand_over_lead(session, text),
            Call::Judge(new) => self.judge(session, new),
            Call::AskUser(question) => self.ask_user(session, question),
            Call::SendMessage {
                to,
                kind,
                text,
                item,
            } => self.send_message(session, &to, kind, text, item),
            Call::MessageBot { kind, text } => self.message_bot(session, kind, text),
            Call::Post(new) => self.post_on_board(session, new),
            Call::ReadBoard(reading) => self.read_board(session, reading),
            Call::Reply { message, text } => self.reply(session, message, text),
            Call::ReadSender { message } => self.read_sender(session, message),
            Call::HandOver { item, to, text } => self.hand_over(session, space, item, &to, text),
            Call::SetAutomation(new) => self.set_automation(space, new),
            Call::DeleteAutomation { name } => self.drop_automation(space, &name),
            Call::BeginMission(_)
            | Call::EndMission { .. }
            | Call::AddMember(_)
            | Call::ReplaceMember { .. }
            | Call::MergeWorker { .. }
            | Call::DiscardWorker { .. }
            | Call::ReadAboutWorkflows {}
            | Call::ReadMemory { .. }
            | Call::SearchMemory { .. }
            | Call::Remember { .. }
            | Call::PromoteMemory { .. }
            | Call::Page(_) => {
                unreachable!("these are not answered at once")
            }
        }
    }

    /// Everything a bot can refer to in other tools in this session, by the names and numbers they
    /// take.
    fn overview(&self, session: SessionId, space: Space) -> String {
        let workbench = self.ledger.workbench();
        let projects = projects_in(workbench, space).map(|project| {
            let trust = if project.trusted {
                ""
            } else {
                " (the user has not trusted it, so no worker can start there)"
            };
            format!("{}: {}{trust}", project.name, project.path.display())
        });
        let others = workbench.bots.iter().filter(|other| other.id != space.bot);
        let others = others.map(|other| {
            let is_paused = workbench.is_paused(space.of(other.id));
            let paused = if is_paused { " (paused)" } else { "" };
            let about = [&*other.position, &*other.job].map(str::trim);
            let about: Vec<_> = about.into_iter().filter(|it| !it.is_empty()).collect();
            format!("{}: {}{paused}", other.name, about.join(". "))
        });
        let automations = workbench.automations.iter();
        let automations = automations.filter(|automation| automation.space == space);
        let automations = automations.map(automations::describe);

        let mut text = String::new();
        section(&mut text, "Projects", projects);
        section(&mut text, "Other bots", others);
        text += &self.how_it_goes(session);
        section(&mut text, "Your automations", automations);
        text
    }

    /// How the work of a session goes on: the mission on its line, its workers, and its items.
    pub fn how_it_goes(&self, session: SessionId) -> String {
        let workbench = self.ledger.workbench();
        let (open, over): (Vec<_>, Vec<_>) = workbench
            .workers_of_session(session)
            .partition(|worker| worker.has_open_job());
        let over = over.iter().rev().take(FINISHED_WORKERS);
        let workers = open.iter().chain(over).map(|worker| {
            let item = worker.item().and_then(|item| workbench.item(item));
            let item = item.map_or(String::new(), |item| format!(", on #{}", item.number));
            let duty = self.duty_of(worker).unwrap_or_default();
            format!("{}: {}{item}{duty}", worker.title, describe(worker))
        });
        let items = workbench
            .items
            .iter()
            .filter(|item| !item.is_closed() && workbench.item_belongs_to_session(item, session));
        let items = items.map(|item| {
            let (number, title) = (item.number, &item.title);
            let (state, done) = (in_words(item.state()), &item.done_means);
            let (part, proposal) = (self.describe_part(item), self.describe_proposal(item.id));
            format!("#{number} {title}: {state}{part}{proposal}. Done means: {done}")
        });

        let mut text = String::new();
        let mission = workbench.mission_of_session(session).or_else(|| {
            workbench
                .mission_of(session)
                .filter(|mission| !mission.is_over())
        });
        if let Some(mission) = mission {
            let team = self.describe_team(mission);
            let lead = mission
                .lead()
                .map(|lead| self.name_of(Party::Worker(lead.session)));
            let title = match lead {
                Some(lead) => format!("The mission that `{lead}` leads"),
                None => "The mission that you lead".into(),
            };
            section(
                &mut text,
                &title,
                std::iter::once(self.describe_mission(mission)),
            );
            section(
                &mut text,
                "Who can do which duty in it, the first one first",
                team.into_iter(),
            );
        }
        section(&mut text, "Your workers", workers);
        section(&mut text, "Your open items", items);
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
