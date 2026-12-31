//! Work that others have to judge before it is joined to the branch of a mission.

use std::{
    fs,
    path::{Path, PathBuf},
};

use mia_domain::*;
use serde_json::{Value, json};

use crate::{
    agent::*,
    bench::*,
    landing::{git, write},
    missions::*,
};

/// What somebody says about work in which they have found this. With nothing it has passed.
fn judgement(item: u32, faults: &[&str]) -> Value {
    let faults: Vec<_> = faults
        .iter()
        .map(|text| json!({"text": text, "file": "codec.rs", "line": 1}))
        .collect();
    json!({
        "item": item,
        "passed": faults.is_empty(),
        "checked": "I ran the tests.",
        "faults": faults,
    })
}

impl Actor {
    /// Says what is wrong with the work on an item, and is gone.
    #[track_caller]
    pub fn judges(self, item: u32, faults: &[&str]) {
        self.calls("judge", judgement(item, faults)).unwrap();
        self.ends(Outcome::Completed);
        self.leaves();
    }

    /// Writes the codec, says that it is done, and is gone.
    #[track_caller]
    fn writes(self, text: &str) {
        write(self.setup.folder.path(), &[("codec.rs", text)]);
        self.finishes(true);
    }
}

impl Led {
    /// Somebody is at work on the codec, which is #2 and has to pass these.
    pub fn has_codec_built(&self, bench: &Bench, judges: &[&str]) -> (Actor, PathBuf) {
        self.plans_judged("Codec", &["codec.rs"], judges);
        self.adds("Codec", "build", Some(2)).unwrap();
        bench.next_member()
    }

    fn plans_judged(&self, title: &str, owns: &[&str], judges: &[&str]) {
        let item = json!({
            "title": title,
            "done_means": "Its tests pass.",
            "owns": owns,
            "judges": judges,
        });
        self.home.calls("add_part", item).unwrap();
    }
}

impl Bench {
    /// The next one who gets work to judge, with what they are told.
    #[track_caller]
    pub fn next_judge(&self) -> (Actor, String) {
        let actor = self.stage.enter();
        let told = actor.begins();
        assert!(told.contains("Judge the work on #"), "{told}");
        (actor, told)
    }

    /// Somebody goes on with work that was sent back, with what they are told.
    #[track_caller]
    fn next_mender(&self) -> (Actor, String) {
        let actor = self.stage.enter();
        let told = actor.begins();
        assert!(told.contains("kind=\"sent_back\""), "{told}");
        (actor, told)
    }

    fn codec_on(&self, led: &Led) -> String {
        let place = format!("{}:codec.rs", led.branch(self));
        git(&led.project, &["show", &place])
    }
}

fn codec_in(folder: &Path) -> String {
    fs::read_to_string(folder.join("codec.rs")).unwrap()
}

#[test]
fn faulty_work_is_sent_back_mended_judged_again_and_only_then_joined() {
    let bench = Bench::new();
    let led = bench.led();
    let (builder, folder) = led.has_codec_built(&bench, &["review"]);
    builder.writes("wrong");

    let (judge, told) = bench.next_judge();
    assert!(
        told.contains("Its tests pass.") && told.contains("> That is all."),
        "{told}"
    );
    assert!(judge.setup.instructions.contains("What you judge"));
    assert!(!judge.setup.instructions.contains("Your report"));
    let place = judge.setup.folder.path().to_owned();
    assert_ne!(place, folder);
    assert_eq!(codec_in(&place), "wrong");
    let shown = git(&place, &["show", "--format=%s", "--name-only"]);
    assert_eq!(shown, "#2 Codec\n\ncodec.rs");
    judge.judges(2, &["It loses a byte."]);

    let (builder, told) = bench.next_mender();
    assert!(
        told.contains("`codec.rs:1`: It loses a byte. (`review`)"),
        "{told}"
    );
    assert_eq!(builder.setup.folder.path(), folder);
    let branch = led.branch(&bench);
    assert_eq!(files(&led.project, &branch), ["README.md"]);
    builder.writes("right");

    let (judge, told) = bench.next_judge();
    assert!(told.contains("It loses a byte."), "{told}");
    assert_eq!(judge.setup.folder.path(), place);
    assert_eq!(codec_in(&place), "right");
    judge.judges(2, &[]);
    bench.sees_done(2);
    assert_eq!(bench.codec_on(&led), "right");

    let mail = led.reads();
    let kinds = ["handed_in", "judgement", "joined"].map(|kind| {
        let kind = format!("kind=\"{kind}\"");
        mail.matches(&kind).count()
    });
    assert_eq!(kinds, [2, 2, 1], "{mail}");
}

