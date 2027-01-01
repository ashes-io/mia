//! What a session goes through from its start to its end.

use jiff::Timestamp;
use mia_domain::*;
use serde_json::json;

use crate::{agent::*, bench::*};

#[test]
fn what_the_user_says_reaches_the_agent_and_both_sides_are_in_the_transcript() {
    let bench = Bench::new();
    let (session, agent) = bench.session();

    bench.say(session, "Say hello");
    assert_eq!(agent.begins(), "Say hello");
    bench.sees_state(session, &SessionState::Working);
    agent.says("Hello.");
    agent.ends(Outcome::Completed);

    let done = bench.sees_state(session, &SessionState::Idle(Some(Outcome::Completed)));
    assert_eq!(done.title, "Say hello");
    assert_eq!(done.queue, Queue::default());
    let expected = [
        Entry::User("Say hello".into()),
        text("Hello."),
        ended(Outcome::Completed),
    ];
    assert_eq!(bench.transcript(session), expected);
}

#[test]
fn what_is_said_during_a_turn_waits_for_its_end_and_goes_one_by_one() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    bench.say(session, "Test it");
    agent.begins();
    bench.say(session, "Commit it");
    bench.say(session, "Push it");

    let working = bench.sees(|it| it.session(session).unwrap().queue.prompts().len() == 2);
    let waiting = [
        ("Commit it", PromptState::Waiting),
        ("Push it", PromptState::Waiting),
    ];
    assert_eq!(queue(working.session(session).unwrap()), waiting);
    assert!(agent.is_left_alone());

    agent.ends(Outcome::Completed);
    let next = agent.is_sent();
    assert_eq!(next.text, "Commit it");
    a_while();
    assert!(agent.is_left_alone());
    agent.takes(&next);
    agent.ends(Outcome::Completed);
    assert_eq!(agent.begins(), "Push it");
}

#[test]
fn steering_reaches_the_agent_in_the_middle_of_its_turn() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    bench.say(session, "Test it");
    agent.begins();
    bench.does(SessionCommand::Say {
        session,
        words: "Only the parser".into(),
        steer: true,
    });
    bench.say(session, "Then commit it");
    assert_eq!(agent.begins(), "Only the parser");

    // The queue still waits for the turn to end, and any prompt of it can steer too.
    assert!(agent.is_left_alone());
    let prompt = queued(&bench, session, "Then commit it");
    bench.does(SessionCommand::SendNow { session, prompt });
    assert_eq!(agent.begins(), "Then commit it");
}

#[test]
fn a_command_waits_for_the_end_of_the_turn_even_if_it_is_to_go_at_once() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    bench.say(session, "Test it");
    agent.begins();
    bench.does(SessionCommand::Say {
        session,
        words: "/compact".into(),
        steer: true,
    });
    a_while();
    assert!(agent.is_left_alone());
    agent.ends(Outcome::Completed);
    assert_eq!(agent.begins(), "/compact");
}

#[test]
fn only_what_the_user_has_written_for_the_shell_goes_there() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    let say = |for_shell, steer| {
        bench.does(SessionCommand::Say {
            session,
            words: Words {
                for_shell,
                ..Words::from("! make test")
            },
            steer,
        });
    };
    say(true, false);
    let input = agent.is_sent();
    assert_eq!((&*input.text, input.for_shell), ("make test", true));
    agent.takes(&input);
    // The agent's work is not called after it, and it waits like any command.
    assert_eq!(bench.now().session(session).unwrap().title, "");
    say(true, true);
    a_while();
    assert!(agent.is_left_alone());
    agent.ends(Outcome::Completed);
    let input = agent.is_sent();
    assert!(input.for_shell);
    agent.takes(&input);
    agent.ends(Outcome::Completed);

    say(false, false);
    let input = agent.is_sent();
    assert_eq!((&*input.text, input.for_shell), ("! make test", false));
}

