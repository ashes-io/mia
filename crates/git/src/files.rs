use std::{collections::HashSet, ffi::OsStr, fs, io, path::Path};

use mia_domain::{TrustedFolder, Worktree};

use crate::{
    Error, Git,
    git::{Place, path_from, separated},
};

// shortcut: a window gets this many names and looks among them itself. Have the service look when
// projects have more.
const MOST: usize = 50_000;

/// In this file a project names what a worker needs although git ignores it. Other tools that make
/// worktrees read it, too.
const NEEDED: &str = ".worktreeinclude";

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

    /// Gives a worktree what git ignores and the project names in `.worktreeinclude`, with patterns
    /// as in `.gitignore`: for example `.env`, without which nothing starts. What is there already
    /// stays as it is, and what would not be ignored there stays away.
    pub fn bring_ignored(&self, project: &TrustedFolder, worktree: &Worktree) -> Result<(), Error> {
        let top = self.locate(project.path(), "--show-toplevel")?;
        let needed = match fs::read_to_string(top.join(NEEDED)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            needed => needed?,
        };
        let place = Place::Folder(&top);
        let ignored: HashSet<_> = self.status(place)?.ignored.into_iter().collect();
        let call = self.call(place, "ls-files");
        let call = call.args(["--others", "--ignored", "-z"]);
        let files = call.arg(format!("--exclude-from={NEEDED}")).output()?;
        let files = files.split(|&byte| byte == 0).map(path_from);
        let files = files.filter(|file| {
            // The file itself, or a folder around it that is ignored as a whole.
            let ignored = file.ancestors().find(|it| ignored.contains(*it));
            let comes_along = |it: &Path| it == file || is_named(it, &needed);
            ignored.is_some_and(comes_along) && has_room(&worktree.path, file)
        });
        let files: Vec<_> = files.collect();
        if files.is_empty() {
            return Ok(());
        }
        // The worker may not have the user's latest list of what to ignore, and would commit them.
        let call = self.call(Place::Worktree(worktree), "check-ignore");
        let call = call.args(["--stdin", "-z"]).input(separated(&files));
        let (_, ignored) = call.answer()?;
        let files = ignored.split(|&byte| byte == 0).map(path_from);
        for file in files.filter(|file| !file.as_os_str().is_empty()) {
            copy(&file, &top, &worktree.path).map_err(|error| {
                let what = format!("`{}` could not be copied: {error}", file.display());
                io::Error::new(error.kind(), what)
            })?;
        }
        Ok(())
    }
}

/// Whether some line has the name of this folder in it. Otherwise nothing is meant there: a pattern
/// such as `.env` fits files anywhere, also those of packages.
fn is_named(folder: &Path, needed: &str) -> bool {
    let lines = needed.lines().map(str::trim);
    let lines = lines.filter(|line| !line.starts_with(['#', '!']));
    let mut names = lines.flat_map(|line| line.split('/'));
    names.any(|name| folder.iter().any(|it| it == OsStr::new(name)))
}

/// Whether a new file can be put there. Where the user has a folder, a commit can have a link that
/// leads anywhere.
fn has_room(to: &Path, file: &Path) -> bool {
    let mut folders = file.ancestors().skip(1).map(|folder| to.join(folder));
    to.join(file).symlink_metadata().is_err()
        && folders.all(|it| it.symlink_metadata().map_or(true, |it| it.is_dir()))
}

/// Copies a file from one folder to another.
fn copy(file: &Path, from: &Path, to: &Path) -> io::Result<()> {
    let (source, target) = (from.join(file), to.join(file));
    // It can have gone meanwhile, and a link can lead to a folder or to nothing.
    if !source.metadata().is_ok_and(|it| it.is_file()) {
        return Ok(());
    }
    fs::create_dir_all(target.parent().unwrap_or(to))?;
    #[cfg(unix)]
    if let Ok(link) = source.read_link()
        && link.is_relative()
        && source.canonicalize()?.starts_with(from)
    {
        return std::os::unix::fs::symlink(link, target);
    }
    fs::copy(source, target).map(drop)
}
