//! Automations: what wakes bots without a word from the user.

use std::{
    collections::HashMap,
    ffi::OsString,
    io,
    process::{Command, Stdio},
};

use jiff::{SignedDuration, Timestamp, tz::TimeZone};
use mia_agents::{Author, Input};
use mia_bridge::{NewAutomation, NewWake};
use mia_domain::{
    Act, Automation, AutomationCommand, AutomationId, Cancel, Due, Entry, Failure, Limits,
    Obstacle, Outcome, Plan, Planner, Precheck, ProjectId, Refused, Role, Run, RunIn, RunResult,
    SessionId, Space, TrustedFolder, Wake, Watch,
};
use uuid::Uuid;

use crate::{
    bots::is_same_name,
    core::{Core, new_id},
    github::Look,
    instructions,
    programs::Sent,
    tools::Told,
    workers::trusted_project,
};

/// How long a precheck may take.
const PATIENCE: SignedDuration = SignedDuration::from_mins(5);

/// What automations have going on outside.
#[derive(Default)]
pub struct Errands {
    prechecks: HashMap<AutomationId, Errand>,
    /// By the project that is looked at.
    pub looks: HashMap<ProjectId, Look>,
    /// By the worker whose changes are in it.
    pub pull_requests: HashMap<SessionId, Look>,
}

/// Work on another thread that must not take forever.
pub struct Errand {
    end: Timestamp,
    pub cancel: Cancel,
}

impl Errand {
    pub fn new(now: Timestamp) -> Self {
        Self {
            end: now + PATIENCE,
            cancel: Cancel::new(),
        }
    }
}

impl Errands {
    fn under_way(&self) -> impl Iterator<Item = &Errand> {
        let looks = self.looks.values().chain(self.pull_requests.values());
        let looks = looks.filter_map(|look| match look {
            Look::UnderWay(errand) => Some(errand),
            Look::Pause(_) => None,
        });
        let all = self.prechecks.values().chain(looks);
        all.filter(|errand| !errand.cancel.is_canceled())
    }

    pub fn cancel(&self) {
        self.under_way().for_each(|errand| errand.cancel.cancel());
    }
}

impl Core {
    pub fn automation_command(&mut self, command: AutomationCommand) -> Result<(), Refused> {
        self.stirred = true;
        let now = self.now();
        match command {
            AutomationCommand::Create { id, space, plan } => {
                self.check_plan(id, space, &plan)?;
                self.home(space)?;
                let automation = Automation::new(id, space, plan, Planner::User, now);
                self.ledger.add(automation);
                Ok(())
            }
            AutomationCommand::CreateIn { id, project, plan } => {
                let known = self.ledger.workbench().project(project);
                if !known.ok_or(Refused::Gone)?.trusted {
                    return Err(Obstacle::NotTrusted.into());
                }
                // No bot comes to be for a plan that cannot be carried out.
                self.check_wake(&plan)?;
                let lead = self.ensure_project_bot(project, "tech-lead")?;
                let space = self.known(lead)?.space().ok_or(Refused::Gone)?;
                self.automation_command(AutomationCommand::Create { id, space, plan })
            }
            AutomationCommand::Edit { automation, plan } => {
                let known = self.automation(automation)?;
                self.check_plan(automation, known.space, &plan)?;
                self.edit(automation)?.follow(plan, Planner::User, now);
                Ok(())
            }
            AutomationCommand::Pause { automation, paused } => {
                self.edit(automation)?.pause(paused, now);
                Ok(())
            }
            AutomationCommand::RunNow(id) => {
                let automation = self.automation(id)?;
                if self.ledger.workbench().is_paused(automation.space) {
                    return Err(Refused::BotPaused);
                }
                if automation.is_running() {
                    return Err(Refused::AtWork);
                }
                self.wake(Run {
                    by_hand: true,
                    ..Run::new(id, now)
                });
                Ok(())
            }
            AutomationCommand::Delete(id) => {
                self.automation(id)?;
                self.delete_automation(id);
                Ok(())
            }
        }
    }

