//! What can complete the word at the cursor: somebody or a file after `@`, and what the agent knows
//! after the prefix that it has for it.

use std::{collections::BTreeSet, ops::Range, path::Path};

use mia_domain::{AgentCommand, Portrait, Prefix};

use crate::{Language, mentions::protected_ranges};

/// How many files are offered at most. Whoever does not see theirs writes on.
const FILES: usize = 50;

/// One name that `@` can complete.
#[derive(Clone, Debug, PartialEq)]
pub struct MentionCandidate {
    /// Text inserted after `@`.
    pub handle: String,
    /// Primary label shown in the completion list.
    pub label: String,
    /// Optional position, duty, or owner shown beside the label.
    pub detail: Option<String>,
    /// Optional portrait shown before the label.
    pub portrait: Option<Portrait>,
}

/// What the user has begun to write.
#[derive(Clone, Debug, PartialEq)]
pub struct Begun {
    pub prefix: Prefix,
    /// From the prefix to the cursor.
    pub range: Range<usize>,
    /// What stands between the two.
    pub word: String,
}

impl Begun {
    /// Whether this is the same word with more letters.
    pub fn goes_on_from(&self, before: &Self) -> bool {
        self.range.start == before.range.start && self.word.starts_with(&before.word)
    }

    /// What is begun at the `cursor`. `None` if there is nothing to complete.
    pub fn at(text: &str, cursor: usize) -> Option<Self> {
        let before = text.get(..cursor)?;
        if let Some(name) = before.strip_prefix('/')
            && !name.contains(|char: char| char.is_whitespace() || char == '/')
        {
            return Some(Self {
                prefix: Prefix::Slash,
                range: 0..cursor,
                word: name.to_owned(),
            });
        }
        let prefixes = [Prefix::At, Prefix::Dollar].into_iter();
        let begun =
            prefixes.filter_map(|prefix| Some((name_before(text, cursor, prefix)?, prefix)));
        let (start, prefix) = begun.max_by_key(|(start, _)| *start)?;
        Some(Self {
            prefix,
            range: start..cursor,
            word: text[start + 1..cursor].to_owned(),
        })
    }
}

/// Where the prefix stands before the name that the cursor is in.
fn name_before(text: &str, cursor: usize, prefix: Prefix) -> Option<usize> {
    let protected = protected_ranges(text);
    if protected
        .iter()
        .any(|range| range.start < cursor && cursor <= range.end)
    {
        return None;
    }
    let line_start = text[..cursor].rfind('\n').map_or(0, |idx| idx + 1);
    let is_fence = |line: &&str| {
        let line = line.trim_start();
        line.starts_with("```") || line.starts_with("~~~")
    };
    let is_in_fence = text[..line_start].lines().filter(is_fence).count() % 2 == 1;
    if is_in_fence {
        return None;
    }
    let at = line_start + text[line_start..cursor].rfind(prefix.char())?;
    if protected.iter().any(|range| range.contains(&at)) {
        return None;
    }
    if text[line_start..at].chars().filter(|&ch| ch == '`').count() % 2 == 1 {
        return None;
    }
    let prev = text[..at].chars().next_back();
    if prev.is_some_and(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == prefix.char()) {
        return None;
    }
    let word = &text[at + 1..cursor];
    // Only people and files have names with blanks in them.
    let is_over = match prefix {
        Prefix::At => word.starts_with(char::is_whitespace) || word.contains(['\r', '\t']),
        _ => word.contains(char::is_whitespace),
    };
    (!is_over).then_some(at)
}

/// One line of what is offered.
#[derive(Clone, Debug, PartialEq)]
pub enum Offer {
    Somebody(MentionCandidate),
    /// By its path from the project's folder.
    File(String),
    Command(AgentCommand),
}

impl Offer {
    /// What stands in the text once it is chosen, with a blank at its end. Some agents have files
    /// marked by the prefix.
    pub fn written(&self, marks_files: bool) -> String {
        match self {
            Self::Somebody(who) => format!("@{} ", who.handle),
            Self::File(path) if marks_files => Prefix::At.before(path) + " ",
            Self::File(path) => in_words(Path::new(path)),
            Self::Command(command) => command.written() + " ",
        }
    }

