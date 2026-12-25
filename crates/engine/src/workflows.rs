//! Missions that a script leads. mia runs the script from the top whenever there is a new result
//! for it, each time in a program of its own, and gives what it asks for to members.

use std::path::Path;

use mia_bridge::{Report, Responder, ToolResult};
use mia_domain::{
    Act, BotId, CallState, Cause, Delivery, Duty, Ending, Gate, Item, ItemId, Kind, Manner, Member,
    MessageId, Mission, MissionId, MissionSettings, NoReport, Part, Party, PermissionMode, Role,
    ScriptCall, ScriptError, ScriptFault, ScriptJob, ScriptLine, ScriptPosition, Session,
    SessionId, Space, TeamSettings, Terms, Verdict, Workflow,
};
use mia_workflow::{
    Answer, Answers, Call, Error, Fault, Input, Job, Next, Place, Progress, check_apart, run_apart,
};
use serde_json::Value;

use crate::{
    bots::is_same_name,
    core::{Core, new_id},
    instructions,
    missions::{Place as MissionPlace, find_duty},
    shelf::Shelf,
    staff::Found,
};

impl Core {
    /// Takes every script as far as it comes now.
    pub fn follow_scripts(&mut self) {
        let missions = self.ledger.workbench().missions.iter();
        let led = missions.filter(|it| it.is_at_work() && it.workflow.is_some());
        for mission in led.map(|mission| mission.id).collect::<Vec<_>>() {
            self.run_script(mission);
            self.hand_out(mission);
        }
    }

    /// Runs a script if there is something new for it.
    fn run_script(&mut self, id: MissionId) {
        let mission = self.ledger.workbench().mission(id);
        let led = mission.and_then(|it| Some((&it.terms, it.workflow.as_ref()?)));
        let Some((terms, workflow)) = led.filter(|(_, workflow)| workflow.is_due()) else {
            return;
        };
        let (terms, results) = (terms.clone(), workflow.results());
        let answers = workflow.calls.iter().filter_map(answer).collect();
        if !self.scripts.insert(id) {
            return;
        }
        let program = self.program.clone();
        self.in_background(
            move || run(&program, &terms, answers),
            move |core, ran| {
                core.scripts.remove(&id);
                core.stirred = true;
                core.has_run(id, results, ran);
            },
        );
    }

    /// Takes note of how far a script has come with so many `results`. If the mission was stopped
    /// meanwhile, the script runs again when that goes on.
    fn has_run(&mut self, id: MissionId, results: usize, ran: Result<Progress, ScriptError>) {
        let now = self.now();
        let mission = self.ledger.edit::<Mission>(id);
        let Some(mission) = mission.filter(|mission| mission.is_at_work()) else {
            return;
        };
        let progress = match ran {
            Ok(progress) => progress,
            Err(error) => return mission.fail(error, now),
        };
        let Some(workflow) = &mut mission.workflow else {
            return;
        };
        workflow.phases = progress.phases;
        let log = progress.log.into_iter().map(|line| ScriptLine {
            phase: line.phase,
            text: line.text,
        });
        workflow.log = log.collect();
        match progress.next {
            Next::Wait(calls) => {
                for call in calls.into_iter().map(script_call) {
                    if workflow.calls.iter().all(|it| it.place != call.place) {
                        workflow.calls.push(call);
                    }
                }
                workflow.has_run(results);
            }
            Next::End(output) => {
                workflow.output = Some(output);
                // It does not run again before it is known whether this was its end.
                self.scripts.insert(id);
                self.close_mission(id, Ending::Reached, move |core, closed| {
                    core.scripts.remove(&id);
                    if let Err(why) = closed {
                        let now = core.now();
                        let mission = core.ledger.edit::<Mission>(id);
                        let error = ScriptError {
                            position: None,
                            fault: ScriptFault::Broken(why.to_string()),
                        };
                        if let Some(mission) = mission {
                            mission.fail(error, now);
                        }
                    }
                });
            }
        }
    }

