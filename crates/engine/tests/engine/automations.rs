//! Bots that are woken without a word from the user.

use std::{fs, path::Path};

use jiff::{SignedDuration, Timestamp};
use mia_agents::{Author, OpenError};
use mia_domain::*;
use serde_json::json;

use crate::{agent::PATIENCE, bench::*};

fn at(time: &str) -> Timestamp {
    time.parse().unwrap()
}

/// Looks at the pull requests every hour, in the bot's Home.
fn hourly() -> Plan {
    Plan {
        name: "Reviews".into(),
        wake: Wake::At {
            schedule: Schedule::Every { minutes: 60 },
            grace: SignedDuration::ZERO,
        },
        instructions: "Look at the open pull requests.".into(),
        run_in: RunIn::Home,
        precheck: None,
    }
}

fn reminder(time: &str) -> Plan {
    Plan {
        name: "Reminder".into(),
        wake: Wake::At {
            schedule: Schedule::Once(at(time)),
            grace: SignedDuration::ZERO,
        },
        ..hourly()
    }
}

impl Bench {
    pub fn plan(&self, bot: BotId, plan: Plan) -> AutomationId {
        let id = new_id();
        let space = space(bot);
        self.does(AutomationCommand::Create { id, space, plan });
        id
    }

    /// The automation as soon as its last run has come as far as described.
    #[track_caller]
    pub fn sees_run(
        &self,
        id: AutomationId,
        description: impl Fn(&RunResult) -> bool,
    ) -> Automation {
        let is_there = |workbench: &Workbench| {
            let run = workbench.automation(id).and_then(|it| it.run.as_ref());
            run.is_some_and(|run| description(&run.result))
        };
        self.sees(is_there).automation(id).unwrap().clone()
    }

    /// The automation as soon as the bot is done with the run of this time.
    #[track_caller]
    pub fn sees_end(&self, id: AutomationId, time: &str) -> Automation {
        let is_done = |workbench: &Workbench| {
            let run = workbench.automation(id).and_then(|it| it.run.as_ref());
            run.is_some_and(|run| run.at == at(time) && is_over(&run.result))
        };
        self.sees(is_done).automation(id).unwrap().clone()
    }

    pub fn history(&self, id: AutomationId) -> Vec<(String, RunResult)> {
        let runs = self.engine.runs(id, 100).wait().unwrap();
        let runs = runs.into_iter();
        runs.map(|run| (run.at.to_string(), run.result)).collect()
    }
}

pub fn is_over(result: &RunResult) -> bool {
    matches!(result, RunResult::Ended { .. })
}

pub fn completed(session: SessionId) -> RunResult {
    let outcome = Outcome::Completed;
    RunResult::Ended { session, outcome }
}

#[test]
fn an_automation_for_a_project_wakes_the_bot_that_leads_there() {
    let bench = Bench::new();
    let project = bench.repository("decoder");
    let create = |project, plan| {
        let id = new_id();
        let created = bench.tries(AutomationCommand::CreateIn { id, project, plan });
        created.map(|()| bench.now().automation(id).unwrap().space)
    };
    let without_task = Plan {
        instructions: " ".into(),
        ..hourly()
    };
    assert_eq!(create(project, without_task), Err(Refused::Empty));
    let foreign = bench.project("foreign", false);
    let refused = create(foreign, hourly());
    assert_eq!(refused, Err(Obstacle::NotTrusted.into()));
    assert_eq!(bench.now().bots, []);

    let space = create(project, hourly()).unwrap();
    let workbench = bench.now();
    let lead = workbench.bot(space.bot).unwrap();
    assert_eq!(space, Space::in_project(lead.id, project));
    assert_eq!(lead.template.as_deref(), Some("tech-lead"));

    assert_eq!(create(project, hourly()), Err(Refused::NameTaken));
    assert_eq!(create(project, reminder("2099-01-01T08:00:00Z")), Ok(space));
    assert_eq!(bench.now().bots.len(), 1);
}