    /// Its name, as it stands in the list.
    pub fn label(&self) -> String {
        match self {
            Self::Somebody(who) => who.label.clone(),
            Self::File(path) => split(path).1.to_owned(),
            Self::Command(command) => format!("{}{}", command.prefix.char(), command.name),
        }
    }

    /// What somebody is or to whom they belong, where a file lies, or what a command does.
    pub fn detail(&self) -> Option<&str> {
        let detail = match self {
            Self::Somebody(who) => who.detail.as_deref()?,
            Self::File(path) => split(path).0,
            Self::Command(command) => &command.description,
        };
        Some(detail).filter(|it| !it.is_empty())
    }

    /// What else a command takes.
    pub fn hint(&self) -> Option<&str> {
        match self {
            Self::Command(command) => command.hint.as_deref(),
            _ => None,
        }
    }
}

/// All that can complete what the user has begun to write, the most likely first: of the
/// `commands` those with that prefix, and after `@` whoever can be named, and the files.
pub fn offers(
    begun: &Begun,
    commands: &[AgentCommand],
    mentions: impl FnOnce() -> Vec<MentionCandidate>,
    files: &[String],
    l: Language,
) -> Vec<Offer> {
    let word = &begun.word;
    let commands = commands.iter().filter(|it| is_behind(it, begun.prefix));
    let commands = matching(commands, word, |it, word| rank_of_command(it, word));
    let commands = commands.into_iter().cloned().map(|mut command| {
        if let Some(built_in) = command.built_in {
            command.description = l.built_in(built_in).into();
        }
        Offer::Command(command)
    });
    match begun.prefix {
        Prefix::Slash | Prefix::Dollar => commands.collect(),
        Prefix::At => {
            let mentions = matching(mentions(), word, rank_of_somebody);
            let mentions = mentions.into_iter().map(Offer::Somebody);
            let files = matching_files(files, word).into_iter();
            mentions
                .chain(commands)
                .chain(files.map(Offer::File))
                .collect()
        }
    }
}

/// A path as it stands among other words.
pub fn in_words(path: &Path) -> String {
    match path.display().to_string() {
        path if path.contains(char::is_whitespace) => format!("\"{path}\" "),
        path => format!("{path} "),
    }
}

/// Where a file or a folder lies, and its name.
fn split(path: &str) -> (&str, &str) {
    let end = path.trim_end_matches('/');
    let start = end.rfind('/');
    start.map_or(("", path), |it| (&path[..it], &path[it + 1..]))
}

/// The files, and behind them the folders in which they lie, each with a slash at its end.
pub fn with_folders(mut files: Vec<String>) -> Vec<String> {
    let parents = files.iter().flat_map(|file| {
        let slashes = file.match_indices('/');
        slashes.map(|(at, _)| file[..=at].to_owned())
    });
    let folders: BTreeSet<_> = parents.collect();
    files.extend(folders);
    files
}

/// Of whatever there is, all that can be meant with this word, the most likely first.
fn matching<T>(
    all: impl IntoIterator<Item = T>,
    word: &str,
    rank: impl Fn(&T, &str) -> Option<u8>,
) -> Vec<T> {
    let word = word.to_lowercase();
    let ranked = all.into_iter();
    let ranked = ranked.filter_map(|it| Some((rank(&it, &word)?, it)));
    let mut ranked: Vec<_> = ranked.collect();
    ranked.sort_by_key(|(rank, _)| *rank);
    ranked.into_iter().map(|(_, it)| it).collect()
}

fn rank_of_somebody(who: &MentionCandidate, word: &str) -> Option<u8> {
    let names = [&who.handle, &who.label].map(|name| name.to_lowercase());
    if names.iter().any(|name| name.starts_with(word)) {
        return Some(0);
    }
    if names.iter().any(|name| name.contains(word)) {
        return Some(1);
    }
    let detail = who.detail.as_ref().map(|detail| detail.to_lowercase());
    let is_name = !word.contains(char::is_whitespace);
    (is_name && detail.is_some_and(|detail| detail.contains(word))).then_some(2)
}

/// Whether the user finds a command behind this prefix. What has one of its own can also be found
/// among the names, as with the agents that have such a prefix.
fn is_behind(command: &AgentCommand, prefix: Prefix) -> bool {
    command.prefix == prefix || (command.prefix == Prefix::Dollar && prefix == Prefix::At)
}

