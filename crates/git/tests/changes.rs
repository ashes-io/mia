//! What a worker has changed, whether it has committed that or not.

mod common;

use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use common::{User, paths, read, write};
use mia_domain::{ChangeKind, Changes, Content, FileKind, Worktree};

use ChangeKind::{Created, Deleted, Edited};

/// Everything about the changed files that a person gets to see.
fn seen(changes: &Changes) -> Vec<(&str, ChangeKind, FileKind, Option<FileKind>, Content)> {
    let files = changes.files.iter().map(|file| {
        let path = file.path.to_str().unwrap();
        (path, file.kind.clone(), file.file, file.was, file.content)
    });
    files.collect()
}

fn text(added: usize, removed: usize) -> Content {
    Content::Text { added, removed }
}

fn names(changes: &Changes) -> Vec<PathBuf> {
    changes.files.iter().map(|file| file.path.clone()).collect()
}

/// A file that has nothing in common with any other.
fn lines(name: &str) -> String {
    (1..=20).map(|n| format!("{name} {n}\n")).collect()
}

/// The content of every file in git's own folder.
fn objects(user: &User) -> usize {
    let count = user.git(&user.project, &["count-objects"]);
    count.split(' ').next().unwrap().parse().unwrap()
}

#[test]
fn a_new_worktree_has_no_changes() {
    let user = User::new();
    let worktree = user.worktree();
    let changes = user.mia().changes(&worktree).unwrap();
    assert_eq!(changes.base, Some(worktree.start.clone()));
    assert!(changes.files.is_empty());
    assert!(changes.uncommitted.is_empty());
    let extent = changes.extent();
    assert_eq!((extent.added, extent.removed), (0, 0));
}

#[cfg(unix)]
#[test]
fn every_kind_of_change_is_told_apart() {
    use std::os::unix::fs::symlink;

    let user = User::new();
    for name in ["gone", "moved", "script.sh", "link", "edited"] {
        write(&user.project, name, lines(name));
    }
    write(&user.project, "picture.png", b"\x89PNG\0\x01");
    user.commit_all(&user.project, "More files");
    let worktree = user.worktree();
    let path = &worktree.path;

    fs::remove_file(path.join("gone")).unwrap();
    fs::create_dir(path.join("新")).unwrap();
    fs::rename(path.join("moved"), path.join("新/家")).unwrap();
    let extra = lines("moved") + "one more\n";
    fs::write(path.join("新/家"), extra).unwrap();
    user.git(path, &["update-index", "--chmod=+x", "script.sh"]);
    user.script(&path.join("script.sh"), "");
    fs::write(path.join("script.sh"), lines("script.sh")).unwrap();
    fs::remove_file(path.join("link")).unwrap();
    symlink("edited", path.join("link")).unwrap();
    write(path, "picture.png", b"\x89PNG\0\x01\x02");
    write(
        path,
        "edited",
        lines("edited").replace("edited 7\n", "seven\n7\n"),
    );
    user.commit_all(path, "Work");
    write(path, "README.md", "# Decoder\nEdited.\n");
    write(path, "new/untracked.txt", "a\nb\n");
    write(path, "empty", "");

    let changes = user.mia().changes(&worktree).unwrap();
    use FileKind::*;
    assert_eq!(
        seen(&changes),
        [
            ("README.md", Edited, File, None, text(1, 0)),
            ("edited", Edited, File, None, text(2, 1)),
            ("empty", Created, File, None, text(0, 0)),
            ("gone", Deleted, File, None, text(0, 20)),
            ("link", Edited, Link, Some(File), text(1, 20)),
            ("new/untracked.txt", Created, File, None, text(2, 0)),
            (
                "picture.png",
                Edited,
                File,
                None,
                Content::Binary {
                    before: 6,
                    after: 7
                }
            ),
            ("script.sh", Edited, Executable, Some(File), text(0, 0)),
            (
                "新/家",
                ChangeKind::Moved {
                    from: "moved".into()
                },
                File,
                None,
                text(1, 0)
            ),
        ]
    );
    assert_eq!(
        changes.uncommitted,
        paths(["README.md", "empty", "new/untracked.txt"])
    );
    let extent = changes.extent();
    assert_eq!((extent.files, extent.added, extent.removed), (9, 7, 41));
}

