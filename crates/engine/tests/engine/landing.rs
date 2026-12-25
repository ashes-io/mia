//! What becomes of a worker's changes: the bot speaks first, the user decides, and mia does it.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command as Program,
};

use jiff::Timestamp;
use mia_domain::*;
use mia_models::Helper;
use serde_json::json;

use crate::{agent::*, bench::*, script};

/// A worker that has reported and left changes, while its bot is still in a turn.
struct Done {
    home: Actor,
    worker: SessionId,
    /// Its worktree.
    folder: PathBuf,
    /// The user's own folder.
    project: PathBuf,
}

impl Bench {
    /// The worker has been given an item to work on and writes `files`.
    fn finished_worker(&self, files: &[(&str, &str)]) -> Done {
        self.repository("decoder");
        let (_, home) = self.busy_bot("Ada");
        let item = json!({"title": "Parser", "done_means": "It parses."});
        home.calls("create_item", item).unwrap();
        let job = json!({"project": "decoder", "task": "Fix the parser", "item": 1});
        home.calls("start_worker", job).unwrap();
        let actor = self.stage.enter();
        actor.begins();
        let folder = actor.setup.folder.path().to_owned();
        write(&folder, files);
        actor.reports();
        Done {
            home,
            worker: self.worker("Fix the parser"),
            folder,
            project: self.folder.path().join("decoder"),
        }
    }

    /// The changes as soon as this is what becomes of them.
    #[track_caller]
    fn sees_landing(&self, worker: SessionId, state: LandingState) -> Landing {
        self.sees_landing_as(worker, |landing| landing.state == state)
    }

    /// Asks each time, because the changes may have been in the same state once before.
    #[track_caller]
    fn sees_landing_as(
        &self,
        worker: SessionId,
        description: impl Fn(&Landing) -> bool,
    ) -> Landing {
        let landing = || self.now().session(worker)?.landing.clone();
        eventually(|| landing().is_some_and(|it| description(&it)));
        landing().unwrap()
    }

    fn tries_with(&self, worker: SessionId, deed: Deed) -> Result<(), Refused> {
        self.tries(Command::Changes { worker, deed })
    }

    fn merges(&self, worker: SessionId, seen: Snapshot) -> Result<(), Refused> {
        let message = "Fix it".into();
        self.tries_with(worker, Deed::Merge { seen, message })
    }

    /// What needs the user, in short.
    fn needs(&self) -> Vec<&'static str> {
        let workbench = self.now();
        let overview = workbench.overview(None, Timestamp::now());
        let needs = overview.needs_you.iter().map(|need| match need {
            Need::Decision { .. } => "decision",
            Need::Changes { .. } => "changes",
            Need::Session(_) => "session",
            Need::Automation { .. } => "automation",
            Need::Chain { .. } => "chain",
            Need::Mission { .. } => "mission",
            Need::Proposal(_) => "proposal",
            Need::Unconfirmed { .. } => "unconfirmed",
            Need::CutOff(_) => "cut off",
            Need::Page { .. } => "page",
        });
        needs.collect()
    }

    fn answer(&self, text: &str) {
        let item = self.now().items[0].id;
        let words = text.into();
        self.does(ItemCommand::Answer { item, words });
    }
}

impl Actor {
    /// Ends its job and is gone.
    fn reports(self) {
        let report = json!({"succeeded": true, "text": "It parses."});
        self.calls("report", report).unwrap();
        self.ends(Outcome::Completed);
        self.leaves();
    }

    /// Reads its mail or what the user says, and has nothing to say about it.
    #[track_caller]
    fn reads(&self) -> String {
        self.ends(Outcome::Completed);
        self.does()
    }
}

pub fn write(folder: &Path, files: &[(&str, &str)]) {
    for (name, content) in files {
        fs::write(folder.join(name), content).unwrap();
    }
}

fn read(path: PathBuf) -> String {
    fs::read_to_string(path).unwrap()
}

