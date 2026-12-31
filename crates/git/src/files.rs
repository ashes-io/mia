use std::path::Path;

use mia_domain::{TrustedFolder, Worktree};

use crate::{Error, Git, git::Place};

// shortcut: a window gets this many names and looks among them itself. Have the service look when
// projects have more.
const MOST: usize = 50_000;

impl Git {
    /// The files of a project by their paths from its folder, without those that git ignores.
    pub fn files(&self, project: &TrustedFolder) -> Result<Vec<String>, Error> {
        self.files_within(Path::new(""), Place::Folder(project.path()))
    }

    /// The same as a worker sees them, by their paths from the folder in which it works.
    pub fn files_of(&self, worktree: &Worktree) -> Result<Vec<String>, Error> {
        let folder = worktree.folder.strip_prefix(&worktree.path);
        self.files_within(folder.unwrap_or(Path::new("")), Place::Worktree(worktree))
    }

    fn files_within(&self, folder: &Path, place: Place) -> Result<Vec<String>, Error> {
        let call = self.call(place, "ls-files").args([
            "--cached",
            "--others",
            "--exclude-standard",
            "--deduplicate",
            "-z",
        ]);
        let output = call.output()?;
        // Nobody can write a name that is no text.
        let files = output.split(|&byte| byte == 0).map(str::from_utf8);
        let files = files.filter_map(|file| Path::new(file.ok()?).strip_prefix(folder).ok());
        // A repository in the folder is one entry, and no file.
        let files = files.filter_map(|file| file.to_str().filter(|file| !file.ends_with('/')));
        let files = files.filter(|file| !file.is_empty());
        Ok(files.take(MOST).map(str::to_owned).collect())
    }
}