#[test]
fn an_agent_that_takes_a_steering_word_only_after_its_turn_gets_nothing_else_meanwhile() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    bench.say(session, "Test it");
    agent.begins();
    bench.does(SessionCommand::Say {
        session,
        words: "Only the parser".into(),
        steer: true,
    });
    bench.say(session, "Then commit it");
    let steering = agent.is_sent();
    agent.ends(Outcome::Completed);
    a_while();
    assert!(agent.is_left_alone());
    agent.takes(&steering);
    agent.ends(Outcome::Completed);
    assert_eq!(agent.begins(), "Then commit it");
}

#[test]
fn a_failed_turn_holds_the_queue_until_the_user_speaks_and_a_turn_succeeds() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    bench.say(session, "Test it");
    agent.begins();
    bench.say(session, "Commit it");
    agent.ends(failed());
    let session_now = bench.sees_state(session, &SessionState::Idle(Some(failed())));
    assert_eq!(queue(&session_now), [("Commit it", PromptState::Held)]);
    a_while();
    assert!(agent.is_left_alone());

    bench.say(session, "Try again");
    assert_eq!(agent.does(), "Try again");
    assert_eq!(agent.begins(), "Commit it");
}

#[test]
fn during_a_known_limit_the_agent_is_given_nothing_unless_the_user_insists() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    bench.say(session, "Test it");
    agent.begins();
    let limit = limited(3_600_000);
    agent.ends(limit.clone());
    bench.sees_state(session, &SessionState::Idle(Some(limit)));
    bench.say(session, "Try again");
    a_while();
    assert!(agent.is_left_alone());

    let prompt = queued(&bench, session, "Try again");
    bench.does(SessionCommand::SendNow { session, prompt });
    assert_eq!(agent.begins(), "Try again");
}

#[test]
fn when_a_known_limit_ends_the_agent_goes_on_and_everyone_is_told() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    bench.say(session, "Test it");
    agent.begins();
    agent.ends(limited(300));
    // Nothing changes but the time.
    let needs_user = |it: &Workbench| it.overview(None, Timestamp::now()).needs_you.len() == 1;
    bench.sees(needs_user);

    bench.say(session, "Try again");
    agent.begins();
    agent.ends(limited(300));
    bench.say(session, "Once more");
    assert_eq!(agent.begins(), "Once more");
}

#[test]
fn a_held_prompt_can_be_sent_or_taken_back_by_the_user() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    bench.say(session, "Test it");
    agent.begins();
    bench.say(session, "Commit it");
    bench.say(session, "Push it");
    agent.ends(failed());

    let push = queued(&bench, session, "Push it");
    bench.does(SessionCommand::TakeBack {
        session,
        prompt: push,
    });
    let commit = queued(&bench, session, "Commit it");
    bench.does(SessionCommand::SendNow {
        session,
        prompt: commit,
    });
    assert_eq!(agent.does(), "Commit it");
    bench.sees_state(session, &SessionState::Idle(Some(Outcome::Completed)));
    assert!(agent.is_left_alone());

    let again = bench.tries(SessionCommand::TakeBack {
        session,
        prompt: commit,
    });
    assert_eq!(again, Err(Refused::Gone));
}

#[test]
fn an_interrupt_ends_the_turn_and_holds_what_was_not_begun() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    bench.say(session, "Test it");
    agent.begins();
    bench.does(SessionCommand::Say {
        session,
        words: "Faster".into(),
        steer: true,
    });
    agent.is_sent();
    bench.say(session, "Commit it");
    bench.does(SessionCommand::Interrupt(session));
    assert_eq!(agent.is_asked(), Asked::Interrupt);
    agent.ends(Outcome::Interrupted);

    let stopped = bench.sees_state(session, &SessionState::Idle(Some(Outcome::Interrupted)));
    let held = [
        ("Faster", PromptState::Held),
        ("Commit it", PromptState::Held),
    ];
    assert_eq!(queue(&stopped), held);
    a_while();
    assert!(agent.is_left_alone());
}

