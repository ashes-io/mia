//! Workers: sessions that do one job for a bot and end it with a report.

use jiff::Timestamp;
use mia_bridge::Report;
use mia_domain::{
    Act, BotFile, ChainId, Delivery, Entry, Event, Fate, Item, ItemId, Kind, Landing, LandingState,
    Mission, NoReport, Outcome, PageAct, Party, Passage, PermissionMode, Project, ProjectId, Role,
    Session, SessionId, SessionState, Space, Verdict, Workbench,
};

use crate::{
    bots::is_same_name,
    core::{Core, new_id},
    mail::Posted,
    messages::held,
    templates::{gist, next_seed},
    tools::{Told, in_words},
    workflows::outcome,
};

/// How much of a transcript a bot or worker gets to read of another, in entries.
const LATEST: usize = 40;

impl Core {
    /// Hands a job to a new worker. It begins as soon as there is a place for it.
    pub fn start_worker(
        &mut self,
        sender: SessionId,
        space: Space,
        project: &str,
        task: String,
        item: Option<u32>,
        template: Option<&str>,
    ) -> Told {
        let project = trusted_project(self.ledger.workbench(), space, project)?.id;
        let item = item
            .map(|number| self.open_item_for(sender, number))
            .transpose()?;
        let mut worker = self.new_worker(space, Some(sender), project, &task, item)?;
        if template.is_some() || self.is_template_session(sender) {
            let seed = next_seed();
            let tpl = self.resolve_template(template, None, &gist("", &task), seed);
            let (gen_name, portrait) = self.generate_persona(Some(project), seed);
            if let Some(choice) = &tpl.agent
                && self.is_agent_able(&choice.agent)
                && let Ok((choice, mode, permission)) = self.setup_for_agent(choice.clone())
            {
                worker.agent = choice;
                worker.mode = mode;
                worker.permission = permission;
            }
            worker.title = self.unused_name(space, &gen_name);
            worker.portrait = Some(portrait);
            worker.position = (!tpl.position.trim().is_empty()).then_some(tpl.position);
            worker.template = Some(tpl.id);
        }
        if let Some(sender) = self.ledger.workbench().session(sender) {
            let wanted = PermissionMode::of_worker(sender.permission, worker.permission);
            if self
                .check_permission(&worker.agent.agent, worker.mode, wanted)
                .is_ok()
            {
                worker.permission = wanted;
            }
        }
        let (id, name) = (worker.id, worker.title.clone());
        let posted = self.post(sender, Party::Worker(id), Kind::Job, task, item);
        let posted = posted.map_err(|refusal| format!("Nothing was started: {refusal}."))?;
        self.ledger.add(worker);
        if let Some(item) = item
            && let Some(item) = self.ledger.edit::<Item>(item)
        {
            let _ = item.proceed((self.clock)());
        }
        let told = format!(
            "The worker `{name}` has the job. Its report will come to you as a message, so end \
             your turn unless you have something else to do."
        ) + held(posted.admission);
        Ok((Act::Sent(posted.id), told))
    }

    /// A worker of a bot that has nothing to do yet. It is named after the beginning of a text.
    pub fn new_worker(
        &self,
        space: Space,
        parent: Option<SessionId>,
        project: ProjectId,
        text: &str,
        item: Option<ItemId>,
    ) -> Result<Session, String> {
        let workbench = self.ledger.workbench();
        let bot = workbench.bot(space.bot);
        let bot = self.as_it_runs(bot.ok_or("this bot was deleted")?);
        let mode = self
            .mode(&bot.agent.agent, bot.mode)
            .map_err(|obstacle| obstacle.to_string())?;
        let host = parent
            .and_then(|id| workbench.session(id))
            .or_else(|| workbench.home(space));
        let host = host.map_or(bot.permission, |home| home.permission);
        let mut permission = PermissionMode::of_worker(host, bot.permission);
        if self
            .check_permission(&bot.agent.agent, mode, permission)
            .is_err()
        {
            permission = bot.permission;
        }
        let (id, role) = (
            new_id(),
            Role::Worker {
                space,
                item,
                parent,
            },
        );
        let mut worker = Session {
            project: Some(project),
            mode,
            permission,
            ..Session::new(id, role, bot.agent.clone(), self.now())
        };
        worker.name_after(text);
        worker.title = self.unused_name(space, &worker.title);
        Ok(worker)
    }