    /// A bot plans something for itself. What the user has planned for it stays theirs.
    pub fn set_automation(&mut self, space: Space, new: NewAutomation) -> Told {
        let known = self.automation_named(space, &new.name);
        let known = known.map(|it| (it.id, it.planned_by));
        if let Some((_, Planner::User)) = known {
            return Err(format!(
                "Nothing was changed: the user has planned `{}`, and only they change it, under \
                 Automations in Mia. Tell them what to change, or take another name.",
                new.name
            ));
        }
        let wake = match new.wake {
            NewWake::At(schedule) => Wake::At {
                grace: schedule.usual_grace(),
                schedule,
            },
            NewWake::On {
                project,
                events,
                label,
                number,
            } => Wake::On(Watch {
                project: trusted_project(self.ledger.workbench(), space, &project)?.id,
                events,
                label,
                number,
            }),
        };
        let plan = Plan {
            name: new.name,
            wake,
            instructions: new.instructions,
            run_in: RunIn::Home,
            precheck: None,
        };
        let id = known.map_or_else(new_id, |(id, _)| id);
        self.check_plan(id, space, &plan)
            .map_err(|refused| format!("Nothing was changed: {refused}."))?;
        let now = self.now();
        match self.edit(id) {
            Ok(automation) => automation.follow(plan, Planner::Bot, now),
            Err(_) => {
                let automation = Automation::new(id, space, plan, Planner::Bot, now);
                self.ledger.add(automation);
            }
        }
        self.stirred = true;
        let automation = self.automation(id).map_err(|error| error.to_string())?;
        let told = format!("The automation is set. {}", describe(automation));
        Ok((Act::Planned(id), told))
    }

    /// A bot gives up something it has planned.
    pub fn drop_automation(&mut self, space: Space, name: &str) -> Told {
        let known = self.automation_named(space, name);
        let known = known.ok_or_else(|| {
            format!("You have no automation `{name}`. Those you have are in `overview`.")
        })?;
        if known.planned_by == Planner::User {
            return Err(format!(
                "Nothing was changed: the user has planned `{name}`, and only they delete it, \
                 under Automations in Mia."
            ));
        }
        let (id, name) = (known.id, known.plan.name.clone());
        self.delete_automation(id);
        let told = format!("The automation `{name}` no longer exists.");
        Ok((Act::Unplanned(name), told))
    }

    fn automation_named(&self, space: Space, name: &str) -> Option<&Automation> {
        let mut automations = self.ledger.workbench().automations.iter();
        automations.find(|it| it.space == space && is_same_name(&it.plan.name, name))
    }

    pub fn delete_automation(&mut self, id: AutomationId) {
        if let Some(precheck) = self.errands.prechecks.remove(&id) {
            precheck.cancel.cancel();
        }
        self.ledger.delete_automation(id);
    }

    /// Makes sure that a plan can be carried out, and told from the others in the space.
    fn check_plan(&self, id: AutomationId, space: Space, plan: &Plan) -> Result<(), Refused> {
        let workbench = self.ledger.workbench();
        workbench.bot(space.bot).ok_or(Refused::Gone)?;
        self.check_wake(plan)?;
        let mut others = workbench.automations.iter().filter(|it| it.space == space);
        if others.any(|other| other.id != id && is_same_name(&other.plan.name, &plan.name)) {
            return Err(Refused::NameTaken);
        }
        Ok(())
    }

    /// What a plan needs, whomever it wakes.
    fn check_wake(&self, plan: &Plan) -> Result<(), Refused> {
        let workbench = self.ledger.workbench();
        let is_empty = |text: &str| text.trim().is_empty();
        if is_empty(&plan.name) || is_empty(&plan.instructions) {
            return Err(Refused::Empty);
        }
        if let Some(precheck) = &plan.precheck {
            workbench.project(precheck.project).ok_or(Refused::Gone)?;
            if is_empty(&precheck.command) {
                return Err(Refused::Empty);
            }
        }
        match &plan.wake {
            Wake::At { schedule, .. } => {
                let next = schedule.next_after(self.now(), &TimeZone::system());
                next.map(drop).ok_or(Refused::NeverDue)
            }
            Wake::On(watch) if watch.events.is_empty() => Err(Refused::Empty),
            Wake::On(watch) => {
                let project = workbench.project(watch.project);
                project.map(drop).ok_or(Refused::Gone)
            }
        }
    }

    pub fn automation(&self, id: AutomationId) -> Result<&Automation, Refused> {
        self.ledger.workbench().automation(id).ok_or(Refused::Gone)
    }

    pub fn edit(&mut self, id: AutomationId) -> Result<&mut Automation, Refused> {
        self.ledger.edit(id).ok_or(Refused::Gone)
    }

