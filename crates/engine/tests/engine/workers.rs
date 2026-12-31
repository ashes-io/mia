//! Jobs that bots hand out, and the reports with which they end.

use std::{fs, time::Duration};

use jiff::Timestamp;
use mia_domain::*;
use serde_json::json;

use crate::{agent::*, bench::*};

#[test]
fn two_workers_at_once_do_their_jobs_and_wake_their_bot_with_their_reports() {
    let bench = Bench::new();
    bench.repository("decoder");
    let (bot, home) = bench.busy_bot("Ada");
    for task in ["Fix the parser", "Write the manual"] {
        let told = home.calls("start_worker", json!({"project": "decoder", "task": task}));
        assert!(told.unwrap().contains(task));
    }
    let workers = [bench.stage.enter(), bench.stage.enter()];
    for worker in workers {
        let job = worker.is_sent();
        assert_eq!(job.author, mia_agents::Author::Other);
        assert!(
            job.text.contains("from=\"Ada\" kind=\"job\""),
            "{}",
            job.text
        );
        worker.takes(&job);
        let report = json!({"succeeded": true, "text": format!("Done:\n{}", job.text)});
        worker.calls("report", report).unwrap();
        // The bot is still at work, so its mail waits.
        worker.ends(Outcome::Completed);
        worker.leaves();
    }
    a_while();
    assert!(home.is_left_alone());
    home.ends(Outcome::Completed);
    let mail = home.begins();
    assert_eq!(
        mail.matches("kind=\"report\" succeeded=\"true\"").count(),
        2
    );
    for name in ["Fix the parser", "Write the manual"] {
        assert!(mail.contains(&format!("from=\"{name}\"")), "{mail}");
        assert_eq!(bench.sees_verdict(bench.worker(name)), Verdict::Succeeded);
    }
    let home = bench.home(bot);
    let has_come = |entries: &[Entry]| matches!(entries.last(), Some(Entry::Messages(_)));
    let transcript = bench.reads(home, has_come);
    let workbench = bench.now();
    let reports = workbench.messages.iter();
    let reports = reports.filter(|it| matches!(it.kind, Kind::Report(_)));
    let reports: Vec<_> = reports.map(|message| message.id).collect();
    assert_eq!(transcript.last(), Some(&Entry::Messages(reports)));
}

#[test]
fn only_so_many_sessions_work_at_once_but_the_user_is_always_heard() {
    let bench = Bench::new();
    bench.does(Command::Set {
        name: Limits::NAME.into(),
        value: json!({"sessions": 2}),
    });
    bench.repository("decoder");
    let (_, home) = bench.busy_bot("Ada");
    bench.stage.delay_next(Duration::from_millis(100));
    for task in ["One", "Two", "Three"] {
        let job = json!({"project": "decoder", "task": task});
        home.calls("start_worker", job).unwrap();
    }
    let one = bench.stage.enter();
    assert!(one.begins().contains("One"));
    a_while();
    assert!(bench.stage.is_empty());

    let other = bench.bot("Grace");
    bench.tell(other, "Hello");
    assert_eq!(bench.stage.enter().does(), "Hello");
    home.ends(Outcome::Completed);
    let two = bench.stage.enter();
    assert!(two.begins().contains("Two"));
    a_while();
    assert!(bench.stage.is_empty());
}

#[test]
fn a_worker_that_forgets_its_report_is_asked_once_and_then_given_up() {
    let bench = Bench::new();
    let (home, worker) = bench.bot_with_worker("Fix the parser");
    worker.ends(Outcome::Completed);
    let reminder = worker.begins();
    assert!(reminder.contains("`report`"), "{reminder}");
    worker.says("I am done, am I not?");
    worker.ends(Outcome::Completed);
    worker.leaves();

    let id = bench.worker("Fix the parser");
    assert_eq!(bench.sees_verdict(id), Verdict::Missing(NoReport::Withheld));
    home.ends(Outcome::Completed);
    let mail = home.begins();
    assert!(
        mail.contains("succeeded=\"false\" automatic=\"true\""),
        "{mail}"
    );
    let said = home.calls("read_worker", json!({"worker": "fix the parser"}));
    let said = said.unwrap();
    assert!(said.contains("I am done, am I not?"), "{said}");
}

