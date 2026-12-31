//! Missions that a script leads.

use std::{fs, time::Duration};

use mia_domain::*;
use serde_json::{Value, json};

use crate::{
    agent::*,
    bench::*,
    landing::{git, write},
    script,
};

impl Bench {
    /// A bot hands in a script for its item #1. Returns it with what it is told.
    fn hands_in(&self, script: &str) -> (Actor, Result<String, String>) {
        let space = self.joins(self.bot("Ada"), self.repository("decoder"));
        let home = self.busy_in(space);
        let goal = json!({"title": "Fast decoder", "done_means": "It takes half the time."});
        home.calls("create_item", goal).unwrap();
        let mission = json!({"item": 1, "script": script});
        let told = home.calls("begin_mission", mission);
        (home, told)
    }

    /// The user has agreed to a script, and its bot rests.
    fn led_by(&self, script: &str) -> Actor {
        self.led_by_with_team(script, None)
    }

    fn led_by_with_team(&self, script: &str, team: Option<Team>) -> Actor {
        let (home, told) = self.hands_in(script);
        told.unwrap();
        home.ends(Outcome::Completed);
        let mut proposal = self.now().proposals[0].clone();
        if let Some(team) = team {
            proposal.terms.team = Some(team);
        }
        self.does(ProposalCommand::Begin {
            proposal: proposal.id,
            title: "Fast decoder".into(),
            done_means: "It takes half the time.".into(),
            terms: Box::new(proposal.terms),
        });
        home
    }

    /// The next member that begins, with what it is told.
    #[track_caller]
    fn next_job(&self) -> (Actor, String) {
        let member = self.stage.enter();
        let told = member.begins();
        (member, told)
    }

    #[track_caller]
    fn sees_mission(&self, state: MissionState) -> Mission {
        let is_there = |it: &Workbench| it.missions.iter().any(|it| it.state() == state);
        self.sees(is_there).missions[0].clone()
    }
}

/// Ends the job of a member well.
fn gives(member: Actor, result: Value) {
    let report = json!({"succeeded": true, "text": "It is done.", "result": result});
    member.calls("report", report).unwrap();
    member.ends(Outcome::Completed);
    member.leaves();
}

#[test]
fn a_script_leads_a_mission_from_its_first_call_to_its_last_word() {
    let bench = Bench::new();
    let home = bench.led_by(
        r#"
phase("Find")
files = agent("Name the files.", duty="explore", schema={"type": "array"})
phase("Mend")
def mend(file):
    if file == "a.txt":
        return agent("Mend %s." % file, duty="build", name="First file")
    return agent("Mend %s.\nAnd test it." % file, duty="build")
for line in parallel(files, mend):
    print(line)
"#,
    );
    let (scout, told) = bench.next_job();
    assert!(
        told.contains("Name the files.") && told.contains("\"array\""),
        "{told}"
    );
    gives(scout, json!(["a.txt", "b.txt"]));
    for _ in 0..2 {
        let (member, told) = bench.next_job();
        let file = if told.contains("Mend a.txt.") {
            "a.txt"
        } else {
            "b.txt"
        };
        write(member.setup.folder.path(), &[(file, "")]);
        gives(member, json!(format!("{file} is good")));
    }

    let mission = bench.sees_mission(MissionState::Over(Ending::Reached));
    let workflow = mission.workflow.unwrap();
    assert_eq!(workflow.phases, ["Find", "Mend"]);
    // Its items, and with them its commits, say what was done, and not who has done it.
    let mut items: Vec<_> = bench
        .now()
        .items
        .iter()
        .map(|it| it.title.clone())
        .collect();
    items.sort();
    assert_eq!(items, ["Fast decoder", "First file", "Mend b.txt."]);
    let project = bench.folder.path().join("decoder");
    let files = git(&project, &["ls-tree", "--name-only", "main"]);
    assert_eq!(files, "README.md\na.txt\nb.txt");
    // The bot has led nothing, so it hears of all this only now.
    let told = home.begins();
    assert!(told.contains("kind=\"report\""), "{told}");
    assert!(told.contains("a.txt is good\nb.txt is good"), "{told}");
    home.ends(Outcome::Completed);
    bench.sees(|it| {
        mission
            .landing
            .and_then(|id| it.session(id))
            .and_then(|s| s.landing.as_ref())
            .is_some_and(|l| l.state == LandingState::Decided(Fate::Merged))
    });
}