fn rank_of_command(command: &AgentCommand, word: &str) -> Option<u8> {
    let name = command.name.to_lowercase();
    name.contains(word)
        .then(|| (!name.starts_with(word)).into())
}

fn rank_of_file(path: &str, word: &str) -> Option<u8> {
    let path = path.to_lowercase();
    let (_, name) = split(&path);
    let rank = match () {
        () if name.starts_with(word) => 0,
        () if name.contains(word) => 1,
        () if path.contains(word) => 2,
        () => return None,
    };
    // Few people name what is hidden.
    let is_hidden = path.starts_with('.') || path.contains("/.");
    Some(rank + if is_hidden { 3 } else { 0 })
}

fn matching_files(all: &[String], word: &str) -> Vec<String> {
    let found = matching(all, word, |path, word| rank_of_file(path, word));
    found.into_iter().take(FILES).cloned().collect()
}

#[cfg(test)]
mod tests {
    use mia_domain::Prefix;

    use super::{
        Begun, MentionCandidate, matching, matching_files, rank_of_somebody, with_folders,
    };

    fn candidate(handle: &str, detail: Option<&str>) -> MentionCandidate {
        MentionCandidate {
            handle: handle.into(),
            label: handle.into(),
            detail: detail.map(str::to_owned),
            portrait: None,
        }
    }

    #[test]
    fn mention_filtering_prefers_prefix_matches_and_drops_unrelated_prose() {
        let all = [
            candidate("Celia", Some("Engineer")),
            candidate("Rowan", Some("Reviewer")),
            candidate("Fix the stream decoder", Some("Celia")),
        ];
        let found = |word: &str| {
            let found = matching(&all, word, |who, word| rank_of_somebody(who, word));
            found.into_iter().map(|it| &*it.handle).collect::<Vec<_>>()
        };
        assert_eq!(found("ro"), ["Rowan"]);
        assert_eq!(found("Fix the"), ["Fix the stream decoder"]);
        assert_eq!(found("Celia please check"), [""; 0]);
    }

    #[test]
    fn hidden_files_stand_below_the_others() {
        let all = [
            ".claude/cart.md",
            ".gitignore",
            "src/cart.rs",
            "src/old-cart.rs",
        ];
        let found = |word| matching_files(&all.map(String::from), word);
        let expected = ["src/cart.rs", "src/old-cart.rs", ".claude/cart.md"];
        assert_eq!(found("cart"), expected);
        assert_eq!(found(".git"), [".gitignore"]);
    }

    #[test]
    fn folders_come_from_the_files_in_them() {
        let all = with_folders(
            ["a.rs", "src/cart/mod.rs", "src/main.rs"]
                .map(String::from)
                .into(),
        );
        assert_eq!(all[3..], ["src/", "src/cart/"]);
        assert_eq!(
            matching_files(&all, "src"),
            ["src/", "src/cart/mod.rs", "src/main.rs", "src/cart/"]
        );
        assert_eq!(super::split("src/cart/"), ("src", "cart/"));
        assert_eq!(super::split("src/"), ("", "src/"));
    }

    #[test]
    fn what_is_begun_ends_at_the_cursor() {
        let begun = |text: &str| {
            let (before, after) = text.split_once('|').unwrap();
            let begun = Begun::at(&format!("{before}{after}"), before.len())?;
            Some((begun.prefix, begun.range.start, begun.word))
        };
        for (text, expected) in [
            ("/|", Some((Prefix::Slash, 0, ""))),
            ("/rel| 1.2", Some((Prefix::Slash, 0, "rel"))),
            ("/release 1|", None),
            ("/usr/b|", None),
            (" /re|", None),
            ("Hi @Ce|", Some((Prefix::At, 3, "Ce"))),
            ("/release @no|", Some((Prefix::At, 9, "no"))),
            ("me@home|", None),
            ("`@Ce|`", None),
            ("Use $|", Some((Prefix::Dollar, 4, ""))),
            ("Use $re|", Some((Prefix::Dollar, 4, "re"))),
            ("Use $release on |", None),
            ("Use $release on @no|", Some((Prefix::At, 16, "no"))),
            ("It costs 5$|", None),
        ] {
            let expected = expected.map(|(prefix, at, word)| (prefix, at, word.to_owned()));
            assert_eq!(begun(text), expected, "{text}");
        }
    }
}
