//! What an agent does and thinks on the way: each step in a line, and several summed up.

use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

use jiff::SignedDuration;
use mia_domain::{Act, ChangeKind, Entry, Passage, Sign, ToolCall, ToolEnd, ToolKind, count_lines};

use crate::{Language, acts::MARKS};

/// So many lines of what a tool gave back are shown before the user asks for the rest.
pub const LINES: usize = 12;
/// It is not worth asking for less than this.
pub const FEW_LINES: usize = 3;
/// More is not even shown then. It can be copied.
pub const MOST_LINES: usize = 1000;

/// What counts when several steps are summed up.
pub enum Counted<'a> {
    /// So many things done with mia's own tools, other than those for the browser.
    Acts(usize),
    /// Something done with a page.
    Browser,
    Tool(&'a ToolCall, Option<ToolEnd>),
    Thought,
}

impl<'a> Counted<'a> {
    /// `None` if the entry is no work, or is told by itself.
    pub fn of(entry: &'a Entry) -> Option<Self> {
        Some(match entry {
            Entry::Tool { call, end, .. } => Self::Tool(call, Some(*end)),
            Entry::Passage(Passage::Reasoning(_)) => Self::Thought,
            Entry::Act(Act::Page(_)) => Self::Browser,
            _ => return None,
        })
    }
}

/// The line that stands for a step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Head {
    /// All of it, for whoever hears it.
    pub name: String,
    /// What it was done to, with what is said before that and after it.
    pub words: [String; 3],
    /// Whether what it was done to is a command, a file or an address.
    pub is_code: bool,
    /// With a word if it did not end as it should.
    pub state: Option<(Sign, Option<&'static str>)>,
    /// How long it took, or has been running.
    pub took: Option<String>,
}

impl Head {
    /// What a tool did, or does if it has no `end` yet.
    pub fn tool(
        call: &ToolCall,
        end: Option<ToolEnd>,
        took: Option<SignedDuration>,
        l: Language,
    ) -> Self {
        let title = first_line(&call.title);
        let runs = end.is_none();
        let ended = end.and_then(|end| l.end(end));
        let took = took.and_then(|took| l.lasted(took));
        // Nobody wants to hear another name every second.
        let heard = took.clone().filter(|_| !runs);
        let say = |title: &str| match (&call.changes[..], end) {
            ([one], Some(ToolEnd::Succeeded)) => l.changed(&one.kind, title),
            _ => l.tool(call.kind, runs, title),
        };
        let changed = (!call.changes.is_empty()).then(|| {
            let (added, removed) = count_lines(&call.changes);
            l.lines_changed(added, removed)
        });
        let name = [Some(say(&title)), changed, ended.map(Into::into), heard];
        let name: Vec<_> = name.into_iter().flatten().collect();
        let [before, after] = match call.kind {
            // A command says itself what it does.
            ToolKind::Run => [String::new(), String::new()],
            _ => around(say),
        };
        let is_code = !matches!(
            call.kind,
            ToolKind::Search | ToolKind::Mia | ToolKind::Other
        );
        let state = match end {
            None => Some((Sign::AtWork, None)),
            Some(_) => ended.map(|word| (Sign::from(end), Some(word))),
        };
        Self {
            name: name.join(l.between_clauses()),
            words: [before, title, after],
            is_code,
            state,
            took,
        }
    }

    /// What the agent thought, or is thinking.
    pub fn thought(text: &str, is_over: bool, l: Language) -> Self {
        let hint = if is_over {
            hint(text.lines())
        } else {
            hint(text.lines().rev())
        };
        Self::plain(l.thought(is_over, &hint))
    }

    /// The user has allowed or forbidden something that never came to be.
    pub fn answered(call: &ToolCall, l: Language) -> Self {
        Self::plain(l.answered(&first_line(&call.title)))
    }

    fn plain(name: String) -> Self {
        Self {
            words: [String::new(), name.clone(), String::new()],
            name,
            is_code: false,
            state: None,
            took: None,
        }
    }
}

/// Which part of a long text is left out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cut {
    Beginning,
    End,
}

impl Cut {
    /// Of what a tool gave back.
    pub fn of_output(kind: ToolKind) -> Self {
        match kind {
            // The end of what a command says tells how it went.
            ToolKind::Run => Self::Beginning,
            _ => Self::End,
        }
    }

    /// Whether this part of a text is shown before the user asks for the rest.
    pub fn is_shown(self, text: &str, part: &Range<usize>) -> bool {
        let text = text.trim_end_matches('\n');
        let (shown, _) = self.apply(text, LINES);
        match self {
            Self::Beginning => part.start >= text.len() - shown.len(),
            Self::End => part.end <= shown.len(),
        }
    }