#[test]
fn a_script_that_cannot_begin_is_not_proposed() {
    let bench = Bench::new();
    let (home, told) = bench.hands_in("x = 1\nagent('Cook.', duty='cook')\n");
    let told = told.unwrap_err();
    assert!(
        told.contains("line 2, column 1: there is no duty `cook`"),
        "{told}"
    );
    let tries = |script: &str| {
        let mission = json!({"item": 1, "formation": "workflow", "script": script});
        home.calls("begin_mission", mission)
    };
    let told = tries("agent('Look.', duty='review', entry='hard parts')").unwrap_err();
    assert!(told.contains("no entry `hard parts`"), "{told}");
    let told = tries("agent('Look.'").unwrap_err();
    assert!(told.contains("line 1"), "{told}");
    assert!(bench.now().proposals.is_empty());

    // The user can spoil it, too.
    tries("agent('Look.', duty='review')").unwrap();
    let Proposal { id, terms, .. } = bench.now().proposals[0].clone();
    let begun = bench.tries(ProposalCommand::Begin {
        proposal: id,
        title: "Fast decoder".into(),
        done_means: String::new(),
        terms: Box::new(Terms {
            script: Some("agent('Look.', duty='cook')".into()),
            ..terms
        }),
    });
    let Err(Refused::Script(error)) = begun else {
        panic!("{begun:?}");
    };
    assert_eq!(error.fault, ScriptFault::NoSuchDuty("cook".into()));
    assert!(bench.now().missions.is_empty());
}

#[test]
fn a_member_tries_again_until_its_result_has_the_form_that_the_script_asks_for() {
    let bench = Bench::new();
    let script = "print(agent('Count.', duty='explore', schema={'type': 'number'}, on_failure=-1))";
    let home = bench.led_by(script);
    let (member, _) = bench.next_job();
    let report = |result: &str| {
        let report = json!({"succeeded": true, "text": "Counted.", "result": result});
        member.calls("report", report)
    };
    for _ in 0..2 {
        let told = report("many").unwrap_err();
        assert!(told.contains("is not of type \"number\""), "{told}");
    }
    report("many").unwrap();
    let told = home.begins();
    assert!(told.contains("-1"), "{told}");
}

#[test]
fn a_script_stops_when_an_agent_has_failed_and_goes_on_with_another_one() {
    let bench = Bench::new();
    let home =
        bench.led_by("print(agent('Look.', duty='review'), agent('Look on.', duty='review'))");
    let (first, _) = bench.next_job();
    gives(first, json!("fine"));
    let (member, _) = bench.next_job();
    let failed = json!({"succeeded": false, "text": "No tokens left"});
    member.calls("report", failed).unwrap();
    member.ends(Outcome::Completed);
    member.leaves();
    let mission = bench.sees_mission(MissionState::Stopped(Halt::Script));
    let error = mission.workflow.unwrap().error.unwrap();
    assert!(error.to_string().contains("No tokens left"), "{error}");
    let workbench = bench.now();
    let needs = workbench.overview(None, jiff::Timestamp::now()).needs_you;
    assert!(
        matches!(
            needs[..],
            [Need::Mission {
                why: Standstill::Script(_),
                ..
            }]
        ),
        "{needs:?}"
    );

    // What the first one has found is still good.
    bench.does(MissionCommand::Continue(mission.id));
    let (member, told) = bench.next_job();
    assert!(told.contains("Look on."), "{told}");
    gives(member, json!("fine as well"));
    let told = home.begins();
    assert!(told.contains("fine fine as well"), "{told}");
}