pub fn git(folder: &Path, args: &[&str]) -> String {
    let user = ["-c", "user.name=Lin", "-c", "user.email=lin@example.com"];
    let output = Program::new("git")
        .args(user)
        .args(args)
        .current_dir(folder)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap().trim().into()
}

/// The user goes on with their own work and commits it.
fn commit(project: &Path, files: &[(&str, &str)]) {
    write(project, files);
    git(project, &["add", "."]);
    git(project, &["commit", "--quiet", "-m", "Go on"]);
}

const UNDECIDED: LandingState = LandingState::Undecided;

fn decided(fate: Fate) -> LandingState {
    LandingState::Decided(fate)
}

#[test]
fn the_bot_speaks_first_about_changes_and_then_the_user_is_asked() {
    let bench = Bench::new();
    let done = bench.finished_worker(&[("a", "1\n2\n"), ("README.md", "# Parser\n")]);
    let landing = bench.sees_landing(done.worker, LandingState::WithBot);
    let extent = &landing.extent;
    assert_eq!((extent.files, extent.added, extent.removed), (2, 3, 1));
    done.home.ends(Outcome::Completed);
    let report = done.home.begins();
    assert!(report.contains("It parses."), "{report}");
    a_while();
    assert_eq!(bench.needs(), [""; 0]);

    done.home.ends(Outcome::Completed);
    bench.sees_landing(done.worker, UNDECIDED);
    assert_eq!(bench.needs(), ["changes"]);
    let done_now = json!({"item": 1, "state": "done"});
    let early = done.home.calls("update_item", done_now).unwrap_err();
    assert!(early.contains("only the user says"), "{early}");
}

#[test]
fn nobody_waits_for_a_bot_that_cannot_say_anything() {
    let bench = Bench::new();
    let done = bench.finished_worker(&[("a", "1\n")]);
    let bot = bench.now().bots[0].id;
    bench.does(BotCommand::Pause { bot, paused: true });
    done.home.leaves();
    bench.sees_landing(done.worker, UNDECIDED);

    // The report wakes it later, and the user is still the one to decide.
    bench.does(BotCommand::Pause { bot, paused: false });
    let home = bench.stage.enter();
    assert!(home.begins().contains("It parses."));
    assert_eq!(bench.needs(), ["changes"]);
}

#[test]
fn a_bot_that_goes_on_with_another_worker_keeps_the_first_word() {
    let bench = Bench::new();
    let done = bench.finished_worker(&[("a", "1\n")]);
    done.home.ends(Outcome::Completed);
    done.home.begins();
    let job = json!({"project": "decoder", "task": "Check it", "item": 1});
    done.home.calls("start_worker", job).unwrap();
    let checker = bench.stage.enter();
    checker.begins();
    done.home.ends(Outcome::Completed);
    a_while();
    bench.sees_landing(done.worker, LandingState::WithBot);
    checker.reports();
    done.home.does();
    bench.sees_landing(done.worker, UNDECIDED);
}

#[test]
fn a_question_of_the_bots_and_the_changes_are_one_decision() {
    let bench = Bench::new();
    let done = bench.finished_worker(&[("a", "1\n")]);
    done.home.ends(Outcome::Completed);
    done.home.begins();
    let question = json!({"question": "Is it fast enough?", "changes_of": "Fix the parser"});
    let told = done.home.calls("ask_user", question).unwrap();
    assert!(told.contains("#1"), "{told}");
    done.home.ends(Outcome::Completed);
    let landing = bench.sees_landing(done.worker, UNDECIDED);
    assert_eq!(bench.needs(), ["decision"]);

    bench.merges(done.worker, landing.extent.snapshot).unwrap();
    assert_eq!(bench.needs(), [""; 0]);
    assert_eq!(bench.now().items[0].state(), &ItemState::InProgress);
    bench.sees_landing(done.worker, decided(Fate::Merged));
    assert_eq!(read(done.project.join("a")), "1\n");
    let subject = git(&done.project, &["log", "-1", "--format=%s"]);
    assert_eq!(subject, "Fix it");
    wait_until(|| !done.folder.exists());

    let told = done.home.begins();
    let expected = "from=\"Fix the parser\" kind=\"landing\" changes=\"merged\" item=\"#1\"";
    assert!(told.contains(expected), "{told}");
    let done_now = json!({"item": 1, "state": "done"});
    done.home.calls("update_item", done_now).unwrap();
}