#[test]
fn a_worker_with_something_to_wait_for_is_not_asked_for_its_report() {
    let bench = Bench::new();
    let (_, worker) = bench.bot_with_worker("Fix the parser");
    let question = json!({"question": "Which parser?"});
    worker.calls("ask_user", question).unwrap();
    worker.ends(Outcome::Completed);
    a_while();
    assert!(worker.is_left_alone());
}

#[test]
fn a_worker_that_crashes_is_reported_with_its_last_words() {
    let bench = Bench::new();
    let (home, worker) = bench.bot_with_worker("Fix the parser");
    worker.crashes(Crash {
        code: Some(137),
        words: "out of memory".into(),
    });
    let id = bench.worker("Fix the parser");
    assert_eq!(
        bench.sees_verdict(id),
        Verdict::Missing(NoReport::ProgramEnded)
    );
    home.ends(Outcome::Completed);
    let mail = home.begins();
    assert!(mail.contains("out of memory"), "{mail}");
    a_while();
    assert!(bench.stage.is_empty());
}

#[test]
fn a_worker_that_ends_while_it_asks_for_approval_leaves_no_question_behind() {
    let bench = Bench::new();
    let (_, worker) = bench.bot_with_worker("Fix the parser");
    let id = bench.worker("Fix the parser");
    let inquiry = InquiryId("approval".into());
    worker.tell(Update::Asking(Inquiry {
        id: inquiry.clone(),
        subject: Subject::Elsewhere {
            dialog: Dialog::Approval,
            words: None,
        },
    }));
    worker.tell(Update::Signal(Signal::Asking(Dialog::Approval)));
    bench.sees_state(id, &SessionState::Asking(Dialog::Approval));
    worker.crashes(Crash::default());

    bench.sees_verdict(id);
    let workbench = bench.now();
    assert_eq!(
        workbench.overview(None, Timestamp::now()).needs_you.len(),
        0
    );
    let news = bench.engine.session(id).next_blocking().unwrap();
    assert_eq!(news.live, Live::default());
    let response = Response::Approval("once".into());
    let late = bench.tries(SessionCommand::Answer {
        session: id,
        inquiry,
        response,
    });
    assert_eq!(late, Err(Refused::Gone));
}

#[test]
fn a_worker_that_cannot_start_is_reported() {
    let bench = Bench::new();
    bench.repository("decoder");
    let (_, home) = bench.busy_bot("Ada");
    let refusal = mia_agents::OpenError::Refused("Not signed in".into());
    bench.stage.fail_next(refusal);
    let job = json!({"project": "decoder", "task": "Fix the parser"});
    home.calls("start_worker", job).unwrap();
    let id = bench.worker("Fix the parser");
    assert_eq!(
        bench.sees_verdict(id),
        Verdict::Missing(NoReport::NotStarted)
    );
    home.ends(Outcome::Completed);
    let mail = home.begins();
    assert!(mail.contains("Not signed in"), "{mail}");
}

#[test]
fn each_worker_has_a_copy_of_what_is_committed_and_leaves_none_with_nothing_in_it() {
    let bench = Bench::new();
    bench.repository("decoder");
    let project = bench.folder.path().join("decoder");
    fs::write(project.join("draft.txt"), "not committed").unwrap();
    let (_, home) = bench.busy_bot("Ada");
    for task in ["Write the parser", "Find the parser"] {
        let job = json!({"project": "decoder", "task": task});
        home.calls("start_worker", job).unwrap();
    }
    let workers = ["Write the parser", "Find the parser"].map(|name| {
        let actor = bench.stage.enter();
        let folder = actor.setup.folder.path().to_owned();
        assert!(folder.join("README.md").exists());
        assert!(!folder.join("draft.txt").exists());
        assert!(!folder.starts_with(&project));
        actor.begins();
        if folder.to_str().unwrap().contains("write-the-parser") {
            fs::write(folder.join("parser.rs"), "fn parse() {}").unwrap();
        }
        let report = json!({"succeeded": true, "text": "Done."});
        actor.calls("report", report).unwrap();
        actor.ends(Outcome::Completed);
        actor.leaves();
        (bench.worker(name), folder)
    });
    let trees = workers.each_ref().map(|(id, _)| {
        let is_over =
            |session: &Session| session.state == SessionState::Stopped { interrupted: false };
        let workbench = bench.sees(|it| it.session(*id).is_some_and(is_over));
        workbench.session(*id).unwrap().worktree.clone().unwrap()
    });
    assert_ne!(trees[0].branch, trees[1].branch);
    let [writer, finder] = trees.map(|tree| tree.folder);
    wait_until(|| !finder.exists());
    a_while();
    assert!(writer.join("parser.rs").exists());

    // Whoever is needed again gets the folder back.
    bench.say(workers[1].0, "What have you found?");
    bench.stage.enter().begins();
    assert!(finder.join("README.md").exists());
}