#[test]
fn a_bot_is_woken_in_its_home_whenever_it_is_time() {
    let bench = Bench::new();
    bench.at("2026-12-23T09:00:00Z");
    let bot = bench.bot("Ada");
    let id = bench.plan(bot, hourly());
    bench.at("2026-12-23T09:59:59Z");
    a_while();
    assert!(bench.stage.is_empty());

    bench.at("2026-12-23T10:00:00Z");
    let agent = bench.stage.enter();
    let input = agent.is_sent();
    assert_eq!(input.author, Author::Other);
    assert!(input.text.contains("\"Reviews\""), "{}", input.text);
    assert!(input.text.contains("the user wants"), "{}", input.text);
    assert!(input.text.contains("Look at the open pull requests."));
    let home = bench.home(bot);
    let running = bench.sees_run(id, |it| *it == RunResult::Started(home));
    assert_eq!(running.run.unwrap().at, at("2026-12-23T10:00:00Z"));
    agent.takes(&input);
    agent.ends(Outcome::Completed);
    bench.sees_end(id, "2026-12-23T10:00:00Z");
    let woken = Entry::Woken {
        automation: "Reviews".into(),
        instructions: "Look at the open pull requests.".into(),
        events: Vec::new(),
    };
    assert_eq!(bench.transcript(home), [woken, ended(Outcome::Completed)]);

    bench.at("2026-12-23T11:00:20Z");
    agent.does();
    bench.sees_end(id, "2026-12-23T11:00:20Z");
    assert_eq!(
        bench.history(id),
        [
            ("2026-12-23T11:00:20Z".into(), completed(home)),
            ("2026-12-23T10:00:00Z".into(), completed(home)),
        ]
    );
}

#[test]
fn a_run_remembers_how_long_it_took_and_what_the_bot_said_last() {
    let bench = Bench::new();
    bench.at("2026-12-23T09:00:00Z");
    let (bot, agent) = bench.busy_bot("Ada");
    agent.says("Hello.");
    agent.ends(Outcome::Completed);
    let id = bench.plan(bot, hourly());
    bench.at("2026-12-23T10:00:00Z");
    agent.begins();
    agent.says("I look through them.");
    agent.says("\nThree new issues.\n\nOne of them matters.");
    bench.at("2026-12-23T10:00:48Z");
    agent.ends(Outcome::Completed);
    let run = bench.sees_end(id, "2026-12-23T10:00:00Z").run.unwrap();
    assert_eq!(run.said.as_deref(), Some("Three new issues."));
    assert_eq!(run.took, Some(SignedDuration::from_secs(48)));

    // Nothing is made up for a run in which nothing was said.
    bench.at("2026-12-23T11:00:00Z");
    agent.does();
    let run = bench.sees_end(id, "2026-12-23T11:00:00Z").run.unwrap();
    assert_eq!(run.said, None);
}

#[test]
fn a_reminder_comes_once() {
    let bench = Bench::new();
    bench.at("2026-12-23T09:00:00Z");
    let bot = bench.bot("Ada");
    let id = bench.plan(bot, reminder("2026-12-23T09:30:00Z"));
    bench.at("2026-12-23T09:30:00Z");
    let agent = bench.stage.enter();
    agent.does();
    let done = bench.sees_run(id, is_over);
    assert_eq!(done.next_run(&jiff::tz::TimeZone::UTC), None);
    bench.at("2026-12-24T09:30:00Z");
    a_while();
    assert!(agent.is_left_alone());
}

#[test]
fn a_run_missed_while_mia_was_closed_is_made_up_for_only_within_the_grace_time() {
    let bench = Bench::new();
    bench.at("2026-12-23T08:00:00Z");
    let bot = bench.bot("Ada");
    let strict = bench.plan(bot, reminder("2026-12-23T09:00:00Z"));
    let patient = Plan {
        name: "Patient reminder".into(),
        wake: Wake::At {
            schedule: Schedule::Once(at("2026-12-23T09:00:00Z")),
            grace: SignedDuration::from_hours(2),
        },
        instructions: "Water the plants.".into(),
        ..hourly()
    };
    let patient = bench.plan(bot, patient);

    let bench = bench.closed_until("2026-12-23T10:30:00Z");
    let agent = bench.stage.enter();
    assert!(agent.does().contains("Water the plants."));
    let home = bench.home(bot);
    bench.sees_run(patient, is_over);
    let done = [("2026-12-23T10:30:00Z".into(), completed(home))];
    assert_eq!(bench.history(patient), done);
    let missed = [("2026-12-23T09:00:00Z".into(), RunResult::Missed)];
    assert_eq!(bench.history(strict), missed);
    assert!(agent.is_left_alone());
}

#[test]
fn no_run_begins_while_the_one_before_still_goes_on() {
    let bench = Bench::new();
    bench.at("2026-12-23T09:00:00Z");
    let bot = bench.bot("Ada");
    let id = bench.plan(bot, hourly());
    bench.at("2026-12-23T10:00:00Z");
    let agent = bench.stage.enter();
    agent.begins();
    bench.at("2026-12-23T11:00:00Z");
    let refused = bench.tries(AutomationCommand::RunNow(id));
    assert_eq!(refused, Err(Refused::AtWork));
    a_while();
    assert!(agent.is_left_alone());

    // The next one is late, but not too late.
    bench.at("2026-12-23T11:00:30Z");
    agent.ends(Outcome::Completed);
    agent.begins();
    bench.at("2026-12-23T12:30:00Z");
    agent.ends(Outcome::Completed);
    let missed = bench.sees_run(id, |it| *it == RunResult::Missed);
    assert_eq!(missed.run.unwrap().at, at("2026-12-23T12:00:30Z"));
    bench.at("2026-12-23T13:30:00Z");
    agent.does();
}

