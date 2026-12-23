//! `mia hook`, called the way agents call it.

use std::{
    io::Write as _,
    process::{Child, Output},
    sync::mpsc::TryRecvError,
    thread,
    time::{Duration, Instant},
};

use crate::{Access, Mia, bot, program, session, worker};
use mia_bridge::{Ask, Gone, HookInput, HookOutput, Responder};

/// Starts the hook and gives it its input, followed by the end of the file.
fn start(access: &Access, arguments: &[&str], input: &str) -> Child {
    let mut hook = program(access, &[&["hook"], arguments].concat())
        .spawn()
        .unwrap();
    let mut stdin = hook.stdin.take().unwrap();
    stdin.write_all(input.as_bytes()).unwrap();
    hook
}

fn run(access: &Access, arguments: &[&str], input: &str) -> Output {
    start(access, arguments, input).wait_with_output().unwrap()
}

#[track_caller]
fn assert_silent_success(output: &Output) {
    assert!(output.status.success(), "{output:?}");
    assert!(
        output.stdout.is_empty() && output.stderr.is_empty(),
        "{output:?}"
    );
}

fn said(mia: &Mia) -> (HookInput, Responder<HookOutput>) {
    match mia.next().ask {
        Ask::Hook(input, responder) => (input, responder),
        _ => panic!("not a hook"),
    }
}

fn waiting(mia: &Mia) -> Responder<HookOutput> {
    match mia.next().ask {
        Ask::WaitingHook(_, responder) => responder,
        _ => panic!("not waiting"),
    }
}

/// Tries a few times whether `hook` ends long before its limit. A busy machine holds up some of
/// the runs, but a hook that waits for its limit is late every time.
#[track_caller]
fn assert_can_be_quick(mut hook: impl FnMut()) {
    let quick = (0..5).any(|_| {
        let started = Instant::now();
        hook();
        started.elapsed() < Duration::from_secs(1)
    });
    assert!(quick);
}

fn mail() -> HookOutput {
    HookOutput {
        stdout: "{\"decision\":\"continue\"}".into(),
        stderr: "read this\n".into(),
        code: 2,
    }
}

#[track_caller]
fn assert_mail(output: &Output) {
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(output.stdout, b"{\"decision\":\"continue\"}");
    assert_eq!(output.stderr, b"read this\n");
}

#[test]
fn what_a_hook_says_reaches_the_engine_unchanged_and_the_answer_reaches_the_agent() {
    let mia = Mia::start();
    let access = mia.bridge.grant(session(7), worker());
    let input = "{ \"b\": 1.0,\n\t\"a\": \"声 \\u0007\" }\n";
    let hook = start(&access, &["Stop"], input);

    let request = mia.next();
    assert_eq!(request.session, session(7));
    let Ask::Hook(said, responder) = request.ask else {
        panic!("not a hook");
    };
    assert_eq!((&*said.event, &*said.input), ("Stop", input));
    assert_eq!(responder.send(mail()), Ok(()));
    assert_mail(&hook.wait_with_output().unwrap());
}

#[test]
fn a_hook_is_silent_and_quick_when_mia_is_gone_or_was_restarted() {
    let mia = Mia::start();
    let access = mia.bridge.grant(session(1), worker());
    let assert_quick = || {
        for arguments in [&["Stop"][..], &["--wait", "Stop"]] {
            assert_can_be_quick(|| assert_silent_success(&run(&access, arguments, "{}")));
        }
    };
    drop(mia.bridge);
    assert_quick();

    let restarted = Mia::start_in(mia.folder);
    assert_quick();
    assert!(restarted.requests.try_recv().is_err());
}

#[test]
fn a_hook_gives_up_on_an_engine_that_does_not_answer() {
    let mia = Mia::start();
    let access = mia.bridge.grant(session(1), worker());
    let started = Instant::now();
    let hook = start(&access, &["PreToolUse"], "{}");
    let (_, responder) = said(&mia);
    assert_silent_success(&hook.wait_with_output().unwrap());
    assert!(started.elapsed() < Duration::from_secs(20));
    assert_eq!(responder.send(mail()), Err(Gone));
}

#[test]
fn a_hook_gives_up_on_an_agent_that_never_ends_its_input() {
    let mia = Mia::start();
    let access = mia.bridge.grant(session(1), worker());
    let mut hook = program(&access, &["hook", "Stop"]).spawn().unwrap();
    let stdin = hook.stdin.take();
    let started = Instant::now();
    assert_silent_success(&hook.wait_with_output().unwrap());
    assert!(started.elapsed() < Duration::from_secs(20));
    drop(stdin);
}

#[test]
fn an_engine_without_an_answer_lets_the_hook_go_at_once() {
    let mia = Mia::start();
    let access = mia.bridge.grant(session(1), worker());
    for arguments in [&["Stop"][..], &["--wait", "Stop"]] {
        assert_can_be_quick(|| {
            let hook = start(&access, arguments, "{}");
            drop(mia.next());
            assert_silent_success(&hook.wait_with_output().unwrap());
        });
    }
}

