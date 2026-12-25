//! Scripts of workflows that are kept to be used again. Each is a file, which the user or an agent
//! has put into one of the folders where mia looks.

use std::{fs, path::PathBuf};

const ENDING: &str = "star";

/// The folders in which a bot finds scripts. The first ones count more.
pub struct Shelf(pub Vec<PathBuf>);

impl Shelf {
    /// The text of a script as it is now.
    pub fn read(&self, name: &str) -> Result<String, String> {
        let file = self.files().into_iter().find(|(known, _)| known == name);
        let (_, file) = file.ok_or_else(|| format!("there is no script `{name}`"))?;
        fs::read_to_string(file).map_err(|error| format!("the script cannot be read: {error}"))
    }

    /// The names of all scripts, each with what its first line says about it.
    pub fn list(&self) -> Vec<(String, String)> {
        let files = self.files().into_iter();
        let about = files.map(|(name, file)| {
            let text = fs::read_to_string(file).unwrap_or_default();
            let first = text.lines().next().and_then(|line| line.strip_prefix('#'));
            (name, first.unwrap_or_default().trim().to_owned())
        });
        about.collect()
    }

    fn files(&self) -> Vec<(String, PathBuf)> {
        let mut files = Vec::<(String, PathBuf)>::new();
        for folder in &self.0 {
            let entries = fs::read_dir(folder).into_iter().flatten().flatten();
            let paths = entries.map(|entry| entry.path());
            let scripts =
                paths.filter(|it| it.extension() == Some(ENDING.as_ref()) && it.is_file());
            for file in scripts {
                let name = file.file_stem().unwrap_or_default().to_string_lossy();
                if files.iter().all(|(known, _)| *known != name) {
                    files.push((name.into_owned(), file));
                }
            }
        }
        files.sort();
        files
    }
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
}
