//! Bots and their workers.

use std::fs;

use mia_domain::*;
use mock_api::Answer;
use serde_json::json;

use crate::bench::*;

/// The call with which the model uses one of mia's tools.
fn tool(answer: Answer, name: &str, arguments: serde_json::Value) -> Answer {
    answer.call(format!("mcp__mia__{name}"), arguments)
}

#[test]
fn a_bot_starts_two_workers_at_once_and_both_report() {
    let bench = Bench::new();
    let (_, folder) = bench.project("decoder");
    let bot = bench.bot("Ada");
    let model = &bench.mock.agent;
    let job = |name: &str| {
        let task = format!("Write {name}\nUse the word {name}-only.");
        json!({"project": "decoder", "task": task})
    };
    let both = tool(Answer::new(), "start_worker", job("parser"));
    model.push_for("You are Ada", tool(both, "start_worker", job("manual")));
    model.push_for("You are Ada", Answer::new().text("Two workers are at it."));
    for name in ["parser", "manual"] {
        let words = format!("Use the word {name}-only.");
        let write = json!({"command": format!("echo {name} > {name}.txt"), "description": "Write"});
        model.push_for(&words, Answer::new().call("Bash", write));
        let report = json!({"succeeded": true, "text": format!("Wrote the {name}.")});
        model.push_for(&words, tool(Answer::new(), "report", report));
        model.push_for(&words, Answer::new().text("Bye."));
    }
    model.push_for("You are Ada", Answer::new().text("A report is there."));
    model.push_for("You are Ada", Answer::new().text("So is the other."));

    let text = "Have the parser and the manual written".into();
    bench.does(BotCommand::Tell { bot, text });
    let workbench = bench.sees(|workbench| {
        let delivered = |it: &&Message| it.delivery == Delivery::Delivered;
        let is_report = |it: &&Message| matches!(it.kind, Kind::Report(_));
        let messages = workbench.messages.iter();
        let at_rest = SessionState::Idle(Some(Outcome::Completed));
        let both = messages.filter(is_report).filter(delivered).count() == 2;
        // The model reads the last one a moment after it was delivered.
        both && workbench
            .home(bot)
            .is_some_and(|home| home.state == at_rest)
    });
    let workers: Vec<_> = workbench
        .sessions
        .iter()
        .filter(|it| it.is_worker())
        .collect();
    assert_eq!(workers.len(), 2);
    for (worker, name) in workers.into_iter().zip(["parser", "manual"]) {
        // Its program ends with its job, and what it did is still there.
        let worker = bench.sees_session(worker.id, |worker| {
            worker.state == SessionState::Stopped { interrupted: false }
        });
        assert_eq!(worker.verdict, Some(Verdict::Succeeded));
        let file = worker.worktree.unwrap().folder.join(format!("{name}.txt"));
        assert_eq!(fs::read_to_string(file).unwrap(), format!("{name}\n"));
    }
    assert!(!folder.join("parser.txt").exists());
    let requests = bench.mock.agent.requests();
    let told = |words: &str| {
        let mut requests = requests.iter().filter(|it| it.mentions("You are Ada"));
        requests.any(|request| request.mentions(words))
    };
    assert!(told("Wrote the parser.") && told("Wrote the manual."));
}

#[test]
fn a_worker_whose_program_is_killed_is_reported_to_its_bot() {
    let bench = Bench::new();
    bench.project("decoder");
    let bot = bench.bot("Ada");
    let model = &bench.mock.agent;
    let job = json!({"project": "decoder", "task": "Write the parser\nUse the word parser-only."});
    model.push_for("You are Ada", tool(Answer::new(), "start_worker", job));
    model.push_for("You are Ada", Answer::new().text("It is at work."));
    model.push_for("parser-only", Answer::new().text("Let me").hold("never"));
    model.push_for("kind=\"report\"", Answer::new().text("That went wrong."));
    let text = "Have the parser written".into();
    bench.does(BotCommand::Tell { bot, text });
    let is_worker = |session: &&Session| session.is_worker();
    let workbench = bench.sees(|workbench| {
        let mut workers = workbench.sessions.iter().filter(is_worker);
        workers.any(|worker| worker.state == SessionState::Working)
    });
    let worker = workbench.sessions.iter().find(is_worker).unwrap().id;
    bench.kill_worker(worker);

    let dead = bench.sees_session(worker, |worker| worker.verdict.is_some());
    assert_eq!(dead.verdict, Some(Verdict::Missing(NoReport::ProgramEnded)));
    let home = workbench.home(bot).unwrap().id;
    bench.sees_entry(home, &text_entry("That went wrong."));
}

#[test]
fn a_decision_of_the_user_reaches_the_bot_that_asked() {
    let bench = Bench::new();
    let bot = bench.bot("Ada");
    let model = &bench.mock.agent;
    let question = json!({"question": "Ship it today?", "answers": ["Yes", "No"]});
    model.push(tool(Answer::new(), "ask_user", question));
    model.push(Answer::new().text("I have asked you."));
    model.push(Answer::new().text("Then I wait."));
    let text = "Prepare the release".into();
    bench.does(BotCommand::Tell { bot, text });
    let workbench = bench.sees(|workbench| {
        let home = workbench.home(bot);
        let asked = workbench.items.first();
        asked.is_some_and(|item| matches!(item.state(), ItemState::NeedsYou(_)))
            && home.is_some_and(|it| it.state == SessionState::Idle(Some(Outcome::Completed)))
    });
    let item = workbench.items[0].id;
    let text = "No".into();
    bench.does(ItemCommand::Answer { item, text });
    let home = workbench.home(bot).unwrap().id;
    bench.sees_entry(home, &text_entry("Then I wait."));
    let requests = bench.mock.agent.requests();
    assert!(requests[2].mentions("> Ship it today?"), "{requests:#?}");
}

#[test]
fn nothing_runs_in_a_project_that_the_user_has_not_trusted() {
    let bench = Bench::new();
    let (project, folder) = bench.project("decoder");
    let trusted = false;
    bench.does(ProjectCommand::Trust { project, trusted });
    let bot = bench.bot("Ada");
    let model = &bench.mock.agent;
    let job = json!({"project": "decoder", "task": "Write the parser"});
    model.push(tool(Answer::new(), "start_worker", job));
    model.push(Answer::new().text("You have to trust it first."));
    let text = "Have the parser written".into();
    bench.does(BotCommand::Tell { bot, text });
    let workbench = bench.sees(|workbench| workbench.home(bot).is_some());
    let home = workbench.home(bot).unwrap().id;
    bench.sees_entry(home, &text_entry("You have to trust it first."));

    let requests = bench.mock.agent.requests();
    let told = "has not trusted the project `decoder`";
    assert!(requests[1].mentions(told), "{requests:#?}");
    let workbench = bench.sees(|_| true);
    assert!(!workbench.sessions.iter().any(Session::is_worker));
    assert!(!folder.join(".git/worktrees").exists());
}
