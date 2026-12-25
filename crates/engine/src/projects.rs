//! The folders the user has added.

use std::{fs, path::Path};

use mia_domain::{
    NoReport, Obstacle, Project, ProjectCommand, ProjectId, Refused, Session, SessionState,
};

use crate::core::{Core, new_id};

impl Core {
    pub fn project_command(&mut self, command: ProjectCommand) -> Result<(), Refused> {
        self.stirred = true;
        match command {
            ProjectCommand::Add(path) => self.add_project(&path),
            ProjectCommand::Trust { project, trusted } => {
                let known: &mut Project = self.ledger.edit(project).ok_or(Refused::Gone)?;
                known.trusted = trusted;
                known.leftovers.clear();
                if trusted {
                    self.retry_sessions_of(project);
                    self.retry_automations_of(project);
                    self.look_for_leftovers_of(project);
                } else {
                    self.end_programs_of(project);
                }
                Ok(())
            }
            ProjectCommand::KeepLogins { project, keep } => {
                let known: &mut Project = self.ledger.edit(project).ok_or(Refused::Gone)?;
                known.lasting_logins = keep;
                Ok(())
            }
            ProjectCommand::Remove(project) => {
                let workbench = self.ledger.workbench();
                workbench.project(project).ok_or(Refused::Gone)?;
                for space in workbench.spaces_in(project).collect::<Vec<_>>() {
                    self.clear(space);
                }
                self.ledger.delete_project(project);
                self.end_programs_of(project);
                Ok(())
            }
            ProjectCommand::Clear { project, leftover } => self.clear_leftover(project, leftover),
        }
    }

    /// A folder that is already there stays as it is.
    fn add_project(&mut self, path: &Path) -> Result<(), Refused> {
        let path = fs::canonicalize(path).map_err(|_| Refused::NotAFolder)?;
        if !path.is_dir() {
            return Err(Refused::NotAFolder);
        }
        if path.to_str().is_none() {
            return Err(Refused::NameNotText);
        }
        let mut known = self.ledger.workbench().projects.iter();
        if known.any(|project| project.path == path) {
            return Ok(());
        }
        let name = path.file_name().unwrap_or(path.as_os_str());
        self.ledger.add(Project {
            id: new_id(),
            name: name.to_string_lossy().into_owned(),
            path,
            trusted: false,
            lasting_logins: false,
            leftovers: Vec::new(),
        });
        Ok(())
    }

    fn sessions_of(&self, project: ProjectId) -> Vec<Session> {
        let sessions = self.ledger.workbench().sessions.iter();
        sessions
            .filter(|session| session.project == Some(project))
            .cloned()
            .collect()
    }

    /// Stops everyone who works in the folder of a project that is not trusted any more. A bot
    /// talks to the user in a folder of its own, which mia has made.
    fn end_programs_of(&mut self, project: ProjectId) {
        for session in self.sessions_of(project) {
            if self.folder(&session).is_ok() {
                continue;
            }
            let why = "The user no longer trusts the project.";
            self.give_up(session.id, NoReport::NotTrusted, why);
            self.end_program(session.id, false);
        }
    }

    /// Starts what only waited for the user's trust.
    fn retry_sessions_of(&mut self, project: ProjectId) {
        for session in self.sessions_of(project) {
            if session.state == SessionState::CannotStart(Obstacle::NotTrusted) {
                self.start_program(session.id, None);
            }
        }
    }
}