    /// What a session may do from now on goes for the workers too that are at a job for it, unless
    /// the user has said what those of their mission may do.
    pub fn pass_on_permission(&mut self, host: SessionId) {
        let workbench = self.ledger.workbench();
        let Some(permission) = workbench.session(host).map(|it| it.permission) else {
            return;
        };
        let has_its_own = |worker: &Session| {
            let mission = workbench.mission_of(worker.id);
            mission.is_some_and(|mission| mission.terms.permission.is_some())
        };
        let workers = workbench.workers_of_session(host);
        let workers = workers.filter(|worker| !has_its_own(worker));
        let wanted = workers.filter_map(|worker| {
            let bot = workbench.bot(worker.bot()?)?;
            Some((
                worker.id,
                PermissionMode::of_worker(permission, bot.permission),
            ))
        });
        self.let_workers_do(wanted.collect());
    }

    /// Changes what workers may do without asking, as far as they are at a job and their agent
    /// knows how to.
    pub fn let_workers_do(&mut self, wanted: Vec<(SessionId, PermissionMode)>) {
        for (worker, wanted) in wanted {
            let Some(known) = self.ledger.workbench().session(worker) else {
                continue;
            };
            let can = self.check_permission(&known.agent.agent, known.mode, wanted);
            if !known.has_open_job() || can.is_err() {
                continue;
            }
            if let Ok(worker) = self.existing(worker) {
                worker.permission = wanted;
            }
            self.apply_settings(worker);
            self.allow_what_is_asked(worker);
        }
    }

    /// Agents name workers by their titles, so no two in one space share one.
    pub(crate) fn unused_name(&self, space: Space, title: &str) -> String {
        let workers: Vec<_> = workers_in(self.ledger.workbench(), space).collect();
        let is_used = |name: &str| workers.iter().any(|it| is_same_name(&it.title, name));
        let numbered = (2..).map(|n| format!("{title} ({n})"));
        let mut names = std::iter::once(title.to_owned()).chain(numbered);
        names.find(|name| !is_used(name)).unwrap_or_default()
    }

    /// The worker says that its job is over. This is the only way to end one well.
    pub fn report(&mut self, worker: SessionId, report: Report) -> Told {
        let session = self.known(worker).map_err(|error| error.to_string())?;
        let to = self.ledger.workbench().superior(session);
        let to = to.ok_or("Only a worker has a job to report on.")?;
        if let Some(item) = self.item_before(worker) {
            return Err(format!(
                "Nothing was sent. Others wait for what you say about the work on #{}: say it with \
                 `judge`.",
                item.number
            ));
        }
        // A report that comes after mia has given up on it is still worth more than none.
        if matches!(session.verdict, Some(Verdict::Succeeded | Verdict::Failed)) {
            return Err(
                "Your bot already has your report, and the job is over. Nothing more \
                        was sent. End your turn."
                    .into(),
            );
        }
        if report.succeeded
            && let Some(item) = self.judged_item(session)
        {
            return self.hand_in(worker, item, report.text);
        }
        let (item, outcome) = (session.item(), outcome(&report));
        let led = self.ledger.workbench().mission_led_from(session);
        if let Some(mission) = led.map(|mission| mission.id) {
            if report.succeeded {
                return self.report_milestone(worker, report.text);
            }
            if let Some(mission) = self.ledger.edit::<Mission>(mission) {
                mission.left_behind = report.text.clone();
            }
        }
        let verdict = if report.succeeded {
            Verdict::Succeeded
        } else {
            Verdict::Failed
        };
        let posted = self
            .post(worker, to, Kind::Report(verdict), report.text, item)
            .map_err(|refusal| format!("Your report was not sent: {refusal}."))?;
        self.close_job(worker, verdict);
        self.answer_script(worker, posted.id, outcome);
        let told = "Your bot has the report, and the job is over. End your turn now.";
        Ok((Act::Sent(posted.id), told.into()))
    }