    /// Gives the calls whose turn it is to those who are to do them.
    fn hand_out(&mut self, id: MissionId) {
        let workflow = |core: &Self| core.ledger.workbench().mission(id)?.workflow.clone();
        let next = workflow(self).map_or(Vec::new(), |workflow| workflow.next_calls());
        for (nth, before) in next {
            if let Some(member) = before {
                // Its program may still be on its way out.
                if self.programs.contains_key(&member) || self.deeds.contains_key(&member) {
                    continue;
                }
                let given = self.give_again(id, nth, member);
                let mission = self.ledger.edit::<Mission>(id);
                let workflow = mission.and_then(|mission| mission.workflow.as_mut());
                if let Some(call) = workflow.and_then(|it| it.calls.get_mut(nth)) {
                    match given {
                        Ok(()) => call.member = Some(member),
                        Err(why) => call.state = CallState::Over(Err(why)),
                    }
                }
                self.stirred = true;
                continue;
            }
            self.appoint_for_script(id, nth);
        }
    }

    /// Gives another call to the member who has done an earlier one under the same name.
    fn give_again(&mut self, id: MissionId, nth: usize, member: SessionId) -> Result<(), String> {
        let mission = self.ledger.workbench().mission(id);
        let mission = mission.ok_or("The mission is gone.")?;
        let call = mission.workflow.as_ref().and_then(|it| it.calls.get(nth));
        let job = call.ok_or("The call is gone.")?.job.clone();
        let space = mission.space;
        let changes = mission
            .member(member)
            .is_some_and(|it| mission.manner(it) == Manner::Changes);
        self.begin_afresh(id, space, member, changes)?;
        let item = self.known(member).ok().and_then(Session::item);
        let (from, to) = (Party::Bot(space), Party::Worker(member));
        let cause = Cause::new(new_id());
        self.store(from, to, Kind::Job, task(&job), item, cause)
            .map_err(|refusal| refusal.to_string())?;
        Ok(())
    }

    /// Another job for a member begins with what is on the branch of the mission by then.
    fn begin_afresh(
        &mut self,
        id: MissionId,
        space: Space,
        member: SessionId,
        changes: bool,
    ) -> Result<(), String> {
        self.reopen_job(member);
        if let Some(old) = self.existing(member).ok().and_then(|it| it.worktree.take()) {
            // Whatever counts of it was joined.
            let tree = old.clone();
            self.clear_away(member, old, move |git| git.loss(&tree));
        }
        if changes {
            let title = self
                .known(member)
                .map_or_else(|_| String::new(), |it| it.title.clone());
            let item = self.part_for_script(id, space, title)?;
            if let Ok(session) = self.existing(member) {
                session.role = Role::Worker {
                    space,
                    item: Some(item),
                };
            }
        }
        Ok(())
    }

    /// Finds somebody in the team for a new call of a script, and hands them the job.
    fn appoint_for_script(&mut self, id: MissionId, nth: usize) {
        let Some(mission) = self.ledger.workbench().mission(id) else {
            return;
        };
        let Some(call) = mission.workflow.as_ref().and_then(|it| it.calls.get(nth)) else {
            return;
        };
        let (call_place, job) = (call.place.clone(), call.job.clone());
        let Some(duty) = find_duty(&mission.terms, &job.duty) else {
            if let Some(mission) = self.ledger.edit::<Mission>(id)
                && let Some(call) = mission
                    .workflow
                    .as_mut()
                    .and_then(|it| it.calls.get_mut(nth))
            {
                call.state = CallState::Over(Err("The duty is gone.".into()));
                self.stirred = true;
            }
            return;
        };
        if !self.appointing.insert((id, call_place.clone())) {
            return;
        }
        let place = MissionPlace {
            mission: id,
            duty: duty.clone(),
            name: job.name.as_ref().unwrap_or(&job.prompt).clone(),
            item: None,
            after: None,
        };
        let entry = job.entry.clone();
        self.find_for_script(&place, entry.as_deref(), move |core, found| {
            core.appointing.remove(&(id, call_place.clone()));
            core.stirred = true;
            let is_waiting = core
                .ledger
                .workbench()
                .mission(id)
                .filter(|mission| !mission.is_over())
                .and_then(|mission| mission.workflow.as_ref())
                .and_then(|wf| wf.calls.iter().find(|it| it.place == call_place))
                .is_some_and(|it| it.member.is_none() && !it.is_over());
            if !is_waiting {
                return;
            }
            let given = found.and_then(|found| core.new_member(id, &job, duty, found));
            let mission = core.ledger.edit::<Mission>(id);
            let workflow = mission.and_then(|mission| mission.workflow.as_mut());
            let call =
                workflow.and_then(|wf| wf.calls.iter_mut().find(|it| it.place == call_place));
            if let Some(call) = call {
                match given {
                    Ok(member) => call.member = Some(member),
                    Err(why) => call.state = CallState::Over(Err(why)),
                }
            }
        });
    }