#[test]
fn nobody_gets_work_past_its_judges() {
    let bench = Bench::new();
    let led = bench.led();
    led.plans_judged("Table", &["table.rs"], &["review"]);
    let is_refused = |answer: Result<String, String>, why: &str| {
        let answer = answer.unwrap_err();
        assert!(answer.contains(why), "{answer}");
    };
    is_refused(led.passes(2), "others judge the work on #2");
    led.adds("Table", "build", Some(2)).unwrap();
    let (builder, folder) = bench.next_member();
    is_refused(led.passes(2), "others judge the work on #2");
    write(&folder, &[("codec.rs", "")]);
    builder.finishes(true);
    let (judge, _) = bench.next_judge();
    is_refused(led.passes(2), "others judge the work on #2");
    let end = json!({"reached": true});
    is_refused(led.home.calls("end_mission", end), "#2");
    let finish = ItemCommand::Finish(bench.item(2).id);
    assert_eq!(bench.tries(finish), Err(Refused::NotJudged));

    let report = json!({"succeeded": true, "text": "It is good."});
    is_refused(judge.calls("report", report), "`judge`");
    let mut contradiction = judgement(2, &["It loses a byte."]);
    contradiction["passed"] = true.into();
    is_refused(judge.calls("judge", contradiction), "has passed");
    let mut nothing = judgement(2, &[]);
    nothing["passed"] = false.into();
    is_refused(judge.calls("judge", nothing), "`faults`");
    let mut blind = judgement(2, &[]);
    blind["checked"] = "   ".into();
    is_refused(judge.calls("judge", blind), "`checked`");
    is_refused(judge.calls("judge", judgement(2, &["   "])), "`faults`");
    is_refused(judge.calls("judge", judgement(3, &[])), "#3");
    assert_eq!(files(&led.project, &led.branch(&bench)), ["README.md"]);

    judge.calls("judge", judgement(2, &[])).unwrap();
    is_refused(
        judge.calls("judge", judgement(2, &[])),
        "Nothing was judged",
    );
    judge.ends(Outcome::Completed);
    bench.sees_done(2);
}

#[test]
fn whoever_builds_cannot_judge() {
    let bench = Bench::new();
    let led = bench.led();
    let (builder, _) = led.has_codec_built(&bench, &["review"]);
    let report = json!({"succeeded": true, "text": "That is all."});
    builder.calls("report", report).unwrap();
    builder.calls("judge", judgement(2, &[])).unwrap_err();
    assert!(!bench.item(2).is_closed());

    let plan = |judge: &str| {
        let item = json!({"title": "X", "done_means": "Y", "judges": [judge]});
        led.home.calls("add_part", item).unwrap_err()
    };
    assert!(plan("build").contains("build"));
    assert!(plan("paint").contains("paint"));
}

#[test]
fn work_goes_back_with_the_faults_of_all_its_judges_at_once() {
    let bench = Bench::new();
    let led = bench.led();
    let (builder, _) = led.has_codec_built(&bench, &["review", "audit"]);
    builder.writes("wrong");
    let (review, _) = bench.next_judge();
    let (audit, _) = bench.next_judge();
    review.judges(2, &["It loses a byte."]);
    a_while();
    assert!(bench.stage.is_empty(), "one has not said anything yet");
    audit.judges(2, &[]);

    let (builder, told) = bench.next_mender();
    assert_eq!(told.matches("codec.rs:1").count(), 1, "{told}");
    builder.writes("right");
    // Whoever has found nothing wrong has not seen this yet.
    for _ in 0..2 {
        bench.next_judge().0.judges(2, &[]);
    }
    bench.sees_done(2);
    assert_eq!(bench.codec_on(&led), "right");
}

