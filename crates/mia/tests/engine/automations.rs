//! Bots that are woken without a word from the user.

use mia_domain::*;
use mock_api::Answer;
use serde_json::json;

use crate::bench::*;

#[test]
fn a_bot_plans_something_for_itself_and_is_woken_to_do_it() {
    let bench = Bench::new();
    let bot = bench.bot("Ada");
    let model = &bench.mock.agent;
    let new_year = json!({
        "name": "Year", "instructions": "Sum up the year.", "cron": "0 9 1 1 *",
    });
    model.push(Answer::new().call("mcp__mia__set_automation", new_year));
    model.push(Answer::new().text("I will do it every year."));
    let text = "Sum up the year whenever it is over".into();
    bench.does(BotCommand::Tell { bot, text });
    let workbench = bench.sees(|workbench| {
        let home = workbench.home(bot);
        !workbench.automations.is_empty()
            && home.is_some_and(|it| it.state == SessionState::Idle(Some(Outcome::Completed)))
    });
    let home = workbench.home(bot).unwrap().id;
    let id = workbench.automations[0].id;

    model.push(Answer::new().text("It was a good one."));
    bench.does(AutomationCommand::RunNow(id));
    let workbench = bench.sees(|workbench| {
        let run = workbench.automation(id).and_then(|it| it.run.as_ref());
        run.is_some_and(Run::is_over)
    });
    let run = workbench.automation(id).unwrap().run.as_ref().unwrap();
    let completed = RunResult::Ended {
        session: home,
        outcome: Outcome::Completed,
    };
    assert_eq!(run.result, completed);
    let requests = bench.mock.agent.requests();
    let [_, told, woken] = &requests[..] else {
        panic!("{requests:#?}");
    };
    assert!(told.mentions("wakes you next on"), "{told:#?}");
    for words in ["wakes you", "in your own words", "Sum up the year."] {
        assert!(woken.mentions(words), "no {words}: {woken:#?}");
    }
    let entries = bench.transcript(home).into_iter();
    let entries = entries.skip_while(|entry| !matches!(entry, Entry::Woken { .. }));
    let entries: Vec<_> = entries.take(2).collect();
    let planned = Entry::Woken {
        automation: "Year".into(),
        instructions: "Sum up the year.".into(),
        events: Vec::new(),
    };
    assert_eq!(entries, [planned, text_entry("It was a good one.")]);
}
