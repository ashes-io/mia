//! Landing what a mission has done: one decision on the branch, line comments that go back to each
//! builder or to the lead and are judged again, helper drafts from goal, items and judgements, and
//! worktrees and branches that go when nothing in them would be lost.

use std::path::Path;

use mia_domain::*;
use mia_models::Helper;
use serde_json::json;

use crate::{
    agent::*,
    bench::*,
    landing::{git, write},
    proposals::as_proposed,
};

fn branches(project: &Path) -> Vec<String> {
    let raw = git(
        project,
        &["for-each-ref", "--format=%(refname:short)", "refs/heads"],
    );
    let mut list: Vec<String> = raw.lines().map(Into::into).collect();
    list.sort();
    list
}

fn passes(judge: Actor, item: u32, checked: &str) {
    judge
        .calls(
            "judge",
            json!({"item": item, "passed": true, "checked": checked}),
        )
        .unwrap();
    judge.ends(Outcome::Completed);
    judge.leaves();
}

#[test]
fn comments_on_files_go_back_to_each_builder_or_to_the_lead_and_what_changes_is_judged_again() {
    let bench = Bench::new();
    let led = bench.led();
    // Both parts have a review gate, without owning paths up front: mia remembers what each joined.
    for (item, name, file, body) in [
        (2, "Codec", "codec.rs", "v1"),
        (3, "Docs", "manual.md", "m1"),
    ] {
        led.home
            .calls(
                "add_part",
                json!({"title": name, "done_means": "Passes.", "judges": ["review"]}),
            )
            .unwrap();
        led.adds(name, "build", Some(item)).unwrap();
        let (builder, folder) = bench.next_member();
        write(&folder, &[(file, body)]);
        builder.finishes(true);
        let reviewer = bench.stage.enter();
        reviewer.begins();
        passes(reviewer, item, &format!("Checked {file}."));
        bench.sees_done(item);
    }

    // One builder is deleted before the user looks at the mission's changes, and an untracked
    // file in the checkout blocks automatic merge so the user reviews the branch directly.
    let docs_id = bench.worker("Docs");
    bench.does(SessionCommand::Delete(docs_id));
    write(&led.project, &[("codec.rs", "wip")]);

    led.reads();
    led.home
        .calls("end_mission", json!({"reached": true}))
        .unwrap();
    bench.sees_mission_as(MissionState::Over(Ending::Reached));
    let home = bench.renewed(led.home);
    let workbench = bench.sees(|it| it.sessions.iter().any(Session::is_undecided));
    let landing_session = workbench
        .sessions
        .iter()
        .find(|it| it.is_undecided())
        .unwrap()
        .clone();
    assert_eq!(
        workbench.landed_mission(landing_session.id).map(|m| m.id),
        Some(workbench.missions[0].id)
    );

    // The user comments on both files: `codec.rs` goes straight back to `Codec`, while `manual.md`
    // goes to the lead because `Docs` is gone.
    bench.does(Command::Changes {
        worker: landing_session.id,
        deed: Deed::Revise(vec![
            FileNote {
                file: "codec.rs".into(),
                text: "Return v2 in codec.rs.".into(),
            },
            FileNote {
                file: "manual.md".into(),
                text: "Mention v2 in manual.md.".into(),
            },
        ]),
    });
    home.leaves();
    bench.sees_mission_as(MissionState::AtWork);
    assert!(!bench.item(2).is_closed() && !bench.item(3).is_closed());

    // Both `Codec` (in a fresh worktree on top of the mission's branch) and the renewed `Home`
    // lead wake up.
    let first = bench.stage.enter();
    let second = bench.stage.enter();
    let (codec, lead_home) = if first.setup.instructions.contains("You are Codec") {
        (first, second)
    } else {
        (second, first)
    };
    let codec_told = codec.begins();
    assert!(
        codec_told.contains("Return v2 in codec.rs."),
        "{codec_told}"
    );
    // Its fresh worktree already has `manual.md` from the mission's branch.
    assert!(codec.setup.folder.path().join("manual.md").exists());
    write(codec.setup.folder.path(), &[("codec.rs", "v2")]);
    codec.finishes(true);

    let lead_told = lead_home.begins();
    assert!(
        lead_told.contains("Mention v2 in manual.md.") && lead_told.contains("#3"),
        "{lead_told}"
    );
    lead_home
        .calls(
            "add_member",
            json!({"name": "DocsAgain", "duty": "build", "task": "Update manual.md", "item": 3}),
        )
        .unwrap();

    // `Codec`'s mended work has to pass `review` again before it is joined, while `DocsAgain`
    // begins on #3.
    let one = bench.stage.enter();
    let two = bench.stage.enter();
    let (reviewer, docs_again) = if one.setup.instructions.contains("What you judge") {
        (one, two)
    } else {
        (two, one)
    };
    reviewer.begins();
    passes(reviewer, 2, "Checked codec.rs v2.");
    bench.sees_done(2);

    docs_again.begins();
    write(docs_again.setup.folder.path(), &[("manual.md", "m2")]);
    docs_again.finishes(true);

    // `DocsAgain`'s work also passes `review` before joining.
    let reviewer = bench.stage.enter();
    reviewer.begins();
    passes(reviewer, 3, "Checked manual.md m2.");
    bench.sees_done(3);

    // The lead hears that everything is joined and ends the mission again.
    lead_home.ends(Outcome::Completed);
    let _mail = lead_home.begins();
    lead_home
        .calls("end_mission", json!({"reached": true}))
        .unwrap();
    let _home = bench.renewed(lead_home);
    let workbench = bench.sees(|it| it.sessions.iter().any(Session::is_undecided));
    let again = workbench
        .sessions
        .iter()
        .find(|it| it.is_undecided())
        .unwrap();
    assert_eq!(
        again.id, landing_session.id,
        "reuses the mission's landing session"
    );

    std::fs::remove_file(led.project.join("codec.rs")).unwrap();
    let seen = again.landing.as_ref().unwrap().extent.snapshot.clone();
    bench.does(Command::Changes {
        worker: again.id,
        deed: Deed::Merge {
            seen,
            message: "Fast decoder v2".into(),
        },
    });
    assert_eq!(git(&led.project, &["show", "main:codec.rs"]), "v2");
    assert_eq!(git(&led.project, &["show", "main:manual.md"]), "m2");
}

