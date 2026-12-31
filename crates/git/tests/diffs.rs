//! The lines of one changed file, as a person reads them.

mod common;

use std::fs;

use common::{User, paths, write};

/// How the file `name` compares whose content changes from `before` to `after`.
fn compare(before: Option<&[u8]>, after: Option<&[u8]>) -> String {
    let user = User::new();
    if let Some(before) = before {
        write(&user.project, "name", before);
        user.commit_all(&user.project, "Before");
    }
    let worktree = user.worktree();
    match after {
        Some(after) => write(&worktree.path, "name", after),
        None => fs::remove_file(worktree.path.join("name")).unwrap(),
    }
    let git = user.mia();
    let look = git.changes(&worktree).unwrap();
    assert_eq!(look.files.len(), 1);
    git.compare(&look, &look.files[0]).unwrap()
}

#[test]
fn a_changed_file_is_shown_with_all_of_its_lines() {
    let before: Vec<_> = (1..=30).map(|n| format!("line {n}\n")).collect();
    let mut after = before.clone();
    after[9] = "ten\n10\n".into();
    after.remove(28);
    let hunk = compare(
        Some(before.concat().as_bytes()),
        Some(after.concat().as_bytes()),
    );
    let lines: Vec<_> = hunk.lines().collect();
    assert_eq!(lines.len(), 33);
    assert_eq!(lines[..2], ["@@ -1,30 +1,30 @@", " line 1"]);
    let changed = [" line 9", "-line 10", "+ten", "+10", " line 11"];
    assert_eq!(lines[9..14], changed);
    assert_eq!(lines[30..], [" line 28", "-line 29", " line 30"]);
}

#[test]
fn new_and_deleted_files_are_shown_whole() {
    let content = Some("一\n\n三".as_bytes());
    let end = "\n\\ No newline at end of file\n";
    let new = format!("@@ -0,0 +1,3 @@\n+一\n+\n+三{end}");
    assert_eq!(compare(None, content), new);
    let deleted = format!("@@ -1,3 +0,0 @@\n-一\n-\n-三{end}");
    assert_eq!(compare(content, None), deleted);
    assert_eq!(compare(None, Some(b"")), "");
}

#[test]
fn lines_that_look_like_a_diff_are_content() {
    let before = b"--- a/x\n@@ -1 +1 @@\n";
    let after = b"+++ b/x\n@@ -1 +1 @@\n";
    assert_eq!(
        compare(Some(before), Some(after)),
        "@@ -1,2 +1,2 @@\n---- a/x\n++++ b/x\n @@ -1 +1 @@\n"
    );
}

#[test]
fn text_in_another_encoding_is_shown_as_far_as_possible() {
    // "Test" in GBK, and a line end of Windows.
    assert_eq!(
        compare(Some(b"\xb2\xe2\xca\xd4\n"), Some(b"x\r\n")),
        "@@ -1 +1 @@\n-\u{fffd}\u{fffd}\u{fffd}\u{fffd}\n+x\r\n"
    );
}

#[test]
fn a_file_that_makes_way_for_a_folder_shows_only_its_own_lines() {
    let user = User::new();
    let worktree = user.worktree();
    fs::remove_file(worktree.path.join("README.md")).unwrap();
    write(&worktree.path, "README.md/a", "inside\n");
    let git = user.mia();
    let look = git.changes(&worktree).unwrap();
    let files = look.files.iter();
    let compared: Vec<_> = files
        .map(|file| git.compare(&look, file).unwrap())
        .collect();
    let expected = [
        "@@ -1,1 +0,0 @@\n-# Decoder\n",
        "@@ -0,0 +1,1 @@\n+inside\n",
    ];
    assert_eq!(compared, expected);
}

#[test]
fn a_patch_and_the_messages_say_in_words_what_has_changed() {
    let user = User::new();
    let worktree = user.worktree();
    write(&worktree.path, "*", "one\n");
    let commit = user.commit_all(&worktree.path, "Add a star\n\nIt shines.");
    write(&worktree.path, "*", "two\n");
    write(&worktree.path, "b", "new\n");
    let git = user.mia();
    let look = git.changes(&worktree).unwrap();

    let patch = git.patch(&look, &commit, &paths(["*"])).unwrap();
    assert!(patch.ends_with("@@ -1 +1 @@\n-one\n+two\n"), "{patch}");
    let all = [look.files[0].path.clone(), look.files[1].path.clone()];
    let patch = git.patch(&look, &worktree.start, &all).unwrap();
    assert!(
        patch.contains("+two\n") && patch.contains("+new\n"),
        "{patch}"
    );
    assert!(!patch.contains("one"), "{patch}");

    let messages = |without| git.messages(&worktree, &commit, without).unwrap();
    assert_eq!(messages(None).trim(), "Add a star\n\nIt shines.\n\nBegin");
    assert_eq!(
        messages(Some(&worktree.start)).trim(),
        "Add a star\n\nIt shines."
    );
}

#[test]
fn a_very_large_change_is_complete() {
    let user = User::new();
    let line = |n: usize| format!("{n}\n");
    let before: String = (0..100_000).map(line).collect();
    write(&user.project, "numbers", before);
    user.commit_all(&user.project, "Numbers");
    let worktree = user.worktree();
    let after: String = (0..100_000).map(|n| line(2 * n)).collect();
    write(&worktree.path, "numbers", after);
    for n in 0..2_000 {
        write(&worktree.path, format!("many/{n}"), line(n));
    }

    let git = user.mia();
    let look = git.changes(&worktree).unwrap();
    // Even numbers stay, up to 99,998. All else goes or comes.
    let extent = look.extent();
    assert_eq!(extent.files, 2_001);
    assert_eq!((extent.added, extent.removed), (50_000 + 2_000, 50_000));
    let numbers = look.files.last().unwrap();
    let hunk = git.compare(&look, numbers).unwrap();
    assert_eq!(hunk.lines().count(), 1 + 150_000);
}