#[test]
fn a_worker_in_a_project_without_commits_is_reported() {
    let bench = Bench::new();
    bench.project("decoder", true);
    let (_, home) = bench.busy_bot("Ada");
    let job = json!({"project": "decoder", "task": "Fix the parser"});
    home.calls("start_worker", job).unwrap();
    let id = bench.worker("Fix the parser");
    assert_eq!(
        bench.sees_verdict(id),
        Verdict::Missing(NoReport::NotStarted)
    );
    let state = bench.now().session(id).unwrap().state.clone();
    assert!(
        matches!(state, SessionState::CannotStart(Obstacle::NoWorktree(_))),
        "{state:?}"
    );
    home.ends(Outcome::Completed);
    let mail = home.begins();
    assert!(mail.contains("not in a git repository"), "{mail}");
}

#[test]
fn deleting_a_worker_leaves_its_work_unless_there_is_none() {
    let bench = Bench::new();
    let (home, one) = bench.bot_with_worker("One");
    let job = json!({"project": "decoder", "task": "Two"});
    home.calls("start_worker", job).unwrap();
    let two = bench.stage.enter();
    let folders = [&one, &two].map(|worker| worker.setup.folder.path().to_owned());
    fs::write(folders[0].join("parser.rs"), "fn parse() {}").unwrap();
    for name in ["One", "Two"] {
        bench.does(SessionCommand::Delete(bench.worker(name)));
    }
    one.leaves();
    two.leaves();
    wait_until(|| !folders[1].exists());
    a_while();
    assert!(folders[0].join("parser.rs").exists());
}

#[test]
fn no_worker_starts_in_a_project_that_is_unknown_or_not_trusted() {
    let bench = Bench::new();
    bench.project("decoder", false);
    let (_, home) = bench.busy_bot("Ada");
    let start = |project: &str| {
        let job = json!({"project": project, "task": "Fix the parser"});
        home.calls("start_worker", job).unwrap_err()
    };
    let refused = start("decoder");
    assert!(
        refused.contains("has not trusted the project `decoder`"),
        "{refused}"
    );
    let refused = start("encoder");
    assert!(refused.contains("only: decoder"), "{refused}");
    assert_eq!(bench.now().sessions.len(), 1);
    assert!(bench.stage.is_empty());
}

#[test]
fn a_second_report_and_unknown_tools_change_nothing() {
    let bench = Bench::new();
    let (home, worker) = bench.bot_with_worker("Fix the parser");
    let report = |succeeded, text: &str| {
        let report = json!({"succeeded": succeeded, "text": text});
        worker.calls("report", report)
    };
    report(true, "It works.").unwrap();
    let again = report(false, "On second thoughts, it does not.").unwrap_err();
    assert!(again.contains("already"), "{again}");
    for (actor, tool) in [(&worker, "start_worker"), (&home, "report"), (&home, "fly")] {
        let unknown = actor.calls(tool, json!({})).unwrap_err();
        assert!(
            unknown.contains(&format!("unknown tool: {tool}")),
            "{unknown}"
        );
    }
    assert_eq!(
        bench.sees_verdict(bench.worker("Fix the parser")),
        Verdict::Succeeded
    );
    worker.ends(Outcome::Completed);
    worker.leaves();
    home.ends(Outcome::Completed);
    let mail = home.begins();
    assert_eq!(mail.matches("kind=\"report\"").count(), 1);
}

#[test]
fn a_bot_can_stop_its_worker_and_hears_no_more_of_it() {
    let bench = Bench::new();
    let (home, worker) = bench.bot_with_worker("Fix the parser");
    let stop = json!({"worker": "Fix the parser"});
    home.calls("stop_worker", stop.clone()).unwrap();
    worker.leaves();
    let id = bench.worker("Fix the parser");
    assert_eq!(
        bench.sees_verdict(id),
        Verdict::Missing(NoReport::StoppedByBot)
    );
    assert!(
        home.calls("stop_worker", stop)
            .unwrap_err()
            .contains("over already")
    );
    home.ends(Outcome::Completed);
    a_while();
    assert!(home.is_left_alone());
}

