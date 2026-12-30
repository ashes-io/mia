//! The changes of workers, and what the user does with them.

use gpui_kit::TestAppContext;
use mia_domain::*;
use mia_ui::*;

use crate::{
    sample::{self, ago, id},
    user::User,
};

const WORKER: u128 = 12;

/// Celia's worker on item 12 is done, and has left these changes for the user to decide on.
fn landed(verdict: Verdict) -> Workbench {
    let mut workbench = sample::workbench(Language::EN);
    let mut sessions = workbench.sessions.iter_mut();
    let worker = sessions.find(|it| it.id == id(WORKER)).unwrap();
    let extent = Extent {
        files: 3,
        added: 40,
        removed: 7,
        snapshot: snapshot(),
    };
    sample::changes::leave(worker, extent);
    worker.verdict = Some(verdict);
    workbench
}

fn snapshot() -> Snapshot {
    Snapshot {
        head: Some(CommitId("2".into())),
        tree: "3".into(),
    }
}

/// The bot of the worker asks for nothing by itself.
fn unasked(mut workbench: Workbench) -> Workbench {
    let item = workbench.items.iter_mut().find(|item| item.id == id(12));
    item.unwrap().proceed(ago(4)).unwrap();
    workbench
}

fn merge() -> Command {
    Command::Changes {
        worker: id(WORKER),
        deed: Deed::Merge {
            seen: snapshot(),
            message: "Fix the stream decoder".into(),
        },
    }
}

#[gpui_kit::test]
async fn changes_are_merged_from_the_card_that_asks_about_them(cx: &mut TestAppContext) {
    let workbench = unasked(landed(Verdict::Succeeded));
    let mut user = User::of(workbench, cx).await;
    assert!(user.sees("Waits for you, Two things need you"));
    let question = "The work is done. What becomes of the changes?";
    assert!(user.sees(question));
    assert!(user.sees("3 files  ·  +40 −7"));
    user.click("Merge into main");
    assert_eq!(user.asked(), [merge()]);
    user.click("Not yet");
    let put_off = Command::Changes {
        worker: id(WORKER),
        deed: Deed::PutOff,
    };
    assert_eq!(user.asked()[1], put_off);
}

#[gpui_kit::test]
async fn changes_are_decided_on_beside_the_work_of_their_item(cx: &mut TestAppContext) {
    let mut workbench = unasked(landed(Verdict::Succeeded));
    let mut user = User::of(workbench.clone(), cx).await;
    user.resize(1400., 1600.);
    user.open("stream decoder");
    user.click("Items");
    let worker = "Fix the stream decoder, shop-web  ·  Done  ·  ";
    assert!(user.sees(&format!("{worker}Changes wait for you, 12 min")));
    user.click_in("item", "Merge into main");
    assert_eq!(user.asked(), [merge()]);

    let mut sessions = workbench.sessions.iter_mut();
    let landing = &mut sessions.find(|it| it.id == id(WORKER)).unwrap().landing;
    landing.as_mut().unwrap().state = LandingState::Decided(Fate::Merged);
    user.show(Ok(workbench));
    assert!(!user.sees("The work is done. What becomes of the changes?"));
    assert!(user.sees(&format!("{worker}Merged, 12 min")));
}

#[gpui_kit::test]
async fn work_that_was_not_finished_is_said_to_be(cx: &mut TestAppContext) {
    let workbench = unasked(landed(Verdict::Missing(NoReport::ProgramEnded)));
    let mut user = User::of(workbench, cx).await;
    assert!(user.sees("The work ended before it was done. What becomes of the changes?"));
}

#[gpui_kit::test]
async fn a_question_about_an_item_comes_with_the_changes_of_its_workers(cx: &mut TestAppContext) {
    let mut user = User::of(landed(Verdict::Succeeded), cx).await;
    assert!(user.sees("Waits for you, Two things need you"));
    assert!(user.sees("All tests pass. Merge into main now?"));
    assert!(user.sees("Fix the stream decoder  ·  3 files  ·  +40 −7"));
    user.click("Merge into main");
    assert_eq!(user.asked(), [merge()]);
}

#[gpui_kit::test]
async fn a_bot_that_asks_about_changes_can_also_be_answered_in_words(cx: &mut TestAppContext) {
    let mut workbench = unasked(landed(Verdict::Succeeded));
    let question = Decision {
        question: "I would merge it. You too?".into(),
        answers: Vec::new(),
        several: false,
        changes_of: Some(id(WORKER)),
    };
    let item = workbench.items.iter_mut().find(|item| item.id == id(12));
    item.unwrap().ask(question, ago(3)).unwrap();
    let mut user = User::of(workbench, cx).await;
    assert!(user.sees("I would merge it. You too?") && user.sees("Merge into main"));
    user.click("In your own words");
    user.type_in("Is it fast enough?");
    user.press("enter");
    let answer = ItemCommand::Answer {
        item: id(12),
        words: "Is it fast enough?".into(),
    };
    assert_eq!(user.asked(), [answer.into()]);
}