#[test]
fn an_answer_in_words_gives_the_bot_the_word_again() {
    let bench = Bench::new();
    let done = bench.finished_worker(&[("a", "1\n")]);
    done.home.ends(Outcome::Completed);
    done.home.begins();
    let question = json!({"question": "Merge it?", "changes_of": "fix the parser"});
    done.home.calls("ask_user", question).unwrap();
    done.home.ends(Outcome::Completed);
    bench.sees_landing(done.worker, UNDECIDED);
    bench.answer("What does it do?");
    bench.sees_landing(done.worker, LandingState::WithBot);
    assert!(done.home.begins().ends_with("What does it do?"));
    done.home.ends(Outcome::Completed);
    bench.sees_landing(done.worker, UNDECIDED);
    assert_eq!(bench.needs(), ["changes"]);

    let text = "Is it tested?".to_owned();
    let discuss = Deed::Discuss(text.clone());
    bench.tries_with(done.worker, discuss).unwrap();
    bench.sees_landing(done.worker, LandingState::WithBot);
    assert_eq!(done.home.begins(), text);
}

#[test]
fn a_bot_can_ask_only_about_changes_that_are_there_to_decide_on() {
    let bench = Bench::new();
    let (home, _worker) = bench.bot_with_worker("Fix the parser");
    let ask = |worker: &str| {
        let question = json!({"question": "Merge it?", "changes_of": worker});
        home.calls("ask_user", question).unwrap_err()
    };
    let early = ask("Fix the parser");
    assert!(early.contains("has not reported yet"), "{early}");
    let unknown = ask("Fix the lexer");
    assert!(unknown.contains("no worker"), "{unknown}");
    assert_eq!(bench.now().items.len(), 0);
}

#[test]
fn nothing_happens_to_changes_the_user_has_not_seen() {
    let bench = Bench::new();
    let done = bench.finished_worker(&[("a", "1\n")]);
    done.home.reads();
    let landing = bench.sees_landing(done.worker, UNDECIDED);
    let old = landing.extent.snapshot;
    write(&done.folder, &[("a", "1\n2\n")]);
    let message = String::from("Fix it");
    let deeds = [
        Deed::Merge {
            seen: old.clone(),
            message: message.clone(),
        },
        Deed::Commit {
            seen: old.clone(),
            message: message.clone(),
        },
        Deed::Propose {
            seen: old.clone(),
            message: message.clone(),
            title: message.clone(),
            text: message,
        },
        Deed::Discard(Loss::default()),
    ];
    for deed in deeds {
        let refused = bench.tries_with(done.worker, deed);
        assert_eq!(refused, Err(Hurdle::Changed.into()));
    }
    // By now mia has looked again.
    let landing = bench.sees_landing_as(done.worker, |landing| landing.extent.added == 2);
    assert_eq!(landing.state, UNDECIDED);
    bench.merges(done.worker, landing.extent.snapshot).unwrap();
    assert_eq!(read(done.project.join("a")), "1\n2\n");
}

