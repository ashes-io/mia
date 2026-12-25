//! What every agent has to do in a mission, as the bot that leads it and as a member.

use std::process::Command;

use mia_domain::{
    Bot, BotCommand, BotId, Command as MiaCommand, Duty, Ending, Formation, Item, ItemState,
    MissionState, Mode, PermissionMode, Portrait, ProposalCommand, Session, SessionCommand,
    SessionState, Space, Team, TeamRow, TeamSettings, Who, WishedMission, Words,
};
use mock_api::Answer;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    bench::{Subject, wait_until},
    whole::Whole,
};

pub fn a_goal_is_reached_with_a_member(subject: &'static Subject) {
    let mia = Whole::open(subject);
    let git = |arguments: &[&str]| {
        let mut git = Command::new("git");
        let output = git
            .current_dir(&mia.folder)
            .args(arguments)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["config", "user.name", "Lin"]);
    git(&["config", "user.email", "lin@example.com"]);
    git(&["commit", "-q", "--allow-empty", "-m", "Begin"]);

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

    let wish = WishedMission {
        formation: Formation::Swarm,
        team: Some(team_id),
    };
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
    assert_eq!(git(&["show", &format!("{branch}:parser.txt")]), "parse\n");
    assert_eq!(git(&["ls-tree", "--name-only", "main"]), "");
}