#[test]
fn the_user_can_start_a_run_by_hand_and_pause_the_others() {
    let bench = Bench::new();
    bench.at("2026-12-23T09:00:00Z");
    let bot = bench.bot("Ada");
    let automation = bench.plan(bot, hourly());
    let pause = |paused| AutomationCommand::Pause { automation, paused };
    bench.does(pause(true));
    bench.does(AutomationCommand::RunNow(automation));
    let agent = bench.stage.enter();
    let text = agent.does();
    assert!(text.contains("started it by hand"), "{text}");
    let done = bench.sees_end(automation, "2026-12-23T09:00:00Z");
    assert!(done.run.unwrap().by_hand);

    bench.at("2026-12-23T10:30:00Z");
    bench.does(pause(false));
    bench.at("2026-12-23T11:29:59Z");
    a_while();
    assert!(agent.is_left_alone());
    bench.at("2026-12-23T11:30:00Z");
    assert!(!agent.does().contains("by hand"));

    bench.does(BotCommand::Pause { bot, paused: true });
    agent.leaves();
    let refused = bench.tries(AutomationCommand::RunNow(automation));
    assert_eq!(refused, Err(Refused::BotPaused));
    bench.at("2026-12-23T12:30:00Z");
    a_while();
    assert!(bench.stage.is_empty());
}

#[test]
fn a_run_can_have_a_session_of_its_own_which_the_user_can_go_on_with() {
    let bench = Bench::new();
    bench.at("2026-12-23T09:00:00Z");
    let bot = bench.bot("Ada");
    let plan = Plan {
        run_in: RunIn::NewSession,
        ..hourly()
    };
    let id = bench.plan(bot, plan);
    bench.at("2026-12-23T10:00:00Z");
    let agent = bench.stage.enter();
    agent.does();
    // Nobody waits there for what comes next, so the program is not kept.
    agent.leaves();
    let first = bench.sees_run(id, is_over).run.unwrap().session().unwrap();
    let session = bench.sees_state(first, &SessionState::Stopped { interrupted: false });
    let role = Role::Run {
        space: space(bot),
        automation: id,
    };
    assert_eq!((session.role, &*session.title), (role, "Reviews"));

    bench.at("2026-12-23T11:00:00Z");
    bench.stage.enter().does();
    let second = bench.sees_run(id, |it| is_over(it) && *it != completed(first));
    assert_ne!(second.run.unwrap().session(), Some(first));
    // The Home has heard nothing of it.
    let workbench = bench.now();
    assert_eq!(workbench.home(space(bot)).unwrap().native_id, None);

    bench.say(first, "And the drafts?");
    let agent = bench.stage.enter();
    assert_eq!(agent.does(), "And the drafts?");
    bench.say(first, "Thanks");
    assert_eq!(agent.does(), "Thanks");
}

#[test]
fn what_the_user_says_comes_before_a_run_that_waits() {
    let bench = Bench::new();
    bench.at("2026-12-23T09:00:00Z");
    let bot = bench.bot("Ada");
    let id = bench.plan(bot, hourly());
    bench.tell(bot, "Hello");
    let agent = bench.stage.enter();
    agent.begins();
    bench.at("2026-12-23T10:00:00Z");
    let home = bench.home(bot);
    bench.sees_run(id, |it| *it == RunResult::Waiting(home));
    bench.tell(bot, "How are you?");
    agent.ends(Outcome::Completed);
    assert_eq!(agent.does(), "How are you?");
    assert!(agent.does().contains("Look at the open pull requests."));
}

#[test]
fn a_run_waits_until_the_user_has_sent_what_they_are_typing() {
    let bench = Bench::new();
    bench.at("2026-12-23T09:00:00Z");
    let mut ada = new_bot("Ada");
    ada.mode = Some(Mode::Terminal);
    let (bot, identity) = (ada.id, String::new());
    bench.does(BotCommand::Create { bot: ada, identity });
    bench.plan(bot, hourly());
    bench.tell(bot, "Hello");
    let agent = bench.stage.enter();
    agent.does();
    let terminal = bench.terminal(bench.home(bot));
    terminal.type_text("Wait, I am just");
    bench.at("2026-12-23T10:00:00Z");
    a_while();
    assert!(agent.is_left_alone());

    agent.tell(Update::Signal(Signal::Working));
    agent.ends(Outcome::Completed);
    assert!(agent.does().contains("wakes you"));
}