#[test]
fn a_conflict_names_the_files_and_the_worker_can_be_sent_back_to_solve_it() {
    let bench = Bench::new();
    let done = bench.finished_worker(&[("README.md", "# Parser\n")]);
    done.home.reads();
    let landing = bench.sees_landing(done.worker, UNDECIDED);
    commit(&done.project, &[("README.md", "# Encoder\n")]);
    let refused = bench.merges(done.worker, landing.extent.snapshot);
    assert_eq!(
        refused,
        Err(Hurdle::Conflicts(vec!["README.md".into()]).into())
    );
    assert_eq!(read(done.project.join("README.md")), "# Encoder\n");
    // Not even a commit was made.
    assert_eq!(git(&done.folder, &["status", "--short"]), "M README.md");

    let send_back = Deed::SendBack("Merge `main` first.".into());
    bench.tries_with(done.worker, send_back).unwrap();
    assert_eq!(bench.needs(), [""; 0]);
    let worker = bench.stage.enter();
    assert_eq!(worker.begins(), "Merge `main` first.");
    let session = bench.now().session(done.worker).unwrap().clone();
    assert_eq!(session.verdict, None);
    assert_eq!(session.landing.unwrap().state, decided(Fate::SentBack));
    git(&done.folder, &["commit", "--quiet", "-am", "Rename"]);
    git(&done.folder, &["merge", "--quiet", "-s", "ours", "main"]);
    worker.reports();

    // The bot hears first that the user has sent it back, and then of the new report.
    let mail = done.home.begins();
    let sent_back = mail.find("changes=\"sent back\"").expect("a word about it");
    assert!(sent_back < mail.find("kind=\"report\"").unwrap(), "{mail}");
    done.home.ends(Outcome::Completed);
    let landing = bench.sees_landing(done.worker, UNDECIDED);
    bench.merges(done.worker, landing.extent.snapshot).unwrap();
    assert_eq!(read(done.project.join("README.md")), "# Parser\n");
}

#[test]
fn what_the_user_has_not_committed_stands_in_the_way_and_stays() {
    let bench = Bench::new();
    let done = bench.finished_worker(&[("README.md", "# Parser\n")]);
    done.home.reads();
    let landing = bench.sees_landing(done.worker, UNDECIDED);
    write(&done.project, &[("README.md", "# Mine\n")]);
    let refused = bench.merges(done.worker, landing.extent.snapshot);
    let in_the_way = Hurdle::InTheWay {
        folder: done.project.canonicalize().unwrap(),
        files: vec!["README.md".into()],
    };
    assert_eq!(refused, Err(in_the_way.into()));
    assert_eq!(read(done.project.join("README.md")), "# Mine\n");

    // Its own commit is made by now, so the changes are others than the user has seen.
    git(&done.project, &["checkout", "--quiet", "README.md"]);
    let is_committed = |landing: &Landing| {
        let head = git(&done.folder, &["rev-parse", "HEAD"]);
        landing.extent.snapshot.head == Some(CommitId(head))
    };
    let landing = bench.sees_landing_as(done.worker, is_committed);
    bench.merges(done.worker, landing.extent.snapshot).unwrap();
    assert_eq!(read(done.project.join("README.md")), "# Parser\n");
}

#[test]
fn changes_that_are_put_off_ask_for_nothing_more() {
    let bench = Bench::new();
    let done = bench.finished_worker(&[("a", "1\n")]);
    done.home.reads();
    bench.sees_landing(done.worker, UNDECIDED);
    bench.tries_with(done.worker, Deed::PutOff).unwrap();
    bench.sees_landing(done.worker, decided(Fate::PutOff));
    assert_eq!(bench.needs(), [""; 0]);
    a_while();
    assert!(done.home.is_left_alone());
    assert!(done.folder.join("a").exists());
    let done_now = json!({"item": 1, "state": "done"});
    done.home.calls("update_item", done_now).unwrap();
}

#[test]
fn changes_are_discarded_with_exactly_what_was_named() {
    let bench = Bench::new();
    let done = bench.finished_worker(&[("a", "1\n")]);
    done.home.reads();
    bench.sees_landing(done.worker, UNDECIDED);
    let loss = bench.engine.loss(done.worker).wait().unwrap();
    assert_eq!(loss.files, [PathBuf::from("a")]);
    bench.tries_with(done.worker, Deed::Discard(loss)).unwrap();
    bench.sees_landing(done.worker, decided(Fate::Discarded));
    assert!(!done.folder.exists());
    assert_eq!(git(&done.project, &["branch"]), "* main");
    assert!(done.home.begins().contains("changes=\"discarded\""));
    let again = bench.tries_with(done.worker, Deed::PutOff);
    assert_eq!(again, Err(Refused::Gone));
}