#[test]
fn calls_with_one_name_are_for_one_agent_that_finds_what_was_done_meanwhile() {
    let bench = Bench::new();
    let home = bench.led_by(
        r#"
agent("Look.", duty="review", name="Eva")
agent("Mend it.", duty="build")
print(agent("Look again.", duty="review", name="Eva"))
"#,
    );
    let (eva, _) = bench.next_job();
    gives(eva, json!("bad"));
    let (builder, _) = bench.next_job();
    write(builder.setup.folder.path(), &[("mended.txt", "")]);
    gives(builder, json!("mended"));
    let (eva, told) = bench.next_job();
    assert!(told.contains("Look again."), "{told}");
    assert!(eva.setup.folder.path().join("mended.txt").exists());
    gives(eva, json!("good"));
    let told = home.begins();
    assert!(told.contains("good"), "{told}");
    let mission = &bench.now().missions[0];
    assert_eq!(mission.members.len(), 2);
}

#[test]
fn a_script_goes_on_after_mia_has_ended_in_the_middle() {
    let bench = Bench::new();
    let script = "a = agent('One.', duty='explore')\nprint(a, agent('Two.', duty='explore'))";
    let _home = bench.led_by(script);
    let (first, _) = bench.next_job();
    let door = bench.stage.close();
    gives(first, json!("one"));
    let tree = bench
        .sees(|it| {
            it.missions.first().is_some_and(|it| it.members.len() == 2)
                && it
                    .sessions
                    .iter()
                    .any(|it| it.title == "Two." && it.worktree.is_some())
        })
        .sessions
        .iter()
        .find(|it| it.title == "Two.")
        .and_then(|it| it.worktree.clone())
        .unwrap();
    wait_until(|| tree.path.join(".git").exists());
    let later = bench.after_power_cut();
    let (second, told) = later.next_job();
    assert!(told.contains("Two."), "{told}");
    gives(second, json!("two"));
    let told = later.stage.enter().begins();
    assert!(told.contains("one two"), "{told}");
    drop(door);
}

#[test]
fn nobody_writes_to_a_script_or_leads_beside_it() {
    let bench = Bench::new();
    let home = bench.led_by("agent('Look.', duty='review')");
    let (member, told) = bench.next_job();
    assert!(!told.contains("JSON Schema"), "{told}");
    let instructions = &member.setup.instructions;
    assert!(
        instructions.contains("A script leads this mission"),
        "{instructions}"
    );
    let question = json!({"kind": "question", "text": "Which one?"});
    let told = member.calls("message_bot", question).unwrap_err();
    assert!(told.contains("a script leads the mission"), "{told}");
    bench.tell_in(bench.now().missions[0].space, "How is it going?");
    home.begins();
    let other = json!({"item": 1});
    let told = home.calls("begin_mission", other).unwrap_err();
    assert!(told.contains("the workflow for #1 goes on"), "{told}");
    let part = json!({"title": "Codec", "done_means": "Its tests pass."});
    home.calls("add_part", part).unwrap_err();
    let told = home.calls("overview", json!({})).unwrap();
    assert!(told.contains("`workflow`"), "{told}");

    // The user ends it, and the bot hears of that.
    let id = bench.now().missions[0].id;
    bench.does(MissionCommand::Cancel(id));
    home.ends(Outcome::Completed);
    let told = home.begins();
    assert!(told.contains("The user has ended the workflow"), "{told}");
}