#[test]
fn others_are_asked_in_place_of_a_judge_who_says_nothing_and_in_the_end_the_user() {
    let bench = Bench::new();
    let led = bench.led();
    let (builder, _) = led.has_codec_built(&bench, &["review"]);
    builder.writes("");
    bench.next_judge().0.crashes(Crash::default());
    let (second, _) = bench.next_judge();
    second.ends(Outcome::Completed);
    second.begins();
    second.ends(Outcome::Completed);
    second.leaves();
    bench.sees_mission_as(MissionState::Stopped(Halt::NoJudge));
    assert_eq!(bench.asks_about(), ["NoJudge"]);
    a_while();
    assert!(bench.stage.is_empty());

    bench.does(MissionCommand::Continue(bench.mission().id));
    bench.next_judge().0.judges(2, &[]);
    bench.sees_done(2);
}

#[test]
fn whoever_leads_decides_on_work_that_is_sent_back_again_and_again() {
    let bench = Bench::new();
    let led = bench.led();
    let mut builder = Some(led.has_codec_built(&bench, &["review"]).0);
    for round in 1..=3 {
        builder.take().unwrap().writes(&round.to_string());
        let (judge, _) = bench.next_judge();
        judge.judges(2, &[&format!("{round} is wrong.")]);
        if round < 3 {
            builder = Some(bench.next_mender().0);
        }
    }
    let mail = led.reads();
    assert!(
        mail.contains("kind=\"undecided\"") && mail.contains("3 is wrong."),
        "{mail}"
    );
    a_while();
    assert!(bench.stage.is_empty() && !bench.item(2).is_closed());

    let word = json!({"to": "Codec", "kind": "question", "text": "Write 4."});
    let told = led.home.calls("send_message", word).unwrap();
    assert!(told.contains("hands the work in again"), "{told}");
    let (builder, told) = bench.next_mender();
    assert!(told.contains("Write 4."), "{told}");
    builder.writes("4");
    bench.next_judge().0.judges(2, &[]);
    bench.sees_done(2);
    assert_eq!(bench.codec_on(&led), "4");
}

#[test]
fn a_judgement_holds_only_for_the_files_that_were_judged() {
    let bench = Bench::new();
    let led = bench.led();
    let (builder, folder) = led.has_codec_built(&bench, &["review"]);
    builder.writes("right");
    let (judge, _) = bench.next_judge();
    write(&folder, &[("codec.rs", "something else")]);
    judge.judges(2, &[]);

    let (judge, _) = bench.next_judge();
    assert_eq!(codec_in(judge.setup.folder.path()), "something else");
    assert_eq!(files(&led.project, &led.branch(&bench)), ["README.md"]);
    judge.judges(2, &[]);
    bench.sees_done(2);
    assert_eq!(bench.codec_on(&led), "something else");
}

#[test]
fn the_user_can_send_work_back_while_others_judge_it() {
    let bench = Bench::new();
    let led = bench.led();
    let (builder, _) = led.has_codec_built(&bench, &["review"]);
    builder.writes("old");
    let (judge, _) = bench.next_judge();
    bench.does(Command::Changes {
        worker: bench.worker("Codec"),
        deed: Deed::SendBack("Write it anew.".into()),
    });
    let builder = bench.stage.enter();
    assert_eq!(builder.begins(), "Write it anew.");
    let refused = judge.calls("judge", judgement(2, &[])).unwrap_err();
    assert!(refused.contains("Nothing was judged"), "{refused}");
    judge.ends(Outcome::Interrupted);
    judge.leaves();
    a_while();
    assert!(!bench.item(2).is_closed());

    builder.writes("new");
    let (judge, _) = bench.next_judge();
    assert_eq!(codec_in(judge.setup.folder.path()), "new");
    judge.judges(2, &[]);
    bench.sees_done(2);
    assert_eq!(bench.codec_on(&led), "new");
}

#[test]
fn an_item_stays_open_if_whoever_has_worked_on_it_is_deleted() {
    let bench = Bench::new();
    let led = bench.led();
    let (builder, _) = led.has_codec_built(&bench, &["review"]);
    builder.writes("");
    let (judge, _) = bench.next_judge();
    bench.does(SessionCommand::Delete(bench.worker("Codec")));
    judge.calls("judge", judgement(2, &[])).unwrap_err();
    judge.ends(Outcome::Interrupted);
    let told = led.reads();
    assert!(told.contains("Nobody is at work"), "{told}");
    assert!(!bench.item(2).is_closed());
    led.adds("Other", "build", Some(2)).unwrap();
}