#[test]
fn a_worker_the_user_stops_is_reported() {
    let bench = Bench::new();
    let (home, worker) = bench.bot_with_worker("Fix the parser");
    let id = bench.worker("Fix the parser");
    bench.does(SessionCommand::Stop(id));
    worker.leaves();
    assert_eq!(
        bench.sees_verdict(id),
        Verdict::Missing(NoReport::StoppedByUser)
    );
    home.ends(Outcome::Completed);
    assert!(home.begins().contains("The user stopped it."));
}

#[test]
fn a_worker_goes_on_when_its_bot_does() {
    let bench = Bench::new();
    let (home, worker) = bench.bot_with_worker("Fix the parser");
    worker.tell(Update::NativeId("conversation-1".into()));
    let bot = bench.now().bots[0].id;
    bench.does(BotCommand::Pause { bot, paused: true });
    home.leaves();
    worker.leaves();
    let id = bench.worker("Fix the parser");
    bench.sees_state(id, &SessionState::Stopped { interrupted: true });
    a_while();
    assert!(bench.stage.is_empty());
    bench.does(BotCommand::Pause { bot, paused: false });
    let worker = bench.stage.enter();
    assert_eq!(worker.setup.resume.as_deref(), Some("conversation-1"));
    worker.begins();
    assert_eq!(bench.now().session(id).unwrap().verdict, None);
}

#[test]
fn after_a_power_cut_a_worker_in_mid_turn_can_go_on_and_an_idle_one_is_given_up() {
    let bench = Bench::new();
    let (home, one) = bench.bot_with_worker("One");
    let job = json!({"project": "decoder", "task": "Two"});
    home.calls("start_worker", job).unwrap();
    let two = bench.stage.enter();
    two.begins();
    two.ends(Outcome::Completed);
    // It is asked for its report, and mia ends before it begins to answer.
    two.is_sent();

    let after = bench.after_power_cut();
    let ids = ["One", "Two"].map(|name| after.worker(name));
    after.sees_state(ids[0], &SessionState::Stopped { interrupted: true });
    assert_eq!(
        after.sees_verdict(ids[1]),
        Verdict::Missing(NoReport::MiaEnded)
    );
    assert_eq!(after.now().session(ids[0]).unwrap().verdict, None);
    // The bot was cut off too. Its mail starts it again.
    let home = after.stage.enter();
    assert!(home.begins().contains("from=\"Two\" kind=\"report\""));
    drop((one, two));
}

#[test]
fn a_bot_sees_what_it_can_refer_to() {
    let bench = Bench::new();
    bench.project("encoder", false);
    let (home, _worker) = bench.bot_with_worker("Fix the parser");
    bench.bot("Grace");
    let item = json!({"title": "Ship 2.0", "done_means": "It is on the server."});
    let told = home.calls("create_item", item).unwrap();
    assert!(told.contains("#1"), "{told}");
    let overview = home.calls("overview", json!({})).unwrap();
    for expected in [
        "decoder: ",
        "encoder: ",
        "has not trusted it",
        "Grace: engineer. Keeps the decoder fast.",
        "Fix the parser: working",
        "#1 Ship 2.0: planned. Done means: It is on the server.",
    ] {
        assert!(overview.contains(expected), "no {expected}: {overview}");
    }
    assert!(!overview.contains("Ada"), "{overview}");
}

#[test]
fn a_worker_knows_its_job_and_the_rules_of_its_bot_but_not_its_memory() {
    let bench = Bench::new();
    let bot = bench.bot("Ada");
    bench.does(BotCommand::Write {
        space: space(bot),
        file: BotFile::Memory,
        seen: None,
        text: "The user is on holiday.".into(),
    });
    bench.repository("decoder");
    bench.tell(bot, "Begin");
    let home = bench.stage.enter();
    let job = json!({"project": "decoder", "task": "Fix the parser"});
    home.calls("start_worker", job).unwrap();
    let instructions = bench.stage.enter().setup.instructions;
    assert!(instructions.contains("You are a worker"));
    assert!(instructions.contains("The bot Ada has given you one job"));
    assert!(instructions.contains("Never push to main."));
    assert!(!instructions.contains("holiday"));
    for text in [instructions, home.setup.instructions.clone()] {
        assert!(!text.contains('{'), "something is not filled in: {text}");
    }
}