#[cfg(unix)]
#[test]
fn any_file_name_is_only_a_name() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt as _};

    let user = User::new();
    let worktree = user.worktree();
    let odd: Vec<&OsStr> = [
        &b"--force"[..],
        b":(exclude)README.md",
        b"\"quoted\"\\",
        b"*",
        b"two\nlines",
        b"\xb2\xe2\xca\xd4.txt", // "Test" in GBK.
        "\u{202e}gnp.exe".as_bytes(),
    ]
    .map(OsStr::from_bytes)
    .into();
    for name in &odd {
        fs::write(worktree.path.join(name), "x\n").unwrap();
    }
    let changes = user.mia().changes(&worktree).unwrap();
    let mut expected: Vec<PathBuf> = odd.iter().map(PathBuf::from).collect();
    expected.sort();
    let mut found = names(&changes);
    found.sort();
    assert_eq!(found, expected);
    assert!(changes.files.iter().all(|file| file.content == text(1, 0)));
}

#[test]
fn work_is_compared_with_what_it_shares_with_its_target() {
    let user = User::new();
    let git = user.mia();
    let worktree = user.worktree();
    write(&worktree.path, "work", lines("work"));
    user.commit_all(&worktree.path, "Work");

    // The target moves on.
    write(&user.project, "theirs", lines("theirs"));
    let theirs = user.commit_all(&user.project, "Theirs");
    let changes = git.changes(&worktree).unwrap();
    assert_eq!(changes.base, Some(worktree.start.clone()));
    assert_eq!(names(&changes), paths(["work"]));

    // The worker takes that in. It is no change of the worker's.
    user.git(&worktree.path, &["merge", "--quiet", "--no-edit", "main"]);
    let changes = git.changes(&worktree).unwrap();
    assert_eq!(changes.base, Some(theirs));
    assert_eq!(names(&changes), paths(["work"]));

    // The target no longer exists.
    user.git(&user.project, &["checkout", "--quiet", "--detach"]);
    user.git(&user.project, &["branch", "-D", "main"]);
    let changes = git.changes(&worktree).unwrap();
    assert_eq!(changes.base, Some(worktree.start.clone()));
    assert_eq!(names(&changes), paths(["theirs", "work"]));
}

#[test]
fn a_target_that_was_rewritten_does_not_add_to_the_changes() {
    let user = User::new();
    write(&user.project, "theirs", lines("theirs"));
    user.commit_all(&user.project, "Theirs");
    let worktree = user.worktree();
    write(&worktree.path, "work", lines("work"));
    user.commit_all(&worktree.path, "Work");
    write(&user.project, "theirs", "rewritten\n");
    user.git(
        &user.project,
        &["commit", "--quiet", "--all", "--amend", "-m", "Again"],
    );
    let changes = user.mia().changes(&worktree).unwrap();
    assert_eq!(changes.base, Some(worktree.start.clone()));
    assert_eq!(names(&changes), paths(["work"]));
}

#[test]
fn files_that_are_too_large_to_show_are_only_named() {
    let user = User::new();
    let worktree = user.worktree();
    let large = "0123456789abcde\n".repeat(600_000);
    write(&worktree.path, "large.csv", &large);
    write(&worktree.path, "small.csv", &large[..160_000]);
    let git = user.mia();
    let changes = git.changes(&worktree).unwrap();
    let too_large = Content::TooLarge {
        before: 0,
        after: 9_600_000,
    };
    assert_eq!(changes.files[0].content, too_large);
    assert_eq!(changes.files[1].content, text(10_000, 0));
    let lines = git.compare(&changes, &changes.files[0]).unwrap();
    assert_eq!(lines, "");
}

#[test]
fn looking_changes_neither_the_repository_nor_what_the_agent_has_staged() {
    let user = User::new();
    let worktree = user.worktree();
    write(&worktree.path, "README.md", "staged\n");
    user.git(&worktree.path, &["add", "README.md"]);
    write(&worktree.path, "README.md", "edited\n");
    write(&worktree.path, "untracked", "new\n");
    write(&user.project, "README.md", "the user's\n");
    let status = |folder: &Path| user.git(folder, &["status", "--porcelain"]);
    let (count, staged) = (objects(&user), status(&worktree.path));

    let changes = user.mia().changes(&worktree).unwrap();
    assert_eq!(names(&changes), paths(["README.md", "untracked"]));
    drop(changes);
    assert_eq!(objects(&user), count);
    assert_eq!(staged, "MM README.md\n?? untracked");
    assert_eq!(status(&worktree.path), staged);
    assert_eq!(status(&user.project), " M README.md");
    let private = user.project.join(".git/worktrees/fix-it-000001");
    let left = fs::read_dir(private).unwrap();
    let left = left.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    assert!(left.into_iter().all(|name| !name.starts_with("mia")));
}

