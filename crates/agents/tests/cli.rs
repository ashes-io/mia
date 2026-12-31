//! The programs of agents on the user's machine, played by a small script.

use std::{
    path::Path,
    thread,
    time::{Duration, Instant},
};

use mia_agents::{Agent, Cli, CliError, Leash, Mia, OpenError, Settings, Setup, View, agents};
use mia_domain::{Cancel, Crash, Profile, TrustedFolder, Version};

const PROGRAM: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/agent.sh");
const MIA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/mia.sh");

/// An agent of which mia needs version 2.1.0.
fn profile() -> Profile {
    let mut profile = agents()[0].profile();
    profile.program = "no-such-agent".into();
    profile.needs = Some(Version(2, 1, 0));
    profile
}

/// The variables with which the program does this.
fn doing(script: &str) -> Vec<(String, String)> {
    vec![("SCRIPT".into(), script.into())]
}

fn find(script: &str) -> Result<Cli, CliError> {
    Cli::find(&profile(), Some(Path::new(PROGRAM)), doing(script))
}

#[test]
fn an_agent_says_its_version_in_its_own_way() {
    for (says, version) in [
        ("2.1.0", Version(2, 1, 0)),
        ("codex-cli 3.0.12", Version(3, 0, 12)),
        ("2.1.357 (Claude Code)", Version(2, 1, 357)),
        ("agent v2.2.0-beta.1", Version(2, 2, 0)),
    ] {
        let script = format!("[ \"$1\" = --version ] && echo '{says}'");
        let cli = find(&script).unwrap();
        let expected = Cli {
            program: PROGRAM.into(),
            version: Some(version),
            environment: doing(&script),
        };
        assert_eq!(cli, expected);
    }
}

#[test]
fn an_agent_that_is_not_installed_is_missing() {
    let not_a_program = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
    for (path, name) in [
        (None, "no-such-agent"),
        (Some("/no/such/path"), "/no/such/path"),
        (Some(not_a_program), not_a_program),
    ] {
        let found = Cli::find(&profile(), path.map(Path::new), Vec::new());
        assert_eq!(found, Err(CliError::Missing(name.into())));
    }
}

#[test]
fn an_agent_that_is_too_old_is_not_used() {
    let error = find("echo 2.0.999").unwrap_err().to_string();
    let expected = format!("{PROGRAM} has version 2.0.999, but Mia needs 2.1.0");
    assert_eq!(error, expected);
}

#[test]
fn an_agent_that_does_not_run_says_why() {
    for (script, words) in [
        ("echo 'no node here' >&2; exit 127", "no node here"),
        ("echo hello", "hello"),
    ] {
        let Err(CliError::Broken { reason, .. }) = find(script) else {
            panic!("{script} runs");
        };
        assert!(reason.contains(words), "{reason}");
    }
}

/// Opens an agent whose program does this. Returns why that fails.
fn why_not(agent: &dyn Agent, script: &str, cancel: &Cancel) -> OpenError {
    let folder = tempfile::tempdir().unwrap();
    let setup = Setup {
        folder: TrustedFolder::made_by_mia(folder.path()),
        project: None,
        private: folder.path().into(),
        resume: None,
        settings: Settings::default(),
        instructions: String::new(),
        mia: Mia {
            program: MIA.into(),
            access: [("A", String::new()), ("B", String::new())],
        },
        leash: Leash {
            cancel: cancel.clone(),
            ..Leash::default()
        },
    };
    let cli = Cli {
        program: PROGRAM.into(),
        version: agent.profile().needs,
        environment: doing(script),
    };
    let opened = agent.open(&cli, setup, View::Chat, Box::new(|_| {}));
    let Err(error) = opened.map(|_| ()) else {
        panic!("{} started", agent.profile().name);
    };
    error
}

#[test]
fn an_agent_that_ends_while_it_starts_leaves_its_last_words() {
    for agent in agents() {
        let script = "echo 'out of memory' >&2; exit 9";
        let OpenError::Crashed(crash) = why_not(&*agent, script, &Cancel::new()) else {
            panic!("{} has not crashed", agent.profile().name);
        };
        let expected = Crash {
            code: Some(9),
            words: "out of memory".into(),
        };
        assert_eq!(crash, expected);
    }
}

#[test]
fn an_agent_that_hangs_can_be_canceled_while_it_starts() {
    for agent in agents() {
        let cancel = Cancel::new();
        let start = Instant::now();
        thread::scope(|scope| {
            let opened = scope.spawn(|| why_not(&*agent, "exec sleep 60", &cancel));
            cancel.cancel();
            opened.join().unwrap();
        });
        assert!(start.elapsed() < Duration::from_secs(30));
    }
}