    /// The automations that can begin a run by themselves, apart from waiting for the time.
    pub fn ready_automations(&self) -> impl Iterator<Item = &Automation> {
        let workbench = self.ledger.workbench();
        let automations = workbench.automations.iter();
        automations.filter(|it| !it.paused && !it.is_running() && !workbench.is_paused(it.space))
    }

    /// Begins every run that is due, and gives up on what takes too long.
    pub fn run_what_is_due(&mut self) {
        if self.quitting {
            return;
        }
        let now = self.now();
        let errands = self.errands.under_way();
        errands
            .filter(|errand| errand.end <= now)
            .for_each(|errand| errand.cancel.cancel());
        let zone = TimeZone::system();
        let mut due = Vec::new();
        for automation in self.ready_automations() {
            if let Wake::At { schedule, grace } = &automation.plan.wake {
                match schedule.due(automation.settled, now, *grace, &zone) {
                    Due::NotBefore(_) => {}
                    Due::Run => due.push(Run::new(automation.id, now)),
                    Due::Missed(at) => due.push(Run {
                        result: RunResult::Missed,
                        ..Run::new(automation.id, at)
                    }),
                }
            }
        }
        for run in due {
            let Ok(automation) = self.edit(run.automation) else {
                continue;
            };
            automation.settled = now;
            // How often is up to the user, but not up to a bot.
            let is_free = automation.planned_by == Planner::User;
            if self.has_no_tokens_left(run.automation)
                || !is_free && self.runs_too_often(run.automation)
            {
                continue;
            }
            match run.result {
                RunResult::Missed => self.note(run, RunResult::Missed),
                _ => self.begin(run),
            }
        }
        self.look_at_github();
    }

    /// When something will be due next.
    pub fn next_due(&self) -> Option<Timestamp> {
        if self.quitting {
            return None;
        }
        let zone = TimeZone::system();
        let ends = self.errands.under_way().map(|errand| errand.end);
        let runs = self
            .ready_automations()
            .filter_map(|automation| match &automation.plan.wake {
                Wake::At { .. } => automation.next_run(&zone),
                Wake::On(watch) => self.next_look(automation, watch.project),
            });
        ends.chain(runs).min()
    }

    /// Whether the bot of an automation has used up its tokens for today. If so, the automation
    /// is left alone until tomorrow.
    pub fn has_no_tokens_left(&mut self, id: AutomationId) -> bool {
        let limit = self.setting::<Limits>(Limits::NAME).tokens_per_day;
        let bot = self.automation(id).map(|automation| automation.space.bot);
        let (Some(limit), Ok(bot)) = (limit, bot) else {
            return false;
        };
        if self.tokens_today(bot) < limit {
            return false;
        }
        let now = self.now();
        let tomorrow = now.to_zoned_datetime(TimeZone::system()).tomorrow();
        let tomorrow = tomorrow.and_then(|day| day.start_of_day()).ok();
        if let Ok(automation) = self.edit(id) {
            let retry_at = tomorrow.map(|day| day.timestamp());
            automation.fail(Failure::NoTokensLeft, retry_at, now);
        }
        true
    }

    /// Whether an automation has begun as many runs within a day as it may without the user having
    /// set the times. If so, it is left alone until the first of them is a day ago.
    pub fn runs_too_often(&mut self, id: AutomationId) -> bool {
        let Some(limit) = self.setting::<Limits>(Limits::NAME).runs_a_day else {
            return false;
        };
        // What cannot be read is no reason to stop.
        let runs = self.ledger.runs(id, limit).unwrap_or_default();
        let is_full = runs.len() == limit as usize;
        let Some(first) = runs.last().filter(|_| is_full) else {
            return false;
        };
        let (now, end) = (self.now(), first.at + SignedDuration::from_hours(24));
        if end <= now {
            return false;
        }
        if let Ok(automation) = self.edit(id) {
            automation.fail(Failure::TooOften(limit), Some(end), now);
        }
        true
    }

    /// Begins a run that nobody has asked for by hand, so the precheck has a say.
    pub fn begin(&mut self, run: Run) {
        let Ok(automation) = self.automation(run.automation) else {
            return;
        };
        let Some(precheck) = automation.plan.precheck.clone() else {
            return self.wake(run);
        };
        let folder = match self.trusted(precheck.project) {
            Ok(folder) => folder,
            Err(failure) => return self.note(run, RunResult::Failed(failure)),
        };
        let errand = Errand::new(self.now());
        let cancel = errand.cancel.clone();
        self.errands.prechecks.insert(run.automation, errand);
        let environment = self.environment.clone();
        self.note(run.clone(), RunResult::Checking);
        self.in_background(
            move || passes(&precheck, &folder, environment, &cancel),
            move |core, passed| core.checked(run, passed),
        );
    }

