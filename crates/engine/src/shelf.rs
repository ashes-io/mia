//! Scripts of workflows that are kept to be used again. Each is a file, which the user or an agent
//! has put into one of the folders where mia looks.

use std::{
    ffi::OsStr,
    fs,
    path::{Component, Path, PathBuf},
};

use mia_domain::KeptWorkflow;

const ENDING: &str = "star";

/// The folders in which a bot finds scripts. The first ones count more.
pub struct Shelf(pub Vec<PathBuf>);

impl Shelf {
    /// The text of a script as it is now.
    pub fn read(&self, name: &str) -> Result<String, String> {
        let file = self.files().into_iter().find(|(known, _, _)| known == name);
        let (_, file, _) = file.ok_or_else(|| format!("there is no script `{name}`"))?;
        fs::read_to_string(file).map_err(|error| format!("the script cannot be read: {error}"))
    }

    /// The names of all scripts, each with what its first line says about it.
    pub fn list(&self) -> Vec<(String, String)> {
        let files = self.files().into_iter();
        let about = files.map(|(name, file, _)| {
            let text = fs::read_to_string(file).unwrap_or_default();
            (name, first_comment(&text).unwrap_or_default().to_owned())
        });
        about.collect()
    }

    /// All scripts kept on this shelf, with their full text and whether each belongs to the
    /// project rather than all projects.
    pub fn kept(&self, has_project: bool) -> Vec<KeptWorkflow> {
        self.files()
            .into_iter()
            .filter_map(|(name, file, folder_index)| {
                let script = fs::read_to_string(file).ok()?;
                let description = first_comment(&script)
                    .filter(|text| !text.is_empty())
                    .map(str::to_owned);
                Some(KeptWorkflow {
                    name,
                    description,
                    script,
                    is_project: has_project && folder_index == 0,
                })
            })
            .collect()
    }

    /// Saves a script in the first folder of this shelf under `name`, refusing path traversal.
    pub fn keep(&self, name: &str, script: &str) -> Result<PathBuf, String> {
        let name = valid_workflow_name(name)?;
        let folder = self
            .0
            .first()
            .ok_or_else(|| "there is no folder for workflows".to_owned())?;
        mia_store::create_folder(folder)
            .map_err(|error| format!("the folder cannot be created: {error}"))?;
        let path = folder.join(format!("{name}.{ENDING}"));
        fs::write(&path, script)
            .map_err(|error| format!("the script cannot be written: {error}"))?;
        Ok(path)
    }

    fn files(&self) -> Vec<(String, PathBuf, usize)> {
        let mut files = Vec::<(String, PathBuf, usize)>::new();
        for (folder_index, folder) in self.0.iter().enumerate() {
            let entries = fs::read_dir(folder).into_iter().flatten().flatten();
            let paths = entries.map(|entry| entry.path());
            let scripts =
                paths.filter(|it| it.extension() == Some(ENDING.as_ref()) && it.is_file());
            for file in scripts {
                let name = file.file_stem().unwrap_or_default().to_string_lossy();
                if files.iter().all(|(known, _, _)| *known != name) {
                    files.push((name.into_owned(), file, folder_index));
                }
            }
        }
        files.sort_by(|a, b| a.0.cmp(&b.0));
        files
    }
}

fn first_comment(script: &str) -> Option<&str> {
    script
        .lines()
        .next()
        .and_then(|line| line.strip_prefix('#'))
        .map(str::trim)
}

fn valid_workflow_name(name: &str) -> Result<&str, String> {
    let trimmed = name.trim();
    let stem = trimmed.strip_suffix(".star").unwrap_or(trimmed);
    let mut components = Path::new(stem).components();
    let is_single_normal = matches!(components.next(), Some(Component::Normal(part)) if part == OsStr::new(stem))
        && components.next().is_none();
    if stem.is_empty()
        || stem.starts_with('.')
        || stem.contains(['/', '\\', '\0'])
        || stem.contains("..")
        || stem.chars().any(char::is_control)
        || !is_single_normal
    {
        return Err(format!("`{trimmed}` is not a valid workflow name"));
    }
    Ok(stem)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_of_the_project_goes_before_one_with_the_same_name_for_all_projects() {
        let root = tempfile::tempdir().unwrap();
        let folders = ["project", "all"].map(|name| root.path().join(name));
        for (folder, name, text) in [
            (0, "review.star", "# Reviews what is new\nprint(1)\n"),
            (0, "notes.md", "# No script\n"),
            (1, "review.star", "# Reviews everything\n"),
            (1, "translate.star", "print(2)\n"),
        ] {
            fs::create_dir_all(&folders[folder]).unwrap();
            fs::write(folders[folder].join(name), text).unwrap();
        }
        fs::write(root.path().join("secret.star"), "").unwrap();
        let shelf = Shelf(folders.into());
        let all = [("review", "Reviews what is new"), ("translate", "")];
        let all = all.map(|(name, about)| (name.to_owned(), about.to_owned()));
        assert_eq!(shelf.list(), all);
        assert!(shelf.read("review").unwrap().ends_with("print(1)\n"));
        for other in ["../secret", "notes", "review.star"] {
            shelf.read(other).unwrap_err();
        }
    }

    #[test]
    fn keeping_a_workflow_writes_a_star_file_lists_its_details_and_refuses_traversal() {
        let root = tempfile::tempdir().unwrap();
        let folders = ["project/.mia/workflows", "all/workflows"].map(|p| root.path().join(p));
        fs::create_dir_all(&folders[1]).unwrap();
        fs::write(
            folders[1].join("global.star"),
            "# Runs everywhere\nprint(0)\n",
        )
        .unwrap();

        let shelf = Shelf(folders.clone().into());
        for bad in [
            "",
            "   ",
            ".",
            "..",
            "../evil",
            "../evil.star",
            "sub/flow",
            "sub\\flow",
            ".hidden",
        ] {
            assert!(shelf.keep(bad, "print(1)\n").is_err(), "accepted `{bad}`");
        }
        assert!(!root.path().join("project/.mia/evil.star").exists());

        let saved = shelf
            .keep("release-check", "# Checks a release\nprint(42)\n")
            .unwrap();
        assert_eq!(saved, folders[0].join("release-check.star"));
        let kept = shelf.kept(true);
        assert_eq!(
            kept,
            vec![
                KeptWorkflow {
                    name: "global".into(),
                    description: Some("Runs everywhere".into()),
                    script: "# Runs everywhere\nprint(0)\n".into(),
                    is_project: false,
                },
                KeptWorkflow {
                    name: "release-check".into(),
                    description: Some("Checks a release".into()),
                    script: "# Checks a release\nprint(42)\n".into(),
                    is_project: true,
                },
            ]
        );
    }
}