#[test]
fn nobody_touches_the_changes_of_a_worker_that_is_at_work_or_not_trusted() {
    let bench = Bench::new();
    let (home, worker) = bench.bot_with_worker("Fix the parser");
    let id = bench.worker("Fix the parser");
    let folder = worker.setup.folder.path().to_owned();
    write(&folder, &[("a", "1\n")]);
    let merge = || bench.merges(id, Snapshot::default());
    assert_eq!(merge(), Err(Refused::AtWork));
    worker.ends(Outcome::Completed);
    assert_eq!(merge(), Err(Refused::AtWork));

    // What the user says about them meanwhile just goes to the worker.
    worker.begins();
    let send_back = Deed::SendBack("No tabs, please.".into());
    bench.tries_with(id, send_back).unwrap();
    worker.ends(Outcome::Completed);
    assert_eq!(worker.begins(), "No tabs, please.");
    worker.reports();
    home.reads();
    bench.sees_landing(id, UNDECIDED);
    let project = bench.now().projects[0].id;
    let trusted = false;
    bench.does(ProjectCommand::Trust { project, trusted });
    assert_eq!(merge(), Err(Hurdle::NotTrusted.into()));
}

#[test]
fn what_a_worker_changes_after_its_job_is_looked_at_again() {
    let bench = Bench::new();
    let done = bench.finished_worker(&[("a", "1\n")]);
    done.home.reads();
    bench.sees_landing(done.worker, UNDECIDED);
    bench.say(done.worker, "And b?");
    let worker = bench.stage.enter();
    worker.begins();
    write(&done.folder, &[("b", "1\n2\n")]);
    worker.ends(Outcome::Completed);
    let landing = bench.sees_landing_as(done.worker, |landing| landing.extent.files == 2);
    assert_eq!(landing.state, UNDECIDED);

    // Its program ends with the merge, and it can still be asked for more.
    bench.merges(done.worker, landing.extent.snapshot).unwrap();
    worker.leaves();
    done.home.does();
    wait_until(|| !done.folder.exists());
    commit(&done.project, &[("c", "")]);
    bench.say(done.worker, "And d?");
    let worker = bench.stage.enter();
    worker.begins();
    assert!(done.folder.join("b").exists());
    write(&done.folder, &[("d", "")]);
    worker.ends(Outcome::Completed);
    let landing = bench.sees_landing(done.worker, UNDECIDED);
    assert_eq!(landing.extent.files, 1);
}

#[test]
fn changes_that_the_user_merges_without_mia_are_done_with() {
    let bench = Bench::new();
    let done = bench.finished_worker(&[("a", "1\n")]);
    done.home.reads();
    bench.sees_landing(done.worker, UNDECIDED);
    git(&done.folder, &["add", "."]);
    git(&done.folder, &["commit", "--quiet", "-m", "By hand"]);
    let branch = git(&done.folder, &["branch", "--show-current"]);
    git(&done.project, &["merge", "--quiet", &branch]);
    drop(done.home);
    let bench = bench.restart();
    bench.sees_landing(done.worker, decided(Fate::Merged));
    wait_until(|| !done.folder.exists());
}

#[test]
fn the_changes_of_a_worker_that_was_given_up_need_the_user_too() {
    let bench = Bench::new();
    let (_home, worker) = bench.bot_with_worker("Fix the parser");
    write(worker.setup.folder.path(), &[("a", "1\n")]);
    let id = bench.worker("Fix the parser");
    bench.does(SessionCommand::Stop(id));
    worker.leaves();
    bench.sees_landing(id, LandingState::WithBot);
}

