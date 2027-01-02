//! What windows see of the engine, and what they have it do.

use std::{
    fs, io,
    sync::{Arc, mpsc},
    time::Duration,
};

use mia_domain::*;
use mia_engine::News;
use mia_link::Heard;
use serde_json::json;

use crate::{
    agent::{PATIENCE, SCRIPTED},
    bench::{entries, new_id, space, text},
    house::{House, Sees, once, sees_the_same},
};

#[test]
fn a_window_does_and_sees_what_the_engine_does() {
    let house = House::new();
    let window = house.window();
    let workbench = Sees::new(window.workbench());
    assert_eq!(*workbench.next().unwrap(), Workbench::default());

    let project = house.bench.project("work", true);
    let new = house.bench.new_session(project);
    let session = new.id;
    window.send(SessionCommand::Start(new)).wait().unwrap();
    let actor = house.bench.stage.enter();
    workbench
        .until(|it| {
            let session = it.as_ref().unwrap().session(session);
            session.is_some_and(|it| it.state == SessionState::Idle(None))
        })
        .unwrap();

    let talk = Sees::new(window.session(session));
    assert!(talk.next().events.is_empty());
    let say = SessionCommand::Say {
        session,
        words: "Hello".into(),
        steer: false,
    };
    window.send(say).wait().unwrap();
    assert_eq!(actor.begins(), "Hello");
    actor.tell(Update::Writing(Passage::Text("Good mor".into())));
    talk.until(|it| it.live.writing == Some(Passage::Text("Good mor".into())));
    actor.says("Good morning");
    talk.until(|it| entries(it).contains(&text("Good morning")) && it.live.writing.is_none());

    window.send(SessionCommand::Delete(session)).wait().unwrap();
    assert!(talk.is_over());
    let gone = window.send(SessionCommand::Interrupt(session)).wait();
    assert_eq!(gone, Err(Refused::Gone));
    let last = workbench.until(|it| it.as_ref().unwrap().sessions.is_empty());
    assert_eq!(last, Ok(house.bench.now()));
}

#[test]
fn a_window_sees_a_mission_and_can_end_it() {
    let house = House::new();
    let window = house.window();
    let workbench = Sees::new(window.workbench());
    let bench = &house.bench;
    let space = bench.joins(bench.bot("Ada"), bench.repository("decoder"));
    let home = bench.busy_in(space);
    let goal = json!({"title": "Fast decoder", "done_means": "It takes half the time."});
    home.calls("create_item", goal).unwrap();
    home.calls("begin_mission", json!({"item": 1})).unwrap();
    let begun = workbench.until(|it| !it.as_ref().unwrap().missions.is_empty());
    let mission = begun.unwrap().missions[0].clone();
    assert_eq!(mission, bench.now().missions[0]);

    let cancel = MissionCommand::Cancel(mission.id);
    window.send(cancel).wait().unwrap();
    workbench
        .until(|it| it.as_ref().unwrap().missions[0].is_over())
        .unwrap();
    let again = window.send(MissionCommand::Continue(mission.id)).wait();
    assert_eq!(again, Err(Refused::Gone));
}

#[test]
fn a_window_gives_the_service_a_picture_and_gets_it_back() {
    let house = House::new();
    let window = house.window();
    let (session, _actor) = house.bench.session();
    let content = [b"\x89PNG\r\n\x1a\n".to_vec(), (0..=255).collect()].concat();
    let picture = Picture::new(content).unwrap();
    let id = new_id();
    let kept = window.keep_picture(session, id, picture.clone()).wait();
    assert_eq!(fs::read(kept.unwrap()).unwrap(), picture.content());
    assert_eq!(window.picture(Some(session), id).wait(), Ok(picture));

    let own = Picture::new(b"\x89PNG\r\n\x1a\n Lin".to_vec()).unwrap();
    let keep = Command::KeepPicture {
        id,
        picture: own.clone(),
    };
    window.send(keep).wait().unwrap();
    assert_eq!(window.picture(None, id).wait(), Ok(own));
    for session in [Some(session), None] {
        let gone = window.picture(session, new_id()).wait();
        assert_eq!(gone, Err(Refused::PictureGone));
    }
}

