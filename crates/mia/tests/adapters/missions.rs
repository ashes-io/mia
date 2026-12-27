//! What every agent has to do in a mission, as the bot that leads it and as a member.

use std::{path::Path, process::Command};

use mia_domain::{
    Bot, BotCommand, BotId, Command as MiaCommand, Duty, Ending, Formation, Item, ItemState,
    MissionState, Mode, PermissionMode, Portrait, ProposalCommand, SessionCommand, SessionState,
    Space, Team, TeamId, TeamRow, TeamSettings, Who, WishedMission, Words,
};
use mock_api::Answer;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    bench::{Subject, wait_until},
    whole::Whole,
};

fn git(folder: &Path, arguments: &[&str]) -> String {
    let mut git = Command::new("git");
    let output = git.current_dir(folder).args(arguments).output().unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

/// mia with a bot Ada in an empty repository.
fn with_ada(subject: &'static Subject) -> (Whole, Space, TeamId) {
    let mia = Whole::open(subject);
    git(&mia.folder, &["init", "-q", "-b", "main"]);
    git(&mia.folder, &["config", "user.name", "Lin"]);
    git(&mia.folder, &["config", "user.email", "lin@example.com"]);
    git(
        &mia.folder,
        &["commit", "-q", "--allow-empty", "-m", "Begin"],
    );
    let bot: BotId = Uuid::new_v4().into();
    mia.does(BotCommand::Create {
        bot: Bot {
            id: bot,
            name: "Ada".into(),
            position: String::new(),
            job: "Keeps the decoder fast.".into(),
            portrait: Portrait::for_new_bot(None, &[]),
            agent: mia.agent(),
            mode: Some(Mode::Chat),
            permission: PermissionMode::FullAccess,
            paused: false,
            paused_in: Default::default(),
            browser: true,
        },
        identity: "You are patient.".into(),
    });
    let project = mia.project;
    mia.does(BotCommand::Join { bot, project });
    let space = Space::in_project(bot, project);
    let team = Team {
        id: Uuid::new_v4().into(),
        name: "Own".into(),
        rows: vec![TeamRow {
            duty: Duty::Review,
            entries: vec![Who::AsTheBot.into()],
            elsewhere: false,
        }],
    };
    let team_id = team.id;
    let teams = TeamSettings {
        usual: Some(team.id),
        teams: vec![team],
        ..TeamSettings::default()
    };
    mia.does(MiaCommand::Set {
        name: TeamSettings::NAME.into(),
        value: serde_json::to_value(teams).unwrap(),
    });
    (mia, space, team_id)
}

/// The user asks for a mission in this formation, and agrees to what the bot proposes.
fn begins(mia: &Whole, space: Space, formation: Formation, team: Option<TeamId>) {
    let wish = WishedMission { formation, team };
    mia.does(SessionCommand::Say {
        session: mia.now().home(space).unwrap().id,
        words: Words {
            wish: Some(wish),
            ..Words::from("Make the decoder")
        },
        steer: false,
    });
    wait_until(|| mia.now().proposal_in(space).is_some());
    let proposal = mia.now().proposals[0].clone();
    mia.does(ProposalCommand::Begin {
        proposal: proposal.id,
        title: "Decoder".into(),
        done_means: "It decodes.".into(),
        terms: Box::new(proposal.terms),
    });
}

pub fn a_goal_is_reached_with_a_member(subject: &'static Subject) {
    let (mia, space, team_id) = with_ada(subject);
    let says = |who: &str, answer| mia.mock.agent.push_for(format!("You are {who}"), answer);
    let calls = |who: &str, tool: &str, arguments: Value| says(who, mia.call(tool, arguments));
    let ends = |who: &str| says(who, Answer::new().text("That is all for now."));
    let goal = json!({"title": "Decoder", "done_means": "It decodes."});
    let part = json!({"title": "Parser", "done_means": "It parses.", "owns": ["parser.txt"]});
    let member = json!({"name": "Parser", "duty": "build", "task": "Write it.", "item": 2});
    calls("Ada", "create_item", goal);
    calls("Ada", "begin_mission", json!({"item": 1}));
    ends("Ada");
    calls("Ada", "add_part", part);
    calls("Ada", "add_member", member);
    ends("Ada");
    let write = "echo parse > parser.txt";
    let (tool, arguments) = (subject.shell)(write, PermissionMode::FullAccess);
    says("Parser", Answer::new().hold("report").call(tool, arguments));
    calls(
        "Parser",
        "report",
        json!({"succeeded": true, "text": "It is written."}),
    );
    ends("Parser");
    calls(
        "review",
        "judge",
        json!({"item": 2, "passed": true, "checked": "It parses."}),
    );
    ends("review");
    calls("Ada", "end_mission", json!({"reached": true}));
    ends("Ada");

    begins(&mia, space, Formation::Swarm, Some(team_id));
    // What comes during a turn is read in it, and here the report is for the next one.
    wait_until(|| {
        let workbench = mia.now();
        let home = workbench.home(space);
        let is_idle = home.is_some_and(|home| matches!(home.state, SessionState::Idle(Some(_))));
        is_idle
            && workbench
                .mission_in(space)
                .is_some_and(|it| !it.members.is_empty())
    });
    mia.mock.release("report");
    wait_until(|| {
        mia.now()
            .missions
            .first()
            .is_some_and(|m| m.state() == MissionState::Over(Ending::Reached))
    });

    let workbench = mia.now();
    let mission = &workbench.missions[0];
    assert_eq!(mission.state(), MissionState::Over(Ending::Reached));
    assert_eq!(mission.terms.formation, Formation::Swarm);
    let is_done = |item: &Item| *item.state() == ItemState::Done;
    assert!(workbench.parts_of(mission.id).all(is_done));
    let git = |arguments: &[&str]| git(&mia.folder, arguments);
    assert_eq!(git(&["show", "main:parser.txt"]), "parse\n");
}

pub fn a_script_has_an_agent_look_again_at_what_another_has_changed(subject: &'static Subject) {
    let (mia, space, _) = with_ada(subject);
    let says = |who: &str, answer| mia.mock.agent.push_for(format!("You are {who}"), answer);
    let calls = |who: &str, tool: &str, arguments: Value| says(who, mia.call(tool, arguments));
    let ends = |who: &str| says(who, Answer::new().text("That is all for now."));
    let runs = |who: &str, command: &str| {
        let (tool, arguments) = (subject.shell)(command, PermissionMode::FullAccess);
        says(who, Answer::new().call(tool, arguments));
    };
    let script = r#"
form = {"type": "array", "items": {"type": "string"}}
files = agent("What is missing?", duty="review", name="Eva", schema=form)
agent("Write %s." % files[0], duty="build", name="Tom")
print("Eva says:", agent("Is it there now?", duty="review", name="Eva"))
"#;
    let goal = json!({"title": "Decoder", "done_means": "It decodes."});
    calls("Ada", "create_item", goal);
    let mission = json!({"item": 1, "formation": "workflow", "script": script});
    calls("Ada", "begin_mission", mission);
    ends("Ada");
    let report = |text: &str, result: Value| {
        let mut report = json!({"succeeded": true, "text": text});
        if !result.is_null() {
            report["result"] = result;
        }
        report
    };
    // The first result does not have the right form.
    calls("Eva", "report", report("The parser.", json!("parser.txt")));
    calls(
        "Eva",
        "report",
        report("The parser.", json!(["parser.txt"])),
    );
    ends("Eva");
    runs("Tom", "echo parse > parser.txt");
    calls("Tom", "report", report("It is written.", Value::Null));
    ends("Tom");
    runs("Eva", "cat parser.txt");
    calls("Eva", "report", report("It is.", Value::Null));
    ends("Eva");
    ends("Ada");
    begins(&mia, space, Formation::Workflow, None);
    wait_until(|| {
        mia.now()
            .missions
            .first()
            .is_some_and(|m| m.state() == MissionState::Over(Ending::Reached))
    });

    let workbench = mia.now();
    let mission = &workbench.missions[0];
    assert_eq!(mission.state(), MissionState::Over(Ending::Reached));
    let output = mission.workflow.as_ref().unwrap().output.as_deref();
    assert_eq!(output, Some("Eva says: It is.\n"));
    assert_eq!(mission.members.len(), 2);
    let parser = git(&mia.folder, &["show", "main:parser.txt"]);
    assert_eq!(parser, "parse\n");
}

#[test]
fn five_agents_reach_a_goal_together() {
    use std::collections::BTreeSet;

    use mia_domain::{AgentChoice, AgentId, Limits, Outcome, Selection};

    use crate::{
        antigravity::ANTIGRAVITY, claude::CLAUDE, codex::CODEX, opencode::OPENCODE, pi::MESSAGES,
    };

    let subjects = [&OPENCODE, &CLAUDE, &CODEX, &MESSAGES, &ANTIGRAVITY];
    let mia = Whole::open_all(&subjects);
    mia.does(MiaCommand::Set {
        name: Limits::NAME.into(),
        value: json!({"sessions": 6}),
    });
    git(&mia.folder, &["init", "-q", "-b", "main"]);
    git(&mia.folder, &["config", "user.name", "Lin"]);
    git(&mia.folder, &["config", "user.email", "lin@example.com"]);
    git(
        &mia.folder,
        &["commit", "-q", "--allow-empty", "-m", "Begin"],
    );

    let bot: BotId = Uuid::new_v4().into();
    mia.does(BotCommand::Create {
        bot: Bot {
            id: bot,
            name: "Ada".into(),
            position: String::new(),
            job: "Coordinates all five agents.".into(),
            portrait: Portrait::for_new_bot(None, &[]),
            agent: mia.agent(),
            mode: Some(Mode::Chat),
            permission: PermissionMode::FullAccess,
            paused: false,
            paused_in: Default::default(),
            browser: true,
        },
        identity: "You are steady.".into(),
    });
    let project = mia.project;
    mia.does(BotCommand::Join { bot, project });
    let space = Space::in_project(bot, project);

    let choice = |id: &str| {
        Who::Agent(AgentChoice {
            agent: AgentId(id.into()),
            selection: Selection::default(),
        })
        .into()
    };
    let team = Team {
        id: Uuid::new_v4().into(),
        name: "All five".into(),
        rows: vec![
            TeamRow {
                duty: Duty::Explore,
                entries: vec![choice("antigravity")],
                elsewhere: false,
            },
            TeamRow {
                duty: Duty::Build,
                entries: vec![choice("claude"), choice("codex"), choice("pi")],
                elsewhere: false,
            },
            TeamRow {
                duty: Duty::Review,
                entries: vec![choice("antigravity")],
                elsewhere: false,
            },
        ],
    };
    let team_id = team.id;
    mia.does(MiaCommand::Set {
        name: TeamSettings::NAME.into(),
        value: serde_json::to_value(TeamSettings {
            usual: Some(team_id),
            teams: vec![team],
            ..TeamSettings::default()
        })
        .unwrap(),
    });

    let says = |who: &str, answer| mia.mock.agent.push_for(who, answer);
    let calls_on = |subject: &Subject, who: &str, tool: &str, arguments: Value| {
        let (tool, arguments) = (subject.tool_of_mia)(tool, arguments);
        says(who, Answer::new().call(tool, arguments))
    };
    let runs_on = |subject: &Subject, who: &str, command: &str| {
        let (tool, arguments) = (subject.shell)(command, PermissionMode::FullAccess);
        says(who, Answer::new().call(tool, arguments))
    };
    let ends = |who: &str| says(who, Answer::new().text("Done for now."));

    // Ada (OpenCode) creates the goal and starts an Orchestrator mission.
    calls_on(
        &OPENCODE,
        "# You are Ada",
        "create_item",
        json!({"title": "Decoder", "done_means": "alpha, beta and gamma exist."}),
    );
    calls_on(
        &OPENCODE,
        "# You are Ada",
        "begin_mission",
        json!({"item": 1, "formation": "orchestrator"}),
    );
    ends("# You are Ada");

    // Turn 2: Scout (Antigravity CLI) explores first.
    calls_on(
        &OPENCODE,
        "# You are Ada",
        "add_member",
        json!({"name": "Scout", "duty": "explore", "task": "Inspect repo."}),
    );
    ends("# You are Ada");

    runs_on(
        &ANTIGRAVITY,
        "You are Scout, a worker in Mia",
        "git status --short",
    );
    calls_on(
        &ANTIGRAVITY,
        "You are Scout, a worker in Mia",
        "report",
        json!({"succeeded": true, "text": "Clean repository."}),
    );
    ends("You are Scout, a worker in Mia");

    // Turn 3: Ada plans parts #2 (Claude, reviewed by Antigravity), #3 (Codex), #4 (Pi).
    calls_on(
        &OPENCODE,
        "# You are Ada",
        "add_part",
        json!({"title": "alpha", "done_means": "alpha.txt", "owns": ["alpha.txt"], "judges": ["review"]}),
    );
    calls_on(
        &OPENCODE,
        "# You are Ada",
        "add_part",
        json!({"title": "beta", "done_means": "beta.txt", "owns": ["beta.txt"], "after": [2]}),
    );
    calls_on(
        &OPENCODE,
        "# You are Ada",
        "add_part",
        json!({"title": "gamma", "done_means": "gamma.txt", "owns": ["gamma.txt"], "after": [3]}),
    );
    calls_on(
        &OPENCODE,
        "# You are Ada",
        "add_member",
        json!({"name": "Alpha", "duty": "build", "task": "Write alpha.", "item": 2, "who": 1}),
    );
    calls_on(
        &OPENCODE,
        "# You are Ada",
        "add_member",
        json!({"name": "Beta", "duty": "build", "task": "Write beta.", "item": 3, "who": 2}),
    );
    calls_on(
        &OPENCODE,
        "# You are Ada",
        "add_member",
        json!({"name": "Gamma", "duty": "build", "task": "Write gamma.", "item": 4, "who": 3}),
    );
    ends("# You are Ada");

    // Alpha (Claude Code) builds alpha.txt; Antigravity reviews and approves #2.
    runs_on(
        &CLAUDE,
        "You are Alpha, a worker in Mia",
        "echo alpha > alpha.txt",
    );
    calls_on(
        &CLAUDE,
        "You are Alpha, a worker in Mia",
        "report",
        json!({"succeeded": true, "text": "alpha written."}),
    );
    ends("You are Alpha, a worker in Mia");

    runs_on(&ANTIGRAVITY, "## Your duty: review", "git show --stat");
    calls_on(
        &ANTIGRAVITY,
        "## Your duty: review",
        "judge",
        json!({"item": 2, "passed": true, "checked": "alpha.txt verified."}),
    );
    ends("## Your duty: review");

    // Ada hears #2 joined.
    ends("# You are Ada");

    // Beta (Codex) builds beta.txt after #2 joins.
    runs_on(
        &CODEX,
        "You are Beta, a worker in Mia",
        "echo beta > beta.txt",
    );
    let (beta_report, beta_args) = (CODEX.tool_of_mia)(
        "report",
        json!({"succeeded": true, "text": "beta written."}),
    );
    says(
        "You are Beta, a worker in Mia",
        Answer::new()
            .hold("alpha-joined")
            .call(beta_report, beta_args),
    );
    ends("You are Beta, a worker in Mia");

    // Ada marks #3 done, unblocking Gamma (Pi).
    calls_on(
        &OPENCODE,
        "# You are Ada",
        "update_item",
        json!({"item": 3, "state": "done"}),
    );
    ends("# You are Ada");

    // Gamma (Pi) builds gamma.txt after #3 is done.
    runs_on(
        &MESSAGES,
        "You are Gamma, a worker in Mia",
        "echo gamma > gamma.txt",
    );
    calls_on(
        &MESSAGES,
        "You are Gamma, a worker in Mia",
        "report",
        json!({"succeeded": true, "text": "gamma written."}),
    );
    ends("You are Gamma, a worker in Mia");

    // Ada marks #4 done and closes the mission when silent.
    calls_on(
        &OPENCODE,
        "# You are Ada",
        "update_item",
        json!({"item": 4, "state": "done"}),
    );
    ends("# You are Ada");
    calls_on(
        &OPENCODE,
        "# You are Ada",
        "end_mission",
        json!({"reached": true}),
    );
    ends("# You are Ada");

    begins(&mia, space, Formation::Orchestrator, Some(team_id));
    wait_until(|| {
        let wb = mia.now();
        let alpha_done = wb
            .items
            .iter()
            .any(|it| it.number == 2 && *it.state() == ItemState::Done);
        let ada_idle = wb
            .home(space)
            .is_some_and(|s| s.state == SessionState::Idle(Some(Outcome::Completed)));
        alpha_done && ada_idle
    });
    mia.mock.release("alpha-joined");
    wait_until(|| {
        mia.now()
            .missions
            .first()
            .is_some_and(|m| m.state() == MissionState::Over(Ending::Reached))
    });

    let wb = mia.now();
    let mission = &wb.missions[0];
    assert_eq!(mission.state(), MissionState::Over(Ending::Reached));
    let mut seen_agents = BTreeSet::from([wb.home(space).unwrap().agent.agent.0.clone()]);
    for member in &mission.members {
        let session = wb.session(member.session).unwrap();
        seen_agents.insert(session.agent.agent.0.clone());
    }
    assert_eq!(
        seen_agents,
        BTreeSet::from([
            "claude".into(),
            "codex".into(),
            "pi".into(),
            "antigravity".into(),
            "opencode".into(),
        ])
    );
    for name in ["alpha", "beta", "gamma"] {
        let shown = git(&mia.folder, &["show", &format!("main:{name}.txt")]);
        assert_eq!(shown, format!("{name}\n"));
    }
}
