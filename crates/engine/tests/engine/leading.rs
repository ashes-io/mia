//! Missions that a member leads, from one milestone to the next, while the bot stays with the user.

use mia_domain::*;
use serde_json::{Value, json};

use crate::{agent::*, bench::*, landing::write, missions::*, proposals::as_proposed};

const REQUIREMENTS: [&str; 2] = ["It is fast.", "It is small."];

/// A project for the item #1 to which the user has agreed. A bot is in a turn beside it.
struct Begun {
    home: Actor,
    project: std::path::PathBuf,
}

fn brief(item: u32, requirements: &[&str]) -> Value {
    let requirements = requirements.iter().map(|text| {
        let check = format!("`bench` says so: {text}");
        json!({"text": text, "check": check})
    });
    json!({
        "item": item,
        "formation": "teamwork",
        "requirements": requirements.collect::<Vec<_>>(),
        "off_limits": ["The public API"],
    })
}

impl Bench {
    fn begun(&self) -> Begun {
        let space = self.joins(self.bot("Ada"), self.repository("decoder"));
        let home = self.busy_in(space);
        let goal = json!({"title": "Fast decoder", "done_means": "It takes half the time."});
        home.calls("create_item", goal).unwrap();
        home.calls("begin_mission", brief(1, &REQUIREMENTS))
            .unwrap();
        self.agrees();
        Begun {
            home,
            project: self.folder.path().join("decoder"),
        }
    }

    /// The user agrees to what is proposed as it is.
    #[track_caller]
    fn agrees(&self) {
        self.does(as_proposed(&self.now().proposals[0]));
    }

    /// A member that leads from here on, with what it is told.
    #[track_caller]
    pub fn next_lead(&self) -> (Actor, String) {
        let actor = self.stage.enter();
        let told = actor.begins();
        assert!(actor.setup.instructions.contains("How you lead"), "{told}");
        (actor, told)
    }

    /// Those with these duties get everything there is before them.
    #[track_caller]
    fn next_judges<const N: usize>(&self) -> [(Actor, String); N] {
        [(); N].map(|()| {
            let actor = self.stage.enter();
            let told = actor.begins();
            assert!(told.contains("Judge "), "{told}");
            (actor, told)
        })
    }

    /// Whoever holds all of it against the brief.
    #[track_caller]
    fn last_judge(&self) -> (Actor, String) {
        let [(judge, told)] = self.next_judges();
        assert!(told.contains("Judge whether the goal #1"), "{told}");
        (judge, told)
    }
}

trait Leading {
    fn reports(&self, text: &str) -> Result<String, String>;
    fn finds(self, item: u32, faults: &[&str]);
}

impl Leading for Actor {
    fn reports(&self, text: &str) -> Result<String, String> {
        self.calls("report", json!({"succeeded": true, "text": text}))
    }

    /// Judges everything there is.
    #[track_caller]
    fn finds(self, item: u32, faults: &[&str]) {
        let faults: Vec<_> = faults.iter().map(|text| json!({"text": text})).collect();
        let judgement = json!({
            "item": item,
            "passed": faults.is_empty(),
            "checked": "I ran the tests.",
            "faults": faults,
        });
        self.calls("judge", judgement).unwrap();
        self.goes();
    }
}

impl Actor {
    fn adds_milestone(&self, title: &str) {
        let milestone = json!({"title": title, "done_means": format!("{title} is there.")});
        self.calls("add_milestone", milestone).unwrap();
    }

    fn goes(self) {
        self.ends(Outcome::Completed);
        self.leaves();
    }

    /// Has somebody build a file for an item with this number, which passes its judges.
    #[track_caller]
    fn has_built(&self, bench: &Bench, item: u32, file: &str) {
        let part = json!({"title": file, "done_means": "It is there.", "owns": [file]});
        self.calls("add_part", part).unwrap();
        let member = json!({"name": file, "duty": "build", "task": "Write it", "item": item});
        self.calls("add_member", member).unwrap();
        let (builder, folder) = bench.next_member();
        write(&folder, &[(file, "")]);
        builder.finishes(true);
        let [(judge, _)] = bench.next_judges();
        judge.finds(item, &[]);
        bench.sees_done(item);
    }