#[test]
fn a_worker_changes_files_in_its_own_copy_without_asking() {
    let bench = Bench::new();
    let (home, worker) = bench.bot_with_worker("Fix the parser");
    assert_eq!(home.setup.settings.permission, PermissionMode::Ask);
    let permission = worker.setup.settings.permission;
    assert_eq!(permission, PermissionMode::AcceptEdits);
}

#[test]
fn what_a_bot_may_do_from_now_on_goes_for_its_workers_too() {
    let bench = Bench::new();
    let (home, worker) = bench.bot_with_worker("Fix the parser");
    let id = bench.worker("Fix the parser");
    let host = bench
        .now()
        .sessions
        .iter()
        .find(|it| !it.is_worker())
        .unwrap()
        .id;
    let goes = |permission, for_worker| {
        bench.does(SessionCommand::Change {
            session: host,
            selection: Selection::default(),
            permission,
        });
        assert_eq!(bench.now().session(id).unwrap().permission, for_worker);
        for (actor, expected) in [(&home, permission), (&worker, for_worker)] {
            let Asked::Change(settings) = actor.is_asked() else {
                panic!("its settings change");
            };
            assert_eq!(settings.permission, expected);
        }
    };
    goes(PermissionMode::FullAccess, PermissionMode::FullAccess);
    goes(PermissionMode::Ask, PermissionMode::AcceptEdits);
}

#[test]
fn a_worker_whose_turn_has_failed_tries_again_before_the_user_has_to_see_to_it() {
    let bench = Bench::new();
    bench.at("2026-12-23T09:00:00Z");
    let (_home, worker) = bench.bot_with_worker("Fix the parser");
    let needs_user = |it: &Workbench, now: &str| {
        let now = now.parse().unwrap();
        !it.overview(None, now).needs_you.is_empty()
    };
    for (fails, tries) in [
        ("2026-12-23T09:01:00Z", "2026-12-23T09:01:05Z"),
        ("2026-12-23T09:02:00Z", "2026-12-23T09:02:30Z"),
        ("2026-12-23T09:03:00Z", "2026-12-23T09:05:00Z"),
    ] {
        bench.at(fails);
        worker.ends(failed());
        a_while();
        assert!(worker.is_left_alone());
        assert!(!needs_user(&bench.now(), fails));
        bench.at(tries);
        assert!(worker.begins().contains("cut off"));
    }
    worker.ends(failed());
    bench.sees(|it| needs_user(it, "2026-12-23T09:05:00Z"));
    bench.at("2026-12-23T10:00:00Z");
    a_while();
    assert!(worker.is_left_alone());
}

#[test]
fn a_worker_inherits_the_broader_permission_of_the_session_that_started_it() {
    let bench = Bench::new();
    bench.repository("decoder");
    let bot = bench.bot("Ada");
    bench.tell(bot, "Begin");
    let home = bench.stage.enter();
    home.begins();
    let home_id = bench.home(bot);
    bench.does(SessionCommand::Change {
        session: home_id,
        selection: Selection::default(),
        permission: PermissionMode::FullAccess,
    });
    assert_eq!(
        bench.now().bot(bot).unwrap().permission,
        PermissionMode::Ask
    );

    let job = json!({"project": "decoder", "task": "Fix the parser"});
    home.calls("start_worker", job).unwrap();
    let worker = bench.stage.enter();
    assert_eq!(worker.setup.settings.permission, PermissionMode::FullAccess);
    assert_eq!(
        bench
            .now()
            .session(bench.worker("Fix the parser"))
            .unwrap()
            .permission,
        PermissionMode::FullAccess
    );
    worker.begins();
    worker
        .calls("report", json!({"succeeded": true, "text": "Done"}))
        .unwrap();
    worker.ends(Outcome::Completed);
    worker.leaves();

    let mut ada = bench.now().bot(bot).unwrap().clone();
    ada.permission = PermissionMode::FullAccess;
    bench.does(BotCommand::Edit(ada));
    bench.does(SessionCommand::Change {
        session: home_id,
        selection: Selection::default(),
        permission: PermissionMode::Ask,
    });
    let second = json!({"project": "decoder", "task": "Write the manual"});
    home.calls("start_worker", second).unwrap();
    let second_worker = bench.stage.enter();
    assert_eq!(
        second_worker.setup.settings.permission,
        PermissionMode::FullAccess
    );
}

