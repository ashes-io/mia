//! What bots with different agents say to each other.

use mia_domain::*;
use mock_api::Answer;
use serde_json::json;

use crate::bench::*;

#[test]
fn claude_code_and_codex_ask_and_answer_each_other() {
    ask_and_answer(Mode::Chat);
}

#[test]
fn claude_code_and_codex_ask_and_answer_each_other_on_terminals() {
    ask_and_answer(Mode::Terminal);
}

fn ask_and_answer(mode: Mode) {
    let bench = Bench::new();
    let ada = bench.bot_with("Ada", agent(CLAUDE), mode);
    bench.bot_with("Grace", agent("codex"), mode);
    bench.trust(bench.engine.bot_folder(ada).wait().unwrap().path());
    let model = &bench.mock.agent;
    let call = |tool: &str, arguments| Answer::new().call(format!("mcp__mia__{tool}"), arguments);
    let ask = |to: &str, text: &str| {
        let question = json!({"to": to, "kind": "question", "text": text});
        call("send_message", question)
    };
    model.push_for("You are Ada", ask("Grace", "Is the parser yours?"));
    model.push_for("You are Ada", Answer::new().text("I have asked Grace."));
    // Grace has a question of its own before it can answer.
    model.push_for("You are Grace", ask("Ada", "The old or the new one?"));
    model.push_for("You are Grace", Answer::new().text("I have asked back."));
    let reply = |message, text: &str| call("reply", json!({"message": message, "text": text}));
    model.push_for("You are Ada", reply(2, "The new one."));
    model.push_for("You are Ada", Answer::new().text("Grace knows now."));
    model.push_for("You are Grace", reply(1, "Then it is mine."));
    model.push_for("You are Grace", Answer::new().text("Ada knows now."));
    model.push_for("You are Ada", Answer::new().text("The parser is Grace's."));

    let text = "Find out whose the parser is".into();
    bench.does(BotCommand::Tell { bot: ada, text });
    let workbench = bench.sees(|workbench| {
        let delivered = |it: &&Message| it.delivery == Delivery::Delivered;
        let done = SessionState::Idle(Some(Outcome::Completed));
        workbench.messages.iter().filter(delivered).count() == 4
            && workbench.sessions.iter().all(|it| it.state == done)
    });
    assert!(workbench.open_questions().is_empty());
    let [conversation] = &workbench.conversations()[..] else {
        panic!("{:#?}", workbench.conversations());
    };
    assert_eq!(conversation.said.len(), 5);

    let requests = bench.mock.agent.requests();
    let told = |name: &str, words: &str| {
        let mut own = requests.iter().filter(|request| request.mentions(name));
        own.any(|request| request.mentions(words))
    };
    assert!(told("You are Grace", "from=\"Ada\" kind=\"question\""));
    assert!(told("You are Grace", "The new one."));
    assert!(told("You are Ada", "Then it is mine."));
}
