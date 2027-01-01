//! What can complete the word at the cursor: somebody or a file after `@`, and what the agent knows
//! after the prefix that it has for it.

use std::{collections::BTreeSet, ops::Range, path::Path, rc::Rc};

use gpui_kit::{
    base,
    component::{Icon as Drawing, StyledExt as _, input::TextareaState},
    prelude::*,
    *,
};
use mia_domain::{AgentCommand, Portrait, Prefix};

use crate::{
    ActivePalette as _, Icon, STRONG, TextSize as _, album::in_words,
    conversation::protected_ranges, portrait, pt, radius,
};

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

type Mentions = Rc<dyn Fn(&App) -> Vec<MentionCandidate>>;
type Files = Rc<dyn Fn(&mut App) -> Task<Vec<String>>>;

/// Where a field gets what it offers after `@`.
#[derive(Clone, Default)]
pub struct Sources {
    pub mentions: Option<Mentions>,
    pub files: Option<Files>,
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
    /// `None` if there is nothing to complete at the cursor.
    pub fn in_field(state: &TextareaState) -> Option<Self> {
        if !state.is_editable() || state.is_composing() || !state.selected_range().is_empty() {
            return None;
        }
        Self::at(&state.value(), state.cursor())
    }

    /// Whether this is the same word with more letters.
    pub fn goes_on_from(&self, before: &Self) -> bool {
        self.range.start == before.range.start && self.word.starts_with(&before.word)
    }

    fn at(text: &str, cursor: usize) -> Option<Self> {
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

    fn label(&self) -> String {
        match self {
            Self::Somebody(who) => who.label.clone(),
            Self::File(path) => split(path).1.to_owned(),
            Self::Command(command) => format!("{}{}", command.prefix.char(), command.name),
        }
    }

    fn detail(&self) -> Option<&str> {
        let detail = match self {
            Self::Somebody(who) => who.detail.as_deref()?,
            Self::File(path) => split(path).0,
            Self::Command(command) => &command.description,
        };
        Some(detail).filter(|it| !it.is_empty())
    }

    fn hint(&self) -> Option<&str> {
        match self {
            Self::Command(command) => command.hint.as_deref(),
            _ => None,
        }
    }

    fn picture(&self, cx: &App) -> Option<AnyElement> {
        let p = cx.palette();
        let sign = |icon: Drawing| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(pt(18.))
                .rounded(pt(18.) * 0.24)
                .bg(p.quiet)
                .child(icon.size(pt(12.)).text_color(p.soft))
                .into_any_element()
        };
        Some(match self {
            Self::Somebody(MentionCandidate {
                portrait: Some(whose),
                ..
            }) => portrait(*whose, pt(18.)).into_any_element(),
            Self::Somebody(_) => sign(Icon::People.regular()),
            Self::File(_) => sign(Icon::Read.regular()),
            Self::Command(_) => return None,
        })
    }

    /// The line itself. Whoever shows it says what a click does.
    pub fn line(&self, nth: usize, is_selected: bool, cx: &App) -> base::Button {
        let p = cx.palette();
        let is_command = matches!(self, Self::Command(_));
        let (label, hint) = (self.label(), self.hint().map(str::to_owned));
        let name = hint
            .iter()
            .fold(label.clone(), |name, hint| name + " " + hint);
        let spoken = match self.detail() {
            Some(detail) => format!("{name} ({detail})"),
            None => name,
        };
        let label = div()
            .min_w_0()
            .truncate()
            .list()
            .font_weight(STRONG)
            .text_color(p.ink)
            .child(label);
        let label = div()
            .h_flex()
            .min_w_0()
            .gap(pt(6.))
            // All descriptions begin at the same place.
            .when(is_command, |it| it.flex_none().w(pt(190.)))
            .child(label.when(is_command, |label| label.flex_none()))
            .children(hint.map(|hint| {
                let hint = div().min_w_0().truncate().child(hint);
                hint.second().text_color(p.faint)
            }));
        let detail = self.detail().map(|detail| {
            let detail = div().min_w_0().truncate().child(detail.to_owned());
            let detail = detail.second().text_color(p.faint);
            match self {
                Self::Somebody(_) => detail.ml_auto().max_w(pt(120.)),
                Self::File(_) => detail.ml_auto(),
                Self::Command(_) => detail.flex_1(),
            }
        });
        base::Button::new(("completion", nth))
            .role(Role::ListBoxOption)
            .accessibility_label(spoken)
            .aria_selected(is_selected)
            .w_full()
            .justify_start()
            .flex_none()
            .h(pt(28.))
            .px(pt(8.))
            .gap(pt(8.))
            .rounded(radius::CONTROL)
            .when(is_selected, |row| row.bg(p.quiet))
            .hover(|row| row.bg(p.quiet))
            .children(self.picture(cx))
            .child(label)
            .children(detail)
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
pub fn matching<T>(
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

pub fn rank_of_somebody(who: &MentionCandidate, word: &str) -> Option<u8> {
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
pub fn is_behind(command: &AgentCommand, prefix: Prefix) -> bool {
    command.prefix == prefix || (command.prefix == Prefix::Dollar && prefix == Prefix::At)
}

pub fn rank_of_command(command: &AgentCommand, word: &str) -> Option<u8> {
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

pub fn matching_files(all: &[String], word: &str) -> Vec<String> {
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