#[gpui_kit::test]
async fn what_keeps_changes_from_being_merged_is_named(cx: &mut TestAppContext) {
    let mut user = User::of(landed(Verdict::Succeeded), cx).await;
    let files = |names: &[&str]| {
        names
            .iter()
            .map(|name| format!("src/{name}").into())
            .collect()
    };
    for (hurdle, words) in [
        (
            Hurdle::Conflicts(files(&["a.rs", "b.rs", "c.rs", "d.rs", "e.rs"])),
            "both sides have changed a.rs, b.rs, c.rs and 2 more",
        ),
        (
            Hurdle::InTheWay {
                folder: "/work/shop-web".into(),
                files: files(&["a.rs"]),
            },
            "your own changes to a.rs in shop-web are not committed",
        ),
        (
            Hurdle::Changed,
            "the changes are others by now, so look at them once more",
        ),
    ] {
        user.backstage.refuses.replace(Some(hurdle.into()));
        user.open("Waits for you");
        user.click("Merge into main");
        assert!(user.sees(&format!("That was not done: {words}")));
    }
}

const LANDING: u128 = 499;

fn landed_mission() -> Workbench {
    let mut workbench = sample::mission(Language::EN, Formation::Teamwork);
    // Clear existing sample needs so our landed mission card is front and center.
    for item in &mut workbench.items {
        if matches!(item.state(), ItemState::NeedsYou(_)) {
            let _ = item.proceed(ago(1));
        }
    }
    let space = sample::in_shop();
    let worktree = workbench.missions[0].worktree.clone();
    for session in &mut workbench.sessions {
        if workbench.missions[0].member(session.id).is_some() {
            session.state = SessionState::Idle(Some(Outcome::Completed));
            session.verdict = Some(Verdict::Succeeded);
            session.worktree = None;
        }
    }
    // Make `JUDGE` (403) run on codex so it is distinct from `PRICES` (402, claude) and shares
    // `codex` with `FIELD` (401, codex)!
    for session in &mut workbench.sessions {
        if session.id == id(sample::JUDGE) {
            session.agent = sample::agent("codex", "o4-mini", "high");
        }
    }
    let auditor_id = id(407);
    let mut auditor = sample::session(
        407,
        Role::Worker {
            space,
            item: Some(id(sample::COUPONS)),
            parent: None,
        },
        "Auditor",
        SessionState::Idle(Some(Outcome::Completed)),
        2,
    );
    auditor.agent = sample::agent("agy", "gemini neon", "high");
    auditor.verdict = Some(Verdict::Succeeded);
    workbench.sessions.push(auditor);

    // Goal #40 has Audit round with brief requirement finding.
    let mut goal_gate = Gate::new([Duty::Audit]);
    goal_gate.hand_in(id(sample::LEAD), "All milestones complete.".into(), ago(3));
    goal_gate.identify(HandedIn {
        commit: CommitId("c9".into()),
        tree: "t9".into(),
    });
    goal_gate.ask(auditor_id, Duty::Audit).unwrap();
    goal_gate
        .judge(
            auditor_id,
            Judgement {
                checked: "Ran checkout benchmark suite.".into(),
                faults: Vec::new(),
                requirements: vec![Finding {
                    is_met: true,
                    how: "`npm run bench` measured 84 ms.".into(),
                }],
                at: ago(2),
            },
        )
        .unwrap();
    let goal = workbench
        .items
        .iter_mut()
        .find(|it| it.id == id(sample::COUPONS))
        .unwrap();
    goal.part = Some(Part::whole(
        id(sample::COUPONS),
        Scope::Goal,
        Vec::new(),
        goal_gate,
    ));

    // #42 built by Prices (claude), reviewed by Judge (codex): distinct agents.
    let mut gate_42 = Gate::new([Duty::Review]);
    gate_42.hand_in(id(sample::PRICES), "Prices ready.".into(), ago(8));
    gate_42.identify(HandedIn {
        commit: CommitId("c1".into()),
        tree: "t1".into(),
    });
    gate_42.ask(id(sample::JUDGE), Duty::Review).unwrap();
    gate_42
        .judge(
            id(sample::JUDGE),
            Judgement {
                checked: "Ran price unit tests, 14 passed.".into(),
                faults: Vec::new(),
                requirements: Vec::new(),
                at: ago(7),
            },
        )
        .unwrap();
    gate_42.begin_anew();
    let item_42 = workbench
        .items
        .iter_mut()
        .find(|it| it.id == id(42))
        .unwrap();
    if let Some(part) = &mut item_42.part {
        part.gate = gate_42;
        part.note_joined(id(sample::PRICES), vec!["crates/decoder/src/lib.rs".into()]);
    }
    item_42.finish(0, ago(6)).unwrap();

    // #43 built by Field (codex), reviewed by Judge (codex): SAME AGENT!
    let mut gate_43 = Gate::new([Duty::Review]);
    gate_43.hand_in(id(sample::FIELD), "Field ready.".into(), ago(6));
    gate_43.identify(HandedIn {
        commit: CommitId("c2".into()),
        tree: "t2".into(),
    });
    gate_43.ask(id(sample::JUDGE), Duty::Review).unwrap();
    gate_43
        .judge(
            id(sample::JUDGE),
            Judgement {
                checked: "Checked keyboard focus and validation.".into(),
                faults: Vec::new(),
                requirements: Vec::new(),
                at: ago(5),
            },
        )
        .unwrap();
    gate_43.begin_anew();
    let item_43 = workbench
        .items
        .iter_mut()
        .find(|it| it.id == id(43))
        .unwrap();
    if let Some(part) = &mut item_43.part {
        part.gate = gate_43;
        part.note_joined(id(sample::FIELD), vec!["README.md".into()]);
    }
    item_43.finish(0, ago(4)).unwrap();

    // #44 canceled during mission -> Put off.
    let item_44 = workbench
        .items
        .iter_mut()
        .find(|it| it.id == id(44))
        .unwrap();
    item_44.reopen(ago(12));
    item_44.cancel(0, ago(10)).unwrap();

    // #45 still open when mission ended -> Stayed open (`left_open = true`).
    let item_45 = workbench
        .items
        .iter_mut()
        .find(|it| it.id == id(45))
        .unwrap();
    if let Some(part) = &mut item_45.part {
        part.left_open = true;
    }
    item_45.cancel(0, ago(1)).unwrap();

    let mut landing_worker = sample::session(
        LANDING,
        Role::Worker {
            space,
            item: Some(id(sample::COUPONS)),
            parent: None,
        },
        "Coupons at the checkout",
        SessionState::Stopped { interrupted: false },
        1,
    );
    landing_worker.project = space.project;
    landing_worker.verdict = Some(Verdict::Succeeded);
    landing_worker.worktree = Some(worktree);
    sample::changes::leave(
        &mut landing_worker,
        Extent {
            files: 7,
            added: 39,
            removed: 9,
            snapshot: snapshot(),
        },
    );
    workbench.sessions.push(landing_worker);

    let mission = &mut workbench.missions[0];
    mission.terms.brief = Some(Brief {
        requirements: vec![Requirement {
            text: "Checkout stays under 120 ms.".into(),
            check: "`npm run bench`".into(),
        }],
        off_limits: Vec::new(),
    });
    mission.members.push(Member {
        session: auditor_id,
        duty: Duty::Audit,
        portrait: Portrait::for_new_bot(None, &[]),
        takes_over: None,
        appointment: Appointment::default(),
    });
    mission.end(Ending::GivenUp, ago(1));
    mission.landing = Some(id(LANDING));
    workbench
}

