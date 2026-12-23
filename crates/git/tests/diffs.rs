//! The lines of one changed file, as a person reads them.

mod common;

use std::fs;

use common::{User, write};
use mia_git::{Hunk, Side};

/// The diff of the file `name` whose content changes from `before` to `after`, one string for
/// each line: number before, number after, text. `⏎` marks a missing line end.
fn diff(before: Option<&[u8]>, after: Option<&[u8]>) -> Vec<Vec<String>> {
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
    let changes = git.changes(&worktree).unwrap();
    assert_eq!(changes.files.len(), 1);
    git.diff(&changes, &changes.files[0])
        .unwrap()
        .iter()
        .map(shown)
        .collect()
}

fn shown(hunk: &Hunk) -> Vec<String> {
    let lines = hunk.lines.iter().map(|line| {
        let place = match line.side {
            Side::Both { before, after } => format!("{before} {after}"),
            Side::Before(before) => format!("{before} -"),
            Side::After(after) => format!("- {after}"),
        };
        let end = if line.ended { "" } else { "⏎" };
        format!("{place} |{}{end}", line.text)
    });
    lines.collect()
}

#[test]
fn a_change_is_shown_with_three_lines_around_it() {
    let before: Vec<_> = (1..=30).map(|n| format!("line {n}\n")).collect();
    let mut after = before.clone();
    after[9] = "ten\n10\n".into();
    after.remove(28);
    let hunks = diff(
        Some(before.concat().as_bytes()),
        Some(after.concat().as_bytes()),
    );
    assert_eq!(
        hunks,
        [
            vec![
                "7 7 |line 7",
                "8 8 |line 8",
                "9 9 |line 9",
                "10 - |line 10",
                "- 10 |ten",
                "- 11 |10",
                "11 12 |line 11",
                "12 13 |line 12",
                "13 14 |line 13",
            ],
            vec![
                "26 27 |line 26",
                "27 28 |line 27",
                "28 29 |line 28",
                "29 - |line 29",
                "30 30 |line 30",
            ],
        ]
    );
}

#[test]
fn new_and_deleted_files_are_shown_whole() {
    let content = Some("一\n\n三".as_bytes());
    assert_eq!(diff(None, content), [["- 1 |一", "- 2 |", "- 3 |三⏎"]]);
    assert_eq!(diff(content, None), [["1 - |一", "2 - |", "3 - |三⏎"]]);
    assert_eq!(diff(None, Some(b"")), [[""; 0]; 0]);
}

#[test]
fn a_missing_line_end_is_shown_on_the_side_that_lacks_it() {
    assert_eq!(
        diff(Some(b"a\nb"), Some(b"a\nb\n")),
        [["1 1 |a", "2 - |b⏎", "- 2 |b"]]
    );
    assert_eq!(
        diff(Some(b"a\nb"), Some(b"a\nc")),
        [["1 1 |a", "2 - |b⏎", "- 2 |c⏎"]]
    );
    assert_eq!(
        diff(Some(b"a\nb"), Some(b"x\nb")),
        [["1 - |a", "- 1 |x", "2 2 |b⏎"]]
    );
}

#[test]
fn lines_that_look_like_a_diff_are_content() {
    let before = b"--- a/x\n@@ -1 +1 @@\n\\ No newline at end of file\n";
    let after = b"+++ b/x\n@@ -1 +1 @@\ndiff --git a/x b/x\n";
    assert_eq!(
        diff(Some(before), Some(after)),
        [[
            "1 - |--- a/x",
            "- 1 |+++ b/x",
            "2 2 |@@ -1 +1 @@",
            "3 - |\\ No newline at end of file",
            "- 3 |diff --git a/x b/x",
        ]]
    );
}

#[test]
fn text_in_another_encoding_is_shown_as_far_as_possible() {
    // "Test" in GBK, and a line end of Windows.
    assert_eq!(
        diff(Some(b"\xb2\xe2\xca\xd4\n"), Some(b"x\r\n")),
        [["1 - |\u{fffd}\u{fffd}\u{fffd}\u{fffd}", "- 1 |x\r"]]
    );
}

#[test]
fn a_file_that_makes_way_for_a_folder_shows_only_its_own_lines() {
    let user = User::new();
    let worktree = user.worktree();
    fs::remove_file(worktree.path.join("README.md")).unwrap();
    write(&worktree.path, "README.md/a", "inside\n");
    let git = user.mia();
    let changes = git.changes(&worktree).unwrap();
    let diffs: Vec<_> = changes
        .files
        .iter()
        .map(|file| shown(&git.diff(&changes, file).unwrap()[0]))
        .collect();
    assert_eq!(diffs, [["1 - |# Decoder"], ["- 1 |inside"]]);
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
    let changes = git.changes(&worktree).unwrap();
    assert_eq!(changes.files.len(), 2_001);
    // Even numbers stay, up to 99,998. All else goes or comes.
    assert_eq!(changes.count(), (50_000 + 2_000, 50_000));
    let numbers = changes.files.last().unwrap();
    let hunks = git.diff(&changes, numbers).unwrap();
    let lines: usize = hunks.iter().map(|hunk| hunk.lines.len()).sum();
    assert_eq!(lines, 150_000);
}
