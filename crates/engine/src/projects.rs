//! The folders the user has added.

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt as _;
use std::{
    fs,
    path::{Path, PathBuf},
};

use mia_domain::{
    FolderEntry, FolderListing, NoReport, Obstacle, Project, ProjectCommand, ProjectId, Refused,
    Session, SessionState,
};

use crate::{
    core::{Core, new_id},
    launch::Sender,
};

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
                self.ledger
                    .workbench()
                    .project(project)
                    .ok_or(Refused::Gone)?;
                for space in self.occupied_spaces(|space| space.project == Some(project)) {
                    self.clear(space);
                }
                self.ledger.delete_project(project);
                self.end_programs_of(project);
                Ok(())
            }
            ProjectCommand::Clear { project, leftover } => self.clear_leftover(project, leftover),
            ProjectCommand::Say { project, words } => self.project_say(project, words),
            ProjectCommand::StartSession {
                id,
                project,
                words,
                setup,
            } => self.start_project_session(id, project, words, setup),
            ProjectCommand::WriteMemory {
                project,
                tier,
                topic,
                seen,
                text,
            } => self.write_project_memory(project, tier, topic.as_deref(), seen.as_deref(), &text),
        }
    }

    /// A folder that is already there stays as it is.
    fn add_project(&mut self, path: &Path) -> Result<(), Refused> {
        let expanded = self.expand_home(path);
        let path = fs::canonicalize(&expanded).map_err(|_| Refused::NotAFolder)?;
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
            .filter(|session| session.in_project(project))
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
            if !session.archived && session.state == SessionState::CannotStart(Obstacle::NotTrusted)
            {
                self.start_program(session.id, None);
            }
        }
    }

    pub fn home_folder(&self) -> Option<PathBuf> {
        let from_env = self
            .environment
            .iter()
            .rfind(|(k, _)| {
                k.to_str() == Some("HOME") || cfg!(windows) && k.to_str() == Some("USERPROFILE")
            })
            .map(|(_, v)| PathBuf::from(v));
        from_env.or_else(std::env::home_dir)
    }

    pub fn expand_home(&self, path: &Path) -> PathBuf {
        let Some(text) = path.to_str() else {
            return path.to_path_buf();
        };
        if text == "~"
            && let Some(home) = self.home_folder()
        {
            return home;
        }
        if let Some(rest) = text.strip_prefix("~/")
            && let Some(home) = self.home_folder()
        {
            return home.join(rest);
        }
        path.to_path_buf()
    }

    pub fn list_folder(&mut self, path: Option<PathBuf>, answer: Sender<FolderListing>) {
        let root = if cfg!(windows) { r"C:\" } else { "/" };
        let target = match path {
            Some(given) if !given.as_os_str().is_empty() => self.expand_home(&given),
            _ => self.home_folder().unwrap_or_else(|| PathBuf::from(root)),
        };
        self.in_background(
            move || read_folder(&target),
            move |_, listed| {
                let _ = answer.try_send(listed);
            },
        );
    }
}

fn read_folder(target: &Path) -> Result<FolderListing, Refused> {
    let path = fs::canonicalize(target).map_err(|_| Refused::NotAFolder)?;
    if !path.is_dir() {
        return Err(Refused::NotAFolder);
    }
    let read = fs::read_dir(&path).map_err(|e| Refused::Unreadable(e.to_string()))?;
    let mut entries = Vec::new();
    for entry in read.flatten() {
        if entries.len() >= 4096 {
            break;
        }
        let entry_path = entry.path();
        let Ok(meta) = fs::metadata(&entry_path) else {
            continue;
        };
        let is_dir = meta.is_dir();
        #[cfg(unix)]
        let is_executable = meta.is_file() && (meta.permissions().mode() & 0o111 != 0);
        #[cfg(windows)]
        let is_executable = meta.is_file() && is_windows_executable(&entry_path);
        if !is_dir && !is_executable {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        entries.push(FolderEntry {
            name,
            path: entry_path,
            is_dir,
            is_executable,
        });
    }
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.starts_with('.').cmp(&b.name.starts_with('.')))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    let parent = path.parent().filter(|p| *p != path).map(Path::to_owned);
    Ok(FolderListing {
        path,
        parent,
        entries,
    })
}

#[cfg(any(windows, test))]
fn is_windows_executable(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|ext| ext.to_str()) else {
        return false;
    };
    ["exe", "cmd", "bat", "ps1", "com"]
        .iter()
        .any(|known| ext.eq_ignore_ascii_case(known))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_executable_extensions_are_recognized_case_insensitively() {
        for name in ["claude.CMD", "codex.exe", "run.Bat", "tool.PS1", "app.com"] {
            assert!(is_windows_executable(Path::new(name)), "{name}");
        }
        for name in ["Cargo.toml", "README.md", "script.sh", "noext"] {
            assert!(!is_windows_executable(Path::new(name)), "{name}");
        }
    }
}
