//! Work that others judge before it is joined.

use std::process::Command as Program;

use mia_domain::*;
use mock_api::Answer;
use serde_json::{Value, json};

use crate::bench::*;

#[test]
fn a_planted_fault_is_found_and_mended_before_the_work_is_joined() {
    let bench = Bench::new();
    let (project, folder) = bench.project("decoder");
    let bot = bench.bot("Ada");
    bench.does(BotCommand::Join { bot, project });

    let says =
        |who: &str, answer: Answer| bench.mock.agent.push_for(format!("You are {who}"), answer);
    let calls = |who: &str, tool: &str, arguments: Value| {
        let tool = format!("mcp__mia__{tool}");
        says(who, Answer::new().call(tool, arguments));
    };
    let runs = |who: &str, command: &str| {
        let arguments = json!({"command": command, "description": "Do it"});
        says(who, Answer::new().call("Bash", arguments));
    };
    let ends = |who: &str| says(who, Answer::new().text("That is all for now."));

    let goal = json!({"title": "Decoder", "done_means": "It adds up."});
    calls("Ada", "create_item", goal);
    calls("Ada", "begin_mission", json!({"item": 1}));
    ends("Ada");
    let part = json!({
        "title": "sum",
        "done_means": "sum.txt has the sum of 2 and 2.",
        "judges": ["review"],
    });
    calls("Ada", "add_part", part);
    let member = json!({"name": "Parser", "duty": "build", "task": "Do it.", "item": 2});
    calls("Ada", "add_member", member);
    ends("Ada");
    for sum in ["5", "4"] {
        runs("Parser", &format!("echo {sum} > sum.txt"));
        let report = json!({"succeeded": true, "text": "It adds up."});
        calls("Parser", "report", report);
        ends("Parser");
    }
    let wrong = json!({"text": "2 and 2 are not 5.", "file": "sum.txt", "line": 1});
    for faults in [vec![wrong], vec![]] {
        says(
            "review",
            Answer::new().call("exec_command", json!({"cmd": "git show"})),
        );
        let judgement = json!({
            "item": 2,
            "passed": faults.is_empty(),
            "checked": "I have added it up.",
            "faults": faults,
        });
        calls("review", "judge", judgement);
        ends("review");
    }
    calls("Ada", "end_mission", json!({"reached": true}));
    ends("Ada");
    bench.tell_in(Space::in_project(bot, project), "Make the decoder");
    let workbench = bench.sees(|it| {
        it.missions
            .first()
            .is_some_and(|m| m.state() == MissionState::Over(Ending::Reached))
    });

    let part = workbench.items.iter().find(|item| item.number == 2);
    let gate = &part.unwrap().part.as_ref().unwrap().gate;
    let faults = gate.rounds().iter().map(|round| round.faults().count());
    assert_eq!(faults.collect::<Vec<_>>(), [1, 0]);
    let requests = bench.mock.agent.requests();
    let has_read = |who: &str, words: &str| {
        let who = format!("You are {who}");
        let mut requests = requests.iter();
        requests.any(|request| request.mentions(&who) && request.mentions(words))
    };
    assert!(has_read("review", "+5") && has_read("review", "+4"));
    assert!(has_read("Parser", "2 and 2 are not 5."));

    let mission = &workbench.missions[0];
    assert_eq!(mission.state(), MissionState::Over(Ending::Reached));
    let agents: Vec<_> = mission
        .members
        .iter()
        .map(|it| {
            workbench
                .session(it.session)
                .unwrap()
                .agent
                .agent
                .0
                .as_str()
        })
        .collect();
    assert_eq!(agents, ["claude", "codex"]);
    let git = Program::new("git")
        .current_dir(&folder)
        .args(["show", "main:sum.txt"])
        .output();
    assert_eq!(String::from_utf8(git.unwrap().stdout).unwrap(), "4\n");
}
