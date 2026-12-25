//! What is left after mia has ended, however it did.

use mia_domain::*;

use crate::bench::*;

#[test]
fn a_session_that_worked_when_the_power_went_is_interrupted_and_goes_on_when_told() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    agent.tell(Update::NativeId("conversation-1".into()));
    bench.say(session, "Test it");
    agent.begins();
    agent.says("Half of it passes.");
    bench.say(session, "Commit it");
    bench.reads(session, |entries| entries.len() == 2);

    let bench = bench.after_power_cut();
    let left = bench.sees_state(session, &SessionState::Stopped { interrupted: true });
    assert_eq!(queue(&left), [("Commit it", PromptState::Held)]);
    let transcript = [Entry::User("Test it".into()), text("Half of it passes.")];
    assert_eq!(bench.transcript(session), transcript);
    a_while();
    assert!(bench.stage.is_empty());

    bench.does(SessionCommand::Resume(session));
    let agent = bench.stage.enter();
    assert_eq!(agent.setup.resume.as_deref(), Some("conversation-1"));
    agent.does();
    assert_eq!(agent.begins(), "Commit it");
}

#[test]
fn what_was_sent_but_not_confirmed_is_not_sent_again_by_itself() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    // Not waiting for the answer, so that only the agent tells when this has happened.
    let words = "Delete the old branch".into();
    let steer = false;
    bench.engine.send(SessionCommand::Say {
        session,
        words,
        steer,
    });
    agent.is_sent();

    let bench = bench.after_power_cut();
    let left = bench.sees_state(session, &SessionState::Stopped { interrupted: false });
    let unconfirmed = [("Delete the old branch", PromptState::Unconfirmed)];
    assert_eq!(queue(&left), unconfirmed);
    a_while();
    assert!(bench.stage.is_empty());

    let prompt = left.queue.prompts()[0].id;
    bench.does(SessionCommand::SendNow { session, prompt });
    assert_eq!(bench.stage.enter().begins(), "Delete the old branch");
}

#[test]
fn what_was_said_but_never_sent_is_sent_after_a_restart() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    bench.does(SessionCommand::Stop(session));
    agent.leaves();
    bench.sees_state(session, &SessionState::Stopped { interrupted: false });
    let door = bench.stage.close();
    bench.say(session, "Test it");
    bench.sees_state(session, &SessionState::Starting);

    let after = bench.after_power_cut();
    assert_eq!(after.stage.enter().begins(), "Test it");
    drop(door);
}

#[test]
fn quitting_in_the_middle_of_a_turn_marks_the_session_too() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    bench.say(session, "Test it");
    agent.begins();
    bench.sees_state(session, &SessionState::Working);
    drop(agent);
    let bench = bench.restart();
    bench.sees_state(session, &SessionState::Stopped { interrupted: true });
}

#[test]
fn a_worker_cut_off_before_its_agent_named_the_conversation_gets_its_job_again() {
    let bench = Bench::new();
    let (home, worker) = bench.bot_with_worker("Write codec");
    bench.sees_state(bench.worker("Write codec"), &SessionState::Working);
    let after = bench.after_power_cut();
    let id = after.worker("Write codec");
    after.sees_state(id, &SessionState::Stopped { interrupted: true });

    after.does(SessionCommand::Resume(id));
    let resumed = after.stage.enter();
    assert!(resumed.begins().contains("Write codec"));
    resumed.finishes(true);
    assert_eq!(after.sees_verdict(id), Verdict::Succeeded);
    drop((home, worker));
}