#[test]
fn a_run_waits_while_enough_others_are_at_work() {
    let bench = Bench::new();
    bench.at("2026-12-23T09:00:00Z");
    bench.does(Command::Set {
        name: Limits::NAME.into(),
        value: json!({ "sessions": 1 }),
    });
    let (session, worker) = bench.session();
    let bot = bench.bot("Ada");
    let id = bench.plan(bot, hourly());
    bench.say(session, "Test it");
    worker.begins();
    bench.at("2026-12-23T10:00:00Z");
    bench.sees_run(id, |it| matches!(it, RunResult::Waiting(_)));
    a_while();
    assert!(bench.stage.is_empty());
    worker.ends(Outcome::Completed);
    bench.stage.enter().does();
}

#[test]
fn a_precheck_decides_in_the_project_whether_a_run_is_worth_it() {
    let bench = Bench::new();
    bench.at("2026-12-23T09:00:00Z");
    let bot = bench.bot("Ada");
    let project = bench.project("work", true);
    let plan = Plan {
        precheck: Some(Precheck {
            command: "echo \"$STAGE\" >> checked; test -e go".into(),
            project,
        }),
        ..hourly()
    };
    let id = bench.plan(bot, plan);
    bench.at("2026-12-23T10:00:00Z");
    bench.sees_run(id, |it| *it == RunResult::Skipped);
    let folder = bench.folder.path().join("work");
    // It sees the user's environment.
    let checked = fs::read_to_string(folder.join("checked")).unwrap();
    assert_eq!(checked.trim(), bench.folder.path().to_str().unwrap());
    assert!(bench.stage.is_empty());

    fs::write(folder.join("go"), "").unwrap();
    bench.at("2026-12-23T11:00:00Z");
    let agent = bench.stage.enter();
    agent.does();
    bench.sees_end(id, "2026-12-23T11:00:00Z");

    // The user knows better.
    fs::remove_file(folder.join("go")).unwrap();
    bench.at("2026-12-23T11:10:00Z");
    bench.does(AutomationCommand::RunNow(id));
    agent.does();
    bench.sees_end(id, "2026-12-23T11:10:00Z");

    // Nothing of a project is run that the user does not trust.
    bench.does(ProjectCommand::Trust {
        project,
        trusted: false,
    });
    bench.at("2026-12-23T12:00:00Z");
    let failed = RunResult::Failed(Failure::NotTrusted);
    let automation = bench.sees_run(id, |it| *it == failed);
    assert!(automation.complaint().is_some());
    let checked = fs::read_to_string(folder.join("checked")).unwrap();
    assert_eq!(checked.lines().count(), 2);

    fs::remove_dir_all(folder).unwrap();
    bench.does(ProjectCommand::Trust {
        project,
        trusted: true,
    });
    bench.at("2026-12-23T13:01:00Z");
    bench.sees_run(id, |it| {
        matches!(it, RunResult::Failed(Failure::Precheck(_)))
    });
}

#[test]
fn a_precheck_ends_when_it_takes_too_long_and_together_with_mia() {
    let bench = Bench::new();
    bench.at("2026-12-23T09:00:00Z");
    let bot = bench.bot("Ada");
    let precheck = Precheck {
        command: "sleep 600 & echo $! > sleeper; wait".into(),
        project: bench.project("work", true),
    };
    let plan = Plan {
        precheck: Some(precheck),
        ..hourly()
    };
    let id = bench.plan(bot, plan);
    let sleeper = bench.folder.path().join("work/sleeper");
    let falls_asleep = || {
        eventually(|| fs::read_to_string(&sleeper).is_ok_and(|id| id.ends_with('\n')));
        let process = fs::read_to_string(&sleeper).unwrap();
        fs::remove_file(&sleeper).unwrap();
        Path::new("/proc").join(process.trim()).join("fd")
    };
    // What is dead has no files open, even if nobody has buried it yet.
    let is_dead =
        |process: &Path| fs::read_dir(process).map_or(true, |mut files| files.next().is_none());

    bench.at("2026-12-23T10:00:00Z");
    let process = falls_asleep();
    bench.at("2026-12-23T10:04:59Z");
    bench.sees_run(id, |it| *it == RunResult::Checking);
    bench.at("2026-12-23T10:05:00Z");
    let failed = RunResult::Failed(Failure::PrecheckTimedOut);
    bench.sees_run(id, |it| *it == failed);
    eventually(|| is_dead(&process));

    bench.at("2026-12-23T11:06:00Z");
    let process = falls_asleep();
    assert!(!is_dead(&process));
    assert!(bench.engine.quit(PATIENCE));
    eventually(|| is_dead(&process));
    assert!(bench.stage.is_empty());
}