#[test]
fn what_was_judged_is_joined_also_if_mia_ends_before_that() {
    let bench = Bench::new();
    let led = bench.led();
    let (builder, _) = led.has_codec_built(&bench, &["review"]);
    builder.writes("right");
    let (judge, _) = bench.next_judge();
    // Nothing can be joined as long as the builder is at something.
    bench.say(bench.worker("Codec"), "What is it about?");
    let builder = bench.stage.enter();
    builder.begins();
    judge.calls("judge", judgement(2, &[])).unwrap();
    a_while();
    assert!(!bench.item(2).is_closed());

    let later = bench.after_power_cut();
    later.sees_done(2);
    assert_eq!(later.codec_on(&led), "right");
}

#[test]
fn one_judge_looks_at_the_work_of_several_and_others_joined_meanwhile_change_nothing() {
    let bench = Bench::new();
    let led = bench.led();
    let builders: Vec<_> = [(2, "Codec", "codec.rs"), (3, "Tests", "tests.rs")]
        .into_iter()
        .map(|(item, name, file)| {
            led.plans_judged(name, &[file], &["review"]);
            led.adds(name, "build", Some(item)).unwrap();
            (bench.next_member(), file)
        })
        .collect();
    for ((builder, folder), file) in builders {
        write(&folder, &[(file, "")]);
        builder.finishes(true);
    }
    for _ in 0..2 {
        let (judge, told) = bench.next_judge();
        a_while();
        assert!(bench.stage.is_empty(), "the others are at rest");
        let item = if told.contains("item=\"#2\"") { 2 } else { 3 };
        judge.judges(item, &[]);
        bench.sees_done(item);
    }
    let mission = bench.mission();
    let judges = mission.members.iter().filter(|it| it.duty == Duty::Review);
    assert_eq!(judges.count(), 1);
    for item in [2, 3] {
        let rounds = bench.item(item).part.unwrap().gate.rounds().len();
        assert_eq!(rounds, 1);
    }
    let all = ["README.md", "codec.rs", "tests.rs"];
    assert_eq!(files(&led.project, &led.branch(&bench)), all);
}

#[test]
fn work_that_conflicts_with_what_was_joined_goes_back_before_anybody_judges_it() {
    let bench = Bench::new();
    let led = bench.led();
    let (one, _) = led.has_codec_built(&bench, &["review"]);
    led.plans("Other codec", &[2], &["codec.rs"]);
    let item = json!({"title": "Table", "done_means": "It fits.", "judges": ["review"]});
    led.home.calls("add_part", item).unwrap();
    led.adds("Table", "build", Some(4)).unwrap();
    let (two, _) = bench.next_member();
    one.writes("one");
    bench.next_judge().0.judges(2, &[]);
    bench.sees_done(2);
    two.writes("two");

    let (_, told) = bench.next_mender();
    assert!(told.contains("- codec.rs"), "{told}");
    let gate = bench.item(4).part.unwrap().gate;
    assert!(gate.rounds().last().unwrap().judges().is_empty());
}

#[test]
fn mia_itself_finds_somebody_in_place_of_a_judge_that_is_stopped() {
    let bench = Bench::new();
    let led = bench.led();
    let (builder, _) = led.has_codec_built(&bench, &["review"]);
    builder.writes("");
    let (judge, _) = bench.next_judge();
    let again = json!({"member": "review", "task": "Look again"});
    let refused = led.home.calls("replace_member", again).unwrap_err();
    assert!(refused.contains("judges something for Mia"), "{refused}");
    // Whoever is stopped is replaced by mia itself.
    let stop = json!({"worker": "review"});
    led.home.calls("stop_worker", stop).unwrap();
    judge.leaves();
    bench.next_judge().0.judges(2, &[]);
    bench.sees_done(2);
}