#[test]
fn a_bot_reads_how_to_write_a_script() {
    let bench = Bench::new();
    let space = bench.joins(bench.bot("Ada"), bench.repository("decoder"));
    let home = bench.busy_in(space);
    let told = home.calls("read_about_workflows", json!({})).unwrap();
    assert!(
        told.contains("`parallel(items, function)`") && told.contains("- `review`"),
        "{told}"
    );
    for expected in [
        "parallel",
        "fresh worktree",
        "schema",
        "adjacent string literals do not concatenate",
    ] {
        assert!(told.contains(expected), "missing `{expected}` in:\n{told}");
    }
    // The examples in it are scripts that run.
    let goal = json!({"title": "Fast decoder", "done_means": "It takes half the time."});
    home.calls("create_item", goal).unwrap();
    let scripts = told.split("```python\n").skip(1);
    let scripts: Vec<_> = scripts
        .filter_map(|it| Some(it.split_once("```")?.0))
        .collect();
    assert_eq!(scripts.len(), 2);
    for script in scripts {
        let mission = json!({"item": 1, "formation": "workflow", "script": script});
        home.calls("begin_mission", mission).unwrap();
    }
}

#[test]
fn a_kept_script_waits_for_the_user_once_and_again_after_it_was_changed() {
    let bench = Bench::new();
    let space = bench.joins(bench.bot("Ada"), bench.repository("decoder"));
    let kept = bench.folder.path().join("decoder/.mia/workflows");
    std::fs::create_dir_all(&kept).unwrap();
    let greet = "# Greets somebody\nprint('Hello', args['name'])\n";
    write(&kept, &[("greet.star", greet)]);
    let home = bench.busy_in(space);
    let told = home.calls("read_about_workflows", json!({})).unwrap();
    assert!(told.contains("- `greet`: Greets somebody"), "{told}");
    let goal = json!({"title": "A greeting", "done_means": "Somebody was greeted."});
    let begins = |item: u32, name: &str| {
        home.calls("create_item", goal.clone()).unwrap();
        let mission = json!({"item": item, "kept_script": "greet", "args": {"name": name}});
        home.calls("begin_mission", mission)
    };
    let told = begins(1, "Lin").unwrap();
    assert!(told.contains("decides on it"), "{told}");
    let Proposal { id, terms, .. } = bench.now().proposals[0].clone();
    home.ends(Outcome::Completed);
    bench.does(ProposalCommand::Begin {
        proposal: id,
        title: "A greeting".into(),
        done_means: "Somebody was greeted.".into(),
        terms: Box::new(terms),
    });
    let told = home.begins();
    assert!(told.contains("Hello Lin"), "{told}");

    let told = begins(2, "Eva").unwrap();
    assert!(told.contains("Its script leads it"), "{told}");
    home.ends(Outcome::Completed);
    let told = home.begins();
    assert!(told.contains("Hello Eva"), "{told}");

    write(&kept, &[("greet.star", "print('Bye', args['name'])\n")]);
    begins(3, "Tom").unwrap();
    let workbench = bench.now();
    assert_eq!(
        (workbench.proposals.len(), workbench.missions.len()),
        (1, 2)
    );
    let unknown = json!({"item": 3, "kept_script": "../greet"});
    let told = home.calls("begin_mission", unknown).unwrap_err();
    assert!(told.contains("there is no script `../greet`"), "{told}");
}