#[test]
fn an_automation_that_keeps_failing_backs_off_and_tells_the_user_once() {
    let bench = Bench::new();
    bench.at("2026-12-23T09:00:00Z");
    let bot = bench.bot("Ada");
    let plan = Plan {
        wake: Wake::At {
            schedule: Schedule::Every { minutes: 1 },
            grace: SignedDuration::ZERO,
        },
        run_in: RunIn::NewSession,
        ..hourly()
    };
    let id = bench.plan(bot, plan);
    let run = |time: &str, outcome| {
        bench.at(time);
        let agent = bench.stage.enter();
        agent.begins();
        agent.ends(outcome);
        agent.leaves();
        bench.sees_end(id, time);
    };
    let needs = |time| {
        let workbench = bench.now();
        let needs = workbench.overview(None, at(time)).needs_you;
        let needs = needs.iter().map(|need| match need {
            Need::Automation { setback, .. } => (setback.since.to_string(), setback.times),
            other => panic!("only the automation speaks: {other:?}"),
        });
        needs.collect::<Vec<_>>()
    };

    run("2026-12-23T09:01:00Z", failed());
    let since = "2026-12-23T09:01:00Z".to_owned();
    assert_eq!(needs("2026-12-23T09:01:00Z"), [(since.clone(), 1)]);
    // It waits a minute, and then for its next time.
    bench.at("2026-12-23T09:02:59Z");
    a_while();
    assert!(bench.stage.is_empty());
    run("2026-12-23T09:03:00Z", failed());
    assert_eq!(needs("2026-12-23T09:03:00Z"), [(since, 2)]);
    bench.at("2026-12-23T09:05:59Z");
    a_while();
    assert!(bench.stage.is_empty());
    run("2026-12-23T09:06:00Z", Outcome::Completed);
    assert_eq!(needs("2026-12-23T09:06:00Z"), []);
    run("2026-12-23T09:07:00Z", Outcome::Completed);
}

#[test]
fn a_run_whose_agent_does_not_start_has_failed_and_the_next_one_tries_again() {
    let bench = Bench::new();
    bench.at("2026-12-23T09:00:00Z");
    let bot = bench.bot("Ada");
    let id = bench.plan(bot, hourly());
    bench.stage.fail_next(OpenError::Refused("no".into()));
    bench.at("2026-12-23T10:00:00Z");
    let obstacle = Obstacle::Refused("no".into());
    let failed = RunResult::Failed(Failure::NotStarted(obstacle.clone()));
    let automation = bench.sees_run(id, |it| *it == failed);
    // The user hears of it from the bot's Home.
    assert_eq!(automation.complaint(), None);
    let home = bench.home(bot);
    bench.sees_state(home, &SessionState::CannotStart(obstacle));

    bench.at("2026-12-23T11:01:00Z");
    bench.stage.enter().does();
    bench.sees_run(id, is_over);
}

#[test]
fn a_run_that_the_user_stops_is_over_whether_it_has_begun_or_not() {
    let bench = Bench::new();
    bench.at("2026-12-23T09:00:00Z");
    let bot = bench.bot("Ada");
    let id = bench.plan(bot, hourly());
    bench.at("2026-12-23T10:00:00Z");
    let agent = bench.stage.enter();
    agent.begins();
    let home = bench.home(bot);
    let interrupted = RunResult::Ended {
        session: home,
        outcome: Outcome::Interrupted,
    };
    bench.does(SessionCommand::Stop(home));
    agent.leaves();
    let automation = bench.sees_run(id, |it| *it == interrupted);
    assert_eq!(automation.setback, None);

    // Another session is at work, and there may be only one.
    bench.does(Command::Set {
        name: Limits::NAME.into(),
        value: json!({ "sessions": 1 }),
    });
    let (session, other) = bench.session();
    bench.say(session, "Test it");
    other.begins();
    bench.at("2026-12-23T11:00:00Z");
    bench.sees_run(id, |it| *it == RunResult::Waiting(home));
    bench.does(SessionCommand::Stop(home));
    bench.sees_run(id, |it| *it == interrupted);
    other.ends(Outcome::Completed);
    a_while();
    assert!(bench.stage.is_empty());
}

#[test]
fn a_run_that_has_begun_is_not_repeated_after_a_power_cut_and_one_that_waits_is_not_lost() {
    let bench = Bench::new();
    bench.at("2026-12-23T09:00:00Z");
    let bot = bench.bot("Ada");
    let id = bench.plan(bot, hourly());
    bench.at("2026-12-23T10:00:00Z");
    let agent = bench.stage.enter();
    // It may have begun, or not.
    agent.is_sent();
    let home = bench.home(bot);

    let after = bench.after_power_cut();
    let interrupted = RunResult::Ended {
        session: home,
        outcome: Outcome::Interrupted,
    };
    after.sees_run(id, |it| *it == interrupted);
    a_while();
    assert!(after.stage.is_empty());

    let door = after.stage.close();
    after.at("2026-12-23T11:00:00Z");
    after.sees_run(id, |it| *it == RunResult::Waiting(home));
    let soon = after.after_power_cut();
    soon.stage.enter().does();
    // Nobody wants the review of the morning in the evening.
    let evening = after.after_power_cut_until(Some(at("2026-12-23T18:00:00Z")));
    evening.sees_run(id, |it| *it == RunResult::Missed);
    a_while();
    assert!(evening.stage.is_empty());
    drop(door);
}