    /// What remains, and how many lines do not.
    pub fn apply(self, text: &str, limit: usize) -> (&str, usize) {
        let count = text.lines().count();
        let hidden = count.saturating_sub(limit);
        if hidden < FEW_LINES {
            return (text, 0);
        }
        let at = |line: usize| {
            text.match_indices('\n')
                .nth(line - 1)
                .map_or(0, |(at, _)| at)
        };
        let shown = match self {
            Self::Beginning => &text[at(hidden) + 1..],
            Self::End => &text[..at(limit)],
        };
        (shown, hidden)
    }
}

/// What a sentence says before the name of what it is about, and after it.
fn around(say: impl Fn(&str) -> String) -> [String; 2] {
    let form = say(MARKS[0]);
    let (before, after) = form.split_once(MARKS[0]).unwrap_or((&form, ""));
    [before.trim().into(), after.trim().into()]
}

/// Whether the input says more than the title.
pub fn tells_more(call: &ToolCall) -> bool {
    let input = call.input.trim();
    let only = input.split_once(": ").map_or(input, |(_, value)| value);
    !input.is_empty() && only != call.title.trim()
}

/// The text as the beginning of a line.
pub fn capitalized(text: &str) -> String {
    let mut letters = text.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect()
}

fn first_line(text: &str) -> String {
    let mut lines = text.trim().lines();
    let first = lines.next().unwrap_or_default();
    match lines.next() {
        Some(_) => format!("{first} …"),
        None => first.into(),
    }
}

/// The first line with something on it, without the marks of Markdown.
fn hint<'a>(mut lines: impl Iterator<Item = &'a str>) -> String {
    let marks = |c: char| c.is_whitespace() || "#*_`>-".contains(c);
    lines
        .find_map(|line| Some(line.trim_matches(marks)).filter(|line| !line.is_empty()))
        .unwrap_or_default()
        .replace("**", "")
        .replace('`', "")
}

impl Language {
    /// What several steps came to.
    pub fn work<'a>(self, steps: impl Iterator<Item = Counted<'a>>) -> String {
        let mut calls = HashMap::<ToolKind, HashSet<(&str, usize)>>::new();
        let (mut acts, mut failed, mut thoughts) = (0, 0, 0);
        let mut in_browser = false;
        for (nth, work) in steps.enumerate() {
            match work {
                Counted::Acts(count) => acts += count,
                Counted::Browser => in_browser = true,
                Counted::Tool(call, end) => {
                    // The same file read twice is still one file.
                    let which = match call.kind {
                        ToolKind::Read | ToolKind::Edit => 0,
                        _ => nth,
                    };
                    let calls = calls.entry(call.kind).or_default();
                    calls.insert((&call.title, which));
                    failed += usize::from(end == Some(ToolEnd::Failed));
                }
                Counted::Thought => thoughts += 1,
            }
        }
        let count = |kind| calls.get(&kind).map_or(0, HashSet::len);
        let mut said: Vec<_> = [
            (
                count(ToolKind::Read),
                self.read_files(count(ToolKind::Read)),
            ),
            (
                count(ToolKind::Edit),
                self.changed_files(count(ToolKind::Edit)),
            ),
            (
                count(ToolKind::Search),
                self.searched_times(count(ToolKind::Search)),
            ),
            (
                count(ToolKind::Run),
                self.ran_commands(count(ToolKind::Run)),
            ),
            (
                count(ToolKind::Fetch),
                self.opened_pages(count(ToolKind::Fetch)),
            ),
            (
                count(ToolKind::Other),
                self.used_other_tools(count(ToolKind::Other)),
            ),
        ]
        .into_iter()
        .filter_map(|(count, words)| (count > 0).then_some(words))
        .collect();
        if in_browser {
            said.push(self.did_use_browser().into());
        }
        if acts > 0 {
            said.push(self.did_things(acts));
        }
        if said.is_empty() && thoughts > 0 {
            said.push(self.thought_about_it().into());
        }
        if failed > 0 {
            said.push(self.how_many_failed(failed));
        }
        said.join(self.between_clauses())
    }

    /// What a tool does or did.
    pub fn tool(self, kind: ToolKind, runs: bool, title: &str) -> String {
        match kind {
            _ if runs => self.doing_with(kind, title),
            ToolKind::Read => self.has_read(title),
            ToolKind::Edit => self.has_changed(title),
            ToolKind::Search => self.searched_for(title),
            ToolKind::Run => self.has_run(title),
            ToolKind::Fetch => self.has_opened(title),
            ToolKind::Mia | ToolKind::Other => self.has_used(title),
        }
    }

    /// What was done to a file.
    pub fn changed(self, kind: &ChangeKind, file: &str) -> String {
        match kind {
            ChangeKind::Edited => self.has_changed(file),
            ChangeKind::Created => self.has_created_file(file),
            ChangeKind::Deleted => self.has_deleted_file(file),
            ChangeKind::Moved { from } => self.has_moved_file(file, from),
        }
    }

    /// How a tool ended, if that is worth a word.
    pub fn end(self, end: ToolEnd) -> Option<&'static str> {
        Some(match end {
            ToolEnd::Succeeded => return None,
            ToolEnd::Failed => self.tool_failed(),
            ToolEnd::Denied => self.not_allowed(),
            ToolEnd::Canceled => self.tool_cut_off(),
        })
    }

    /// That the agent thought or is thinking, with a hint at what about if there is one.
    pub fn thought(self, is_over: bool, hint: &str) -> String {
        match (is_over, hint) {
            (true, "") => self.thought_once().into(),
            (false, "") => self.thinking().into(),
            (true, _) => self.thought_that(hint),
            (false, _) => self.thinking_that(hint),
        }
    }
}