#[test]
fn each_call_gets_whoever_in_the_team_can_do_its_duty_and_entry() {
    let bench = Bench::new();
    let team = Team {
        id: new_id(),
        name: "Every day".into(),
        rows: vec![
            TeamRow {
                duty: Duty::Explore,
                entries: [
                    Who::Agent(agent_of("gone")).into(),
                    Who::Agent(agent_of(OTHER)).into(),
                ]
                .into(),
                elsewhere: true,
            },
            TeamRow {
                duty: Duty::Build,
                entries: vec![
                    TeamEntry {
                        who: Who::AsTheBot,
                        good_for: "simple parts".into(),
                    },
                    TeamEntry {
                        who: Who::Agent(agent_of(SUPPLE)),
                        good_for: "hard parts".into(),
                    },
                ],
                elsewhere: true,
            },
        ],
    };
    let home = bench.led_by_with_team(
        r#"
a = agent("Look.", duty="explore")
b = agent("Easy.", duty="build")
c = agent("Hard.", duty="build", entry="hard parts")
print(a, b, c)
"#,
        Some(team),
    );
    let about = home.calls("read_about_workflows", json!({})).unwrap();
    assert!(
        about.contains("- `build`, with the entries `simple parts`, `hard parts`"),
        "{about}"
    );
    let (scout, _) = bench.next_job();
    assert_eq!(scout.agent, OTHER);
    let missing = WhyNot::CannotStart(Obstacle::UnknownAgent("gone".into()));
    assert_eq!(
        bench.now().missions[0].members[0].appointment.instead_of,
        [(Who::Agent(agent_of("gone")), missing)]
    );
    gives(scout, json!("looked"));

    let (easy, _) = bench.next_job();
    assert_eq!(easy.agent, SCRIPTED);
    write(easy.setup.folder.path(), &[("easy.txt", "1")]);
    gives(easy, json!("easy"));

    let (hard, _) = bench.next_job();
    assert_eq!(hard.agent, SUPPLE);
    write(hard.setup.folder.path(), &[("hard.txt", "2")]);
    hard.ends(limited(60_000));
    hard.leaves();

    let (takeover, told) = bench.next_job();
    assert_eq!(takeover.agent, SCRIPTED);
    assert!(told.contains("Hard."), "{told}");
    assert!(takeover.setup.folder.path().join("hard.txt").exists());
    gives(takeover, json!("hard"));

    let _mission = bench.sees_mission(MissionState::Over(Ending::Reached));
    let project = bench.folder.path().join("decoder");
    let files = git(&project, &["ls-tree", "--name-only", "main"]);
    assert_eq!(files, "README.md\neasy.txt\nhard.txt");
    let told = home.begins();
    assert!(told.contains("looked easy hard"), "{told}");
}

#[test]
fn an_automation_starts_a_kept_script_and_untrusted_ones_stay_hidden() {
    let bench = Bench::new();
    let bot = bench.bot("Ada");
    let project = bench.repository("decoder");
    bench.does(ProjectCommand::Trust {
        project,
        trusted: false,
    });
    let in_project = bench.folder.path().join("decoder/.mia/workflows");
    std::fs::create_dir_all(&in_project).unwrap();
    write(
        &in_project,
        &[("secret.star", "# Untrusted\nprint('no')\n")],
    );
    let in_mia = bench.data.path().join("workflows");
    std::fs::create_dir_all(&in_mia).unwrap();
    let shared = "# Shared across projects\nprint(args['tag'], agent('Check.', duty='explore'))\n";
    write(&in_mia, &[("shared.star", shared)]);

    let space = bench.joins(bot, project);
    let home = bench.busy_in(space);
    let about = home.calls("read_about_workflows", json!({})).unwrap();
    assert!(
        about.contains("- `shared`: Shared across projects"),
        "{about}"
    );
    assert!(!about.contains("secret"), "{about}");
    let goal = json!({"title": "Check", "done_means": "Checked."});
    home.calls("create_item", goal.clone()).unwrap();
    let untrusted = json!({"item": 1, "kept_script": "secret"});
    let refused = home.calls("begin_mission", untrusted).unwrap_err();
    assert!(refused.contains("there is no script `secret`"), "{refused}");

    bench.does(ProjectCommand::Trust {
        project,
        trusted: true,
    });
    let first = json!({"item": 1, "kept_script": "shared", "args": {"tag": "v1"}});
    home.calls("begin_mission", first).unwrap();
    home.ends(Outcome::Completed);
    let Proposal { id, terms, .. } = bench.now().proposals[0].clone();
    bench.does(ProposalCommand::Begin {
        proposal: id,
        title: "Check".into(),
        done_means: "Checked.".into(),
        terms: Box::new(terms),
    });
    let (checker, _) = bench.next_job();
    // Changing the file on the disk while the mission runs does not alter what the user agreed to.
    write(
        &in_mia,
        &[("shared.star", "print('Nightly', args['day'])\n")],
    );
    gives(checker, json!("ok"));
    let told = home.begins();
    assert!(told.contains("v1 ok"), "{told}");
    home.ends(Outcome::Completed);

    // Once the user has agreed to the new script, an automation can start it with arguments.
    bench.tell_in(space, "Once more");
    let _ = home.begins();
    home.calls("create_item", goal.clone()).unwrap();
    let second = json!({"item": 2, "kept_script": "shared", "args": {"day": "Sunday"}});
    home.calls("begin_mission", second).unwrap();
    home.ends(Outcome::Completed);
    let Proposal { id, terms, .. } = bench.now().proposals[0].clone();
    bench.does(ProposalCommand::Begin {
        proposal: id,
        title: "Check".into(),
        done_means: "Checked.".into(),
        terms: Box::new(terms),
    });
    let _ = home.begins();
    home.ends(Outcome::Completed);

    let automation = new_id();
    let plan = Plan {
        name: "Nightly".into(),
        wake: Wake::At {
            schedule: Schedule::Every { minutes: 60 },
            grace: jiff::SignedDuration::ZERO,
        },
        instructions: "Run the nightly workflow.".into(),
        run_in: RunIn::NewSession,
        precheck: None,
    };
    bench.does(AutomationCommand::Create {
        id: automation,
        space,
        plan,
    });
    bench.does(AutomationCommand::RunNow(automation));
    let run = bench.stage.enter();
    let _ = run.begins();
    run.calls("create_item", goal).unwrap();
    let started = json!({"item": 3, "kept_script": "shared", "args": {"day": "Monday"}});
    let told = run.calls("begin_mission", started).unwrap();
    assert!(told.contains("Its script leads it"), "{told}");
    run.ends(Outcome::Completed);
    run.leaves();
    let run = bench.stage.enter();
    let told = run.begins();
    assert!(told.contains("Nightly Monday"), "{told}");
    run.ends(Outcome::Completed);
    a_while();
    assert!(home.is_left_alone());
}