    /// The precheck of a run is over. `None` if it was canceled.
    fn checked(&mut self, run: Run, passed: io::Result<Option<bool>>) {
        self.errands.prechecks.remove(&run.automation);
        // When mia starts again, so does the precheck.
        if self.quitting {
            return;
        }
        match passed {
            Ok(Some(true)) => self.wake(run),
            Ok(Some(false)) => self.note(run, RunResult::Skipped),
            Ok(None) => self.note(run, RunResult::Failed(Failure::PrecheckTimedOut)),
            Err(error) => {
                let failure = Failure::Precheck(error.to_string());
                self.note(run, RunResult::Failed(failure));
            }
        }
    }

    /// Has the bot woken as soon as its agent is free.
    fn wake(&mut self, run: Run) {
        let result = match self.session_for(run.automation) {
            Ok(session) => {
                self.try_again(session);
                RunResult::Waiting(session)
            }
            Err(Refused::Agent(obstacle)) => RunResult::Failed(Failure::NotStarted(obstacle)),
            Err(other) => {
                let obstacle = Obstacle::Failed(other.to_string());
                RunResult::Failed(Failure::NotStarted(obstacle))
            }
        };
        self.note(run, result);
    }

    /// The session in which an automation wakes its bot.
    fn session_for(&mut self, id: AutomationId) -> Result<SessionId, Refused> {
        let automation = self.automation(id)?;
        let space = automation.space;
        if automation.plan.run_in == RunIn::Home {
            return self.home(space);
        }
        let title = automation.plan.name.clone();
        let role = Role::Run {
            space,
            automation: id,
        };
        self.open_session(role, title)
    }

    /// Takes note of how far a run has come, for now and for the history.
    fn note(&mut self, run: Run, result: RunResult) {
        let now = self.now();
        let run = run.turned(result, now);
        if let Ok(automation) = self.edit(run.automation) {
            automation.note(run.clone(), now);
            self.ledger.keep(run);
        }
        self.stirred = true;
    }

    /// The run that has waited longest for the agent of a session.
    pub fn waiting_run(&self, session: SessionId) -> Option<&Run> {
        let waits = RunResult::Waiting(session);
        let automations = self.ledger.workbench().automations.iter();
        let runs = automations.filter_map(|automation| automation.run.as_ref());
        runs.filter(|run| run.result == waits)
            .min_by_key(|run| run.at)
    }

    /// Wakes a bot in this session.
    pub fn send_run(&mut self, session: SessionId, run: Run) {
        let Ok(automation) = self.automation(run.automation) else {
            return;
        };
        let nonce = Uuid::new_v4().simple().to_string();
        let text = instructions::wake_up(automation, &run, &nonce[..12]);
        let entry = Entry::Woken {
            automation: automation.plan.name.clone(),
            instructions: automation.plan.instructions.clone(),
            events: run.events.clone(),
        };
        self.note(run, RunResult::Started(session));
        let input = Input::new(new_id(), text, Author::Other);
        self.send(session, Sent::Run(entry), input);
    }

    /// The turn in which the agent of a session worked on a run is over.
    pub fn run_ended(&mut self, session: SessionId, outcome: &Outcome) {
        for run in self.runs_in(session) {
            if let RunResult::Started(_) = run.result {
                let outcome = outcome.clone();
                let program = self.programs.get(&session);
                let said = program.and_then(|program| program.said.clone());
                self.note(Run { said, ..run }, RunResult::Ended { session, outcome });
                // Nothing else ever wakes the bot in a session that was opened for one run. If
                // the user has something to say there, its program starts again.
                if let Ok(Role::Run { .. }) = self.known(session).map(|session| session.role)
                    && let Some(program) = self.programs.get_mut(&session)
                {
                    program.is_done = true;
                }
            }
        }
    }

    /// Nothing more comes of the runs in a session, whether they have begun or not.
    pub fn drop_runs(&mut self, session: SessionId) {
        for run in self.runs_in(session) {
            let outcome = Outcome::Interrupted;
            self.note(run, RunResult::Ended { session, outcome });
        }
    }

