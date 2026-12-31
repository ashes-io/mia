//! Folders, and the trust without which nothing runs in them.

use std::fs;
#[cfg(unix)]
use std::{ffi::OsStr, os::unix::ffi::OsStrExt as _};

use mia_domain::*;

use crate::bench::*;

#[test]
fn a_folder_is_added_once_and_not_trusted() {
    let bench = Bench::new();
    let path = bench.folder.path().join("work");
    fs::create_dir(&path).unwrap();
    bench.does(ProjectCommand::Add(path.clone()));
    bench.does(ProjectCommand::Add(path.join("../work")));
    let workbench = bench.sees(|it| !it.projects.is_empty());
    let [project] = &workbench.projects[..] else {
        panic!("{:#?}", workbench.projects);
    };
    assert_eq!((&*project.name, project.trusted), ("work", false));

    #[cfg(unix)]
    {
        let odd = path.join(OsStr::from_bytes(b"caf\xe9"));
        fs::create_dir(&odd).unwrap();
        assert_eq!(
            bench.tries(ProjectCommand::Add(odd)),
            Err(Refused::NameNotText)
        );
    }
    let nowhere = bench.tries(ProjectCommand::Add(path.join("nowhere")));
    assert_eq!(nowhere, Err(Refused::NotAFolder));
}

#[test]
fn no_agent_starts_in_a_project_that_is_not_trusted() {
    let bench = Bench::new();
    let new = bench.new_session(bench.project("work", false));
    let refused = bench.tries(SessionCommand::Start(new));
    assert_eq!(refused, Err(Refused::Agent(Obstacle::NotTrusted)));
    assert!(bench.stage.is_empty());
}

#[test]
fn the_files_of_a_project_are_told_once_it_is_trusted() {
    let bench = Bench::new();
    let project = bench.repository("decoder");
    fs::write(bench.folder.path().join("decoder/new.rs"), "").unwrap();
    let files = bench.engine.list_files(project, None).wait().unwrap();
    assert!(files.contains(&"new.rs".to_owned()), "{files:?}");

    bench.does(ProjectCommand::Trust {
        project,
        trusted: false,
    });
    let refused = bench.engine.list_files(project, None).wait();
    assert_eq!(refused, Err(Refused::Agent(Obstacle::NotTrusted)));
}

#[test]
fn a_project_that_loses_its_trust_stops_its_sessions_until_it_is_trusted_again() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    let project = bench.now().session(session).unwrap().project.unwrap();
    bench.does(ProjectCommand::Trust {
        project,
        trusted: false,
    });
    agent.leaves();
    bench.sees_state(session, &SessionState::Stopped { interrupted: false });
    bench.say(session, "Test it");
    let not_trusted = SessionState::CannotStart(Obstacle::NotTrusted);
    bench.sees_state(session, &not_trusted);
    assert!(bench.stage.is_empty());

    bench.does(ProjectCommand::Trust {
        project,
        trusted: true,
    });
    assert_eq!(bench.stage.enter().begins(), "Test it");
}

#[test]
fn a_project_that_is_removed_stops_its_sessions_and_leaves_the_folder() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    let project = bench.now().session(session).unwrap().project.unwrap();
    bench.does(ProjectCommand::Remove(project));
    agent.leaves();
    bench.sees_state(session, &SessionState::Stopped { interrupted: false });
    assert!(bench.folder.path().join("work").is_dir());

    bench.does(SessionCommand::Resume(session));
    bench.sees_state(session, &SessionState::CannotStart(Obstacle::NoProject));
    assert!(bench.stage.is_empty());
}