    fn new_member(
        &mut self,
        id: MissionId,
        job: &ScriptJob,
        duty: Duty,
        found: Found,
    ) -> Result<SessionId, String> {
        let workbench = self.ledger.workbench();
        let mission = workbench.mission(id).ok_or("The mission is gone.")?;
        let space = mission.space;
        let project = space.project.ok_or("The project is gone.")?;
        let changes = duty.manner(&mission.terms.duties) == Manner::Changes;
        // Whatever changes something is an item of the mission, by which its work is joined.
        let item = changes.then(new_id);
        let name = job.name.as_ref().unwrap_or(&job.prompt);
        let mode = self
            .mode(&found.runs.agent, found.mode)
            .map_err(|obstacle| obstacle.to_string())?;
        let mut worker = Session {
            mode,
            agent: found.runs,
            ..self.new_worker(space, project, name, item)?
        };
        if self
            .check_permission(&worker.agent.agent, worker.mode, worker.permission)
            .is_err()
        {
            worker.permission = PermissionMode::Ask;
        }
        let bot = found.appointment.bot.and_then(|bot| workbench.bot(bot));
        let portrait = bot.map_or_else(|| self.unused_portrait(mission), |bot| bot.portrait);
        let member = worker.id;
        if let Some(item) = item {
            self.add_part_for_script(id, space, item, worker.title.clone())?;
        }
        if let Some(mission) = self.ledger.edit::<Mission>(id) {
            mission.members.push(Member {
                session: member,
                duty,
                portrait,
                takes_over: None,
                appointment: found.appointment,
            });
        }
        let (from, to) = (Party::Bot(space), Party::Worker(member));
        let cause = Cause::new(new_id());
        if let Err(refusal) = self.store(from, to, Kind::Job, task(job), item, cause) {
            if let Some(mission) = self.ledger.edit::<Mission>(id) {
                mission.members.pop();
            }
            return Err(refusal.to_string());
        }
        self.ledger.add(worker);
        Ok(member)
    }

    fn part_for_script(
        &mut self,
        mission: MissionId,
        space: Space,
        title: String,
    ) -> Result<ItemId, String> {
        let item = new_id();
        self.add_part_for_script(mission, space, item, title)?;
        Ok(item)
    }

    fn add_part_for_script(
        &mut self,
        mission: MissionId,
        space: Space,
        item: ItemId,
        title: String,
    ) -> Result<(), String> {
        let part = Part::new(mission, Default::default(), Vec::new(), Gate::new([]))
            .map_err(|error| error.to_string())?;
        self.add_item(item, space, title, String::new());
        if let Some(item) = self.ledger.edit::<Item>(item) {
            item.part = Some(part);
        }
        Ok(())
    }

    /// How to write a script that leads a mission of this bot, and who there is for it.
    pub fn read_about_workflows(&mut self, session: SessionId, answer: Responder<ToolResult>) {
        let space = self.known(session).ok().and_then(Session::space);
        let duties = space.map_or(String::new(), |space| self.duties_for_scripts(space.bot));
        let shelf = self.shelf(space);
        self.in_background(
            move || shelf.list(),
            move |core, kept| {
                let how = instructions::about_workflows();
                let mut text = format!("{how}\nThese are the duties:\n\n{duties}\n");
                if !kept.is_empty() {
                    let line = |(name, about): (String, String)| format!("- `{name}`: {about}");
                    let kept: Vec<_> = kept.into_iter().map(line).collect();
                    text += &format!("\nThese scripts are kept:\n\n{}\n", kept.join("\n"));
                }
                core.answer_call(session, Ok((Act::LookedAround, text)), answer);
            },
        );
    }

    /// The scripts that are kept for a bot in this space. Those of a project are there only if the
    /// user trusts it.
    pub fn shelf(&self, space: Option<Space>) -> Shelf {
        let project = space.and_then(|space| self.ledger.workbench().project(space.project?));
        let project = project.filter(|project| project.trusted);
        let own = project.map(|project| project.path.join(".mia/workflows"));
        Shelf(own.into_iter().chain([self.workflows.clone()]).collect())
    }

