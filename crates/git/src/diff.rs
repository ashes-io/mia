use std::path::PathBuf;

use mia_domain::{ChangedFile, CommitId, Content, Worktree};

use crate::{Error, Git, Look, changes::without_large_files, git::Place};

/// More lines than any file has that is small enough to be compared.
const ALL: &str = "--unified=99999999";

/// How many files are in a patch at most, and how many messages are shown.
const FILES: usize = 200;
const MESSAGES: &str = "--max-count=20";

impl Git {
    /// All lines of one of the files in `look`, before and after, as the one hunk of a unified
    /// diff, from its `@@` on. Bytes that are not UTF-8 are replaced by `\u{fffd}`. Empty unless
    /// lines have changed.
    pub fn compare(&self, look: &Look, file: &ChangedFile) -> Result<String, Error> {
        if !matches!(file.content, Content::Text { added, removed } if added + removed > 0) {
            return Ok(String::new());
        }
        let whole = |name: &str, mark: char| {
            let call = self.call_about(&look.contents, "cat-file");
            Ok(whole(&text_of(&call.args(["blob", name]).output()?), mark))
        };
        match (&file.before, &file.after) {
            (Some(before), None) => whole(before, '-'),
            (None, Some(after)) => whole(after, '+'),
            (Some(before), Some(after)) => {
                // Two contents and no paths: then nothing else can get into the answer.
                let call = without_large_files(self.call_about(&look.contents, "diff"));
                let call = call.args([
                    "--no-color",
                    "--no-ext-diff",
                    "--no-textconv",
                    "--text",
                    "--inter-hunk-context=0",
                    ALL,
                    before,
                    after,
                ]);
                let mut diff = text_of(&call.output()?);
                // What comes before is about the files as such.
                let start = diff.find("\n@@ ").map_or(diff.len(), |start| start + 1);
                diff.drain(..start);
                Ok(diff)
            }
            (None, None) => Ok(String::new()),
        }
    }

    /// What has changed since a commit in some of the files, for a model to read. If they are
    /// very many, some are missing.
    pub fn patch(&self, look: &Look, since: &CommitId, files: &[PathBuf]) -> Result<String, Error> {
        let call = self.call_about(&look.contents, "diff-tree");
        let call = without_large_files(call)
            .env("GIT_LITERAL_PATHSPECS", "1")
            .args(["-r", "-p", "--no-color", "--no-ext-diff", "--no-textconv"])
            .args([&since.0, &look.snapshot.tree, "--"])
            .args(files.iter().take(FILES));
        Ok(text_of(&call.output()?))
    }

    /// The messages of the last commits that `commit` has and `without` does not, the newest
    /// first.
    pub fn messages(
        &self,
        worktree: &Worktree,
        commit: &CommitId,
        without: Option<&CommitId>,
    ) -> Result<String, Error> {
        let call = self.call(Place::Repository(&worktree.repository), "log");
        let call = call
            .args(["--no-show-signature", "--format=%B", MESSAGES, &commit.0])
            .args(without.map(|commit| format!("^{commit}")));
        Ok(text_of(&call.output()?))
    }
}

/// A file that is new or deleted, as a hunk.
fn whole(content: &str, mark: char) -> String {
    let lines = content.split_inclusive('\n');
    let count = lines.clone().count();
    let mut hunk = match mark {
        '-' => format!("@@ -1,{count} +0,0 @@\n"),
        _ => format!("@@ -0,0 +1,{count} @@\n"),
    };
    for line in lines {
        hunk.push(mark);
        hunk.push_str(line);
    }
    if !hunk.ends_with('\n') {
        hunk.push_str("\n\\ No newline at end of file\n");
    }
    hunk
}

fn text_of(line: &[u8]) -> String {
    String::from_utf8_lossy(line).into_owned()
}