    /// Ends the job of a worker that will not report any more, so that its bot does not wait for
    /// ever. `why` is for the bot to read.
    pub fn give_up(&mut self, worker: SessionId, reason: NoReport, why: &str) {
        if self.excuse_judge(worker, reason) {
            return;
        }
        let Ok(session) = self.known(worker) else {
            return;
        };
        let to = self.ledger.workbench().superior(session);
        let Some(to) = to.filter(|_| session.has_open_job()) else {
            return;
        };
        let item = session.item();
        let verdict = Verdict::Missing(reason);
        if matches!(to, Party::Bot(_) | Party::Session(_)) && self.reader(to).is_none() {
            self.set_verdict(worker, verdict);
            return;
        }
        let text = format!(
            "This worker did not report. {why}\n\nWhat it has done so far is still there: see \
             `read_worker`."
        );
        let sent = self.post(worker, to, Kind::Report(verdict), text, item);
        self.set_verdict(worker, verdict);
        let Ok(Posted { id: message, .. }) = sent else {
            return;
        };
        if reason == NoReport::StoppedByBot {
            // The bot knows. It is told all the same, so that every job ends with a report.
            self.advance(&[message], Delivery::HandedOver);
            self.advance(&[message], Delivery::Delivered);
        }
        self.answer_script(worker, message, Err(why.into()));
    }

    /// The job of a worker is over, and so is its program after this turn.
    pub fn close_job(&mut self, worker: SessionId, verdict: Verdict) {
        self.set_verdict(worker, verdict);
        if let Some(program) = self.programs.get_mut(&worker) {
            program.is_done = true;
        }
    }

    fn set_verdict(&mut self, worker: SessionId, verdict: Verdict) {
        if let Some(session) = self.ledger.edit::<Session>(worker) {
            session.verdict = Some(verdict);
            session.page_requests.withdraw();
        }
    }

    /// A worker by its name with the number of its item, if the user can decide on its changes.
    pub fn worker_with_changes(
        &self,
        caller: SessionId,
        name: &str,
    ) -> Result<(SessionId, Option<u32>), String> {
        let workbench = self.ledger.workbench();
        let worker = worker_named_for(workbench, caller, name)?;
        let name = &worker.title;
        if worker.has_open_job() {
            return Err(format!(
                "Nothing was asked, because `{name}` has not reported yet."
            ));
        }
        let mission = workbench.mission_of(worker.id);
        if mission.is_some_and(|mission| !mission.is_over()) {
            return Err(format!(
                "Nothing was asked: you decide on the work of `{name}`, because you lead the \
                 mission. If it is good, set its item to `done`."
            ));
        }
        if worker.landing.as_ref().is_some_and(Landing::is_over) {
            return Err(format!(
                "Nothing was asked: the user has already decided on the changes of `{name}`, \
                 and they are {}.",
                fate(worker).unwrap_or_default()
            ));
        }
        let item = worker.item().and_then(|item| workbench.item(item));
        Ok((worker.id, item.map(|item| item.number)))
    }

    pub fn stop_worker(&mut self, caller: SessionId, name: &str) -> Told {
        let worker = worker_named_for(self.ledger.workbench(), caller, name)?;
        let (id, name) = (worker.id, worker.title.clone());
        if !worker.has_open_job() {
            return Err(format!("The job of `{name}` is over already."));
        }
        self.give_up(id, NoReport::StoppedByBot, "You stopped it.");
        self.end_program(id, false);
        let told = format!("The worker `{name}` is stopped. No report will come.");
        Ok((Act::Stopped(id), told))
    }

    /// What a worker has said and done lately, for its bot to read.
    pub fn read_worker(&self, caller: SessionId, name: &str) -> Told {
        let worker = worker_named_for(self.ledger.workbench(), caller, name)?;
        let latest = self.latest(worker.id, None)?;
        let told = format!("`{}`: {}\n{latest}", worker.title, describe(worker));
        Ok((Act::Read(Party::Worker(worker.id)), told))
    }

    /// The end of a transcript, for a model to read, or of what belongs to one chain in it.
    pub fn latest(&self, session: SessionId, chain: Option<ChainId>) -> Result<String, String> {
        let mut messages = self.ledger.workbench().messages.iter();
        let first = messages.find(|message| Some(message.chain) == chain);
        let belongs = |event: &Event| chain.is_none() || event.chain == chain;
        // Between the word that a chain follows from and its first message is nothing else.
        let is_before =
            |event: &Event| !belongs(event) && first.is_some_and(|it| event.at < it.sent_at);
        let mut latest = Vec::new();
        let mut before = None;
        loop {
            let page = self.page(session, before, LATEST as u32);
            let page = page.map_err(|error| error.to_string())?;
            let has_begun = page.events.first().is_none_or(is_before);
            latest.extend(page.events.into_iter().rev().filter(belongs));
            before = page.earlier;
            if latest.len() >= LATEST || has_begun || before.is_none() {
                break;
            }
        }
        latest.truncate(LATEST);
        let mut text = String::new();
        for event in latest.iter().rev() {
            if let Some(line) = self.retell(&event.entry) {
                text += &format!("\n[{}] {line}\n", event.at.strftime("%H:%M"));
            }
        }
        if text.is_empty() {
            text += "\nThere is no record of it.\n";
        }
        Ok(text)
    }