#[test]
fn ending_mia_while_a_script_call_probes_the_team_leaves_the_call_open() {
    let bench = Bench::new();
    let probe = bench.folder.path().join("slow-script-probe");
    let stage = bench.folder.path().display();
    script::write(
        &probe,
        &format!(
            r#"touch "{stage}/probing"; until [ -e "{stage}/probed" ]; do sleep 0.01; done; touch "{stage}/probe-done"; exit 1"#
        ),
    );
    let slow_id = AgentId("slow-script-probe".into());
    bench.does(Command::Set {
        name: AgentSettings::NAME.into(),
        value: json!(AgentSettings {
            custom: vec![CustomAgent {
                id: slow_id.clone(),
                name: "Slow".into(),
                program: probe.to_string_lossy().into_owned(),
                arguments: Vec::new(),
                mode: Mode::Chat,
            }],
            ..AgentSettings::default()
        }),
    });
    let slow = Who::Agent(AgentChoice {
        agent: slow_id,
        selection: Selection {
            model: Some("m".into()),
            options: Default::default(),
        },
    });
    let team = Team {
        id: new_id(),
        name: "Slow explore".into(),
        rows: vec![TeamRow {
            duty: Duty::Explore,
            entries: vec![slow.into(), Who::Agent(agent_of(OTHER)).into()],
            elsewhere: true,
        }],
    };

    let home = bench.led_by_with_team("print(agent('Check.', duty='explore'))", Some(team));
    home.exits();
    wait_until(|| bench.folder.path().join("probing").exists());
    assert!(bench.engine.quit(Duration::from_secs(2)));
    fs::write(bench.folder.path().join("probed"), "").unwrap();
    wait_until(|| bench.folder.path().join("probe-done").exists());
    fs::remove_file(&probe).unwrap();

    let later = bench.after_power_cut();
    let (member, told) = later.next_job();
    assert_eq!(member.agent, OTHER);
    assert!(told.contains("Check."), "{told}");
    gives(member, json!("checked"));
    let told = later.stage.enter().begins();
    assert!(told.contains("checked"), "{told}");
}