#[test]
fn a_bot_that_was_paused_goes_on_only_with_what_is_not_too_late_and_the_others_notice_nothing() {
    let bench = Bench::new();
    bench.at("2026-12-23T09:00:00Z");
    let (ada, grace) = (bench.bot("Ada"), bench.bot("Grace"));
    let (hers, others) = (bench.plan(ada, hourly()), bench.plan(grace, hourly()));
    let project = bench.project("work", true);
    let checked = Plan {
        name: "Checked".into(),
        precheck: Some(Precheck {
            command: "echo >> checked; sleep 600".into(),
            project,
        }),
        ..hourly()
    };
    let checked = bench.plan(grace, checked);
    let mut meeting = reminder("2026-12-23T10:01:00Z");
    if let Wake::At { grace, .. } = &mut meeting.wake {
        *grace = SignedDuration::from_hours(1);
    }
    let meeting = bench.plan(ada, meeting);
    bench.tell(ada, "Hello");
    let agent = bench.stage.enter();
    agent.begins();
    bench.at("2026-12-23T10:00:00Z");
    let other = bench.stage.enter();
    other.begins();
    bench.sees_run(hers, |it| matches!(it, RunResult::Waiting(_)));
    let pause = |paused| BotCommand::Pause { bot: ada, paused };
    bench.does(pause(true));
    agent.leaves();

    bench.at("2026-12-23T10:02:00Z");
    a_while();
    assert_eq!(bench.now().automation(meeting).unwrap().run, None);
    bench.does(pause(false));
    bench.sees_run(hers, |it| *it == RunResult::Missed);
    let text = bench.stage.enter().begins();
    assert!(text.contains("\"Reminder\" wakes you"), "{text}");
    let results = [others, checked].map(|id| {
        let workbench = bench.now();
        let run = workbench.automation(id).unwrap().run.clone();
        run.unwrap().result
    });
    let home = bench.home(grace);
    assert_eq!(results, [RunResult::Started(home), RunResult::Checking]);
    // It is checked once, and not again.
    let times = || fs::read_to_string(bench.folder.path().join("work/checked")).unwrap_or_default();
    eventually(|| !times().is_empty());
    a_while();
    assert_eq!(times(), "\n");
    other.ends(Outcome::Completed);
    bench.sees_end(others, "2026-12-23T10:00:00Z");
}

#[test]
fn a_run_goes_with_its_automation_and_its_bot() {
    let bench = Bench::new();
    bench.at("2026-12-23T09:00:00Z");
    let bot = bench.bot("Ada");
    let id = bench.plan(bot, hourly());
    let door = bench.stage.close();
    bench.at("2026-12-23T10:00:00Z");
    bench.sees_run(id, |it| matches!(it, RunResult::Waiting(_)));
    bench.does(AutomationCommand::Delete(id));
    drop(door);
    let agent = bench.stage.enter();
    a_while();
    assert!(agent.is_left_alone());
    let gone = bench.engine.runs(id, 1).wait();
    assert_eq!(gone, Err(Refused::Gone));

    let id = bench.plan(bot, hourly());
    bench.at("2026-12-23T11:00:00Z");
    agent.begins();
    bench.does(BotCommand::Delete(bot));
    agent.leaves();
    let workbench = bench.sees(|workbench| workbench.bots.is_empty());
    assert_eq!(workbench.automations, []);
    let refused = bench.tries(AutomationCommand::RunNow(id));
    assert_eq!(refused, Err(Refused::Gone));
}

