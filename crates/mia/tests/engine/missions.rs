//! Several agents that work at one goal.

use std::process::Command as Program;

use mia_domain::*;
use mock_api::{Answer, Failure};
use serde_json::{Value, json};

use crate::bench::*;

#[test]
fn a_bot_reaches_a_goal_with_three_members_on_two_agents() {
    let bench = Bench::new();
    let (project, folder) = bench.project("decoder");
    let bot = bench.bot("Ada");
    bench.does(BotCommand::Join { bot, project });
    let space = Space::in_project(bot, project);

    let says =
        |who: &str, answer: Answer| bench.mock.agent.push_for(format!("You are {who}"), answer);
    let calls = |who: &str, tool: &str, arguments: Value| {
        says(
            who,
            Answer::new().call(format!("mcp__mia__{tool}"), arguments),
        );
    };
    let ends = |who: &str| says(who, Answer::new().text("That is all for now."));
    let part = |title: &str, after: &[u32]| {
        json!({
            "title": title,
            "done_means": "It is written.",
            "owns": [format!("{title}.txt")],
            "after": after,
        })
    };
    let member = |name: &str, duty: &str, item: Option<u32>| {
        let mut member = json!({"name": name, "duty": duty, "task": "Do your part."});
        if let Some(item) = item {
            member["item"] = item.into();
        }
        member
    };
    let done = |item: u32| json!({"item": item, "state": "done"});
    let report = || json!({"succeeded": true, "text": "It is written."});

    // The manual comes after the parser and is made from it.
    let goal = json!({"title": "Decoder", "done_means": "Both files are there."});
    calls("Ada", "create_item", goal);
    calls("Ada", "begin_mission", json!({"item": 1}));
    ends("Ada");
    calls("Ada", "add_part", part("parser", &[]));
    calls("Ada", "add_part", part("manual", &[2]));
    calls("Ada", "add_member", member("Parser", "build", Some(2)));
    calls("Ada", "add_member", member("Manual", "build", Some(3)));
    ends("Ada");
    for (name, command) in [
        ("Parser", "echo parse > parser.txt"),
        ("Manual", "cat parser.txt parser.txt > manual.txt"),
    ] {
        let write = json!({"command": command, "description": "Write it"});
        says(name, Answer::new().call("Bash", write));
        calls(name, "report", report());
        ends(name);
    }
    calls("Ada", "update_item", done(2));
    ends("Ada");
    calls("Ada", "update_item", done(3));
    let begins = Answer::new().text("Both are good.").hold("another agent");
    says("Ada", begins.text(" That is all for now."));
    bench.tell_in(space, "Make the decoder");
    let is_done = |item: &&Item| *item.state() == ItemState::Done;
    let workbench = bench.sees(|it| it.items.iter().filter(is_done).count() == 2);

    // Now everybody is silent, and mia tells whoever leads.
    let codex = agent("codex");
    bench.does(BotCommand::Edit(Bot {
        agent: codex.clone(),
        ..workbench.bot(bot).unwrap().clone()
    }));
    calls("Ada", "add_member", member("Judge", "review", None));
    ends("Ada");
    calls("Judge", "report", report());
    ends("Judge");
    calls("Ada", "end_mission", json!({"reached": true}));
    ends("Ada");
    bench.mock.release("another agent");
    let workbench = bench.sees(|it| it.sessions.iter().any(Session::is_undecided));

    let mission = &workbench.missions[0];
    assert_eq!(mission.state(), MissionState::Over(Ending::Reached));
    let agents = mission.members.iter().map(|member| {
        let session = workbench.session(member.session).unwrap();
        session.agent.agent.clone()
    });
    let claude = agent(CLAUDE).agent;
    assert_eq!(
        agents.collect::<Vec<_>>(),
        [claude.clone(), claude, codex.agent]
    );
    let git = |args: &[&str]| {
        let output = Program::new("git").current_dir(&folder).args(args).output();
        String::from_utf8(output.unwrap().stdout).unwrap()
    };
    let branch = &mission.worktree.branch;
    let files = git(&["ls-tree", "--name-only", branch]);
    assert_eq!(files, "manual.txt\nparser.txt\n");
    let manual = git(&["show", &format!("{branch}:manual.txt")]);
    assert_eq!(manual, "parse\nparse\n");
    assert_eq!(git(&["ls-tree", "--name-only", "main"]), "");
    let change = workbench.sessions.iter().find(|it| it.is_undecided());
    assert_eq!(change.unwrap().title, "Decoder");
}