#[test]
fn an_interrupt_also_reaches_a_turn_that_has_not_begun() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    bench.say(session, "Test it");
    let input = agent.is_sent();
    bench.does(SessionCommand::Interrupt(session));
    // Now it would find nothing to stop, and the turn would begin all the same.
    a_while();
    assert!(agent.is_left_alone());
    agent.takes(&input);
    assert_eq!(agent.is_asked(), Asked::Interrupt);
    agent.ends(Outcome::Interrupted);

    bench.does(SessionCommand::Stop(session));
    agent.leaves();
    bench.sees_state(session, &SessionState::Stopped { interrupted: false });
    let door = bench.stage.close();
    bench.say(session, "Commit it");
    bench.does(SessionCommand::Interrupt(session));
    drop(door);
    let agent = bench.stage.enter();
    let idle = bench.sees_state(session, &SessionState::Idle(None));
    assert_eq!(queue(&idle), [("Commit it", PromptState::Held)]);
    assert!(agent.is_left_alone());
}

#[test]
fn a_session_can_be_stopped_while_its_agent_starts() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    bench.does(SessionCommand::Stop(session));
    agent.leaves();
    bench.sees_state(session, &SessionState::Stopped { interrupted: false });

    let _door = bench.stage.close();
    bench.does(SessionCommand::Resume(session));
    bench.sees_state(session, &SessionState::Starting);
    // The program is up by then, but not ready.
    a_while();
    bench.does(SessionCommand::Stop(session));
    bench.sees_state(session, &SessionState::Stopped { interrupted: false });
}

#[test]
fn a_stopped_session_goes_on_in_a_new_program_when_the_user_speaks() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    agent.tell(Update::NativeId("conversation-1".into()));
    bench.say(session, "Test it");
    agent.does();
    bench.does(SessionCommand::Stop(session));
    agent.leaves();
    bench.sees_state(session, &SessionState::Stopped { interrupted: false });

    bench.say(session, "Commit it");
    let agent = bench.stage.enter();
    assert_eq!(agent.setup.resume.as_deref(), Some("conversation-1"));
    assert_eq!(agent.begins(), "Commit it");
}

#[test]
fn what_is_said_or_wanted_while_a_program_ends_is_done_by_the_next_one() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    agent.tell(Update::NativeId("conversation-1".into()));
    bench.does(SessionCommand::Stop(session));
    bench.say(session, "Test it");
    agent.leaves();
    let agent = bench.stage.enter();
    assert_eq!(agent.begins(), "Test it");

    bench.does(SessionCommand::Stop(session));
    bench.does(SessionCommand::Resume(session));
    agent.leaves();
    let agent = bench.stage.enter();
    assert_eq!(agent.is_sent().author, mia_agents::Author::Other);
}

#[test]
fn a_program_that_dies_leaves_its_input_unconfirmed_and_is_told_to_go_on_when_resumed() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    agent.tell(Update::NativeId("conversation-1".into()));
    bench.say(session, "Test it");
    agent.begins();
    bench.does(SessionCommand::Say {
        session,
        words: "Faster".into(),
        steer: true,
    });
    agent.is_sent();
    agent.crashes(Crash {
        code: Some(1),
        words: "out of memory".into(),
    });

    let dead = bench.sees_state(session, &SessionState::Stopped { interrupted: true });
    assert_eq!(queue(&dead), [("Faster", PromptState::Unconfirmed)]);
    a_while();
    assert!(bench.stage.is_empty());

    bench.does(SessionCommand::Resume(session));
    let agent = bench.stage.enter();
    assert_eq!(agent.setup.resume.as_deref(), Some("conversation-1"));
    let nudge = agent.is_sent();
    assert_eq!(nudge.author, mia_agents::Author::Other);
    agent.takes(&nudge);
    agent.ends(Outcome::Completed);
    let transcript = bench.reads(session, |entries| entries.len() == 5);
    assert_eq!(transcript[3], Entry::Notice(Notice::Nudged(Nudge::GoOn)));
    a_while();
    assert!(agent.is_left_alone());
}