#[test]
fn a_waiting_hook_stays_until_there_is_mail() {
    let mia = Mia::start();
    let access = mia.bridge.grant(session(1), bot());
    let mut hook = start(&access, &["--wait", "SessionStart"], "{\"id\":1}");
    let Ask::WaitingHook(said, responder) = mia.next().ask else {
        panic!("not waiting");
    };
    assert_eq!((&*said.event, &*said.input), ("SessionStart", "{\"id\":1}"));
    // Longer than a report may take.
    thread::sleep(Duration::from_secs(3));
    assert!(hook.try_wait().unwrap().is_none());
    assert_eq!(responder.send(mail()), Ok(()));
    assert_mail(&hook.wait_with_output().unwrap());
}

#[test]
fn the_engine_learns_that_a_waiting_hook_was_killed() {
    let mia = Mia::start();
    let access = mia.bridge.grant(session(1), bot());
    let mut hook = start(&access, &["--wait", "Stop"], "{}");
    let responder = waiting(&mia);
    hook.kill().unwrap();
    hook.wait().unwrap();
    assert_eq!(responder.send(mail()), Err(Gone));
}

#[test]
fn waiting_hooks_end_in_silence_with_their_session_and_with_mia() {
    let mia = Mia::start();
    let ended = mia.bridge.grant(session(1), bot());
    let ended = start(&ended, &["--wait", "Stop"], "{}");
    let responder = waiting(&mia);
    let other = mia.bridge.grant(session(2), bot());
    let mut other = start(&other, &["--wait", "Stop"], "{}");
    let _other_responder = waiting(&mia);

    mia.bridge.revoke(session(1));
    assert_silent_success(&ended.wait_with_output().unwrap());
    assert_eq!(responder.send(mail()), Err(Gone));
    assert!(other.try_wait().unwrap().is_none());

    drop(mia.bridge);
    assert_silent_success(&other.wait_with_output().unwrap());
}

#[test]
fn only_a_current_token_is_let_in() {
    let mia = Mia::start();
    let revoked = mia.bridge.grant(session(1), worker());
    mia.bridge.revoke(session(1));
    let replaced = mia.bridge.grant(session(2), worker());
    let current = mia.bridge.grant(session(2), worker());
    let mut wrong = current.clone();
    wrong[1].1.replace_range(..1, "x");
    assert_eq!(current[1].1.len(), 32);

    for access in [revoked, replaced, wrong] {
        for arguments in [&["Stop"][..], &["--wait", "Stop"]] {
            assert_silent_success(&run(&access, arguments, "{}"));
        }
    }
    assert_eq!(mia.requests.try_recv().err(), Some(TryRecvError::Empty));

    let hook = start(&current, &["Stop"], "{}");
    assert_eq!(mia.next().session, session(2));
    hook.wait_with_output().unwrap();
}

#[test]
fn a_hook_may_carry_a_whole_file() {
    let mia = Mia::start();
    let access = mia.bridge.grant(session(1), worker());
    let input = format!("{{\"tool_response\":\"{}\"}}", "\\n声".repeat(2_000_000));
    let hook = start(&access, &["PostToolUse"], &input);
    let (said, responder) = said(&mia);
    assert!(said.input == input);
    drop(responder);
    assert_silent_success(&hook.wait_with_output().unwrap());
}

#[test]
fn many_hooks_at_once_each_get_their_own_answer() {
    let mia = Mia::start();
    let hooks: Vec<_> = (0..20)
        .map(|n| {
            let access = mia.bridge.grant(session(n), bot());
            start(&access, &["--wait", "Stop"], &n.to_string())
        })
        .collect();
    let mut waiting: Vec<_> = (0..20).map(|_| mia.next()).collect();
    waiting.sort_by_key(|request| request.session);
    for request in waiting {
        let Ask::WaitingHook(said, responder) = request.ask else {
            panic!("not waiting");
        };
        let stdout = format!("for {}", said.input);
        let answer = HookOutput {
            stdout,
            ..HookOutput::default()
        };
        assert_eq!(responder.send(answer), Ok(()));
    }
    for (n, hook) in hooks.into_iter().enumerate() {
        let output = hook.wait_with_output().unwrap();
        assert_eq!(output.stdout, format!("for {n}").as_bytes());
    }
}

#[test]
fn wrong_usage_is_a_plain_failure_because_agents_take_code_two_for_an_objection() {
    let mia = Mia::start();
    let access = mia.bridge.grant(session(1), worker());
    for arguments in [&[][..], &["--wait"], &["Stop", "--wait"], &["a", "b", "c"]] {
        let output = run(&access, arguments, "");
        assert_eq!(output.status.code(), Some(1), "{arguments:?}");
        assert!(!output.stderr.is_empty());
    }
}