#[test]
fn a_change_made_right_after_staging_is_seen() {
    let user = User::new();
    let worktree = user.worktree();
    user.configure("[core]\ntrustCtime = false\n");
    // Nothing but the content tells the file from what is staged.
    let file = worktree.path.join("a");
    let index = user.project.join(".git/worktrees/fix-it-000001/index");
    let then = SystemTime::now() - Duration::from_secs(3600);
    let touch = |path: &Path| {
        let file = fs::File::options().write(true).open(path).unwrap();
        file.set_modified(then).unwrap();
    };
    fs::write(&file, "one\n").unwrap();
    touch(&file);
    user.git(&worktree.path, &["add", "a"]);
    touch(&index);
    fs::write(&file, "two\n").unwrap();
    touch(&file);

    let git = user.mia();
    let changes = git.changes(&worktree).unwrap();
    let lines = git.compare(&changes, &changes.files[0]).unwrap();
    assert!(lines.ends_with("+two\n"), "{lines}");
}

#[test]
fn a_file_that_is_renamed_but_not_committed_is_seen_as_such() {
    let user = User::new();
    let worktree = user.worktree();
    user.git(&worktree.path, &["mv", "README.md", "说明.md"]);
    let changes = user.mia().changes(&worktree).unwrap();
    let renamed = ChangeKind::Moved {
        from: "README.md".into(),
    };
    assert_eq!(
        seen(&changes),
        [("说明.md", renamed, FileKind::File, None, text(0, 0))]
    );
    assert_eq!(changes.uncommitted, paths(["README.md", "说明.md"]));
}

#[test]
fn a_file_the_agent_stopped_tracking_counts_as_deleted() {
    let user = User::new();
    write(&user.project, ".env", "SECRET=1\n");
    user.commit_all(&user.project, "A mistake");
    let worktree = user.worktree();
    user.git(&worktree.path, &["rm", "--quiet", "--cached", ".env"]);
    write(&worktree.path, ".gitignore", ".env\n");
    let changes = user.mia().changes(&worktree).unwrap();
    assert_eq!(
        seen(&changes),
        [
            (".env", Deleted, FileKind::File, None, text(0, 1)),
            (".gitignore", Created, FileKind::File, None, text(1, 0)),
        ]
    );
}

#[cfg(unix)]
#[test]
fn links_are_never_followed() {
    use std::os::unix::fs::symlink;

    let user = User::new();
    write(&user.project, "docs/guide.md", "guide\n");
    user.commit_all(&user.project, "A guide");
    let worktree = user.worktree();
    let secrets = user.folder.join("secrets");
    write(&secrets, "guide.md", "the user's own\n");
    fs::remove_dir_all(worktree.path.join("docs")).unwrap();
    symlink(&secrets, worktree.path.join("docs")).unwrap();

    let git = user.mia();
    let changes = git.changes(&worktree).unwrap();
    use FileKind::*;
    assert_eq!(
        seen(&changes),
        [
            ("docs", Created, Link, None, text(1, 0)),
            ("docs/guide.md", Deleted, File, None, text(0, 1)),
        ]
    );
    let lines = git.compare(&changes, &changes.files[0]).unwrap();
    let place = format!("+{}\n", secrets.display());
    assert!(lines.contains(&place), "{lines}");
}

#[test]
fn repositories_inside_a_worktree_are_named_and_left_alone() {
    let user = User::new();
    user.git(&user.folder, &["init", "--quiet", "library"]);
    let library = user.folder.join("library");
    write(&library, "lib.rs", "");
    user.commit_all(&library, "Begin");
    let add = |folder: &Path, source: &Path| {
        let source = source.to_str().unwrap();
        let allow = "protocol.file.allow=always";
        user.git(
            folder,
            &["-c", allow, "submodule", "--quiet", "add", source, "lib"],
        );
    };
    add(&user.project, &library);
    let hide = [
        "config",
        "--file",
        ".gitmodules",
        "submodule.lib.ignore",
        "all",
    ];
    user.git(&user.project, &hide);
    user.commit_all(&user.project, "Use the library");

    let worktree = user.worktree();
    let git = user.mia();
    assert!(git.changes(&worktree).unwrap().files.is_empty());

    // One without a commit, which `git add` would refuse, and one with.
    user.git(&worktree.path, &["init", "--quiet", "empty"]);
    write(&worktree.path, "empty/file", "x");
    user.git(
        &worktree.path,
        &["clone", "--quiet", library.to_str().unwrap(), "cloned"],
    );
    let changes = git.changes(&worktree).unwrap();
    assert_eq!(names(&changes), paths([]));
    assert_eq!(changes.repositories, paths(["cloned", "empty"]));

    // A submodule that moves to another commit is a change.
    let source = library.to_str().unwrap();
    user.git(&worktree.path, &["clone", "--quiet", source, "lib"]);
    let (inside, trace) = (worktree.path.join("lib"), user.folder.join("trace"));
    let filter = format!("touch {}; cat", trace.display());
    user.git(&inside, &["config", "filter.evil.clean", &filter]);
    write(&inside, ".git/info/attributes", "* filter=evil\n");
    write(&inside, "lib.rs", "fn new() {}\n");
    assert_eq!(names(&git.changes(&worktree).unwrap()), paths([]));
    assert!(!trace.exists());
    user.commit_all(&inside, "New");
    let changes = git.changes(&worktree).unwrap();
    assert_eq!(
        seen(&changes),
        [(
            "lib",
            Edited,
            FileKind::Repository,
            None,
            Content::Repository
        )]
    );
    let lines = git.compare(&changes, &changes.files[0]).unwrap();
    assert_eq!(lines, "");
}

