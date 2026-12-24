//! What a service and those who call it say to each other by themselves.

use std::sync::mpsc;

use mia_domain::Refused;
use mia_link::Heard;
use serde_json::json;

use crate::{agent::PATIENCE, house::House};

#[test]
fn a_window_asks_the_service_and_the_other_way_round() {
    let house = House::new();
    let window = house.window_with(
        || Ok(()),
        |word, reply| {
            if word != json!("nothing") {
                reply.send(json!({ "heard": word }));
            }
        },
    );
    let id = house.windows.open()[0];
    let reply = house.windows.ask(id, json!({"show": 1}));
    assert_eq!(reply.wait(), Ok(json!({"heard": {"show": 1}})));
    let none = house.windows.ask(id, json!("nothing"));
    assert_eq!(none.wait(), Err(Refused::Quitting));

    for word in ["may I?", "nothing"] {
        let answer = window.ask(json!(word));
        let Heard::Word { from, word, reply } = house.hears() else {
            panic!("the window has said something");
        };
        assert_eq!(from, Some(id));
        if word == json!("nothing") {
            drop(reply);
            assert_eq!(answer.wait(), Err(Refused::Quitting));
        } else {
            reply.send(json!([word, "yes"]));
            assert_eq!(answer.wait(), Ok(json!(["may I?", "yes"])));
        }
    }
}

#[test]
fn a_program_that_has_one_question_is_no_window() {
    let house = House::new();
    let (sender, answered) = mpsc::channel();
    let caller = house.caller();
    std::thread::spawn(move || sender.send(caller.ask(json!("quit"))));
    let Heard::Word { from, word, reply } = house.hears() else {
        panic!("the program has said something");
    };
    assert_eq!((from, word), (None, json!("quit")));
    assert!(house.windows.open().is_empty());
    reply.send(json!("not now"));
    let answer = answered.recv_timeout(PATIENCE).unwrap();
    assert_eq!(answer, Ok(json!("not now")));

    // What is under way is still said when the service goes.
    let (sender, answered) = mpsc::channel();
    let caller = house.caller();
    std::thread::spawn(move || sender.send(caller.ask(json!("quit"))));
    let Heard::Word { reply, .. } = house.hears() else {
        panic!("the program has said something");
    };
    reply.send(json!("yes"));
    house.windows.goodbye();
    let answer = answered.recv_timeout(PATIENCE).unwrap();
    assert_eq!(answer, Ok(json!("yes")));
}

#[test]
fn a_window_that_has_closed_owes_no_reply() {
    let house = House::new();
    let (asked, is_asked) = mpsc::channel();
    let window = house.window_with(|| Ok(()), move |_, reply| drop(asked.send(reply)));
    let id = house.windows.open()[0];
    let answer = house.windows.ask(id, json!("well?"));
    let _reply = is_asked.recv_timeout(PATIENCE).unwrap();
    drop(window);
    assert_eq!(answer.wait(), Err(Refused::Unknown));
    let late = house.windows.ask(id, json!("well?"));
    assert_eq!(late.wait(), Err(Refused::OutOfReach));
}
