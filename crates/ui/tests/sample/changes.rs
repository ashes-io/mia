//! What the worker on the stream decoder has changed.

use std::{collections::HashMap, path::PathBuf, sync::Arc};

use mia_domain::*;
use mia_ui::Language;

use super::{Either as _, ago};

/// The worktree of a worker, and the changes it has left there for the user to decide on.
pub fn leave(worker: &mut Session, extent: Extent) {
    worker.verdict = Some(Verdict::Succeeded);
    worker.worktree = Some(Worktree {
        repository: "/work/shop-web/.git".into(),
        path: "/worktrees/fix".into(),
        folder: "/worktrees/fix".into(),
        branch: "mia/fix".into(),
        start: CommitId("1".into()),
        target: Some("main".into()),
        left_out: 2,
    });
    worker.landing = Some(Landing {
        state: LandingState::Undecided,
        ..Landing::new(extent, ago(5))
    });
}

/// The files with their lines, as far as they have any.
pub fn review(l: Language) -> (Review, HashMap<PathBuf, String>) {
    let whole = l.either(
        "/// Decodes a stream that can be cut anywhere, also within a character.",
        "/// 解码可以在任意位置切断的流，哪怕切在一个字符中间。",
    );
    let tail = l.either(
        "/// The first bytes of a character whose end has yet to come.",
        "/// 一个字符开头的几个字节，后半截还没到。",
    );
    let edited = |lines: &[&str]| {
        let count = |sign: char| lines.iter().filter(|line| !line.starts_with(sign)).count();
        let (before, after) = (count('+'), count('-'));
        let first = |count: usize| count.min(1);
        let head = format!(
            "@@ -{},{before} +{},{after} @@",
            first(before),
            first(after)
        );
        let lines = lines.iter().copied();
        let lines = [head.as_str()].into_iter().chain(lines);
        lines.map(|line| format!("{line}\n")).collect::<String>()
    };
    let library = edited(&[
        " //! Reads what a server sends piece by piece.",
        " ",
        " mod frame;",
        "+mod tail;",
        " ",
        " use std::str;",
        " ",
        "-use crate::frame::Frame;",
        "+use crate::{frame::Frame, tail::Tail};",
        " ",
        " #[derive(Debug, thiserror::Error)]",
        " pub enum Error {",
        "     #[error(\"the stream ended within a character\")]",
        "     CutOff,",
        "     #[error(\"byte {0} is not part of any text\")]",
        "     NotText(usize),",
        " }",
        " ",
        &format!("+{whole}"),
        " #[derive(Default)]",
        " pub struct Decoder {",
        "     frame: Frame,",
        &format!("+    {tail}"),
        "+    tail: Tail,",
        " }",
        " ",
        " impl Decoder {",
        "-    pub fn push(&mut self, bytes: &[u8]) -> Result<&str, Error> {",
        "-        let text = str::from_utf8(bytes).map_err(|_| Error::CutOff)?;",
        "-        Ok(self.frame.feed(text))",
        "+    pub fn push(&mut self, bytes: &[u8]) -> Result<&str, Error> {",
        "+        let bytes = self.tail.join(bytes);",
        "+        let (text, rest) = split(&bytes)?;",
        "+        self.tail.keep(rest);",
        "+        Ok(self.frame.feed(text))",
        "     }",
        " ",
        "     pub fn finish(self) -> Result<(), Error> {",
        "-        Ok(())",
        "+        match self.tail.is_empty() {",
        "+            true => Ok(()),",
        "+            false => Err(Error::CutOff),",
        "+        }",
        "     }",
        " }",
        " ",
        " /// So much of the bytes is text, and the rest may become a character.",
        " fn split(bytes: &[u8]) -> Result<(&str, &[u8]), Error> {",
        "     match str::from_utf8(bytes) {",
        "         Ok(text) => Ok((text, &[])),",
        "         Err(error) if error.error_len().is_none() => {",
        "             let (text, rest) = bytes.split_at(error.valid_up_to());",
        "             Ok((str::from_utf8(text).unwrap_or_default(), rest))",
        "         }",
        "         Err(error) => Err(Error::NotText(error.valid_up_to())),",
        "     }",
        " }",
    ]);
    let new = edited(&[
        "+/// At most three bytes: a character has no more than four.",
        "+#[derive(Default)]",
        "+pub struct Tail(Vec<u8>);",
        "+",
        "+impl Tail {",
        "+    pub fn join(&mut self, bytes: &[u8]) -> Vec<u8> {",
        "+        let mut joined = std::mem::take(&mut self.0);",
        "+        joined.extend_from_slice(bytes);",
        "+        joined",
        "+    }",
        "+",
        "+    pub fn keep(&mut self, rest: &[u8]) {",
        "+        self.0 = rest.to_vec();",
        "+    }",
        "+}",
    ]);
    let gone = edited(&[
        "-pub fn lossy(bytes: &[u8]) -> String {",
        "-    String::from_utf8_lossy(bytes).into_owned()",
        "-}",
    ]);
    let test = edited(&[
        " use decoder::Decoder;",
        " ",
        " #[test]",
        " fn whole_text_arrives() {",
        "     let mut decoder = Decoder::default();",
        "     assert_eq!(decoder.push(b\"data: a\\n\\n\").unwrap(), \"a\");",
        " }",
        "+",
        "+#[test]",
        "+fn a_character_can_be_split() {",
        "+    let mut decoder = Decoder::default();",
        "+    let bytes = \"data: 青\\n\\n\".as_bytes();",
        "+    assert_eq!(decoder.push(&bytes[..7]).unwrap(), \"\");",
        "+    assert_eq!(decoder.push(&bytes[7..]).unwrap(), \"青\");",
        "+    decoder.finish().unwrap();",
        "+}",
    ]);
    let readme = edited(&[
        " # Decoder",
        " ",
        "-Reads streams of server-sent events.",
        "+Reads streams of server-sent events, wherever they are cut.",
        " ",
        " MIT",
    ]);
    let created = ChangeKind::Created;
    let moved = ChangeKind::Moved {
        from: "docs/notes.md".into(),
    };
    let binary = Content::Binary {
        before: 0,
        after: 18_432,
    };
    let files = [
        ("README.md", ChangeKind::Edited, Ok(readme)),
        ("crates/decoder/src/lib.rs", ChangeKind::Edited, Ok(library)),
        ("crates/decoder/src/lossy.rs", ChangeKind::Deleted, Ok(gone)),
        ("crates/decoder/src/tail.rs", created.clone(), Ok(new)),
        ("crates/decoder/tests/data/split.bin", created, Err(binary)),
        (
            "crates/decoder/tests/stream.rs",
            ChangeKind::Edited,
            Ok(test),
        ),
        ("docs/protocol.md", moved, Ok(String::new())),
    ];
    let mut lines = HashMap::new();
    let files = files.into_iter().map(|(path, kind, content)| {
        let content = content.map(|hunk: String| {
            let count = |sign: char| hunk.lines().filter(|line| line.starts_with(sign)).count();
            let (added, removed) = (count('+'), count('-'));
            lines.insert(path.into(), hunk);
            Content::Text { added, removed }
        });
        ChangedFile {
            path: path.into(),
            before: (kind != ChangeKind::Created).then(|| "1".into()),
            after: (kind != ChangeKind::Deleted).then(|| "2".into()),
            kind,
            file: FileKind::File,
            was: None,
            content: content.unwrap_or_else(|other| other),
        }
    });
    let changes = Changes {
        snapshot: Snapshot {
            head: Some(CommitId("2".into())),
            tree: "3".into(),
        },
        base: Some(CommitId("1".into())),
        files: files.collect(),
        uncommitted: Vec::new(),
        repositories: Vec::new(),
    };
    let review = Review {
        changes: Arc::new(changes),
        standing: Standing::Clean {
            target_has_moved: true,
        },
    };
    (review, lines)
}
