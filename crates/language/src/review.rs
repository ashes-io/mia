//! How the user's review of changes is told, in the window and to whoever has made them.

use std::path::PathBuf;

use mia_domain::{
    ChangeKind, ChangedFile, Checks, Content, FileKind, FileNote, Loss, PullRequest,
    PullRequestState, Reviewed, Standing, Worktree,
    review_notes::{Comment, Line},
};

use crate::{Language, joined};

/// So many lines are repeated in a message at most. The rest is where the message says.
const QUOTED: usize = 12;

/// All comments in one message, which can be understood without mia's window.
pub fn message(comments: &[Comment], l: Language) -> String {
    let mut message = String::from(l.please_see_to_these());
    for comment in comments {
        message += "\n\n";
        message += &describe_comment(comment, l);
    }
    message
}

/// Each comment paired with the file it is on, so that a mission can hand each file back to
/// whoever built that part.
pub fn notes(comments: &[Comment], l: Language) -> Vec<FileNote> {
    comments
        .iter()
        .map(|comment| FileNote {
            file: comment.path.clone().into(),
            text: describe_comment(comment, l),
        })
        .collect()
}

fn describe_comment(comment: &Comment, l: Language) -> String {
    let mut out = l.place(comment);
    out += "\n\n";
    for line in comment.lines.lines().take(QUOTED) {
        out += &format!("> {line}\n");
    }
    if comment.lines.lines().count() > QUOTED {
        out += "> …\n";
    }
    out += "\n";
    out += &comment.text;
    out
}

/// Rounded, as people say it.
pub fn size(bytes: u64) -> String {
    let (mut size, mut unit) = (bytes as f64, "B");
    for larger in ["KB", "MB", "GB"] {
        if size < 1000. {
            break;
        }
        (size, unit) = (size / 1000., larger);
    }
    match unit {
        "B" => format!("{bytes} B"),
        _ => format!("{size:.1} {unit}"),
    }
}

impl Language {
    /// Where the lines of a comment are.
    fn place(self, comment: &Comment) -> String {
        let Comment { path, from, to, .. } = comment;
        let line = |line: Line| match (line.is_old, line.number.to_string()) {
            (true, number) => self.line_before_the_change(&number),
            (false, number) => self.line_of_a_file(&number),
        };
        match from == to {
            true => self.place_of_a_comment(&line(*from), path),
            false => self.place_of_a_long_comment(&line(*from), path, &line(*to)),
        }
    }

    /// What happened to a file apart from an ordinary change.
    pub fn change(self, kind: &ChangeKind) -> Option<String> {
        Some(match kind {
            ChangeKind::Edited => return None,
            ChangeKind::Created => self.file_is_new().into(),
            ChangeKind::Deleted => self.file_is_deleted().into(),
            ChangeKind::Moved { from } => self.file_is_moved(from),
        })
    }

    /// A changed file as it is read out: `what` happened to it, and how many lines have changed.
    pub fn changed_file(
        self,
        path: &str,
        what: Option<&str>,
        added: usize,
        removed: usize,
    ) -> String {
        match what {
            None => self.lines_of_file(added, path, removed),
            Some(what) => self.lines_of_file_and_more(added, path, removed, what),
        }
    }

    /// A file in the tree as it is read out: also whether the user has seen it.
    pub fn reviewed_file(self, file: &ChangedFile, is_seen: bool, comments: usize) -> String {
        let what = self.change(&file.kind);
        let words = match file.content {
            Content::Text { added, removed } => {
                self.changed_file(&file.name(), what.as_deref(), added, removed)
            }
            _ => [Some(file.name()), what]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(self.between_clauses()),
        };
        let words = match comments > 0 {
            true => self.file_with_comments(comments, &words),
            false => words,
        };
        match is_seen {
            true => self.file_that_is_seen(&words),
            false => words,
        }
    }

    /// Whether the changes fit into the branch they are for, or what they are if they are for none.
    pub fn where_it_stands(
        self,
        standing: &Standing,
        worktree: Option<&Worktree>,
        project: Option<String>,
    ) -> Option<String> {
        let target = worktree.map(|it| it.target.as_deref().unwrap_or_default());
        Some(match standing {
            Standing::Nothing => self.nothing_new_for(target?),
            Standing::Contained => self.target_has_all_of_it(target?),
            Standing::Clean {
                target_has_moved: false,
            } => self.fits_into(target?),
            Standing::Clean {
                target_has_moved: true,
            } => self.still_fits_into(target?),
            Standing::Conflicts(files) => self.conflicts_with(&self.files(files), target?),
            Standing::NoTarget => self.target_is_missing().into(),
            Standing::InPlace { branch } => {
                let place = joined([project, branch.clone()].into_iter().flatten());
                self.everything_not_committed_in(&place)
            }
        })
    }