#[gpui_kit::test]
async fn a_landed_mission_shows_its_brief_items_judges_same_agent_and_what_stayed_open(
    cx: &mut TestAppContext,
) {
    let workbench = landed_mission();
    let (review, lines) = sample::changes::review(Language::EN);
    let backstage = sample::Backstage::default();
    backstage.compares(move |file| Ok(lines[&file.path].clone()));
    backstage.has_changed(id(LANDING), Ok(review));
    let mut user = User::with(Ok(std::sync::Arc::new(workbench)), backstage, cx).await;
    user.resize(1400., 1200.);

    assert!(user.sees("The mission ended before all was done. What becomes of the changes?"));
    assert!(user.sees("Checkout stays under 120 ms."));
    assert!(user.sees("`npm run bench` measured 84 ms."));
    assert!(user.sees("#42 Calculation of prices"));
    assert!(user.sees("Built by Prices"));
    assert!(user.sees("Review by Judge: Ran price unit tests, 14 passed."));
    assert!(user.sees("#43 Field at the checkout"));
    assert!(user.sees("Built by Field"));
    assert!(user.sees("Same agent"));
    assert!(user.sees("Put off"));
    assert!(user.sees("Stayed open"));

    // Clicking "Show changes" opens the mission pane alongside the Changes review, where the
    // summary also stands.
    user.click("Show changes");
    assert!(user.sees("7 files  ·  +39 −9"));
    assert!(user.sees("Checkout stays under 120 ms."));
    assert!(user.sees("Same agent"));
}

