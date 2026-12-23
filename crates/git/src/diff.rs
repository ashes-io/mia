use crate::{Changes, Content, Error, FileChange, Git};

/// Changed lines that are close together, with a few unchanged ones around them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    /// The line that git takes for the heading of this part, such as the start of a function.
    /// May be empty.
    pub heading: String,
    pub lines: Vec<Line>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub side: Side,
    /// Without its end. A line that ends as on Windows keeps its `\r`. Bytes that are not UTF-8
    /// are replaced by `\u{fffd}`.
    pub text: String,
    /// `false` for the last line of a file without a final line end.
    pub ended: bool,
}

/// Which version of the file a line is in, and its number there, starting from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Both {
        before: usize,
        after: usize,
    },
    /// The line was removed.
    Before(usize),
    /// The line was added.
    After(usize),
}

impl Git {
    /// The changed lines of one of the files in `changes`. Empty unless its content is
    /// [`Content::Text`].
    pub fn diff(&self, changes: &Changes, file: &FileChange) -> Result<Vec<Hunk>, Error> {
        let Content::Text { .. } = file.content else {
            return Ok(Vec::new());
        };
        let whole = |name: &str, side: fn(usize) -> Side| {
            let call = self.call_about(changes, "cat-file").args(["blob", name]);
            Ok(whole(&call.output()?, side))
        };
        match (&file.before, &file.after) {
            (Some(before), None) => whole(before, Side::Before),
            (None, Some(after)) => whole(after, Side::After),
            (Some(before), Some(after)) if before != after => {
                // Two contents and no paths: then nothing else can get into the answer.
                let call = self.call_about(changes, "diff").args([
                    "--no-color",
                    "--no-ext-diff",
                    "--no-textconv",
                    "--text",
                    "--unified=3",
                    "--inter-hunk-context=0",
                    before,
                    after,
                ]);
                Ok(parse(&call.output()?))
            }
            _ => Ok(Vec::new()),
        }
    }
}

/// A file that is new or deleted.
fn whole(content: &[u8], side: impl Fn(usize) -> Side) -> Vec<Hunk> {
    let lines: Vec<_> = content
        .split_inclusive(|&byte| byte == b'\n')
        .enumerate()
        .map(|(index, line)| {
            let text = line.strip_suffix(b"\n");
            Line {
                side: side(index + 1),
                text: String::from_utf8_lossy(text.unwrap_or(line)).into_owned(),
                ended: text.is_some(),
            }
        })
        .collect();
    if lines.is_empty() {
        return Vec::new();
    }
    vec![Hunk {
        heading: String::new(),
        lines,
    }]
}

/// Reads a unified diff. The heading of each hunk says how many lines follow, so nothing in the
/// lines themselves can be mistaken for the diff's own marks.
fn parse(diff: &[u8]) -> Vec<Hunk> {
    let mut hunks = Vec::new();
    let mut rest = diff.split(|&byte| byte == b'\n').peekable();
    while let Some(line) = rest.next() {
        let Some((before, after, heading)) = heading(line) else {
            continue;
        };
        let (mut before, before_end) = (before.0, before.0 + before.1);
        let (mut after, after_end) = (after.0, after.0 + after.1);
        let mut lines: Vec<Line> = Vec::new();
        loop {
            let open = before < before_end || after < after_end;
            let Some(line) = rest.next_if(|line| open || line.starts_with(b"\\")) else {
                break;
            };
            let (mark, text) = line.split_at(line.len().min(1));
            let side = match mark {
                b"\\" => {
                    if let Some(last) = lines.last_mut() {
                        last.ended = false;
                    }
                    continue;
                }
                b"-" => Side::Before(before),
                b"+" => Side::After(after),
                _ => Side::Both { before, after },
            };
            before += usize::from(!matches!(side, Side::After(_)));
            after += usize::from(!matches!(side, Side::Before(_)));
            lines.push(Line {
                side,
                text: String::from_utf8_lossy(text).into_owned(),
                ended: true,
            });
        }
        hunks.push(Hunk { heading, lines });
    }
    hunks
}

type Range = (usize, usize);

/// `@@ -start,count +start,count @@ heading`, where a count of 1 is left out.
fn heading(line: &[u8]) -> Option<(Range, Range, String)> {
    let line = String::from_utf8_lossy(line.strip_prefix(b"@@ -")?);
    let (ranges, heading) = line.split_once(" @@")?;
    let (before, after) = ranges.split_once(" +")?;
    let range = |text: &str| {
        let (start, count) = text.split_once(',').unwrap_or((text, "1"));
        Some((start.parse().ok()?, count.parse().ok()?))
    };
    Some((range(before)?, range(after)?, heading.trim().into()))
}
