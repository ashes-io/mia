//! Several agents that work at one goal.

use std::process::Command as Program;

use mia_domain::*;
use mock_api::Answer;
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