#[gpui_kit::test]
async fn comments_on_a_missions_changes_go_back_by_file_and_conflicts_go_to_the_team(
    cx: &mut TestAppContext,
) {
    let mut workbench = landed_mission();
    let memory = serde_json::json!({
        "language": "English",
        "panes": sample::mission_pane(sample::COUPONS),
        "panel": "Changes",
        "side_open": true,
    });
    workbench.settings.insert("window".into(), memory);
    let (review, lines) = sample::changes::review(Language::EN);
    let backstage = sample::Backstage::default();
    backstage.compares(move |file| Ok(lines[&file.path].clone()));
    backstage.has_changed(id(LANDING), Ok(review.clone()));
    let mut user = User::with(Ok(std::sync::Arc::new(workbench)), backstage, cx).await;
    user.resize(1400., 1200.);

    // With target moved on, clicking Merge opens the form pre-filled from goal, items & judgements.
    user.click_in("landing", "Merge into main");
    user.click_in("landing", "Merge into main");
    let asked = user.asked();
    let [
        Command::Changes {
            worker,
            deed: Deed::Merge { message, .. },
        },
    ] = &asked[..]
    else {
        panic!("{asked:?}");
    };
    assert_eq!(*worker, id(LANDING));
    assert!(
        message.contains("Coupons at the checkout")
            && message.contains("Calculation of prices")
            && message.contains("Ran price unit tests, 14 passed."),
        "{message}"
    );

    // Line comments emit `Deed::Revise` per file so each builder (or lead) gets its own file.
    user.click("lib.rs, 14 added, 5 removed");
    user.press("enter f7 c");
    user.type_in("Guard empty input.");
    user.press("enter");
    user.click("README.md, 1 added, 1 removed");
    user.press("enter f7 c");
    user.type_in("Mention coupons.");
    user.press("enter");
    user.click("Send 2 comments to the team");
    let asked = user.asked();
    let Command::Changes {
        deed: Deed::Revise(notes),
        ..
    } = &asked[1]
    else {
        panic!("{asked:?}");
    };
    assert_eq!(notes.len(), 2);
    assert_eq!(
        notes[0].file,
        std::path::Path::new("crates/decoder/src/lib.rs")
    );
    assert!(
        notes[0].text.contains("Guard empty input."),
        "{}",
        notes[0].text
    );
    assert_eq!(notes[1].file, std::path::Path::new("README.md"));
    assert!(
        notes[1].text.contains("Mention coupons."),
        "{}",
        notes[1].text
    );

    // When there are conflicts with target, the team is offered to resolve them.
    let conflict = Review {
        standing: Standing::Conflicts(vec!["README.md".into()]),
        ..review
    };
    let backstage = user.backstage.clone();
    user.act(|_, cx| backstage.changes(id(LANDING), Ok(conflict), cx));
    assert!(user.sees("Have the team resolve it"));
}

#[gpui_kit::test]
async fn a_comment_added_while_others_are_being_sent_stays_for_the_next_round(
    cx: &mut TestAppContext,
) {
    let mut workbench = landed_mission();
    let memory = serde_json::json!({
        "language": "English",
        "panes": sample::mission_pane(sample::COUPONS),
        "panel": "Changes",
        "side_open": true,
    });
    workbench.settings.insert("window".into(), memory);
    let (review, lines) = sample::changes::review(Language::EN);
    let backstage = sample::Backstage::default();
    backstage.compares(move |file| Ok(lines[&file.path].clone()));
    backstage.has_changed(id(LANDING), Ok(review));
    let mut user = User::with(Ok(std::sync::Arc::new(workbench)), backstage, cx).await;
    user.resize(1400., 1200.);

    user.click("lib.rs, 14 added, 5 removed");
    user.press("enter f7 c");
    user.type_in("Guard empty input.");
    user.press("enter");

    let release = user.backstage.hold_next();
    user.click("Send 1 comment to the team");
    assert_eq!(user.asked().len(), 1);

    // While the first batch is in flight, the user writes another comment on a second file.
    user.click("README.md, 1 added, 1 removed");
    user.press("enter f7 c");
    user.type_in("Mention coupons.");
    user.press("enter");

    release.send_blocking(Ok(())).unwrap();
    user.cx.run_until_parked();

    assert!(user.sees("Mention coupons.") && user.sees("Send 1 comment to the team"));
    user.click("Send 1 comment to the team");
    let asked = user.asked();
    assert_eq!(asked.len(), 2);
    let Command::Changes {
        deed: Deed::Revise(notes),
        ..
    } = &asked[1]
    else {
        panic!("{asked:?}");
    };
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].file, std::path::Path::new("README.md"));
    assert!(notes[0].text.contains("Mention coupons."));
}
