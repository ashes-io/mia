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
    let workbench = bench.sees(|it| {
        it.missions
            .first()
            .is_some_and(|m| m.state() == MissionState::Over(Ending::Reached))
    });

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
    let files = git(&["ls-tree", "--name-only", "main"]);
    assert_eq!(files, "manual.txt\nparser.txt\n");
    let manual = git(&["show", "main:manual.txt"]);
    assert_eq!(manual, "parse\nparse\n");
    let change = workbench.session(mission.landing.unwrap()).unwrap();
    assert_eq!(change.title, "Decoder");
    assert_eq!(
        change.landing.as_ref().unwrap().state,
        LandingState::Decided(Fate::Merged)
    );
}

#[test]
fn another_agent_goes_on_when_that_of_a_member_has_reached_its_limit() {
    let bench = Bench::new();
    let (project, folder) = bench.project("decoder");
    let bot = bench.bot("Ada");
    bench.does(BotCommand::Join { bot, project });
    bench.has_team(&[(Duty::Build, &["codex", CLAUDE])]);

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

    let workbench = bench.sees(|it| {
        it.missions
            .first()
            .is_some_and(|m| m.state() == MissionState::Over(Ending::Reached))
    });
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
    let file = git
        .current_dir(&folder)
        .args(["show", "main:a.txt"])
        .output();
    assert_eq!(file.unwrap().stdout, b"fixed\n");
}

#[test]
fn four_agents_agree_on_their_board_and_reach_a_goal() {
    let bench = Bench::new();
    bench.does(Command::Set {
        name: Limits::NAME.into(),
        value: json!({"sessions": 5}),
    });
    let (project, folder) = bench.project("decoder");
    let bot = bench.bot("Ada");
    bench.does(BotCommand::Join { bot, project });
    let space = Space::in_project(bot, project);
    let builders = [CLAUDE, "codex", "pi"];
    bench.has_team(&[(Duty::Build, &builders), (Duty::Review, &["antigravity"])]);

    let mock = &bench.mock.agent;
    mock.always(Answer::new().text("I see."));
    let calls = |who: &str, answer: Answer, tool: &str, arguments: Value| {
        let (tool, arguments) = match who {
            "Max" => (
                "call_mcp_tool".into(),
                json!({"ServerName": "mia", "ToolName": tool, "Arguments": arguments}),
            ),
            _ => (format!("mcp__mia__{tool}"), arguments),
        };
        mock.push_for(format!("You are {who}"), answer.call(tool, arguments));
    };
    let goal = json!({"title": "Decoder", "done_means": "All count in the same way."});
    calls("Ada", Answer::new(), "create_item", goal);
    let begin = json!({"item": 1, "formation": "swarm"});
    calls("Ada", Answer::new(), "begin_mission", begin);
    mock.push_for("You are Ada", Answer::new().text("It has begun."));
    let names = ["Ida", "Kim", "Lou", "Max"];
    for name in &names[..3] {
        let part = json!({"title": name, "done_means": "It counts.", "owns": [name]});
        calls("Ada", Answer::new(), "add_part", part);
    }
    for (nth, name) in (1..).zip(names) {
        let member = match nth {
            4 => json!({"name": name, "duty": "review", "task": "Look at all of it"}),
            _ => json!({
                "name": name,
                "duty": "build",
                "task": "Do your part",
                "item": nth + 1,
                "who": nth,
            }),
        };
        calls("Ada", Answer::new(), "add_member", member);
    }

    // Each names the next one, and everybody is there by then.
    let post_of = |n: usize| format!("{} counts from {n}", names[n]);
    for (n, name) in names.into_iter().enumerate() {
        let post = json!({"text": post_of(n), "wakes": [names[(n + 1) % 4]]});
        let answer = Answer::new().hold("all are there");
        calls(name, answer, "post", post);
        mock.push_for(format!("You are {name}"), Answer::new().text("Waiting."));

        // What was said to others they find on the board, and then they go on.
        let answer = Answer::new().hold("the user has spoken");
        calls(name, answer, "read_board", json!({}));
        let write = format!("echo 0 > {name}");
        let shell = match name {
            "Ida" => Some(("Bash", json!({"command": write, "description": "Write it"}))),
            "Kim" => Some(("exec_command", json!({"cmd": write}))),
            "Lou" => Some(("bash", json!({"command": write}))),
            _ => None,
        };
        if let Some((tool, arguments)) = shell {
            mock.push_for(
                format!("You are {name}"),
                Answer::new().call(tool, arguments),
            );
        }
        let report = json!({"succeeded": true, "text": "It counts from 0."});
        calls(name, Answer::new(), "report", report);
    }
    for item in 2..=4 {
        let judged = json!({"item": item, "passed": true, "checked": "It counts from 0."});
        let call = json!({"ServerName": "mia", "ToolName": "judge", "Arguments": judged});
        mock.push_for(
            format!("Judge the work on #{item},"),
            Answer::new().call("call_mcp_tool", call),
        );
    }
    bench.tell_in(space, "Agree on how to count");
    let is_there = |mission: &Mission| mission.members.len() == names.len();
    bench.sees(|workbench| workbench.missions.iter().any(is_there));
    bench.mock.release("all are there");
    let is_heard =
        |it: &&Message| matches!(it.kind, Kind::Post(_)) && it.delivery == Delivery::Delivered;
    let workbench = bench.sees(|it| it.messages.iter().filter(is_heard).count() == names.len());
    bench.does(Command::Post {
        mission: workbench.missions[0].id,
        words: "All count from 0".into(),
        names: vec![Named::Everybody],
        answers: None,
    });
    bench.mock.release("the user has spoken");
    let has_reported = |it: &&Session| it.verdict == Some(Verdict::Succeeded);
    bench.sees(|it| it.sessions.iter().filter(has_reported).count() == names.len());
    let requests = mock.requests();
    for (n, name) in names.into_iter().enumerate() {
        let of_it = |it: &&mock_api::Request| it.mentions(&format!("You are {name}"));
        let last = requests.iter().rfind(of_it).unwrap();
        for text in (0..names.len()).filter(|other| *other != n).map(post_of) {
            assert!(last.mentions(&text), "{name} does not know: {text}");
        }
        let session = workbench.missions[0].members[n].session;
        bench.sees_entry(session, &Entry::User("All count from 0".into()));
    }

    let is_done = |item: &&Item| *item.state() == ItemState::Done;
    let workbench = bench.sees(|it| it.items.iter().filter(is_done).count() == 3);
    let board = workbench.board(workbench.missions[0].id).unwrap();
    let judgements = board
        .all()
        .into_iter()
        .filter(|it| {
            matches!(
                it,
                OnBoard::Message(Message {
                    kind: Kind::Judgement { passed: true },
                    ..
                })
            )
        })
        .count();
    assert_eq!(judgements, 3);
    let end = json!({"reached": true});
    calls("Ada", Answer::new(), "end_mission", end);
    bench.tell_in(space, "Then come to an end");
    let workbench = bench.sees(|it| {
        it.missions
            .first()
            .is_some_and(|m| m.state() == MissionState::Over(Ending::Reached))
    });
    let mission = &workbench.missions[0];
    assert_eq!(mission.state(), MissionState::Over(Ending::Reached));
    assert_eq!(mission.members.len(), 4);
    let mut git = Program::new("git");
    let files = ["ls-tree", "--name-only", "main"];
    let files = git.current_dir(&folder).args(files).output().unwrap();
    assert_eq!(files.stdout, b"Ida\nKim\nLou\n");
}