#[test]
fn another_agent_goes_on_when_that_of_a_member_has_reached_its_limit() {
    let bench = Bench::new();
    let (project, folder) = bench.project("decoder");
    let bot = bench.bot("Ada");
    bench.does(BotCommand::Join { bot, project });
    let team = Team {
        id: uuid::Uuid::new_v4().into(),
        name: "Every day".into(),
        rows: vec![TeamRow {
            duty: Duty::Build,
            entries: ["codex", CLAUDE]
                .map(|it| Who::Agent(agent(it)).into())
                .into(),
            elsewhere: true,
        }],
    };
    let teams = TeamSettings {
        usual: Some(team.id),
        teams: vec![team],
        ..TeamSettings::default()
    };
    bench.does(Command::Set {
        name: TeamSettings::NAME.into(),
        value: serde_json::to_value(teams).unwrap(),
    });

    let mock = &bench.mock.agent;
    mock.always(Answer::new().text("I see."));
    let calls = |who: &str, tool: &str, arguments: Value| {
        let answer = Answer::new().call(format!("mcp__mia__{tool}"), arguments);
        mock.push_for(format!("You are {who}"), answer);
    };
    let goal = json!({"title": "Decoder", "done_means": "It decodes."});
    calls("Ada", "create_item", goal);
    calls("Ada", "begin_mission", json!({"item": 1}));
    mock.push_for("You are Ada", Answer::new().text("It has begun."));
    let part = json!({"title": "Parser", "done_means": "It parses.", "owns": ["parser.txt"]});
    calls("Ada", "add_part", part);
    let member = json!({"name": "Parser", "duty": "build", "task": "Write it.", "item": 2});
    calls("Ada", "add_member", member);
    let limit = Failure::new(429, "The usage limit has been reached")
        .kind("usage_limit_reached")
        .header("x-codex-primary-used-percent", "100")
        .header("x-codex-primary-window-minutes", "300")
        .header("x-codex-primary-reset-at", "1893456000");
    mock.push_for("You are Parser", limit);
    let write = json!({"command": "echo parse > parser.txt", "description": "Write it"});
    mock.push_for("You are Parser", Answer::new().call("Bash", write));
    let report = json!({"succeeded": true, "text": "It is written."});
    calls("Parser", "report", report);

    let space = Space::in_project(bot, project);
    bench.tell_in(space, "Make the decoder");
    let has_reported = |it: &Session| it.verdict == Some(Verdict::Succeeded);
    bench.sees(|workbench| workbench.sessions.iter().any(has_reported));
    let done = json!({"item": 2, "state": "done"});
    calls("Ada", "update_item", done);
    bench.tell_in(space, "Is it good?");
    let is_done = |item: &Item| item.number == 2 && *item.state() == ItemState::Done;
    let workbench = bench.sees(|workbench| workbench.items.iter().any(is_done));

    let mission = &workbench.missions[0];
    let members = mission.members.iter().map(|member| {
        let session = workbench.session(member.session).unwrap();
        (&*session.title, &*session.agent.agent.0)
    });
    let members: Vec<_> = members.collect();
    assert_eq!(members, [("Parser", "codex"), ("Parser (2)", CLAUDE)]);
    let mut git = Program::new("git");
    let file = format!("{}:parser.txt", mission.worktree.branch);
    let file = git.current_dir(&folder).args(["show", &file]).output();
    assert_eq!(file.unwrap().stdout, b"parse\n");
}

