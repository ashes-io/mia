//! What those who look on get to see.

use mia_domain::*;

use crate::{agent::*, bench::*};

#[test]
fn whoever_follows_a_session_sees_what_is_going_on_and_no_entry_twice() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    bench.say(session, "Test it");
    agent.begins();
    agent.says("First.");
    bench.reads(session, |entries| entries.len() == 2);

    let follower = follow(bench.engine.session(session));
    let mut seen = Vec::new();
    let mut live = Live::default();
    let written = |live: &Live| match &live.writing {
        Some(Passage::Text(text)) => text.clone(),
        _ => String::new(),
    };
    for word in ["Sec", "ond", "."] {
        agent.tell(Update::Writing(Passage::Text(word.into())));
    }
    while written(&live) != "Second." {
        let news = follower.recv_timeout(PATIENCE).unwrap();
        seen.extend(entries(&news));
        live = news.live;
    }
    agent.says("Second.");
    agent.ends(Outcome::Completed);
    while seen.len() < 4 {
        let news = follower.recv_timeout(PATIENCE).unwrap();
        seen.extend(entries(&news));
        live = news.live;
    }
    let expected = [
        Entry::User("Test it".into()),
        text("First."),
        text("Second."),
        ended(Outcome::Completed),
    ];
    assert_eq!(seen, expected);
    assert_eq!(live, Live::default());
}

#[test]
fn a_long_transcript_comes_in_pages() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    bench.say(session, "Count");
    agent.begins();
    for n in 1..=250 {
        agent.says(&n.to_string());
    }
    agent.ends(Outcome::Completed);
    bench.sees_state(session, &SessionState::Idle(Some(Outcome::Completed)));

    let news = bench.engine.session(session).next_blocking().unwrap();
    let mut pages = vec![news.events];
    let mut earlier = news.earlier;
    while let Some(position) = earlier {
        let page = bench.engine.earlier(session, position, 60).wait().unwrap();
        pages.push(page.events);
        earlier = page.earlier;
    }
    let all: Vec<_> = pages.into_iter().rev().flatten().collect();
    assert_eq!(all.len(), 252);
    assert_eq!(all[0].entry, Entry::User("Count".into()));
    assert_eq!(all[137].entry, text("137"));
    assert_eq!(all[251].entry, ended(Outcome::Completed));
}

#[test]
fn a_flood_of_updates_neither_stops_the_engine_nor_loses_anything() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    bench.say(session, "Flood me");
    agent.begins();
    let follower = follow(bench.engine.session(session));
    let flood = std::thread::spawn(move || {
        for _ in 0..200_000 {
            agent.tell(Update::Writing(Passage::Text("ha".into())));
        }
        for n in 0..5_000 {
            agent.says(&n.to_string());
        }
        agent.ends(Outcome::Completed);
        agent
    });
    // Everyone else is still heard.
    for name in ["one", "two", "three"] {
        bench.project(name, false);
    }
    bench.sees_state(session, &SessionState::Idle(Some(Outcome::Completed)));
    flood.join().unwrap();
    let mut seen = Vec::new();
    while seen.last() != Some(&ended(Outcome::Completed)) {
        seen.extend(entries(&follower.recv_timeout(PATIENCE).unwrap()));
    }
    assert_eq!(seen.len(), 5_002);
}

#[test]
fn what_an_agent_asks_is_answered_by_the_user() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    bench.say(session, "Ask me");
    agent.begins();
    let inquiry = Inquiry {
        id: InquiryId("a".into()),
        subject: Subject::Decisions(vec![Decision {
            question: "Merge?".into(),
            ..Decision::default()
        }]),
    };
    agent.tell(Update::Asking(inquiry.clone()));
    agent.tell(Update::Signal(Signal::Asking(Dialog::Question)));
    bench.sees_state(session, &SessionState::Asking(Dialog::Question));
    let news = bench.engine.session(session).next_blocking().unwrap();
    assert_eq!(news.live.inquiries, std::slice::from_ref(&inquiry));

    let response = Response::Answers(vec![vec!["Yes".into()]]);
    bench.does(SessionCommand::Answer {
        session,
        inquiry: inquiry.id.clone(),
        response: response.clone(),
    });
    assert_eq!(agent.is_asked(), Asked::Answer(inquiry.id, response));
}

#[test]
fn whoever_follows_a_session_learns_that_it_was_deleted() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    let follower = follow(bench.engine.session(session));
    follower.recv_timeout(PATIENCE).unwrap();
    bench.does(SessionCommand::Delete(session));
    bench.sees(|workbench| workbench.session(session).is_none());
    let hung_up = std::sync::mpsc::RecvTimeoutError::Disconnected;
    while follower.recv_timeout(PATIENCE).err() != Some(hung_up) {}
    // What the agent still has to say is of no interest any more.
    agent.says("Wait, there is more.");
    agent.leaves();
    assert_eq!(
        bench.tries(SessionCommand::Resume(session)),
        Err(Refused::Gone)
    );
}