    /// Says for each requirement whether it is met.
    fn weighs(&self, met: &[bool]) -> Result<String, String> {
        let requirements = met.iter().zip(1..).map(|(met, number)| {
            json!({"number": number, "met": met, "how": format!("`bench` {number}")})
        });
        self.calls(
            "judge",
            json!({
                "item": 1,
                "passed": met.iter().all(|met| *met),
                "checked": "I ran the benchmark.",
                "requirements": requirements.collect::<Vec<_>>(),
            }),
        )
    }
}

#[test]
fn a_project_goes_from_milestone_to_milestone_until_nobody_misses_anything() {
    let bench = Bench::new();
    let begun = bench.begun();
    let (first, told) = bench.next_lead();
    let instructions = &first.setup.instructions;
    assert!(
        told.contains("1. It is fast.") && told.contains("- off limits: The public API"),
        "{told}"
    );
    assert!(instructions.contains("The public API"), "{instructions}");
    first.adds_milestone("Table");
    first.adds_milestone("Size");
    // Its number is the next one after both milestones.
    first.has_built(&bench, 4, "table.rs");
    first
        .reports("The table is there. Mind the endianness.")
        .unwrap();
    first.goes();
    for (judge, told) in bench.next_judges::<3>() {
        assert!(told.contains("Judge whether milestone #2"), "{told}");
        assert!(judge.setup.folder.path().join("table.rs").exists());
        judge.finds(2, &[]);
    }
    bench.sees_done(2);

    let (second, told) = bench.next_lead();
    assert!(
        told.contains("milestone #3") && told.contains("> The table is there. Mind"),
        "{told}"
    );
    second.has_built(&bench, 5, "size.rs");
    second.reports("It is small.").unwrap();
    second.goes();
    for (judge, _) in bench.next_judges::<3>() {
        judge.finds(3, &[]);
    }

    let (auditor, told) = bench.last_judge();
    assert!(told.contains("2. It is small. To be checked"), "{told}");
    let is_fresh = |it: &Workbench| {
        let mission = &it.missions[0];
        let audits = mission.members.iter().filter(|it| it.duty == Duty::Audit);
        audits.count() == 2
    };
    assert!(is_fresh(&bench.now()), "{:?}", bench.mission().members);
    let refused = auditor.weighs(&[true]).unwrap_err();
    assert!(refused.contains("each of the 2 requirements"), "{refused}");
    auditor.weighs(&[true, true]).unwrap();
    auditor.goes();
    bench.sees_mission_as(MissionState::Over(Ending::Reached));

    let home = bench.renewed(begun.home);
    let mail = home.begins();
    assert!(mail.contains("- met: It is small. (`bench` 2)"), "{mail}");
    assert!(mail.contains("merged into `main`"), "{mail}");
    home.ends(Outcome::Completed);
    assert!(bench.asks_about().is_empty());
    let all = ["README.md", "size.rs", "table.rs"];
    assert_eq!(files(&begun.project, "main"), all);
}

#[test]
fn nothing_goes_past_an_open_item_or_a_goal_without_milestones() {
    let bench = Bench::new();
    let _begun = bench.begun();
    let (lead, _) = bench.next_lead();
    let refused = lead.reports("All is done.").unwrap_err();
    assert!(refused.contains("`add_milestone`"), "{refused}");
    let part = json!({"title": "Table", "done_means": "It is there."});
    let refused = lead.calls("add_part", part.clone()).unwrap_err();
    assert!(refused.contains("`add_milestone`"), "{refused}");
    lead.adds_milestone("Table");
    lead.calls("add_part", part).unwrap();
    let refused = lead.reports("All is done.").unwrap_err();
    assert!(refused.contains("#3"), "{refused}");
    for (item, state) in [(1, "done"), (2, "done")] {
        let update = json!({"item": item, "state": state});
        lead.calls("update_item", update).unwrap_err();
    }
    let missing = lead.calls("end_mission", json!({"reached": true}));
    assert!(missing.is_err());
    assert!(bench.mission().is_at_work());
}