#[test]
fn session_instructions_preserve_launched_xml_tags_tools_and_exclude_memory_on_workers() {
    let bench = Bench::new();
    let bot = bench.bot("Ada");
    let project = bench.repository("decoder");
    let in_project = bench.joins(bot, project);
    let global_folder = bench.engine.space_folder(space(bot)).wait().unwrap();
    let initial_identity = global_folder.read(&BotFile::Identity).unwrap();
    global_folder
        .write(
            &BotFile::Identity,
            initial_identity.as_deref(),
            "Never push to main.",
        )
        .unwrap();
    bench.does(BotCommand::Write {
        space: space(bot),
        file: BotFile::Memory,
        seen: None,
        text: "Prefers concise diffs.".into(),
    });
    bench.does(BotCommand::Write {
        space: in_project,
        file: BotFile::Memory,
        seen: None,
        text: "Decoder uses cents.".into(),
    });

    let home_id = bench
        .now()
        .home(in_project)
        .expect("project home exists")
        .id;
    let idle_home = bench.engine.instructions(home_id).wait().unwrap();
    assert!(
        idle_home
            .text
            .contains("<identity>\nNever push to main.\n</identity>"),
        "{}",
        idle_home.text
    );
    assert!(
        idle_home.text.contains("<memory-of-all-projects>")
            && idle_home.text.contains("Prefers concise diffs."),
        "{}",
        idle_home.text
    );
    assert!(
        idle_home.text.contains("<memory>") && idle_home.text.contains("Decoder uses cents."),
        "{}",
        idle_home.text
    );
    assert!(
        idle_home
            .text
            .contains("never commit, stash or undo it for them"),
        "{}",
        idle_home.text
    );
    assert!(idle_home.tools.contains(&"start_worker".to_owned()));
    assert!(idle_home.tools.contains(&"begin_mission".to_owned()));

    bench.tell_in(in_project, "Begin");
    let home = bench.stage.enter();
    home.begins();
    // Editing IDENTITY.md while the program runs does not alter what the running program launched
    // with, until it stops.
    global_folder
        .write(
            &BotFile::Identity,
            Some("Never push to main."),
            "Always run clippy first.",
        )
        .unwrap();
    let running_home = bench.engine.instructions(home_id).wait().unwrap();
    assert_eq!(running_home.text, home.setup.instructions);
    assert!(running_home.text.contains("Never push to main."));
    assert!(!running_home.text.contains("Always run clippy first."));

    let job = json!({"project": "decoder", "task": "Fix the parser"});
    home.calls("start_worker", job).unwrap();
    let worker = bench.stage.enter();
    let worker_id = bench.worker("Fix the parser");
    let worker_instructions = bench.engine.instructions(worker_id).wait().unwrap();
    assert_eq!(worker_instructions.text, worker.setup.instructions);
    assert!(
        worker_instructions
            .text
            .contains("<identity>\nAlways run clippy first.\n</identity>")
    );
    assert!(!worker_instructions.text.contains("<memory>"));
    assert!(
        !worker_instructions
            .text
            .contains("<memory-of-all-projects>")
    );
    assert!(worker_instructions.tools.contains(&"report".to_owned()));
    assert!(
        !worker_instructions
            .tools
            .contains(&"start_worker".to_owned())
    );

    bench.does(SessionCommand::Stop(home_id));
    home.leaves();
    let stopped_home = bench.engine.instructions(home_id).wait().unwrap();
    assert!(stopped_home.text.contains("Always run clippy first."));
}

impl Bench {
    /// A bot in the middle of a turn in its Home, with a worker in the middle of its job.
    pub fn bot_with_worker(&self, task: &str) -> (Actor, Actor) {
        self.repository("decoder");
        let (_, home) = self.busy_bot("Ada");
        let job = json!({"project": "decoder", "task": task});
        home.calls("start_worker", job).unwrap();
        let worker = self.stage.enter();
        worker.begins();
        (home, worker)
    }
}