#[test]
fn a_window_that_comes_late_sees_everything_that_was_before() {
    let house = House::new();
    let (session, actor) = house.bench.session();
    house.bench.say(session, "Count");
    actor.begins();
    let spoken: Vec<_> = (0..250).map(|n| n.to_string()).collect();
    spoken.iter().for_each(|it| actor.says(it));
    house
        .bench
        .reads(session, |it| it.last() == Some(&text("249")));

    let window = house.window();
    sees_the_same(&window, &house.bench);
    let News {
        mut events,
        mut earlier,
        ..
    } = Sees::new(window.session(session)).next();
    while let Some(before) = earlier {
        let page = window.earlier(session, before, 100).wait().unwrap();
        events.splice(0..0, page.events);
        earlier = page.earlier;
    }
    let mut said = events.into_iter().map(|event| event.entry);
    assert_eq!(said.next(), Some(Entry::User("Count".into())));
    assert!(said.eq(spoken.iter().map(|it| text(it))));
}

#[test]
fn a_slow_window_gets_everything_in_one_piece_and_holds_nobody_up() {
    let house = House::new();
    let (going_on, wait) = mpsc::channel::<()>();
    let wait = once(wait);
    // As long as this is not done, the window reads nothing.
    let stands_still = move |_, _| {
        let _ = wait().recv_timeout(PATIENCE);
    };
    let slow = house.window_with(|| Err(io::ErrorKind::Other.into()), stands_still);
    let id = house.windows.open()[0];
    let quick = house.window();
    let (session, actor) = house.bench.session();
    house.bench.say(session, "Tell me everything");
    actor.begins();
    let slow_talk = Sees::new(slow.session(session));
    let slow_workbench = Sees::new(slow.workbench());
    slow_talk.next();
    slow_workbench.next().unwrap();
    house.windows.ask(id, json!("stand still"));

    // Far more than the socket takes.
    let quick_talk = Sees::new(quick.session(session));
    let long = "x".repeat(20_000);
    for n in 0..200 {
        actor.says(&format!("{n} {long}"));
        let title = format!("{n} {long}");
        let new = NewItem {
            id: new_id(),
            owner: space(house.bench.bot(&format!("Lin {n}"))),
            title,
            done_means: String::new(),
        };
        quick.send(ItemCommand::Create(new)).wait().unwrap();
    }
    let last = |news: &News| {
        let last = news.events.last().map(|event| &event.entry);
        matches!(last, Some(Entry::Passage(Passage::Text(it))) if it.starts_with("199"))
    };
    quick_talk.until(last);

    going_on.send(()).unwrap();
    let mut said = 0;
    let mut pieces = 0;
    slow_talk.until(|news| {
        said += news.events.len();
        pieces += 1;
        last(news)
    });
    assert_eq!(said, 200);
    assert!(pieces < 100, "it came in {pieces} pieces");
    let now = house.bench.now();
    slow_workbench.until(|it| it.as_ref() == Ok(&now)).unwrap();
}

#[test]
fn several_windows_see_the_same_and_come_and_go_as_they_like() {
    let house = House::new();
    let windows = [house.window(), house.window(), house.window()];
    let seen: Vec<_> = windows.iter().map(|it| Sees::new(it.workbench())).collect();
    assert_eq!(house.windows.open().len(), 3);
    house.bench.bot("Lin");
    for workbench in &seen {
        workbench
            .until(|it| it.as_ref().unwrap().bots.len() == 1)
            .unwrap();
    }

    let ids = house.windows.open();
    let [first, second, third] = windows;
    drop(second);
    assert_eq!(house.closes(), ids[1]);
    assert_eq!(house.windows.open(), [ids[0], ids[2]]);
    assert!(seen[1].is_over());
    house.bench.bot("Mo");
    for window in [&first, &third] {
        sees_the_same(window, &house.bench);
    }
}

#[test]
fn what_a_window_has_said_is_heard_even_if_it_closes_at_once() {
    let house = House::new();
    let window = house.window();
    // It has much to read when it closes.
    let _workbench = window.workbench();
    for n in 0..200 {
        window.send(Command::Set {
            name: "draft".into(),
            value: json!(n),
        });
    }
    drop(window);
    house.closes();
    assert_eq!(house.bench.now().settings["draft"], json!(199));
}