    /// The duties of members, with the entries of the bot's team that a script can ask for.
    fn duties_for_scripts(&self, bot: BotId) -> String {
        let MissionSettings { duties, .. } = self.setting(MissionSettings::NAME);
        let teams: TeamSettings = self.setting(TeamSettings::NAME);
        let team = teams.team(bot);
        let lines = Duty::of_members(&duties).map(|duty| {
            let row = team.and_then(|team| team.row(&duty));
            let entries = row.into_iter().flat_map(|row| &row.entries);
            let words = entries.map(|entry| entry.good_for.trim());
            let words: Vec<_> = words.filter(|it| !it.is_empty()).collect();
            let entries = match &words[..] {
                [] => String::new(),
                words => format!(", with the entries `{}`", words.join("`, `")),
            };
            format!("- `{}`{entries}", duty.name(&duties))
        });
        let lines: Vec<_> = lines.collect();
        lines.join("\n")
    }

    /// Whether a member has its job from a script.
    pub fn works_for_script(&self, member: SessionId) -> bool {
        let mission = self.ledger.workbench().mission_of(member);
        mission.is_some_and(|mission| mission.workflow.is_some())
    }

    /// The call that a member is at, if it has its job from a script.
    fn call_of(&mut self, member: SessionId) -> Option<&mut ScriptCall> {
        let mission = self.ledger.workbench().mission_of(member)?;
        let id = mission.workflow.as_ref().map(|_| mission.id)?;
        let mission = self.ledger.edit::<Mission>(id)?;
        mission.workflow.as_mut()?.call_of(member)
    }

    /// A member that has its job from a script reports. What it gives has to have the form that
    /// the script asks for.
    pub fn report_to_script(
        &mut self,
        member: SessionId,
        report: Report,
        answer: Responder<ToolResult>,
    ) {
        let schema = self.call_of(member).map(|call| call.job.schema.clone());
        let Some(schema) = schema.filter(|_| report.succeeded) else {
            let told = self.report(member, report);
            return self.answer_call(member, told, answer);
        };
        let (program, result) = (self.program.clone(), outcome(&report));
        let check = move || result.and_then(|result| check_apart(&program, &schema, &result));
        self.in_background(check, move |core, checked| {
            let told = match checked {
                Ok(()) => core.report(member, report),
                Err(why) if core.call_of(member).is_some_and(ScriptCall::miss) => Err(format!(
                    "The script cannot use this:\n\n{why}\n\nCall `report` again, with a \
                     `result` in the form that the job asks for."
                )),
                Err(why) => {
                    let failure = Report {
                        succeeded: false,
                        text: format!("{}\n\nThe script cannot use this: {why}", report.text),
                        result: None,
                    };
                    core.report(member, failure)
                }
            };
            core.answer_call(member, told, answer);
        });
    }

    /// The job of a member is over. If it has that from a script, the script goes on with what has
    /// come of it, and nobody else reads the report.
    pub fn answer_script(
        &mut self,
        member: SessionId,
        report: MessageId,
        outcome: Result<Value, String>,
    ) {
        if !self.works_for_script(member) {
            return;
        }
        self.advance(&[report], Delivery::HandedOver);
        self.advance(&[report], Delivery::Delivered);
        self.stirred = true;
        let item = self.known(member).ok().and_then(Session::item);
        let Some(call) = self.call_of(member) else {
            return;
        };
        match (outcome, item) {
            (Ok(result), Some(item)) => {
                call.state = CallState::Unjoined(result);
                let _ = self.pass(item);
            }
            (outcome, item) => {
                call.state = CallState::Over(outcome);
                let now = self.now();
                if let Some(item) = item.and_then(|item| self.ledger.edit::<Item>(item)) {
                    let _ = item.cancel(0, now);
                }
            }
        }
    }

    /// The work of a member did not go together with that of others, so there is no result yet.
    pub fn reopen_call(&mut self, member: SessionId) {
        if let Some(call) = self.call_of(member) {
            call.state = CallState::Open;
        }
    }

    /// The work for an item is on the branch of its mission. A script that has asked for it goes
    /// on.
    pub fn go_on_with_joined(&mut self, item: ItemId) {
        let workers = self.ledger.workbench().workers(item);
        for worker in workers.map(|worker| worker.id).collect::<Vec<_>>() {
            if let Some(call) = self.call_of(worker)
                && let CallState::Unjoined(result) = &call.state
            {
                call.state = CallState::Over(Ok(result.clone()));
            }
        }
    }
}