#[test]
fn a_plan_that_cannot_be_carried_out_is_refused() {
    let bench = Bench::new();
    bench.at("2026-12-23T09:00:00Z");
    let bot = bench.bot("Ada");
    let watch = |project, events: &[EventKind]| Watch {
        project,
        events: events.iter().copied().collect(),
        label: None,
        number: None,
    };
    let project = bench.project("work", true);
    let february_30 = Schedule::Cron("0 9 30 2 *".parse().unwrap());
    let precheck = |command: &str, project| {
        Some(Precheck {
            command: command.into(),
            project,
        })
    };
    let known = bench.plan(bot, hourly());
    let other = Plan {
        name: "Other".into(),
        ..hourly()
    };
    for (plan, refused) in [
        (
            Plan {
                name: " ".into(),
                ..hourly()
            },
            Refused::Empty,
        ),
        (
            Plan {
                instructions: "\n".into(),
                ..other.clone()
            },
            Refused::Empty,
        ),
        (
            Plan {
                name: "reviews".into(),
                ..hourly()
            },
            Refused::NameTaken,
        ),
        (reminder("2026-12-23T08:59:59Z"), Refused::NeverDue),
        (
            Plan {
                wake: Wake::At {
                    schedule: february_30,
                    grace: SignedDuration::ZERO,
                },
                ..other.clone()
            },
            Refused::NeverDue,
        ),
        (
            Plan {
                precheck: precheck(" ", project),
                ..other.clone()
            },
            Refused::Empty,
        ),
        (
            Plan {
                precheck: precheck("true", new_id()),
                ..other.clone()
            },
            Refused::Gone,
        ),
        (
            Plan {
                wake: Wake::On(watch(project, &[])),
                ..other.clone()
            },
            Refused::Empty,
        ),
        (
            Plan {
                wake: Wake::On(watch(new_id(), &EventKind::ALL)),
                ..other.clone()
            },
            Refused::Gone,
        ),
    ] {
        let id = new_id();
        let answer = bench.tries(AutomationCommand::Create {
            id,
            space: space(bot),
            plan: plan.clone(),
        });
        assert_eq!(answer, Err(refused), "{plan:?}");
    }
    let nobody = AutomationCommand::Create {
        id: new_id(),
        space: space(new_id()),
        plan: hourly(),
    };
    assert_eq!(bench.tries(nobody), Err(Refused::Gone));

    // It may keep its own name, and another bot may have the same.
    let edited = Plan {
        instructions: "Look at the drafts too.".into(),
        ..hourly()
    };
    bench.does(AutomationCommand::Edit {
        automation: known,
        plan: edited.clone(),
    });
    let workbench = bench.now();
    assert_eq!(workbench.automation(known).unwrap().plan, edited);
    let id = bench.plan(bench.bot("Grace"), hourly());
    let same = AutomationCommand::Edit {
        automation: bench.plan(bot, other),
        plan: hourly(),
    };
    assert_eq!(bench.tries(same), Err(Refused::NameTaken));
    assert!(bench.now().automation(id).is_some());
}

#[test]
fn a_bot_plans_for_itself_and_leaves_alone_what_the_user_has_planned() {
    let bench = Bench::new();
    bench.at("2026-12-23T09:00:00Z");
    let (bot, agent) = bench.busy_bot("Ada");
    let project = bench.project("work", true);
    bench.project("strange", false);
    let own = json!({"name": "Digest", "instructions": "Sum up the day.", "cron": "* * * * *"});
    agent.calls("set_automation", own.clone()).unwrap();
    let review = |project: &str| {
        json!({"name": "Digest", "instructions": "Read the review.", "github": {
            "project": project, "events": ["pull_request_reviewed"], "number": 7,
        }})
    };
    let told = agent.calls("set_automation", review("Work")).unwrap();
    assert!(told.contains("pull request reviewed"), "{told}");
    let workbench = bench.now();
    let [automation] = &workbench.automations[..] else {
        panic!("the second replaces the first: {:?}", workbench.automations);
    };
    let watch = Watch {
        project,
        events: [EventKind::PullRequestReviewed].into(),
        label: None,
        number: Some(7),
    };
    assert_eq!(automation.plan.wake, Wake::On(watch));
    let (whose, planner) = (automation.space, automation.planned_by);
    assert_eq!((whose, planner), (space(bot), Planner::Bot));

    let told = agent
        .calls("set_automation", review("strange"))
        .unwrap_err();
    assert!(told.contains("not trusted"), "{told}");
    let told = agent
        .calls("set_automation", review("nowhere"))
        .unwrap_err();
    assert!(told.contains("only: work, strange"), "{told}");
    let past = json!({"name": "Late", "instructions": "x", "at": "2020-01-01T09:00"});
    let told = agent.calls("set_automation", past).unwrap_err();
    assert!(told.contains("never comes"), "{told}");

    // What the user has planned is their word, so a bot must not put words into it.
    bench.plan(bot, hourly());
    let mut other = own.clone();
    other["name"] = json!("reviews");
    let told = agent.calls("set_automation", other).unwrap_err();
    assert!(told.contains("the user has planned"), "{told}");
    let theirs = json!({"name": "Reviews"});
    let told = agent.calls("delete_automation", theirs).unwrap_err();
    assert!(told.contains("the user has planned"), "{told}");
    let overview = agent.calls("overview", json!({})).unwrap();
    assert!(
        overview
            .contains("- Reviews (planned by the user): wakes you next on Wednesday, 2026-12-23")
    );

    let digest = json!({"name": "Digest"});
    agent.calls("delete_automation", digest.clone()).unwrap();
    agent.calls("delete_automation", digest).unwrap_err();
    let left = bench.now();
    let left: Vec<_> = left.automations.iter().map(|it| &*it.plan.name).collect();
    assert_eq!(left, ["Reviews"]);

    agent.calls("set_automation", own).unwrap();
    agent.ends(Outcome::Completed);
    bench.at("2026-12-23T09:01:00Z");
    let text = agent.does();
    assert!(text.contains("in your own words"), "{text}");
    assert!(!text.contains("the user wants"), "{text}");
}