#[test]
fn a_faked_test_sends_the_milestone_back_to_whoever_leads() {
    let bench = Bench::new();
    let _begun = bench.begun();
    let (lead, _) = bench.next_lead();
    lead.adds_milestone("Table");
    lead.has_built(&bench, 3, "table.rs");
    lead.reports("The table is there.").unwrap();
    lead.goes();
    let faults = [&["`table_is_right` checks nothing."][..], &[], &[]];
    for ((judge, _), faults) in bench.next_judges::<3>().into_iter().zip(faults) {
        judge.finds(2, faults);
    }
    let (lead, told) = bench.next_lead();
    assert!(
        told.contains("kind=\"sent_back\"") && told.contains("checks nothing"),
        "{told}"
    );
    lead.has_built(&bench, 4, "tests.rs");
    lead.reports("It is mended.").unwrap();
    lead.goes();
    for (judge, told) in bench.next_judges::<3>() {
        assert!(told.contains("checks nothing"), "{told}");
        judge.finds(2, &[]);
    }
    bench.sees_done(2);
}

#[test]
fn a_requirement_that_is_not_met_takes_another_milestone() {
    let bench = Bench::new();
    let _begun = bench.begun();
    let (lead, _) = bench.next_lead();
    lead.adds_milestone("Table");
    lead.has_built(&bench, 3, "table.rs");
    lead.reports("The table is there.").unwrap();
    lead.goes();
    for (judge, _) in bench.next_judges::<3>() {
        judge.finds(2, &[]);
    }
    let (auditor, _) = bench.last_judge();
    auditor.weighs(&[true, false]).unwrap();
    auditor.goes();

    let (lead, told) = bench.next_lead();
    assert!(told.contains("Not met: It is small. `bench` 2"), "{told}");
    lead.adds_milestone("Size");
    lead.has_built(&bench, 5, "size.rs");
    lead.reports("It is small now.").unwrap();
    lead.goes();
    for (judge, _) in bench.next_judges::<3>() {
        judge.finds(4, &[]);
    }
    let (auditor, _) = bench.last_judge();
    auditor.weighs(&[true, true]).unwrap();
    auditor.goes();
    bench.sees_mission_as(MissionState::Over(Ending::Reached));
}

#[test]
fn a_fresh_member_takes_the_lead_from_one_that_is_lost_and_after_two_the_user_is_asked() {
    let bench = Bench::new();
    let _begun = bench.begun();
    let (lead, _) = bench.next_lead();
    lead.adds_milestone("Table");
    let scout = json!({"name": "Scout", "duty": "explore", "task": "Look"});
    lead.calls("add_member", scout).unwrap();
    let (scout, _) = bench.next_member();
    lead.crashes(Crash::default());
    bench.does(SessionCommand::Stop(bench.worker("lead")));

    let (lead, told) = bench.next_lead();
    assert!(told.contains("#2 Table"), "{told}");
    // What the others have to say goes to whoever leads now.
    scout.finishes(true);
    lead.ends(Outcome::Completed);
    let mail = lead.begins();
    assert!(mail.contains("from=\"Scout\" kind=\"report\""), "{mail}");
    let gives_up = json!({"succeeded": false, "text": "It cannot be done."});
    lead.calls("report", gives_up).unwrap();
    lead.goes();
    bench.sees_mission_as(MissionState::Stopped(Halt::NoLead));
    assert_eq!(bench.asks_about(), ["NoLead"]);
    a_while();
    assert!(bench.stage.is_empty());

    bench.does(MissionCommand::Continue(bench.mission().id));
    let (_lead, told) = bench.next_lead();
    assert!(told.contains("> It cannot be done."), "{told}");
}

