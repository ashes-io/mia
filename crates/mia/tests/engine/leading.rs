//! A project that a member leads from milestone to milestone.

use std::process::Command as Program;

use mia_domain::*;
use mock_api::Answer;
use serde_json::{Value, json};

use crate::bench::*;

#[test]
fn a_project_with_two_milestones_ends_with_every_requirement_judged_by_somebody_fresh() {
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
    let runs_on_codex = |who: &str, command: &str| {
        says(
            who,
            Answer::new().call("exec_command", json!({"cmd": command})),
        );
    };
    let done = || Answer::new().text("That is all for now.");
    let ends = |who: &str| says(who, done());
    let passes = |who: &str, item: u32| {
        let judgement = json!({"item": item, "passed": true, "checked": "I have read it."});
        calls(who, "judge", judgement);
        ends(who);
    };
    let reports = |who: &str, text: &str| {
        calls(who, "report", json!({"succeeded": true, "text": text}));
        ends(who);
    };
    bench.mock.agent.always(done());

    let goal = json!({"title": "Decoder", "done_means": "It adds up."});
    calls("Ada", "create_item", goal);
    let brief = json!({
        "item": 1,
        "formation": "teamwork",
        "requirements": [
            {"text": "Two are added.", "check": "`cat sum.txt` prints 4."},
            {"text": "Two are multiplied.", "check": "`cat product.txt` prints 6."},
        ],
        "off_limits": ["The licence"],
    });
    calls("Ada", "begin_mission", brief);
    ends("Ada");
    for file in ["sum", "product"] {
        let milestone = json!({"title": file, "done_means": format!("{file}.txt is right.")});
        calls("lead", "add_milestone", milestone);
    }
    for (milestone, item, file, number) in [(2, 4, "sum", 4), (3, 5, "product", 6)] {
        let part = json!({"title": file, "done_means": format!("It is {number}.")});
        calls("lead", "add_part", part);
        let member = json!({"name": file, "duty": "build", "task": "Do it.", "item": item});
        calls("lead", "add_member", member);
        ends("lead");
        runs(file, &format!("echo {number} > {file}.txt"));
        reports(file, "It is right.");
        passes("review", item);
        reports("lead", &format!("{file}.txt has a line for each."));
        for judge in ["review", "challenge", "audit"] {
            passes(judge, milestone);
        }
    }
    runs_on_codex("audit", "cat sum.txt product.txt | tr '\\n' '+'");
    let finding = |number: u32| json!({"number": number, "met": true, "how": "I have run it."});
    let judgement = json!({
        "item": 1,
        "passed": true,
        "checked": "I have run both.",
        "requirements": [finding(1), finding(2)],
    });
    calls("audit", "judge", judgement);
    ends("audit");

    bench.tell_in(Space::in_project(bot, project), "Make the decoder");
    let proposal = bench.sees(|it| !it.proposals.is_empty()).proposals[0].clone();
    bench.does(ProposalCommand::Begin {
        proposal: proposal.id,
        title: "Decoder".into(),
        done_means: "It adds up.".into(),
        terms: Box::new(proposal.terms),
    });
    let workbench = bench.sees(|it| {
        it.missions
            .first()
            .is_some_and(|m| m.state() == MissionState::Over(Ending::Reached))
    });

    let mission = &workbench.missions[0];
    assert_eq!(mission.state(), MissionState::Over(Ending::Reached));
    let with = |duty: Duty| {
        let members = mission.members.iter();
        members.filter(move |it| it.duty == duty).count()
    };
    assert_eq!((with(Duty::Lead), with(Duty::Audit)), (2, 2));
    for member in &mission.members {
        let agent = &*workbench.session(member.session).unwrap().agent.agent.0;
        let expected = match member.duty {
            Duty::Lead | Duty::Build => "claude",
            _ => "codex",
        };
        assert_eq!(agent, expected, "{:?}", member.duty);
    }
    let goal = workbench.item(mission.terms.goal).unwrap();
    let last = goal.part.as_ref().unwrap().gate.rounds().last().unwrap();
    let findings = last.judges().iter().filter_map(|judge| judge.said.as_ref());
    let findings: Vec<_> = findings.flat_map(|said| &said.requirements).collect();
    assert!(findings.len() == 2 && findings.iter().all(|it| it.is_met));

    let requests = bench.mock.agent.requests();
    let has_read = |who: &str, words: &str| {
        let who = format!("You are {who}");
        let mut requests = requests.iter();
        requests.any(|request| request.mentions(&who) && request.mentions(words))
    };
    assert!(has_read("audit", "4+6+"));
    assert!(has_read("lead", "> sum.txt has a line for each."));
    for who in ["sum", "lead", "audit"] {
        assert!(has_read(who, "- The licence"), "{who}");
    }

    let git = Program::new("git")
        .current_dir(&folder)
        .args(["show", "main:product.txt"])
        .output();
    assert_eq!(String::from_utf8(git.unwrap().stdout).unwrap(), "6\n");
}