#[test]
fn engine_lists_and_keeps_workflows_for_project_and_global_spaces_and_rejects_traversal() {
    let bench = Bench::new();
    let bot = bench.bot("Ada");
    let project = bench.repository("decoder");
    let in_project = bench.joins(bot, project);
    let global = space(bot);

    bench
        .engine
        .keep_workflow(
            global,
            "triage".into(),
            "# Triage issues\nprint('global')\n".into(),
        )
        .wait()
        .unwrap();
    bench
        .engine
        .keep_workflow(
            in_project,
            "release".into(),
            "# Check release\nprint('project')\n".into(),
        )
        .wait()
        .unwrap();
    assert!(
        bench
            .engine
            .keep_workflow(in_project, "../escape".into(), "print('bad')\n".into())
            .wait()
            .is_err()
    );

    let listed_project = bench.engine.workflows(in_project).wait().unwrap();
    assert_eq!(
        listed_project,
        vec![
            KeptWorkflow {
                name: "release".into(),
                description: Some("Check release".into()),
                script: "# Check release\nprint('project')\n".into(),
                is_project: true,
            },
            KeptWorkflow {
                name: "triage".into(),
                description: Some("Triage issues".into()),
                script: "# Triage issues\nprint('global')\n".into(),
                is_project: false,
            },
        ]
    );
    let listed_global = bench.engine.workflows(global).wait().unwrap();
    assert_eq!(listed_global.len(), 1);
    assert_eq!(listed_global[0].name, "triage");
    assert!(!listed_global[0].is_project);

    bench.does(ProjectCommand::Trust {
        project,
        trusted: false,
    });
    assert_eq!(
        bench
            .engine
            .keep_workflow(in_project, "untrusted".into(), "print(1)\n".into())
            .wait(),
        Err(Refused::Agent(Obstacle::NotTrusted))
    );
    let untrusted_list = bench.engine.workflows(in_project).wait().unwrap();
    assert_eq!(untrusted_list, listed_global);
}

#[test]
fn stringified_json_report_results_are_coerced_when_workflow_schema_expects_structured_values() {
    let bench = Bench::new();
    let script = r#"
info = agent(
    "Count lines.",
    duty="explore",
    schema={
        "type": "object",
        "properties": {"lines": {"type": "integer"}},
        "required": ["lines"],
    },
)
print(info["lines"] + 1)
"#;
    let home = bench.led_by(script);
    let (member, _) = bench.next_job();
    member
        .calls(
            "report",
            json!({
                "succeeded": true,
                "text": "Counted 258 lines.",
                "result": "{\"lines\": 258}",
            }),
        )
        .unwrap();
    member.ends(Outcome::Completed);
    member.leaves();

    let told = home.begins();
    assert!(told.contains("259"), "{told}");
}

#[test]
fn optional_nulls_and_typed_strings_in_workflow_reports_are_coerced_in_process() {
    let bench = Bench::new();
    let script = r#"
info = agent(
    "Inspect module.",
    duty="explore",
    schema={
        "type": "object",
        "properties": {
            "lines": {"type": "integer"},
            "warning": {"type": "string"},
            "note": {"type": ["string", "null"]},
        },
        "required": ["lines"],
    },
)
print(info["lines"] + 1, "warning" in info, info["note"])
"#;
    let home = bench.led_by(script);
    let (member, _) = bench.next_job();
    member
        .calls(
            "report",
            json!({
                "succeeded": true,
                "text": "Inspected module.",
                "result": {
                    "lines": "41",
                    "warning": null,
                    "note": null,
                },
            }),
        )
        .unwrap();
    member.ends(Outcome::Completed);
    member.leaves();

    let told = home.begins();
    assert!(told.contains("42 False None"), "{told}");
}