#[test]
fn whoever_leads_leaves_that_to_a_fresh_member_before_its_context_is_full() {
    let bench = Bench::new();
    let _begun = bench.begun();
    let (lead, _) = bench.next_lead();
    lead.adds_milestone("Table");
    let context = |used| {
        Update::Context(Context {
            model: "m".into(),
            used,
            window: Some(200_000),
        })
    };
    lead.tell(context(100_000));
    lead.tell(context(150_000));
    lead.ends(Outcome::Completed);
    let told = lead.begins();
    assert!(told.contains("`hand_over_lead`"), "{told}");
    let text = json!({"text": "Mind the endianness."});
    lead.calls("hand_over_lead", text).unwrap();
    lead.calls("add_milestone", json!({"title": "X", "done_means": "Y"}))
        .unwrap_err();
    lead.goes();
    let (_lead, told) = bench.next_lead();
    assert!(told.contains("> Mind the endianness."), "{told}");
}

#[test]
fn a_project_goes_on_after_mia_was_closed_for_a_night() {
    let bench = Bench::new();
    let _begun = bench.begun();
    let (lead, _) = bench.next_lead();
    lead.adds_milestone("Table");
    lead.has_built(&bench, 3, "table.rs");
    lead.reports("The table is there.").unwrap();
    lead.goes();
    let judges = bench.next_judges::<3>();
    for (judge, _) in &judges {
        judge.tell(Update::NativeId("judge".into()));
    }
    bench.sees(|it| {
        let ready = it.sessions.iter().filter(|it| it.native_id.is_some());
        ready.count() == 3
    });
    let bench = bench.after_power_cut();
    let mission = bench.mission().id;
    bench.does(MissionCommand::Continue(mission));
    drop(judges);
    for session in bench.now().sessions.iter().filter(|it| it.is_cut_off()) {
        bench.does(SessionCommand::Resume(session.id));
    }
    for _ in 0..3 {
        let judge = bench.stage.enter();
        judge.begins();
        judge.finds(2, &[]);
    }
    bench.sees_done(2);
    bench.last_judge();
}

#[test]
fn a_changed_brief_counts_once_the_user_agrees_to_it() {
    let bench = Bench::new();
    let begun = bench.begun();
    let (lead, _) = bench.next_lead();
    let home = bench.renewed(begun.home);
    let instructions = &home.setup.instructions;
    assert!(
        instructions.contains("A mission goes on here"),
        "{instructions}"
    );
    bench.tell_in(bench.mission().space, "It has to be quiet, too");
    home.begins();
    home.calls(
        "add_member",
        json!({"name": "X", "duty": "build", "task": "Y"}),
    )
    .unwrap_err();
    let three = [REQUIREMENTS[0], REQUIREMENTS[1], "It is quiet."];
    home.calls("begin_mission", brief(1, &three)).unwrap();
    let count = |bench: &Bench| {
        let brief = bench.mission().terms.brief.unwrap();
        brief.requirements.len()
    };
    assert_eq!((count(&bench), bench.asks_about().len()), (2, 1));
    bench.agrees();
    assert_eq!((count(&bench), bench.now().missions.len()), (3, 1));
    lead.ends(Outcome::Completed);
    let told = lead.begins();
    assert!(told.contains("3. It is quiet."), "{told}");
}

#[test]
fn a_project_whose_brief_the_user_does_not_want_does_not_begin() {
    let bench = Bench::new();
    let space = bench.joins(bench.bot("Ada"), bench.repository("decoder"));
    let home = bench.busy_in(space);
    let goal = json!({"title": "Fast decoder", "done_means": "It takes half the time."});
    home.calls("create_item", goal).unwrap();
    let vague = json!({"item": 1, "formation": "teamwork"});
    let refused = home.calls("begin_mission", vague).unwrap_err();
    assert!(refused.contains("`requirements`"), "{refused}");
    home.calls("begin_mission", brief(1, &REQUIREMENTS))
        .unwrap();
    a_while();
    assert!(bench.stage.is_empty() && bench.now().missions.is_empty());
    let proposal = bench.now().proposals[0].id;
    let words = "Only fast".into();
    bench.does(ProposalCommand::Dismiss { proposal, words });
    a_while();
    assert!(bench.stage.is_empty() && bench.now().missions.is_empty());
}