#[test]
fn a_workflow_reviews_files_in_parallel_and_goes_on_after_a_restart() {
    let bench = Bench::new();
    let (project, folder) = bench.project("decoder");
    let bot = bench.bot("Ada");
    bench.does(BotCommand::Join { bot, project });
    let team = Team {
        id: uuid::Uuid::new_v4().into(),
        name: "Mixed".into(),
        rows: vec![
            TeamRow {
                duty: Duty::Review,
                entries: vec![Who::Agent(agent("codex")).into()],
                elsewhere: true,
            },
            TeamRow {
                duty: Duty::Build,
                entries: vec![
                    TeamEntry {
                        who: Who::Agent(agent("codex")),
                        good_for: "routine".into(),
                    },
                    TeamEntry {
                        who: Who::Agent(agent(CLAUDE)),
                        good_for: "fixes".into(),
                    },
                ],
                elsewhere: true,
            },
        ],
    };
    let teams = TeamSettings {
        usual: Some(team.id),
        teams: vec![team],
        ..TeamSettings::default()
    };
    bench.does(Command::Set {
        name: TeamSettings::NAME.into(),
        value: serde_json::to_value(teams).unwrap(),
    });

    let script = r#"
def check(file):
    form = {"type": "array", "items": {"type": "string"}}
    problems = agent("Review %s." % file, duty="review", schema=form, name="Rev-" + file)
    if not problems:
        return file + ": clean"
    agent("Fix %s." % file, duty="build", entry="fixes", name="Fix-" + file)
    left = agent("Check %s again." % file, duty="review", schema=form, name="Rev-" + file)
    return "%s: %d left" % (file, len(left))

phase("Find")
files = agent("Find files.", duty="explore", name="Scout", schema={"type": "array", "items": {"type": "string"}})
phase("Review")
for line in parallel(files, check):
    print(line)
"#;

    let mock = &bench.mock.agent;
    let says = |who: &str, answer: Answer| mock.push_for(format!("You are {who}"), answer);
    let calls = |who: &str, tool: &str, arguments: Value| {
        says(
            who,
            Answer::new().call(format!("mcp__mia__{tool}"), arguments),
        );
    };
    let ends = |who: &str| says(who, Answer::new().text("Done."));
    let report = |text: &str, result: Value| {
        let mut report = json!({"succeeded": true, "text": text});
        if !result.is_null() {
            report["result"] = result;
        }
        report
    };

    calls(
        "Ada",
        "create_item",
        json!({"title": "Decoder", "done_means": "Reviewed."}),
    );
    calls(
        "Ada",
        "begin_mission",
        json!({"item": 1, "formation": "workflow", "script": script}),
    );
    ends("Ada");
    calls(
        "Scout",
        "report",
        report("Two files.", json!(["a.txt", "b.txt"])),
    );
    ends("Scout");
    calls(
        "Rev-a.txt",
        "report",
        report("Needs a.txt.", json!(["missing"])),
    );
    ends("Rev-a.txt");
    calls("Rev-b.txt", "report", report("Clean.", json!([])));
    ends("Rev-b.txt");
    let write = json!({"command": "echo fixed > a.txt", "description": "Fix a.txt"});
    says("Fix-a.txt", Answer::new().call("Bash", write));
    calls("Fix-a.txt", "report", report("Fixed.", Value::Null));
    ends("Fix-a.txt");
    says(
        "Rev-a.txt",
        Answer::new()
            .hold("before restart")
            .call("mcp__mia__report", report("All clear.", json!([]))),
    );
    calls("Rev-a.txt", "report", report("All clear.", json!([])));
    ends("Rev-a.txt");
    ends("Ada");

    let space = Space::in_project(bot, project);
    bench.tell_in(space, "Review the decoder");
    let workbench = bench.sees(|it| !it.proposals.is_empty());
    let proposal = workbench.proposals[0].clone();
    bench.does(ProposalCommand::Begin {
        proposal: proposal.id,
        title: "Decoder".into(),
        done_means: "Reviewed.".into(),
        terms: Box::new(proposal.terms),
    });

    // Wait until Fix-a.txt's work is joined and Rev-a.txt has begun its second turn, then restart.
    bench.sees(|it| {
        let joined = it
            .items
            .iter()
            .any(|item| item.part.is_some() && *item.state() == ItemState::Done);
        let reviewing_again = it
            .sessions
            .iter()
            .any(|s| s.title == "Rev-a.txt" && s.state == SessionState::Working);
        joined && reviewing_again
    });
    let bench = bench.restart();
    bench.mock.release("before restart");
    let restarted = bench.sees(|_| true);
    for session in &restarted.sessions {
        if session.state == (SessionState::Stopped { interrupted: true }) {
            bench.does(SessionCommand::Resume(session.id));
        }
    }

    let workbench = bench.sees(|it| it.sessions.iter().any(Session::is_undecided));
    let mission = &workbench.missions[0];
    assert_eq!(mission.state(), MissionState::Over(Ending::Reached));
    let workflow = mission.workflow.as_ref().unwrap();
    assert_eq!(
        workflow.output.as_deref(),
        Some("a.txt: 0 left\nb.txt: clean\n")
    );
    let agents: Vec<_> = mission
        .members
        .iter()
        .map(|member| {
            let session = workbench.session(member.session).unwrap();
            (session.title.clone(), session.agent.agent.0.clone())
        })
        .collect();
    assert!(
        agents.contains(&("Rev-a.txt".into(), "codex".into())),
        "{agents:?}"
    );
    assert!(
        agents.contains(&("Rev-b.txt".into(), "codex".into())),
        "{agents:?}"
    );
    assert!(
        agents.contains(&("Fix-a.txt".into(), CLAUDE.into())),
        "{agents:?}"
    );
    let mut git = Program::new("git");
    let file = format!("{}:a.txt", mission.worktree.branch);
    let file = git.current_dir(&folder).args(["show", &file]).output();
    assert_eq!(file.unwrap().stdout, b"fixed\n");
}