#[test]
fn a_helper_drafts_the_merge_and_pull_request_from_goal_items_brief_and_judgements() {
    let bench = Bench::new();
    let space = bench.joins(bench.bot("Ada"), bench.repository("decoder"));
    let home = bench.busy_in(space);
    home.calls(
        "create_item",
        json!({"title": "Fast decoder", "done_means": "Under 5 ms."}),
    )
    .unwrap();
    home.calls(
        "begin_mission",
        json!({
            "item": 1,
            "formation": "teamwork",
            "requirements": [{"text": "Under 5 ms.", "check": "`bench`"}],
            "off_limits": ["The licence"],
        }),
    )
    .unwrap();
    bench.does(as_proposed(&bench.now().proposals[0]));
    let (lead, _) = bench.next_lead();
    let home = bench.renewed(home);
    lead.calls(
        "add_milestone",
        json!({"title": "Table", "done_means": "Table works."}),
    )
    .unwrap();
    lead.calls(
        "add_part",
        json!({"title": "Lookup table", "done_means": "Builds.", "owns": ["table.rs"]}),
    )
    .unwrap();
    lead.calls(
        "add_part",
        json!({"title": "Fuzz harness", "done_means": "Fuzzes."}),
    )
    .unwrap();
    lead.calls("update_item", json!({"item": 4, "state": "canceled"}))
        .unwrap();
    lead.calls(
        "add_member",
        json!({"name": "Table", "duty": "build", "task": "Write table.rs", "item": 3}),
    )
    .unwrap();
    let (builder, folder) = bench.next_member();
    write(&folder, &[("table.rs", "pub const TABLE: u8 = 1;\n")]);
    builder.finishes(true);
    let reviewer = bench.stage.enter();
    reviewer.begins();
    passes(reviewer, 3, "Ran `cargo test table`, 8 passed.");
    bench.sees_done(3);

    lead.calls(
        "report",
        json!({"succeeded": true, "text": "Table is ready."}),
    )
    .unwrap();
    lead.ends(Outcome::Completed);
    lead.leaves();
    for _ in 0..3 {
        let judge = bench.stage.enter();
        judge.begins();
        passes(judge, 2, "Checked milestone diff.");
    }
    bench.sees_done(2);

    write(&bench.folder.path().join("decoder"), &[("table.rs", "wip")]);
    let auditor = bench.stage.enter();
    auditor.begins();
    auditor
        .calls(
            "judge",
            json!({
                "item": 1,
                "passed": true,
                "checked": "Ran full benchmark.",
                "requirements": [{"number": 1, "met": true, "how": "`bench` measured 3.8 ms."}],
            }),
        )
        .unwrap();
    auditor.ends(Outcome::Completed);
    auditor.leaves();

    // The bot is renewed once the mission is over, hears that the goal is reached, and ends its turn.
    home.leaves();
    let home = bench.stage.enter();
    home.begins();
    home.ends(Outcome::Completed);
    let workbench = bench.sees(|it| it.sessions.iter().any(Session::is_undecided));
    let landing_id = workbench
        .sessions
        .iter()
        .find(|it| it.is_undecided())
        .unwrap()
        .id;

    let draft = bench
        .engine
        .draft_about_changes(landing_id, Helper::PullRequest);
    let writer = bench.stage.enter();
    let prompt = writer.begins();
    for expected in [
        "Fast decoder",
        "Under 5 ms.",
        "`bench` measured 3.8 ms.",
        "Lookup table",
        "Ran `cargo test table`, 8 passed.",
        "Fuzz harness",
        "+pub const TABLE: u8 = 1;",
    ] {
        assert!(
            prompt.contains(expected),
            "missing {expected:?} in:\n{prompt}"
        );
    }
    writer.says("Fast decoder\n\nAdds the lookup table and meets the 5 ms target.");
    writer.ends(Outcome::Completed);
    writer.leaves();
    let written = draft.wait().unwrap();
    assert!(written.text.starts_with("Fast decoder"));
}