#[test]
fn a_judge_runs_on_another_agent_and_falls_back_when_none_can() {
    let bench = Bench::new();
    let led = bench.led();
    let (builder, _) = led.has_codec_built(&bench, &["review"]);
    assert_eq!(builder.agent, SCRIPTED);
    builder.writes("first");
    let (judge, _) = bench.next_judge();
    assert_eq!(judge.agent, OTHER);
    let first_judge = bench.mission().members.last().unwrap().clone();
    assert_eq!(first_judge.appointment.shares, None);
    judge.judges(2, &[]);
    bench.sees_done(2);

    bench.does(SessionCommand::Delete(first_judge.session));
    let team = Team {
        id: new_id(),
        name: "Fallback".into(),
        rows: vec![TeamRow {
            duty: Duty::Review,
            entries: vec![Who::Agent(agent_of("gone")).into(), Who::AsTheBot.into()],
            elsewhere: true,
        }],
    };
    bench.does(MissionCommand::SetTeam(bench.mission().id, team));
    led.plans_judged("More", &["more.rs"], &["review"]);
    led.adds("More", "build", Some(3)).unwrap();
    let (builder, folder) = bench.next_member();
    write(&folder, &[("more.rs", "second")]);
    builder.finishes(true);
    let (judge, _) = bench.next_judge();
    assert_eq!(judge.agent, SCRIPTED);
    let fallback = bench.mission().members.last().unwrap().clone();
    assert_eq!(fallback.appointment.shares, Some(InCommon::AgentAndModel));
    judge.judges(3, &[]);
    bench.sees_done(3);
}

#[test]
fn a_fresh_member_that_takes_over_hears_what_judges_found_wrong() {
    let bench = Bench::new();
    let led = bench.led();
    let mut builder = Some(led.has_codec_built(&bench, &["review"]).0);
    for round in 1..=3 {
        builder.take().unwrap().writes(&round.to_string());
        bench
            .next_judge()
            .0
            .judges(2, &[&format!("{round} is wrong.")]);
        if round < 3 {
            builder = Some(bench.next_mender().0);
        }
    }
    let _ = led.reads();
    let replace = json!({"member": "Codec", "task": "Mend it properly."});
    led.home.calls("replace_member", replace).unwrap();
    let (fresh, _) = bench.next_member_told("`codec.rs:1`: 3 is wrong.");
    fresh.writes("right");
    bench.next_judge().0.judges(2, &[]);
    bench.sees_done(2);
    assert_eq!(bench.codec_on(&led), "right");
}

#[test]
fn both_builder_and_judge_worktrees_stay_held_while_work_is_placed_before_the_judge() {
    let bench = Bench::new();
    let led = bench.led();
    let (builder, _) = led.has_codec_built(&bench, &["review"]);
    let builder_id = bench.worker("Codec");
    builder.writes("wrong");

    let (judge, _) = bench.next_judge();
    let judge_id = bench.worker("review");
    judge.judges(2, &["It loses a byte."]);

    let (builder, _) = bench.next_mender();
    let filter = bench.folder.path().join("pause-smudge");
    let stage = bench.folder.path().display();
    crate::script::write(
        &filter,
        &format!(
            "trap '' TERM\n\
             touch \"{stage}/staging\"\n\
             until [ -e \"{stage}/staged\" ]; do sleep 0.01; done\n\
             exec cat"
        ),
    );
    fs::create_dir_all(led.project.join(".git/info")).unwrap();
    fs::write(
        led.project.join(".git/info/attributes"),
        "codec.rs filter=pause\n",
    )
    .unwrap();
    git(
        &led.project,
        &["config", "filter.pause.smudge", filter.to_str().unwrap()],
    );

    builder.writes("right");
    wait_until(|| bench.folder.path().join("staging").exists());

    assert_eq!(
        bench.tries(SessionCommand::Delete(builder_id)),
        Err(Refused::AtWork)
    );
    assert_eq!(
        bench.tries(SessionCommand::Delete(judge_id)),
        Err(Refused::AtWork)
    );
    let busy = led
        .home
        .calls(
            "send_message",
            json!({"to": "Codec", "kind": "question", "text": "Wait."}),
        )
        .unwrap_err();
    assert!(busy.contains("at work in the worktree"), "{busy}");

    fs::write(bench.folder.path().join("staged"), "").unwrap();
    let (judge, _) = bench.next_judge();
    assert_eq!(codec_in(judge.setup.folder.path()), "right");
    judge.judges(2, &[]);
    bench.sees_done(2);
    assert_eq!(bench.codec_on(&led), "right");
}
