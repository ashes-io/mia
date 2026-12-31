//! What is not committed in the project's own folder.

mod common;

use std::{fs, path::Path};

use common::{User, paths, project, write};
use mia_domain::{ChangeKind, ChangedFile, Content};
use mia_git::Look;

use ChangeKind::{Created, Deleted, Edited};

fn look(user: &User, folder: &Path) -> Look {
    let (look, branch) = user.mia().uncommitted(&project(folder)).unwrap();
    let on = user.git(folder, &["branch", "--show-current"]);
    assert_eq!(branch, Some(on));
    look
}

fn seen(files: &[ChangedFile]) -> Vec<(&str, ChangeKind, Content)> {
    let seen = files.iter().map(|file| {
        let path = file.path.to_str().unwrap();
        (path, file.kind.clone(), file.content)
    });
    seen.collect()
}

fn text(added: usize, removed: usize) -> Content {
    Content::Text { added, removed }
}

/// Everything in git's own folder, with the index as it is.
fn inside_git(user: &User) -> (Vec<u8>, String) {
    let git = user.project.join(".git");
    let index = fs::read(git.join("index")).unwrap();
    let mut names: Vec<_> = fs::read_dir(git)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    names.sort();
    let objects = user.git(&user.project, &["count-objects"]);
    (index, format!("{names:?} {objects}"))
}

#[test]
fn what_is_not_committed_is_seen_and_nothing_of_the_users_changes() {
    let user = User::new();
    write(&user.project, "old.rs", "one\n");
    user.commit_all(&user.project, "More files");
    let clean = look(&user, &user.project);
    assert!(clean.files.is_empty() && clean.uncommitted.is_empty());

    write(&user.project, "README.md", "# Decoder\nStaged.\n");
    user.git(&user.project, &["add", "README.md"]);
    write(&user.project, "README.md", "# Decoder\nStaged.\nAnd not.\n");
    write(&user.project, "src/new.rs", "a\nb\n");
    fs::remove_file(user.project.join("old.rs")).unwrap();
    let before = inside_git(&user);

    let look = look(&user, &user.project);
    assert_eq!(
        seen(&look.files),
        [
            ("README.md", Edited, text(2, 0)),
            ("old.rs", Deleted, text(0, 1)),
            ("src/new.rs", Created, text(2, 0)),
        ]
    );
    assert_eq!(
        look.uncommitted,
        paths(["README.md", "old.rs", "src/new.rs"])
    );
    let lines = user.mia().compare(&look, &look.files[2]).unwrap();
    assert!(lines.ends_with("+a\n+b\n"), "{lines}");
    assert_eq!(inside_git(&user), before);
}

#[test]
fn a_folder_within_a_repository_or_in_a_worktree_of_the_users_is_looked_at_as_a_whole() {
    let user = User::new();
    write(&user.project, "apps/shop/cart.rs", "one\n");
    user.commit_all(&user.project, "An app");
    let other = user.folder.join("other");
    let path = other.to_str().unwrap();
    user.git(&user.project, &["worktree", "add", "--quiet", path]);
    write(&user.project, "README.md", "# Mine\n");

    for (top, files) in [
        (&user.project, &["README.md", "apps/shop/cart.rs"][..]),
        (&other, &["apps/shop/cart.rs"]),
    ] {
        write(top, "apps/shop/cart.rs", "two\n");
        let look = look(&user, &top.join("apps/shop"));
        let names = look.files.iter().map(|file| file.path.to_str().unwrap());
        assert_eq!(names.collect::<Vec<_>>(), files);
    }
}

#[test]
fn everything_is_new_before_the_first_commit() {
    let user = User::without_project();
    user.git(&user.folder, &["init", "--quiet", "decoder"]);
    assert!(look(&user, &user.project).files.is_empty());

    write(&user.project, "main.rs", "fn main() {}\n");
    let look = look(&user, &user.project);
    assert_eq!(seen(&look.files), [("main.rs", Created, text(1, 0))]);
    assert_eq!(look.base, None);
}

#[test]
fn a_large_new_file_is_named_and_not_read() {
    let user = User::new();
    let size = 3 << 30;
    let dump = fs::File::create(user.project.join("dump.bin")).unwrap();
    // It takes no room on the disk, and would take long to read.
    dump.set_len(size).unwrap();
    write(&user.project, "a.rs", "a\n");
    write(&user.project, "z.rs", "z\n");

    let look = look(&user, &user.project);
    let too_large = Content::TooLarge {
        before: 0,
        after: size,
    };
    assert_eq!(
        seen(&look.files),
        [
            ("a.rs", Created, text(1, 0)),
            ("dump.bin", Created, too_large),
            ("z.rs", Created, text(1, 0)),
        ]
    );
}