#[test]
fn whoever_follows_a_review_sees_the_worker_at_work() {
    let bench = Bench::new();
    let (_home, worker) = bench.bot_with_worker("Fix the parser");
    let id = bench.worker("Fix the parser");
    let folder = worker.setup.folder.path().to_owned();
    let news = follow(bench.engine.review(id));
    let next = || news.recv_timeout(PATIENCE).unwrap().unwrap();
    let review = next();
    assert_eq!(review.standing, Standing::Nothing);
    assert_eq!(review.changes.files, []);

    write(&folder, &[("README.md", "# Parser\n")]);
    worker.says("Renamed.");
    let review = next();
    let clean = Standing::Clean {
        target_has_moved: false,
    };
    assert_eq!(review.standing, clean);
    let [file] = &review.changes.files[..] else {
        panic!("{review:?}");
    };
    let compared = bench.engine.compare(id, file.clone()).wait().unwrap();
    assert_eq!(compared, "@@ -1 +1 @@\n-# Decoder\n+# Parser\n");
    // Nobody has to decide anything while it is at work.
    assert_eq!(bench.now().session(id).unwrap().landing, None);

    // The target moves on, about which no agent says anything.
    commit(
        &bench.folder.path().join("decoder"),
        &[("README.md", "# Encoder\n")],
    );
    let conflict = Standing::Conflicts(vec!["README.md".into()]);
    assert_eq!(next().standing, conflict);
}

#[test]
fn a_review_ends_with_its_worktree() {
    let bench = Bench::new();
    let done = bench.finished_worker(&[("a", "1\n")]);
    done.home.reads();
    let landing = bench.sees_landing(done.worker, UNDECIDED);
    let news = follow(bench.engine.review(done.worker));
    let next = || news.recv_timeout(PATIENCE).unwrap();
    assert!(next().is_ok());
    bench.merges(done.worker, landing.extent.snapshot).unwrap();
    assert_eq!(next(), Err(Hurdle::Gone.into()));
    bench.does(SessionCommand::Delete(done.worker));
}

#[test]
fn a_helper_reads_what_it_writes_about() {
    let bench = Bench::new();
    let done = bench.finished_worker(&[("README.md", "# Parser\n")]);
    let helper = Helper::CommitMessage;
    let draft = bench.engine.draft_about_changes(done.worker, helper);
    let agent = bench.stage.enter();
    let prompt = agent.begins();
    assert!(prompt.contains("Begin"), "{prompt}");
    assert!(prompt.contains("-# Decoder\n+# Parser"), "{prompt}");
    agent.says("Rename it");
    agent.ends(Outcome::Completed);
    agent.leaves();
    assert_eq!(draft.wait().unwrap().text, "Rename it");
}

/// What `gh` says about the only pull request.
fn pull_request(state: &str, head: &str) -> String {
    json!({
        "number": 12,
        "url": "https://github.com/ashes/decoder/pull/12",
        "baseRefName": "main",
        "state": state,
        "isDraft": false,
        "headRefOid": head,
        "reviewDecision": "",
        "reviewRequests": [],
        "statusCheckRollup": [],
    })
    .to_string()
}

impl Bench {
    /// From now on GitHub knows a pull request in this state, or none yet.
    fn has_pull_request(&self, state: &str, head: &str) {
        let view = pull_request(state, head);
        self.gh(&format!(
            "case \"$1 $2\" in\n\
             'pr list') echo '[]';;\n\
             'pr create') cat > \"$STAGE/body\"; echo https://github.com/ashes/decoder/pull/12;;\n\
             'pr view') echo '{view}'; touch \"$STAGE/viewed\";;\n\
             esac\n"
        ));
    }

    /// The user opens a pull request for the changes. Returns what was pushed.
    fn proposes(&self, done: &Done) -> String {
        let remote = self.folder.path().join("remote");
        git(self.folder.path(), &["init", "--quiet", "--bare", "remote"]);
        let remote = remote.to_str().unwrap();
        git(&done.project, &["remote", "add", "origin", remote]);
        done.home.reads();
        let landing = self.sees_landing(done.worker, UNDECIDED);
        self.has_pull_request("OPEN", "");
        let propose = Deed::Propose {
            seen: landing.extent.snapshot,
            message: "Fix it".into(),
            title: "Fix the parser".into(),
            text: "It parses.".into(),
        };
        self.tries_with(done.worker, propose).unwrap();
        // The engine looks at it right away, and must not see what the test does with it later.
        wait_until(|| self.folder.path().join("viewed").exists());
        git(&done.folder, &["rev-parse", "HEAD"])
    }
}

