//! mia calls the user back when a bot has a question, and a click on the notice leads there.

use mia_store::{Change, Store};
use mock_api::{Answer, MockApi};
use serde_json::json;

use crate::{desktop::*, notices::Notices, work::Work};

#[test]
fn a_new_bot_calls_the_user_back_whether_mia_has_a_window_or_not() {
    let mut desktop = Desktop::new();
    let notices = Notices::on(&desktop);
    let mock = MockApi::start();
    for (name, value) in Work::environment(&mock) {
        desktop.set(name, &value);
    }
    for (question, until) in [
        ("Ship it today?", "elsewhere"),
        ("And tell them?", "closed"),
    ] {
        let input = json!({"question": question, "answers": ["Go ahead"]});
        let ask = Answer::new().hold(until);
        mock.agent.push(ask.call("mcp__mia__ask_user", input));
        mock.agent.push(Answer::new().text("I have asked you."));
    }
    mock.agent.push(Answer::new().text("Then I ship it."));
    let knows = json!({ "knows_mia_goes_on": true });
    let (mut store, _) = Store::open(&desktop.data()).unwrap();
    store.save(&[Change::Setting("window", &knows)]).unwrap();
    drop(store);
    let hears = |question: &str| {
        let requests = mock.agent.requests();
        let mut requests = requests.iter();
        requests.any(|it| it.mentions(&format!("> {question}")) && it.mentions("Go ahead"))
    };
    // The question is in the side panel, below its tabs, the buttons that enlarge and close it,
    // and the way to all items.
    let answer = ["F6", "Tab", "Tab", "Tab", "Tab", "Return"];

    let (_mia, window) = desktop.open();
    desktop.keys(&["ctrl+k"]);
    desktop.types("New bot");
    desktop.keys(&["Return"]);
    desktop.types("Ada");
    desktop.keys(&["Return", "ctrl+k"]);
    desktop.types("Ada, prepare the release");
    desktop.keys(&["Return"]);
    mock.agent.wait_for(1);

    desktop.open_another();
    mock.release("elsewhere");
    let about = "Ada  ·  #1 Ship it today?";
    assert_eq!(notices.sees_one(), ("Ship it today?".into(), about.into()));
    notices.click(&desktop, "mia in front", |desktop| {
        desktop.is_in_front(&window)
    });
    desktop.keys(&answer);
    desktop.wait_until("the first answer", |_| hears("Ship it today?"));

    desktop.close(&window);
    mock.release("closed");
    let about = "Ada  ·  #2 And tell them?";
    assert_eq!(notices.sees_one(), ("And tell them?".into(), about.into()));
    notices.click(&desktop, "a window in front", |desktop| {
        let windows = desktop.windows();
        windows.first().is_some_and(|it| desktop.is_in_front(it))
    });
    desktop.keys(&answer);
    desktop.wait_until("the second answer", |_| hears("And tell them?"));
}