    /// Why there are no lines to see although the file has changed.
    pub fn no_lines(self, file: &ChangedFile) -> String {
        let sizes = |before: u64, after: u64| match file.kind {
            ChangeKind::Created => size(after),
            ChangeKind::Deleted => size(before),
            _ => format!("{} \u{2192} {}", size(before), size(after)),
        };
        match (file.content, &file.kind) {
            (Content::Binary { before, after }, _) => self.is_not_text(&sizes(before, after)),
            (Content::TooLarge { before, after }, _) => {
                self.too_large_to_be_shown(&sizes(before, after))
            }
            (Content::Repository, _) => self.submodule_is_at_another_commit().into(),
            (Content::Text { .. }, ChangeKind::Created | ChangeKind::Deleted) => {
                self.the_file_is_empty().into()
            }
            (Content::Text { .. }, _) => match file.file {
                FileKind::Executable if file.was.is_some() => self.file_can_be_run_now(),
                _ if file.was == Some(FileKind::Executable) => self.file_can_no_longer_be_run(),
                _ => self.lines_are_the_same(),
            }
            .into(),
        }
    }

    /// What the worker is told about conflicts.
    pub fn resolve_conflicts(self, target: &str, files: &[PathBuf]) -> String {
        let files: Vec<_> = files
            .iter()
            .map(|it| format!("- `{}`", it.display()))
            .collect();
        self.please_resolve_conflicts(&files.join("\n"), target)
    }

    /// What nobody can bring back once the changes are discarded.
    pub fn what_is_lost(self, loss: &Loss) -> String {
        let (files, commits) = (loss.files.len(), loss.commits.len());
        let repositories = loss.repositories.len();
        let lost = [
            (files > 0).then(|| self.files_without_a_commit(files)),
            (commits > 0).then(|| self.commits_only_here(commits)),
            (repositories > 0).then(|| self.folders_with_a_repository(repositories)),
        ];
        let lost: Vec<_> = lost.into_iter().flatten().collect();
        match lost.is_empty() {
            true => self.nothing_is_lost().into(),
            false => self.lost_for_good(&self.row(&lost)),
        }
    }

    /// How a pull request is doing.
    pub fn state_of_pull_request(self, it: &PullRequest) -> String {
        let state = match it.state {
            PullRequestState::Draft => self.pull_request_is_a_draft(),
            PullRequestState::Open => self.pull_request_is_open(),
            PullRequestState::Merged => self.was_merged(),
            PullRequestState::Closed => self.pull_request_is_closed(),
        };
        let checks = match &it.checks {
            Checks::None => None,
            Checks::Running => Some(self.checks_running().to_owned()),
            Checks::Passing => Some(self.checks_have_passed().to_owned()),
            Checks::Failing(names) => Some(self.checks_failed(&self.row(names))),
        };
        let review = match it.review {
            Reviewed::NotAsked => None,
            Reviewed::Wanted => Some(self.waits_for_a_review()),
            Reviewed::Approved => Some(self.changes_are_approved()),
            Reviewed::ChangesRequested => Some(self.changes_requested()),
        };
        let state = self.pull_request_is(&it.number.to_string(), state);
        let parts = [Some(state), checks, review.map(str::to_owned)];
        joined(parts.into_iter().flatten())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_names_the_place_and_repeats_the_lines_of_each_comment() {
        let line = |is_old, number| Line { is_old, number };
        let comment = |from, to, lines: &str, text: &str| Comment {
            file: "\"a.rs\"".into(),
            path: "a.rs".into(),
            from,
            to,
            lines: lines.into(),
            text: text.into(),
        };
        let long = "x\n".repeat(13);
        let comments = [
            comment(line(false, 3), line(false, 3), "let a = 1;\n", "Why 1?"),
            comment(line(true, 4), line(false, 17), &long, "Shorter, please."),
        ];
        let expected = format!(
            "I have looked at your changes. Please see to this:\n\n\
             `a.rs`, line 3:\n\n> let a = 1;\n\nWhy 1?\n\n\
             `a.rs`, from line 4 (before the change) to line 17:\n\n{}> …\n\nShorter, please.",
            "> x\n".repeat(12)
        );
        assert_eq!(message(&comments, Language::EN), expected);
    }

    #[test]
    fn sizes_are_rounded() {
        let sizes = [0, 999, 1000, 1_234_567].map(size);
        assert_eq!(sizes, ["0 B", "999 B", "1.0 KB", "1.2 MB"]);
    }
}