#[test]
fn the_team_chooses_who_leads_each_milestone_and_who_judges_it() {
    let bench = Bench::new();
    let row = |duty, who: Who, elsewhere| TeamRow {
        duty,
        entries: vec![who.into()],
        elsewhere,
    };
    let team = Team {
        id: new_id(),
        name: "Trio".into(),
        rows: vec![
            row(Duty::Lead, Who::Agent(agent_of(SUPPLE)), false),
            row(Duty::Build, Who::Agent(agent_of(SCRIPTED)), false),
            row(Duty::Review, Who::Agent(agent_of(OTHER)), true),
            row(Duty::Challenge, Who::Agent(agent_of(OTHER)), true),
            row(Duty::Audit, Who::Agent(agent_of(OTHER)), true),
        ],
    };
    let space = bench.joins(bench.bot("Ada"), bench.repository("decoder"));
    let home = bench.busy_in(space);
    let goal = json!({"title": "Fast decoder", "done_means": "It takes half the time."});
    home.calls("create_item", goal).unwrap();
    home.calls("begin_mission", brief(1, &REQUIREMENTS))
        .unwrap();
    let proposal = bench.now().proposals[0].clone();
    bench.does(ProposalCommand::Begin {
        proposal: proposal.id,
        title: "Fast decoder".into(),
        done_means: "It takes half the time.".into(),
        terms: Box::new(Terms {
            team: Some(team),
            ..proposal.terms
        }),
    });

    let (first, _) = bench.next_lead();
    assert_eq!(first.agent, SUPPLE);
    first.adds_milestone("Table");
    first.adds_milestone("Size");
    let part = json!({"title": "table.rs", "done_means": "It is there.", "owns": ["table.rs"]});
    first.calls("add_part", part).unwrap();
    let build = json!({"name": "table", "duty": "build", "task": "Write it", "item": 4});
    first.calls("add_member", build).unwrap();
    let (builder, folder) = bench.next_member();
    assert_eq!(builder.agent, SCRIPTED);
    write(&folder, &[("table.rs", "")]);
    builder.finishes(true);
    let [(reviewer, _)] = bench.next_judges();
    assert_eq!(reviewer.agent, OTHER);
    reviewer.finds(4, &[]);
    bench.sees_done(4);

    let broken = Team {
        id: new_id(),
        name: "No lead".into(),
        rows: vec![row(Duty::Lead, Who::Agent(agent_of("gone")), false)],
    };
    bench.does(MissionCommand::SetTeam(bench.mission().id, broken));
    first.reports("The table is there.").unwrap();
    first.goes();
    for (judge, _) in bench.next_judges::<3>() {
        assert_eq!(judge.agent, OTHER);
        judge.finds(2, &[]);
    }
    bench.sees_mission_as(MissionState::Stopped(Halt::NoLead));
}

#[test]
fn milestone_judges_are_told_to_omit_requirements_and_rejected_with_leave_it_out_even_when_unmet() {
    let bench = Bench::new();
    let _begun = bench.begun();
    let (lead, _) = bench.next_lead();
    lead.adds_milestone("Table");
    lead.adds_milestone("Size");
    lead.has_built(&bench, 4, "table.rs");
    lead.reports("Table milestone complete.").unwrap();
    lead.goes();

    let judges = bench.next_judges::<3>();
    for (judge, told) in judges {
        assert!(
            told.contains("leave `requirements` out until the final goal"),
            "{told}"
        );
        // Passing `requirements` with a future requirement marked `met: false` on a milestone must
        // explain that `requirements` belongs only to the final goal, not claim a pass/fail contradiction.
        let refused = judge
            .calls(
                "judge",
                json!({
                    "item": 2,
                    "passed": true,
                    "checked": "Ran table tests.",
                    "requirements": [
                        {"number": 1, "met": true, "how": "table bench"},
                        {"number": 2, "met": false, "how": "deferred to milestone #3"},
                    ],
                }),
            )
            .unwrap_err();
        assert!(refused.contains("Leave it out"), "{refused}");
        judge.finds(2, &[]);
    }
    bench.sees_done(2);
}