    /// An entry of a transcript in words, if it says anything about the work.
    fn retell(&self, entry: &Entry) -> Option<String> {
        let shorten = |text: &str| {
            let mut short: String = text.chars().take(600).collect();
            if short.len() < text.len() {
                short += " …";
            }
            short
        };
        Some(match entry {
            Entry::User(words) if words.pictures.is_empty() => {
                format!("The user: {}", shorten(&words.text))
            }
            Entry::User(words) => {
                let pictures = words.pictures.len();
                format!(
                    "The user, with pictures ({pictures}): {}",
                    shorten(&words.text)
                )
            }
            Entry::Passage(Passage::Text(text)) => shorten(text),
            Entry::Tool { call, end, .. } => format!("{end:?}: {}", shorten(&call.title)),
            Entry::Act(act) => shorten(&self.retell_act(act)?),
            Entry::Ended { outcome, .. } => match outcome {
                Outcome::Completed => "Its turn ended.".into(),
                Outcome::Interrupted => "Its turn was cut off.".into(),
                Outcome::Failed { reason, .. } => format!("Its turn failed: {}", shorten(reason)),
            },
            Entry::Messages(_)
            | Entry::Passage(Passage::Reasoning(_))
            | Entry::Answered { .. }
            | Entry::Woken { .. }
            | Entry::Notice(_) => return None,
        })
    }

    fn retell_act(&self, act: &Act) -> Option<String> {
        let workbench = self.ledger.workbench();
        let item = |id| {
            let item = workbench.item(id)?;
            Some(format!("#{} {}", item.number, item.title))
        };
        let goal = |id| item(workbench.mission(id)?.terms.goal);
        Some(match act {
            Act::Page(PageAct::Opened(address)) => format!("It opened {address} in the browser."),
            Act::LookedAround | Act::Read(_) | Act::ReadBoard(_) | Act::Page(_) => return None,
            Act::Sent(id) => {
                let message = workbench.message(*id)?;
                format!(
                    "It wrote to `{}`: {}",
                    self.name_of(message.to),
                    message.text
                )
            }
            Act::Posted(_, id) => {
                format!("It wrote on the board: {}", workbench.post(*id)?.words.text)
            }
            Act::Created(id) => format!("It created {}.", item(*id)?),
            Act::Moved(id, state) => format!("{} was then {}.", item(*id)?, in_words(state)),
            Act::Stopped(worker) => {
                format!("It stopped `{}`.", self.name_of(Party::Worker(*worker)))
            }
            Act::Settled(worker, fate) => {
                let what = match fate {
                    Fate::Merged => "merged",
                    _ => "discarded",
                };
                let worker = self.name_of(Party::Worker(*worker));
                format!("It {what} the changes of `{worker}`.")
            }
            Act::Proposed(_, goal) => format!("It proposed a mission for {}.", item(*goal)?),
            Act::Began(id) => format!("It began a mission for {}.", goal(*id)?),
            Act::Ended(id) => format!("It ended the mission for {}.", goal(*id)?),
            Act::Planned(id) => format!(
                "It set the automation `{}`.",
                workbench.automation(*id)?.plan.name
            ),
            Act::Unplanned(name) => format!("It deleted the automation `{name}`."),
            Act::Noted(file) => match file {
                BotFile::Identity => "It updated its identity.".into(),
                BotFile::Memory => "It updated its memory.".into(),
                BotFile::ShortTermMemory => "It updated its short-term memory.".into(),
                BotFile::Topic(topic) => format!("It updated its memory topic `{topic}`."),
                BotFile::ProjectMemory => "It updated project memory.".into(),
                BotFile::ProjectShortTermMemory => "It updated project short-term memory.".into(),
                BotFile::ProjectTopic(topic) => {
                    format!("It updated project memory topic `{topic}`.")
                }
            },
        })
    }