#[test]
fn member_worktrees_and_branches_go_when_nothing_is_lost_and_the_missions_after_landing() {
    let bench = Bench::new();
    let led = bench.led();
    // 1. An explorer whose worktree & branch must go as soon as its job ends.
    led.adds("Scout", "explore", None).unwrap();
    let (scout, scout_folder) = bench.next_member();
    write(&scout_folder, &[("scratch.txt", "notes")]);
    scout.finishes(true);

    // 2. A builder that changes nothing: its worktree & branch must also go while the mission runs!
    led.home
        .calls(
            "add_part",
            json!({"title": "Idle", "done_means": "Nothing needed."}),
        )
        .unwrap();
    led.adds("Idle", "build", Some(2)).unwrap();
    let (idle, idle_folder) = bench.next_member();
    idle.finishes(true);

    // 3. A builder whose work passes a judge and is joined.
    led.home
        .calls(
            "add_part",
            json!({"title": "Codec", "done_means": "Works.", "judges": ["review"]}),
        )
        .unwrap();
    led.adds("Codec", "build", Some(3)).unwrap();
    let (codec, codec_folder) = bench.next_member();
    write(&codec_folder, &[("codec.rs", "pub fn decode() {}\n")]);
    codec.finishes(true);
    let reviewer = bench.stage.enter();
    reviewer.begins();
    let judge_folder = reviewer.setup.folder.path().to_owned();
    passes(reviewer, 3, "Checked codec.rs.");
    bench.sees_done(3);

    // Before the mission ends, Scout, Idle, and Codec worktrees & branches are already gone;
    // only the judge's worktree is kept while the mission runs.
    eventually(|| !scout_folder.exists() && !idle_folder.exists() && !codec_folder.exists());
    assert!(judge_folder.exists());

    write(&led.project, &[("codec.rs", "wip")]);
    led.reads();
    led.home
        .calls("update_item", json!({"item": 2, "state": "done"}))
        .unwrap();
    led.home
        .calls("end_mission", json!({"reached": true}))
        .unwrap();
    let _home = bench.renewed(led.home);
    let workbench = bench.sees(|it| it.sessions.iter().any(Session::is_undecided));
    let mission = &workbench.missions[0];
    let landing_session = workbench
        .sessions
        .iter()
        .find(|it| it.is_undecided())
        .unwrap();

    // Once the mission is over, the judge's worktree & branch go too; only `main` and the
    // mission's own branch remain while waiting for the user to land it.
    eventually(|| !judge_folder.exists());
    let mut expected_branches = vec!["main".to_owned(), mission.worktree.branch.clone()];
    expected_branches.sort();
    eventually(|| branches(&led.project) == expected_branches);
    assert!(mission.worktree.path.exists());

    // After landing (merge), the mission's worktree and branch are removed too.
    std::fs::remove_file(led.project.join("codec.rs")).unwrap();
    let seen = landing_session
        .landing
        .as_ref()
        .unwrap()
        .extent
        .snapshot
        .clone();
    let mission_folder = mission.worktree.path.clone();
    bench.does(Command::Changes {
        worker: landing_session.id,
        deed: Deed::Merge {
            seen,
            message: "Fast decoder".into(),
        },
    });
    eventually(|| !mission_folder.exists() && branches(&led.project) == ["main"]);
}