    /// The agent of a session does not start.
    pub fn runs_cannot_start(&mut self, session: SessionId, obstacle: &Obstacle) {
        for run in self.runs_in(session) {
            let failure = Failure::NotStarted(obstacle.clone());
            self.note(run, RunResult::Failed(failure));
        }
    }

    /// The runs that wait for the agent of a session, or that it works on.
    fn runs_in(&self, session: SessionId) -> Vec<Run> {
        let automations = self.ledger.workbench().automations.iter();
        let runs = automations.filter_map(|automation| automation.run.as_ref());
        runs.filter(|run| !run.is_over() && run.session() == Some(session))
            .cloned()
            .collect()
    }

    /// Goes on with the runs that had not begun when mia ended. One that the agent was given
    /// already is not repeated.
    pub fn recover_runs(&mut self) {
        let now = self.now();
        let automations = self.ledger.workbench().automations.iter();
        let runs = automations.filter_map(|it| Some((it.run.clone()?, it.is_late(now))));
        for (run, is_late) in runs.collect::<Vec<_>>() {
            match run.result {
                RunResult::Started(session) => self.run_ended(session, &Outcome::Interrupted),
                RunResult::Checking | RunResult::Waiting(_) if is_late => {
                    self.note(run, RunResult::Missed);
                }
                RunResult::Checking => self.begin(run),
                _ => {}
            }
        }
    }

    /// Forgets that automations have failed because the user did not trust the project.
    pub fn retry_automations_of(&mut self, project: ProjectId) {
        let automations = self.ledger.workbench().automations.iter();
        let waited = automations.filter(|automation| {
            let setback = automation.setback.as_ref();
            setback.is_some_and(|setback| setback.failure == Failure::NotTrusted)
                && automation.plan.projects().any(|it| it == project)
        });
        for automation in waited.map(|automation| automation.id).collect::<Vec<_>>() {
            if let Some(automation) = self.ledger.edit::<Automation>(automation) {
                automation.setback = None;
            }
        }
    }

    /// Gives up the runs that have waited too long because their bot was paused.
    pub fn give_up_late_runs(&mut self, space: Space) {
        let now = self.now();
        let automations = self.ledger.workbench().automations.iter();
        let late = automations.filter(|it| it.space == space && it.is_late(now));
        let late = late.filter_map(|it| it.run.clone());
        for run in late.collect::<Vec<_>>() {
            if let RunResult::Waiting(_) = run.result {
                self.note(run, RunResult::Missed);
            }
        }
    }

    /// The folder of a project, if the user trusts it.
    pub fn trusted(&self, project: ProjectId) -> Result<TrustedFolder, Failure> {
        let project = self.ledger.workbench().project(project);
        let project = project.ok_or(Failure::NoProject)?;
        project.folder().ok_or(Failure::NotTrusted)
    }
}

/// An automation in words for its bot.
pub fn describe(automation: &Automation) -> String {
    let zone = TimeZone::system();
    let when = match (&automation.plan.wake, automation.next_run(&zone)) {
        _ if automation.paused => "paused by the user, and only they let it go on".into(),
        (Wake::On(watch), _) => {
            let events: Vec<_> = watch.events.iter().map(|event| event.words()).collect();
            format!("wakes you when GitHub has this: {}", events.join(", "))
        }
        (Wake::At { .. }, Some(next)) => {
            let next = next.to_zoned_datetime(zone).strftime("%A, %F %H:%M");
            format!("wakes you next on {next} in the user's time")
        }
        (Wake::At { .. }, None) => "has had its time and does not come again".into(),
    };
    let planner = match automation.planned_by {
        Planner::User => " (planned by the user)",
        Planner::Bot => "",
    };
    format!("{}{planner}: {when}.", automation.plan.name)
}

/// Whether a precheck succeeds. `None` if it was canceled.
fn passes(
    precheck: &Precheck,
    folder: &TrustedFolder,
    environment: Vec<(OsString, OsString)>,
    cancel: &Cancel,
) -> io::Result<Option<bool>> {
    let mut command = Command::new("sh");
    command
        .args(["-c", &precheck.command])
        .current_dir(folder.path())
        .env_clear()
        .envs(environment)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let status = mia_program::run(&mut command, cancel)?;
    Ok(status.map(|status| status.success()))
}