    /// Whether a worker that does nothing has a good reason to.
    pub fn is_awaiting_something(&self, worker: &Session) -> bool {
        let mut messages = self.ledger.workbench().messages.iter();
        !worker.queue.is_empty()
            || self.awaits_something(worker, Timestamp::MIN)
            || messages.any(|message| {
                let is_coming =
                    message.delivery.is_open() || message.delivery == Delivery::HandedOver;
                message.to == Party::Worker(worker.id) && message.kind.wakes() && is_coming
            })
    }
}

/// The state of a worker in words.
pub fn describe(worker: &Session) -> String {
    let state = match &worker.state {
        SessionState::Starting | SessionState::Working => "working",
        SessionState::Asking(_) => "waiting for the user to answer it",
        SessionState::Unresponsive => "not responding, and may be waiting for the user",
        SessionState::Unknown => "running, but it does not say what it is doing",
        SessionState::CannotStart(_) => "could not be started",
        SessionState::Idle(Some(Outcome::Failed { .. })) => "stuck, because its last turn failed",
        SessionState::Idle(_) => "idle",
        SessionState::Stopped { interrupted: true } => "cut off in the middle of its work",
        SessionState::Stopped { interrupted: false } => "waiting for a place to work",
    };
    let verdict = match worker.verdict {
        None => return state.into(),
        Some(Verdict::Succeeded) => "has reported success",
        Some(Verdict::Failed) => "has reported a failure",
        Some(Verdict::Missing(_)) => "is over without a report",
    };
    match fate(worker) {
        Some(fate) => format!("{verdict}; its changes are {fate}"),
        None => verdict.into(),
    }
}

/// What has become of the changes of a worker, in words.
fn fate(worker: &Session) -> Option<&'static str> {
    Some(match worker.landing.as_ref()?.state {
        LandingState::WithBot => "ready for `merge_worker` or `discard_worker`",
        LandingState::Undecided => "waiting for the user to decide",
        LandingState::Decided(Fate::PutOff) => "put off by the user",
        LandingState::Decided(Fate::SentBack) => "sent back to it",
        LandingState::Decided(Fate::Proposed) => "in a pull request",
        LandingState::Decided(Fate::Merged) => "merged",
        LandingState::Decided(Fate::Discarded) => "discarded",
    })
}

/// Whether the user has not said yet what becomes of the changes of a worker.
pub fn awaits_decision(worker: &Session) -> bool {
    let landing = worker.landing.as_ref();
    landing.is_some_and(|landing| !matches!(landing.state, LandingState::Decided(_)))
}

pub fn workers_in(workbench: &Workbench, space: Space) -> impl Iterator<Item = &Session> {
    let is_worker = move |session: &&Session| session.space() == Some(space) && session.is_worker();
    workbench.sessions.iter().filter(is_worker)
}

pub fn worker_named_for<'a>(
    workbench: &'a Workbench,
    caller: SessionId,
    name: &str,
) -> Result<&'a Session, String> {
    let mut workers = workbench.workers_of_session(caller);
    let worker = workers.find(|worker| is_same_name(&worker.title, name));
    worker.ok_or_else(|| format!("You have no worker `{name}`. `overview` lists them."))
}

/// The projects that a bot knows in a space: the one to which it belongs, or else all.
pub fn projects_in(workbench: &Workbench, space: Space) -> impl Iterator<Item = &Project> {
    let projects = workbench.projects.iter();
    projects.filter(move |project| space.project.is_none_or(|own| own == project.id))
}

/// The project that a bot names, if the user trusts it.
pub fn trusted_project<'a>(
    workbench: &'a Workbench,
    space: Space,
    name: &str,
) -> Result<&'a Project, String> {
    let mut projects = projects_in(workbench, space);
    let project = projects.find(|project| is_same_name(&project.name, name));
    let project = project.ok_or_else(|| {
        let names: Vec<_> = projects_in(workbench, space).map(|it| &*it.name).collect();
        match &names[..] {
            [] => "There is no project yet. Ask the user to add one in Mia.".into(),
            names => format!("There is no project `{name}`, only: {}.", names.join(", ")),
        }
    })?;
    if project.trusted {
        return Ok(project);
    }
    Err(format!(
        "Nothing was done: the user has not trusted the project `{}`, and only they can do that, \
         in Mia's list of projects. Tell them, and go on when they have.",
        project.name
    ))
}

/// How many workers of an item have not reported yet.
pub fn open_jobs(workbench: &Workbench, item: ItemId) -> usize {
    let workers = workbench.workers(item);
    workers.filter(|worker| worker.has_open_job()).count()
}