#[test]
fn what_only_the_engine_knows_can_be_asked_for() {
    let house = House::new();
    let window = house.window();
    let agent = || AgentId(SCRIPTED.into());
    let agents = window.agents().wait().unwrap();
    assert_eq!(agents[0].id, agent());
    assert_eq!(agents, house.bench.engine.agents().wait().unwrap());
    let models = window.models(agent()).wait().unwrap();
    assert_eq!(models[0].name, "Large");
    let found = window.find(agent()).wait().unwrap();
    assert!(found.program.ends_with("git"), "{found:?}");
    let nobody = window.find(AgentId("nobody".into())).wait();
    assert!(matches!(
        nobody,
        Err(Refused::Agent(Obstacle::UnknownAgent(_)))
    ));

    let bot = house.bench.bot("Lin");
    let files = window.files(space(bot)).wait().unwrap();
    let (file, written) = &files[0];
    assert_eq!(*file, BotFile::Identity);
    assert_eq!(written.text, "Never push to main.");
    let project = house.bench.project("decoder", true);
    house.bench.does(ProjectCommand::WriteMemory {
        project,
        tier: MemoryTier::LongTerm,
        topic: None,
        seen: None,
        text: "- Build in Docker.\n".into(),
    });
    let project_files = window.project_files(project).wait().unwrap();
    assert_eq!(project_files.len(), 1);
    assert_eq!(project_files[0].0, BotFile::ProjectMemory);
    assert_eq!(project_files[0].1.text, "- Build in Docker.\n");
    assert_eq!(window.project_files(new_id()).wait(), Err(Refused::Gone));

    let listed = window
        .list_memory(MemoryFilter {
            scopes: vec![MemoryScope::Project(project)],
            limit: 10,
            ..Default::default()
        })
        .wait()
        .unwrap();
    assert_eq!(listed.len(), 1);
    assert!(listed[0].content.contains("Build in Docker"));

    let hits = window
        .search_memory(MemoryQuery {
            query: "Docker".into(),
            scopes: vec![MemoryScope::Project(project)],
            limit: 5,
            ..Default::default()
        })
        .wait()
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].file, Some(BotFile::ProjectMemory));
    assert_eq!(window.runs(new_id(), 5).wait(), Err(Refused::Gone));
    assert_eq!(window.loss(new_id()).wait(), Err(Refused::Gone));
    let nothing = Sees::new(window.review(new_id()));
    assert_eq!(nothing.next(), Err(Refused::Gone));
}

#[test]
fn trouble_with_the_data_is_shown_until_another_try_goes_well() {
    let house = House::without_data();
    let window = house.window();
    let workbench = Sees::new(window.workbench());
    let trouble = Trouble {
        cause: DataError::Damaged("page 3".into()),
        folder: "/data".into(),
    };
    house.windows.show(Err(trouble.clone()));
    assert_eq!(workbench.next(), Err(trouble));
    let create = BotCommand::Pause {
        bot: new_id(),
        paused: true,
    };
    assert_eq!(window.send(create.clone()).wait(), Err(Refused::OutOfReach));
    assert!(Sees::new(window.session(new_id())).is_over());

    window.send(Command::Retry).wait().unwrap();
    assert!(matches!(house.hears(), Heard::Retry));
    house.bench.bot("Lin");
    house.windows.show(Ok(house.bench.engine.clone()));
    assert_eq!(workbench.next(), Ok(house.bench.now()));
    assert_eq!(window.send(create).wait(), Err(Refused::Gone));
}

#[test]
fn nothing_of_the_engine_is_kept_once_it_is_not_shown_any_more() {
    let house = House::new();
    let window = house.window();
    let (session, _actor) = house.bench.session();
    let _workbench = Sees::new(window.workbench());
    let _talk = Sees::new(window.session(session));
    sees_the_same(&window, &house.bench);
    assert_eq!(Arc::strong_count(&house.bench.engine), 2);
    house.windows.show(Err(Trouble {
        cause: DataError::InUse,
        folder: "/data".into(),
    }));
    assert_eq!(Arc::strong_count(&house.bench.engine), 1);
    house.windows.show(Ok(house.bench.engine.clone()));
    house.windows.goodbye();
    assert_eq!(Arc::strong_count(&house.bench.engine), 1);
    let none = house.heard.recv_timeout(Duration::ZERO);
    assert!(matches!(none, Ok(Heard::Closed(_))));
}