#[test]
fn archiving_a_running_session_stops_it_hides_it_from_views_and_persists_across_restart() {
    let bench = Bench::new();
    let bot = bench.bot("Ada");
    let project = bench.repository("decoder");
    let bot_space = bench.joins(bot, project);
    let home_actor = bench.busy_in(bot_space);
    let home = bench.now().home(bot_space).unwrap().id;
    home_actor.says("Working on it.");
    bench.say(home, "Queued follow-up");

    bench.does(SessionCommand::Archive {
        session: home,
        archived: true,
    });
    // Archiving an already archived session is idempotent.
    bench.does(SessionCommand::Archive {
        session: home,
        archived: true,
    });
    home_actor.leaves();

    let stopped = bench.sees(|wb| {
        wb.session(home)
            .is_some_and(|s| s.archived && !s.state.has_program())
    });
    let now = Timestamp::now();
    assert_eq!(stopped.home(bot_space), None);
    assert!(stopped.overview(None, now).in_progress.is_empty());
    assert!(stopped.overview(None, now).quiet.is_empty());
    assert!(stopped.active(now).is_empty());
    assert!(stopped.under_way(now).is_nothing());
    assert_eq!(stopped.presence_in(bot_space, now), Presence::Idle);
    assert!(!bench.transcript(home).is_empty());

    // Archived sessions never auto-start for queued prompts or mail.
    a_while();
    assert!(bench.stage.is_empty());

    // Archived state survives store reload.
    let bench = bench.restart();
    let reloaded = bench.now();
    let reloaded_session = reloaded
        .session(home)
        .expect("archived session remains readable");
    assert!(reloaded_session.archived);
    assert_eq!(reloaded.home(bot_space), None);
    assert!(reloaded.active(Timestamp::now()).is_empty());
    assert!(reloaded.under_way(Timestamp::now()).is_nothing());
    assert_eq!(
        reloaded.presence_in(bot_space, Timestamp::now()),
        Presence::Idle
    );
    assert!(!bench.transcript(home).is_empty());
    a_while();
    assert!(bench.stage.is_empty());
}

#[test]
fn unarchiving_and_explicit_say_or_resume_restore_an_archived_session() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    agent.tell(Update::NativeId("conversation-archive".into()));
    bench.say(session, "First turn");
    agent.does();

    bench.does(SessionCommand::Archive {
        session,
        archived: true,
    });
    agent.leaves();
    bench.sees(|wb| {
        wb.session(session)
            .is_some_and(|s| s.archived && !s.state.has_program())
    });

    // Explicit unarchive clears the flag.
    bench.does(SessionCommand::Archive {
        session,
        archived: false,
    });
    assert!(!bench.now().session(session).unwrap().archived);

    // Explicit `Say` on an archived session clears `archived` and runs the prompt.
    bench.does(SessionCommand::Archive {
        session,
        archived: true,
    });
    assert!(bench.now().session(session).unwrap().archived);
    bench.say(session, "Continue after archive");
    let agent = bench.stage.enter();
    assert_eq!(agent.setup.resume.as_deref(), Some("conversation-archive"));
    assert_eq!(agent.does(), "Continue after archive");
    assert!(!bench.now().session(session).unwrap().archived);

    // Explicit `Resume` on an archived session clears `archived` and starts the program.
    bench.does(SessionCommand::Archive {
        session,
        archived: true,
    });
    agent.leaves();
    bench.sees(|wb| {
        wb.session(session)
            .is_some_and(|s| s.archived && !s.state.has_program())
    });
    bench.does(SessionCommand::Resume(session));
    let resumed = bench.stage.enter();
    assert_eq!(
        resumed.setup.resume.as_deref(),
        Some("conversation-archive")
    );
    assert!(!bench.now().session(session).unwrap().archived);
}