/// Runs a script with the answers that there are. Whoever it asks for has to exist.
pub fn run(program: &Path, terms: &Terms, answers: Answers) -> Result<Progress, ScriptError> {
    let input = Input {
        script: terms.script.clone().unwrap_or_default(),
        args: terms.args.clone(),
        answers,
        ..Input::default()
    };
    let progress = run_apart(program, &input).map_err(script_error)?;
    if let Next::Wait(calls) = &progress.next {
        for call in calls {
            check_who(terms, &call.job).map_err(|fault| ScriptError {
                position: call.position.map(script_position),
                fault,
            })?;
        }
    }
    Ok(progress)
}

fn check_who(terms: &Terms, job: &Job) -> Result<(), ScriptFault> {
    let duty = find_duty(terms, &job.duty);
    let duty = duty.ok_or_else(|| ScriptFault::NoSuchDuty(job.duty.clone()))?;
    let Some(words) = &job.entry else {
        return Ok(());
    };
    let row = terms.team.as_ref().and_then(|team| team.row(&duty));
    let mut entries = row.into_iter().flat_map(|row| &row.entries);
    match entries.any(|entry| is_same_name(&entry.good_for, words)) {
        true => Ok(()),
        false => Err(ScriptFault::NoSuchEntry(words.clone())),
    }
}

/// What the bot hears when a mission is over that a script has led.
pub fn last_words(workflow: &Workflow, ending: Ending) -> (Verdict, String) {
    if ending == Ending::Reached {
        let output = workflow.output.as_deref().unwrap_or_default().trim_end();
        let text = match output {
            "" => "The script is through. It has printed nothing.",
            output => output,
        };
        return (Verdict::Succeeded, text.into());
    }
    let mut text = "The user has ended the workflow before its script was through.".to_owned();
    if let Some(error) = &workflow.error {
        text += &format!(" It could not go on: {error}.");
    }
    (Verdict::Missing(NoReport::StoppedByUser), text)
}

/// What a script gets from a report: the result, or why there is none.
pub fn outcome(report: &Report) -> Result<Value, String> {
    let text = || report.text.clone();
    match report.succeeded {
        true => Ok(report.result.clone().unwrap_or_else(|| text().into())),
        false => Err(text()),
    }
}

/// What a member is told to do for a script.
fn task(job: &ScriptJob) -> String {
    let is_text = job.schema.len() == 1 && job.schema.get("type") == Some(&"string".into());
    if is_text {
        return job.prompt.clone();
    }
    let schema = serde_json::to_string_pretty(&job.schema).unwrap_or_default();
    format!(
        "{}\n\nGive the `result` of your `report` in the form that this JSON Schema describes:\n\n\
         ```json\n{schema}\n```",
        job.prompt
    )
}

/// What the script gets for a call, if that is over.
fn answer(call: &ScriptCall) -> Option<(Place, Answer)> {
    let CallState::Over(result) = &call.state else {
        return None;
    };
    let job = call.job.clone();
    let answer = Answer {
        job: Job {
            prompt: job.prompt,
            duty: job.duty,
            schema: job.schema,
            name: job.name,
            entry: job.entry,
        },
        result: result.clone(),
    };
    Some((Place(call.place.clone()), answer))
}

fn script_call(call: Call) -> ScriptCall {
    let job = ScriptJob {
        prompt: call.job.prompt,
        duty: call.job.duty,
        schema: call.job.schema,
        name: call.job.name,
        entry: call.job.entry,
    };
    ScriptCall::new(call.place.0, call.phase, job).at(call.position.map(script_position))
}

fn script_position(position: mia_workflow::Position) -> ScriptPosition {
    ScriptPosition {
        line: position.line,
        column: position.column,
    }
}

fn script_error(error: Error) -> ScriptError {
    let fault = match error.fault {
        Fault::Script(why) => ScriptFault::Wrong(why),
        Fault::Failed { place, why } => ScriptFault::AgentFailed {
            place: place.0,
            why,
        },
        Fault::Changed => ScriptFault::Changed,
        Fault::TwoWithOneName(name) => ScriptFault::TwoWithOneName(name),
        Fault::TooManyAgents(most) => ScriptFault::TooManyAgents(most),
        Fault::TooManySteps(most) => ScriptFault::TooManySteps(most),
        Fault::TooLong(seconds) => ScriptFault::TooLong(seconds),
        Fault::Broken(why) => ScriptFault::Broken(why),
    };
    ScriptError {
        position: error.position.map(script_position),
        fault,
    }
}
