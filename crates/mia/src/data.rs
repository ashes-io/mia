use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use mia_domain::{Command, Project, Workbench};
use mia_store::{Change, Error, Store};
use mia_ui::{Cause, Trouble};
use uuid::Uuid;

/// What mia knows, kept in a folder, or why it cannot be.
pub struct Data {
    folder: PathBuf,
    open: Result<Open, Trouble>,
}

struct Open {
    store: Store,
    workbench: Arc<Workbench>,
}

impl Data {
    pub fn open(folder: PathBuf) -> Self {
        let open = Open::new(&folder);
        Self { folder, open }
    }

    pub fn state(&self) -> Result<Arc<Workbench>, Trouble> {
        match &self.open {
            Ok(open) => Ok(open.workbench.clone()),
            Err(trouble) => Err(trouble.clone()),
        }
    }

    /// Does what the user wants. A change that cannot be kept is not made: the data is closed
    /// until the user has it opened again.
    pub fn obey(&mut self, command: Command) {
        match &mut self.open {
            Ok(open) => {
                if let Err(error) = open.obey(command) {
                    self.open = Err(trouble(error, &self.folder));
                }
            }
            Err(_) if command == Command::Retry => self.open = Open::new(&self.folder),
            Err(_) => {}
        }
    }
}

impl Open {
    fn new(folder: &Path) -> Result<Self, Trouble> {
        match Store::open(folder) {
            Ok((store, workbench)) => Ok(Self {
                store,
                workbench: workbench.into(),
            }),
            Err(error) => Err(trouble(error, folder)),
        }
    }

    fn obey(&mut self, command: Command) -> Result<(), Error> {
        let store = &mut self.store;
        let known = Arc::make_mut(&mut self.workbench);
        match command {
            Command::Set { name, value } => {
                store.save(&[Change::Setting(&name, &value)])?;
                known.settings.insert(name, value);
            }
            Command::AddProject(path) => {
                let name = path.file_name().unwrap_or(path.as_os_str());
                let project = Project {
                    id: Uuid::now_v7().into(),
                    name: name.to_string_lossy().into(),
                    path,
                    trusted: false,
                };
                store.save(&[Change::Project(&project)])?;
                known.projects.push(project);
            }
            Command::TrustProject { project, trusted } => {
                if let Some(project) = known.projects.iter_mut().find(|it| it.id == project) {
                    project.trusted = trusted;
                    store.save(&[Change::Project(project)])?;
                }
            }
            Command::RemoveProject(id) => {
                store.save(&[Change::DeleteProject(id)])?;
                known.projects.retain(|project| project.id != id);
            }
            // The data is open already.
            Command::Retry => {}
            // There is no bot, item or session yet that these could be about.
            Command::Answer { .. }
            | Command::Tell { .. }
            | Command::PauseBot { .. }
            | Command::SwitchMode { .. } => {}
        }
        Ok(())
    }
}

fn trouble(error: Error, folder: &Path) -> Trouble {
    Trouble {
        cause: match error {
            Error::InUse => Cause::InUse,
            Error::Newer { .. } => Cause::Newer,
            Error::Damaged(reason) => Cause::Damaged(reason),
            error => Cause::Unreachable(error.to_string()),
        },
        folder: folder.into(),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::json;
    use tempfile::TempDir;

    use super::*;

    fn open(folder: &TempDir) -> Data {
        Data::open(folder.path().join("mia"))
    }

    #[test]
    fn projects_and_settings_are_there_at_the_next_start() {
        let folder = tempfile::tempdir().unwrap();
        let mut first = open(&folder);
        assert_eq!(*first.state().unwrap(), Workbench::default());
        for path in ["/work/shop-web", "/work/stream-kit"] {
            first.obey(Command::AddProject(path.into()));
        }
        first.obey(Command::Set {
            name: "window".into(),
            value: json!({ "place": "Inbox" }),
        });
        let known = first.state().unwrap();
        let [shop, stream] = &known.projects[..] else {
            panic!("{:?}", known.projects);
        };
        assert_eq!((&*shop.name, shop.trusted), ("shop-web", false));
        assert_eq!(stream.path, PathBuf::from("/work/stream-kit"));

        first.obey(Command::TrustProject {
            project: shop.id,
            trusted: true,
        });
        first.obey(Command::RemoveProject(stream.id));
        let known = first.state().unwrap();
        assert_eq!(known.projects.len(), 1);
        assert!(known.projects[0].trusted);

        drop(first);
        assert_eq!(open(&folder).state().unwrap(), known);
    }

    #[test]
    fn data_in_use_can_be_opened_once_it_is_free() {
        let folder = tempfile::tempdir().unwrap();
        let first = open(&folder);
        let mut second = open(&folder);
        second.obey(Command::Retry);
        let trouble = Trouble {
            cause: Cause::InUse,
            folder: folder.path().join("mia"),
        };
        assert_eq!(second.state(), Err(trouble));

        drop(first);
        second.obey(Command::AddProject("/work/shop-web".into()));
        assert!(second.state().is_err(), "nothing but trying again opens it");
        second.obey(Command::Retry);
        assert_eq!(second.state().unwrap().projects, []);
    }

    #[test]
    fn data_that_makes_no_sense_is_left_alone() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("mia/mia.db");
        fs::create_dir(folder.path().join("mia")).unwrap();
        let contents = "not a database, but something that somebody may still need".repeat(20);
        fs::write(&file, &contents).unwrap();
        let trouble = open(&folder).state().unwrap_err();
        assert!(matches!(trouble.cause, Cause::Damaged(_)), "{trouble:?}");
        assert_eq!(fs::read_to_string(&file).unwrap(), contents);
    }

    #[test]
    fn a_folder_that_cannot_be_made_is_out_of_reach() {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join("mia"), "a file is in the way").unwrap();
        let trouble = open(&folder).state().unwrap_err();
        assert!(
            matches!(trouble.cause, Cause::Unreachable(_)),
            "{trouble:?}"
        );
    }
}
