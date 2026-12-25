//! What every agent has to do in a mission, as the bot that leads it and as a member.

use std::{path::Path, process::Command};

use mia_domain::{
    Bot, BotCommand, BotId, Command as MiaCommand, Duty, Ending, Formation, Item, ItemState,
    MissionState, Mode, PermissionMode, Portrait, ProposalCommand, Session, SessionCommand,
    SessionState, Space, Team, TeamId, TeamRow, TeamSettings, Who, WishedMission, Words,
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
    wait_until(|| mia.now().sessions.iter().any(Session::is_undecided));

    let workbench = mia.now();
    let mission = &workbench.missions[0];
    assert_eq!(mission.state(), MissionState::Over(Ending::Reached));
    assert_eq!(mission.terms.formation, Formation::Swarm);
    let is_done = |item: &Item| *item.state() == ItemState::Done;
    assert!(workbench.parts_of(mission.id).all(is_done));
    let branch = &mission.worktree.branch;
    let git = |arguments: &[&str]| git(&mia.folder, arguments);
    assert_eq!(git(&["show", &format!("{branch}:parser.txt")]), "parse\n");
    assert_eq!(git(&["ls-tree", "--name-only", "main"]), "");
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
    wait_until(|| mia.now().sessions.iter().any(Session::is_undecided));

    let workbench = mia.now();
    let mission = &workbench.missions[0];
    assert_eq!(mission.state(), MissionState::Over(Ending::Reached));
    let output = mission.workflow.as_ref().unwrap().output.as_deref();
    assert_eq!(output, Some("Eva says: It is.\n"));
    assert_eq!(mission.members.len(), 2);
    let branch = &mission.worktree.branch;
    let parser = git(&mia.folder, &["show", &format!("{branch}:parser.txt")]);
    assert_eq!(parser, "parse\n");
}