#[test]
fn a_bot_cannot_keep_itself_busy_all_day() {
    let bench = Bench::new();
    bench.at("2026-12-23T09:00:00Z");
    bench.does(Command::Set {
        name: Limits::NAME.into(),
        value: json!({ "runs_a_day": 2 }),
    });
    let (_, agent) = bench.busy_bot("Ada");
    let minutely = json!({"name": "Look", "instructions": "Look.", "cron": "* * * * *"});
    agent.calls("set_automation", minutely).unwrap();
    agent.ends(Outcome::Completed);
    let id = bench.now().automations[0].id;
    for time in ["2026-12-23T09:01:00Z", "2026-12-23T09:02:00Z"] {
        bench.at(time);
        agent.does();
        bench.sees_end(id, time);
    }
    bench.at("2026-12-23T09:03:00Z");
    let failure = Failure::TooOften(2);
    let is_told = |it: &Workbench| {
        let complaint = it.automation(id).and_then(Automation::complaint);
        complaint.is_some_and(|setback| setback.failure == failure)
    };
    bench.sees(is_told);
    a_while();
    assert!(agent.is_left_alone());
    bench.at("2026-12-24T09:02:00Z");
    agent.does();
}

#[test]
fn a_bot_that_has_used_up_its_tokens_is_not_woken_before_tomorrow() {
    let bench = Bench::new();
    bench.at("2026-12-23T09:00:00Z");
    bench.does(Command::Set {
        name: Limits::NAME.into(),
        value: json!({ "tokens_per_day": 100 }),
    });
    let (bot, agent) = bench.busy_bot("Ada");
    let schedule = Schedule::Every { minutes: 60 };
    let wake = Wake::At {
        grace: schedule.usual_grace(),
        schedule,
    };
    let id = bench.plan(bot, Plan { wake, ..hourly() });
    let outcome = Outcome::Completed;
    agent.tell(Update::Entry(Entry::Ended {
        outcome: outcome.clone(),
        usage: Some(Usage {
            output: 100,
            ..Usage::default()
        }),
    }));
    agent.tell(Update::Signal(Signal::Ended(outcome.clone())));
    bench.sees_state(bench.home(bot), &SessionState::Idle(Some(outcome)));
    bench.at("2026-12-23T10:00:00Z");
    let automation = bench.sees_setback(id, &Failure::NoTokensLeft);
    assert!(automation.complaint().is_some());
    a_while();
    assert!(agent.is_left_alone());
    bench.at("2026-12-24T10:00:00Z");
    agent.does();
}

#[test]
fn what_a_bot_sends_during_a_run_begins_a_chain_of_its_own() {
    let bench = Bench::new();
    bench.at("2026-12-23T09:00:00Z");
    bench.repository("decoder");
    let (bot, agent) = bench.busy_bot("Ada");
    let id = bench.plan(bot, hourly());
    let job = |task: &str| json!({"project": "decoder", "task": task});
    agent.calls("start_worker", job("Fix it")).unwrap();
    agent.calls("start_worker", job("Test it")).unwrap();
    // The two start side by side, so both have to be there before the next one is told apart.
    let _others = [(); 2].map(|()| bench.stage.enter());
    agent.ends(Outcome::Completed);
    bench.tell(bot, "Thanks");
    agent.does();
    bench.at("2026-12-23T10:00:00Z");
    bench.sees_run(id, |it| matches!(it, RunResult::Started(_)));
    agent.begins();
    agent.says("It is time for a review.");
    agent.calls("start_worker", job("Review it")).unwrap();
    let workbench = bench.now();
    let chains: Vec<_> = workbench.messages.iter().map(|it| it.chain).collect();
    assert_eq!(chains.len(), 3);
    assert_eq!(chains[0], chains[1]);
    assert_ne!(chains[1], chains[2]);
    let words = workbench.chains.iter().map(|chain| chain.words.len());
    assert_eq!(words.collect::<Vec<_>>(), [1, 0]);

    let reviewer = bench.stage.enter();
    reviewer.begins();
    let job = json!({"message": workbench.messages.last().unwrap().id.0});
    let sender = reviewer.calls("read_sender", job).unwrap();
    assert!(sender.contains("time for a review"), "{sender}");
    assert!(!sender.contains("Thanks"), "{sender}");
}