#[cfg(test)]
mod tests {
    use mia_domain::{ToolCall, ToolEnd, ToolKind};

    use super::{Counted, Cut, LINES, hint};
    use crate::Language;

    #[test]
    fn a_long_output_loses_its_beginning_or_its_end() {
        let text = "1\n2\n3\n4\n5";
        assert_eq!(Cut::Beginning.apply(text, 2), ("4\n5", 3));
        assert_eq!(Cut::End.apply(text, 1), ("1", 4));
        // Nobody has to ask for a line or two.
        assert_eq!(Cut::End.apply(text, 3), (text, 0));
    }

    #[test]
    fn a_part_that_was_left_out_is_not_shown() {
        let text = "line\n".repeat(2 * LINES);
        let (first, last) = (0..4, text.len() - 5..text.len() - 1);
        assert!(Cut::End.is_shown(&text, &first) && !Cut::End.is_shown(&text, &last));
        assert!(Cut::Beginning.is_shown(&text, &last) && !Cut::Beginning.is_shown(&text, &first));
    }

    #[test]
    fn a_hint_is_the_first_line_that_says_something() {
        let thought = "\n**Checking the decoder**\n\nIt drops *bytes*.\n\n---\n";
        assert_eq!(hint(thought.lines()), "Checking the decoder");
        assert_eq!(hint(thought.lines().rev()), "It drops *bytes*.");
        let named = "It is **not** in `src/cart.py`.";
        assert_eq!(hint(named.lines()), "It is not in src/cart.py.");
        assert_eq!(hint("".lines()), "");
    }

    #[test]
    fn work_is_summed_up_in_a_line() {
        let call = |kind, title: &str| ToolCall {
            id: String::new(),
            kind,
            title: title.into(),
            input: String::new(),
            changes: Vec::new(),
        };
        let calls = [
            (call(ToolKind::Read, "a.rs"), ToolEnd::Succeeded),
            (call(ToolKind::Read, "b.rs"), ToolEnd::Succeeded),
            (call(ToolKind::Read, "a.rs"), ToolEnd::Succeeded),
            (call(ToolKind::Run, "cargo test"), ToolEnd::Failed),
            (call(ToolKind::Run, "cargo test"), ToolEnd::Succeeded),
            (call(ToolKind::Edit, "a.rs"), ToolEnd::Succeeded),
        ];
        let steps = || {
            let calls = calls
                .iter()
                .map(|(call, end)| Counted::Tool(call, Some(*end)));
            std::iter::once(Counted::Thought).chain(calls)
        };
        assert_eq!(
            Language::EN.work(steps()),
            "read 2 files, changed 1 file, ran 2 commands, 1 failed"
        );
        assert_eq!(
            Language::ZH_HANS.work(steps()),
            "读取了 2 个文件，修改了 1 个文件，运行了 2 条命令，1 次失败"
        );
        let few = |steps: Vec<Counted>| Language::EN.work(steps.into_iter());
        assert_eq!(few(vec![Counted::Thought]), "thought about it");
        assert_eq!(
            few(vec![Counted::Thought, Counted::Acts(1)]),
            "did one thing in Mia"
        );
        assert_eq!(
            few(vec![Counted::Browser, Counted::Browser]),
            "used the browser"
        );
    }
}
