use crate::{FileChange, ToolCall, ToolKind};

/// What a tool is about to do, as far as its title does not say it.
#[derive(Clone, Debug, PartialEq)]
pub enum Evidence<'a> {
    Changes(&'a [FileChange]),
    /// What the tool is given.
    Input(String),
}

impl<'a> Evidence<'a> {
    /// What fits on a card in a list, in lines and characters.
    pub const IN_A_LIST: (usize, usize) = (6, 300);
    /// What is enough where there is room.
    pub const IN_PLACE: (usize, usize) = (400, 40_000);

    /// As much as there is room for, in lines and characters. Changes are not cut.
    pub fn of(call: &'a ToolCall, (lines, characters): (usize, usize)) -> Option<Self> {
        if !call.changes.is_empty() {
            return Some(Self::Changes(&call.changes));
        }
        if !matches!(call.kind, ToolKind::Mia | ToolKind::Other) || call.input.trim().is_empty() {
            return None;
        }
        let cut: String = call.input.chars().take(characters).collect();
        let mut text = cut.lines().take(lines).collect::<Vec<_>>().join("\n");
        if text.len() < call.input.trim_end().len() {
            text.push_str(" …");
        }
        Some(Self::Input(text))
    }
}

impl ToolCall {
    /// Whether the title says no more than the changes.
    pub fn names_only_what_changes(&self) -> bool {
        let changes = |file: &str| self.changes.iter().any(|change| change.path == file);
        self.title.split(", ").all(changes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ChangeKind;

    fn call(kind: ToolKind, title: &str, input: &str) -> ToolCall {
        ToolCall {
            id: "1".into(),
            kind,
            title: title.into(),
            input: input.into(),
            changes: Vec::new(),
        }
    }

    #[test]
    fn what_a_title_does_not_say_is_shown_as_far_as_there_is_room() {
        let run = call(ToolKind::Run, "ls", "command: ls");
        assert_eq!(Evidence::of(&run, Evidence::IN_PLACE), None);

        let other = call(ToolKind::Other, "deploy", "a\nb\nc");
        let shown = |room| Evidence::of(&other, room);
        assert_eq!(shown((3, 300)), Some(Evidence::Input("a\nb\nc".into())));
        assert_eq!(shown((2, 300)), Some(Evidence::Input("a\nb …".into())));
        assert_eq!(shown((3, 1)), Some(Evidence::Input("a …".into())));
    }

    #[test]
    fn a_title_that_names_the_changed_files_says_no_more_than_the_changes() {
        let change = |path: &str| FileChange {
            path: path.into(),
            kind: ChangeKind::Edited,
            hunks: Vec::new(),
        };
        let mut edit = call(ToolKind::Edit, "a.rs, b.rs", "");
        assert!(!edit.names_only_what_changes());
        edit.changes = vec![change("a.rs"), change("b.rs")];
        assert!(edit.names_only_what_changes());
        assert_eq!(
            Evidence::of(&edit, Evidence::IN_A_LIST),
            Some(Evidence::Changes(&edit.changes))
        );
        edit.title = "apply_patch".into();
        assert!(!edit.names_only_what_changes());
    }
}