#[test]
fn changes_are_cleared_away_once_their_pull_request_is_merged() {
    let bench = Bench::new();
    bench.at("2026-10-05T09:00:00Z");
    let done = bench.finished_worker(&[("a", "1\n")]);
    let head = bench.proposes(&done);
    let landing = bench.sees_landing(done.worker, decided(Fate::Proposed));
    let opened = landing.pull_request.unwrap();
    assert_eq!((opened.number, &*opened.base), (12, "main"));
    assert_eq!(read(bench.folder.path().join("body")), "It parses.");
    let branch = git(&done.folder, &["branch", "--show-current"]);
    let remote = bench.folder.path().join("remote");
    assert_eq!(git(&remote, &["rev-parse", &branch]), head);
    let told = done.home.begins();
    assert!(told.contains("changes=\"in a pull request\""), "{told}");
    assert!(told.contains("/pull/12"), "{told}");
    assert_eq!(bench.needs(), [""; 0]);

    // Nobody knows its commits any more, as after a squash merge.
    git(&remote, &["branch", "-D", &branch]);
    git(&done.project, &["fetch", "--quiet", "--prune", "origin"]);
    bench.has_pull_request("MERGED", &head);
    a_while();
    bench.sees_landing(done.worker, decided(Fate::Proposed));
    bench.at("2026-10-05T09:03:00Z");
    bench.sees_landing(done.worker, decided(Fate::Merged));
    wait_until(|| git(&done.project, &["branch"]) == "* main");
    assert!(!done.folder.exists());
    assert!(done.home.reads().contains("changes=\"merged\""));
}

#[test]
fn what_no_pull_request_has_held_stays() {
    let bench = Bench::new();
    bench.at("2026-10-05T09:00:00Z");
    let done = bench.finished_worker(&[("a", "1\n")]);
    let head = bench.proposes(&done);
    write(&done.folder, &[("b", "")]);
    bench.has_pull_request("MERGED", &head);
    bench.at("2026-10-05T09:03:00Z");
    bench.sees_landing(done.worker, LandingState::WithBot);
    assert!(done.folder.join("b").exists());
}

#[test]
fn the_user_is_asked_again_if_a_pull_request_is_closed() {
    let bench = Bench::new();
    bench.at("2026-10-05T09:00:00Z");
    let done = bench.finished_worker(&[("a", "1\n")]);
    let head = bench.proposes(&done);
    bench.has_pull_request("CLOSED", &head);
    bench.at("2026-10-05T09:03:00Z");
    let landing = bench.sees_landing(done.worker, UNDECIDED);
    let closed = landing.pull_request.unwrap().state;
    assert_eq!(closed, PullRequestState::Closed);
}

#[test]
fn a_merge_is_completed_even_if_the_bot_is_deleted_meanwhile() {
    let bench = Bench::new();
    let done = bench.finished_worker(&[("a", "1\n")]);
    done.home.reads();
    let landing = bench.sees_landing(done.worker, UNDECIDED);
    let hook = done.project.join(".git/hooks/pre-commit");
    let waits = r#"touch "$GIT_DIR/began"; until [ -e "$GIT_DIR/go" ]; do sleep 0.01; done"#;
    script::write(&hook, waits);
    let private = git(&done.folder, &["rev-parse", "--absolute-git-dir"]);
    let private = PathBuf::from(private);
    let deed = Deed::Merge {
        seen: landing.extent.snapshot,
        message: "Fix it".into(),
    };
    let worker = done.worker;
    let merged = bench.engine.send(Command::Changes { worker, deed });
    wait_until(|| private.join("began").exists());
    let deleted = bench.tries(SessionCommand::Delete(worker));
    assert_eq!(deleted, Err(Refused::AtWork));
    let bot = bench.now().bots[0].id;
    bench.does(BotCommand::Delete(bot));
    a_while();
    assert!(done.folder.exists());

    fs::write(private.join("go"), "").unwrap();
    merged.wait().unwrap();
    assert_eq!(read(done.project.join("a")), "1\n");
    wait_until(|| !done.folder.exists());
}