#[test]
fn archiving_an_active_mission_member_is_refused_until_the_mission_ends() {
    let bench = Bench::new();
    let led = bench.led();
    led.plans("Codec", &[], &["codec.rs"]);
    led.adds("Codec", "build", Some(2)).unwrap();
    let (member, _) = bench.next_member();
    let member_id = bench.worker("Codec");
    let mission_id = bench.mission().id;
    let lead_home = bench.now().home(bench.mission().space).unwrap().id;

    assert_eq!(
        bench.tries(SessionCommand::Archive {
            session: member_id,
            archived: true,
        }),
        Err(Refused::InMission)
    );
    assert_eq!(
        bench.tries(SessionCommand::Archive {
            session: lead_home,
            archived: true,
        }),
        Err(Refused::InMission)
    );
    assert_eq!(
        bench.tries(SessionCommand::Delete(lead_home)),
        Err(Refused::InMission)
    );
    assert!(!bench.now().session(member_id).unwrap().archived);
    assert!(!bench.now().session(lead_home).unwrap().archived);
    assert!(bench.now().session(lead_home).is_some());

    bench.does(MissionCommand::Cancel(mission_id));
    bench.sees_mission_as(MissionState::Over(Ending::Canceled));
    member.leaves();
    bench.sees_verdict(member_id);
    eventually(|| {
        bench.tries(SessionCommand::Archive {
            session: member_id,
            archived: true,
        }) == Ok(())
    });
    assert!(bench.now().session(member_id).unwrap().archived);
}

#[test]
fn landed_mission_holder_cannot_be_archived_or_deleted() {
    let bench = Bench::new();
    let led = bench.led();
    led.plans("Codec", &[], &["codec.rs"]);
    led.adds("Codec", "build", Some(2)).unwrap();
    let (builder, folder) = bench.next_member();
    std::fs::write(folder.join("codec.rs"), "pub fn decode() {}\n").unwrap();
    builder.finishes(true);
    led.passes(2).unwrap();
    bench.sees_done(2);

    // Block automatic merge with an untracked local file so the mission's branch awaits landing.
    std::fs::write(led.project.join("codec.rs"), "local wip\n").unwrap();
    led.home
        .calls("end_mission", serde_json::json!({"reached": true}))
        .unwrap();
    bench.sees_mission_as(MissionState::Over(Ending::Reached));
    let home = bench.renewed(led.home);
    let wb = bench.sees(|it| it.sessions.iter().any(Session::is_undecided));
    let landing_id = wb.missions[0].landing.expect("mission landing session");
    home.exits();

    assert_eq!(
        bench.tries(SessionCommand::Archive {
            session: landing_id,
            archived: true,
        }),
        Err(Refused::InMission)
    );
    assert_eq!(
        bench.tries(SessionCommand::Delete(landing_id)),
        Err(Refused::InMission)
    );
    assert!(bench.now().session(landing_id).is_some_and(|s| !s.archived));
}

/// The id of a prompt that is in the queue.
#[track_caller]
fn queued(bench: &Bench, session: SessionId, text: &str) -> InputId {
    let is_queued =
        |prompt: &&Prompt| prompt.words == text.into() && prompt.state != PromptState::Sent;
    let find = |workbench: &Workbench| {
        let session = workbench.session(session)?;
        let prompt = session.queue.prompts().iter().find(is_queued)?;
        Some(prompt.id)
    };
    find(&bench.sees(|workbench| find(workbench).is_some())).unwrap()
}

#[test]
fn the_user_gives_a_session_another_title() {
    let bench = Bench::new();
    let project = bench.repository("decoder");
    let id = new_id();
    bench.does(ProjectCommand::StartSession {
        id,
        project,
        words: "Make it faster".into(),
        setup: None,
    });
    let home = bench.stage.enter();
    home.begins();
    let title = || bench.now().session(id).unwrap().title.clone();
    let rename = |session, title: &str| SessionCommand::Rename {
        session,
        title: title.into(),
    };
    assert_eq!(title(), "Make it faster");
    bench.does(rename(id, "  Fast decoder \n"));
    assert_eq!(title(), "Fast decoder");
    assert_eq!(bench.tries(rename(id, "  ")), Err(Refused::Empty));
    assert_eq!(bench.tries(rename(new_id(), "Else")), Err(Refused::Gone));

    // Others address a worker by its name.
    let job = json!({"project": "decoder", "task": "Measure it."});
    home.calls("start_worker", job).unwrap();
    let workbench = bench.now();
    let worker = workbench.sessions.iter().find(|it| it.is_worker()).unwrap();
    let refused = bench.tries(rename(worker.id, "Else"));
    assert_eq!(refused, Err(Refused::NameInUse));
    assert_eq!(title(), "Fast decoder");
}