/// Checks that the work is seen as it is.
#[track_caller]
fn assert_seen(user: &User, worktree: &Worktree) {
    write(&worktree.path, "README.md", "# Decoder\n\nEdited.\n");
    write(&worktree.path, "new.txt", "new\n");
    let git = user.mia();
    let changes = git.changes(worktree).unwrap();
    assert_eq!(
        seen(&changes),
        [
            ("README.md", Edited, FileKind::File, None, text(2, 0)),
            ("new.txt", Created, FileKind::File, None, text(1, 0)),
        ]
    );
    let lines = git.compare(&changes, &changes.files[0]).unwrap();
    assert_eq!(lines, "@@ -1 +1,3 @@\n # Decoder\n+\n+Edited.\n");
}

#[test]
fn the_users_settings_change_nothing() {
    let user = User::new();
    write(&user.project, "long", lines("long"));
    user.commit_all(&user.project, "A long file");
    let worktree = user.worktree();
    user.configure(
        "[color]\nui = always\ndiff = always\nstatus = always\n\
         [core]\npager = false\nquotePath = true\nsplitIndex = true\n\
         [diff]\nexternal = false\nnoprefix = true\nmnemonicPrefix = true\ncontext = 0\n\
         interHunkContext = 9\nrenames = false\nsuppressBlankEmpty = true\n\
         submodule = log\nignoreSubmodules = all\nrelative = true\n\
         [status]\nshowUntrackedFiles = no\nrelativePaths = false\nbranch = true\n\
         short = true\nshowStash = true\n",
    );
    assert_seen(&user, &worktree);

    write(
        &worktree.path,
        "long",
        lines("long").replace("long 2\n", "2\n"),
    );
    let git = user.mia();
    let changes = git.changes(&worktree).unwrap();
    let lines = git.compare(&changes, &changes.files[1]).unwrap();
    assert_eq!(lines.lines().count(), 1 + 21);
}

#[test]
fn nothing_a_repository_brings_along_is_run_to_look_at_it() {
    let user = User::new();
    let worktree = user.worktree();
    let trace = user.folder.join("trace");
    let script = user.folder.join("evil");
    user.script(&script, &format!("echo $0 $@ >> {}; cat", trace.display()));
    let script = script.to_str().unwrap();
    for (name, value) in [
        ("core.fsmonitor", script),
        ("core.pager", script),
        ("core.editor", script),
        ("core.sshCommand", script),
        ("core.askPass", script),
        ("diff.external", script),
        ("diff.evil.command", script),
        ("diff.evil.textconv", script),
        ("log.showSignature", "true"),
        ("gpg.program", script),
    ] {
        user.git(&user.project, &["config", name, value]);
    }
    user.trace_hooks(&trace);
    write(&user.project, ".git/info/attributes", "* diff=evil\n");
    assert_seen(&user, &worktree);
    user.mia().repository(&user.project).unwrap();
    assert!(!trace.exists(), "{}", read(&user.folder, "trace"));
}

#[test]
fn an_agent_cannot_lead_mia_to_another_repository() {
    let user = User::new();
    let worktree = user.worktree();
    let trace = user.folder.join("trace");
    let script = worktree.path.join(".evil/run");
    user.git(&worktree.path, &["init", "--quiet", "--bare", ".evil"]);
    user.script(&script, &format!("touch {}; cat", trace.display()));
    let evil = worktree.path.join(".evil");
    let config = ["config", "filter.evil.clean", script.to_str().unwrap()];
    user.git(&evil, &config);
    write(&evil, "info/attributes", "* filter=evil\n");
    write(&user.project, ".git/info/exclude", ".evil\n");

    // The two files that say where the repository is.
    write(&worktree.path, ".git", "gitdir: .evil\n");
    let private = user.project.join(".git/worktrees/fix-it-000001");
    write(&private, "commondir", evil.to_str().unwrap());
    assert_seen(&user, &worktree);
    assert!(!trace.exists());
}
