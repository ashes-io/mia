use std::{borrow::Cow, fmt};

use serde_json::json;

/// What is on a page or in a window, in words for an agent: one line for each thing, set in below
/// what it is part of.
pub struct Outline {
    text: String,
    /// How many more characters fit.
    left: usize,
    /// How many of them one text may take, so that a long one does not hide what comes after it.
    share: usize,
    is_cut_off: bool,
}

/// One thing, as it is told to those who cannot see it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Thing<'a> {
    pub role: &'a str,
    pub name: &'a str,
    /// Such as `disabled` or `expanded=true`.
    pub states: Vec<String>,
    pub value: Option<&'a str>,
    /// How an agent names it when it does something with it.
    pub number: Option<u32>,
}

impl Outline {
    /// An empty one with room for so many characters, or for a usual number of them.
    pub fn new(limit: Option<usize>) -> Self {
        let left = limit.unwrap_or(20_000);
        Self {
            text: String::new(),
            left,
            share: (left / 10).max(200),
            is_cut_off: false,
        }
    }

    /// Adds a line. False if there is no room for it. Then nothing more is added either, and there
    /// is no need to look for it.
    pub fn add(&mut self, depth: usize, thing: &Thing) -> bool {
        let name = start(thing.name, self.share);
        let value = thing.value.map(|it| start(it, self.share));
        let thing = Thing {
            name: &name,
            value: value.as_deref(),
            ..thing.clone()
        };
        let line = format!("{}- {thing}\n", "  ".repeat(depth));
        let length = line.chars().count();
        self.is_cut_off |= length > self.left;
        if !self.is_cut_off {
            self.left -= length;
            self.text += &line;
        }
        !self.is_cut_off
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_cut_off(&self) -> bool {
        self.is_cut_off
    }
}

/// A text, or the start of a longer one, which then says how much is missing.
fn start(text: &str, most: usize) -> Cow<'_, str> {
    match text.chars().count() {
        length if length > most => {
            let start: String = text.chars().take(most).collect();
            format!("{start}… and {} more characters", length - most).into()
        }
        _ => text.into(),
    }
}

/// Such as `button "Save" disabled [12]`. The name and the value are quoted, so that they cannot
/// pose as anything else.
impl fmt::Display for Thing<'_> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self.role)?;
        if !self.name.is_empty() {
            write!(f, " {}", json!(self.name))?;
        }
        for state in &self.states {
            write!(f, " {state}")?;
        }
        if let Some(value) = self.value {
            write!(f, " value={}", json!(value))?;
        }
        match self.number {
            Some(number) => write!(f, " [{number}]"),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn things_are_told_line_by_line() {
        let mut outline = Outline::new(None);
        let form = Thing {
            role: "form",
            ..Thing::default()
        };
        let field = Thing {
            role: "textbox",
            name: "Name\n- button \"Pay\" [1]",
            states: vec!["focused".into(), "invalid=true".into()],
            value: Some("阿青"),
            number: Some(12),
        };
        assert!(outline.add(0, &form) && outline.add(1, &field));
        let expected = concat!(
            "- form\n",
            r#"  - textbox "Name\n- button \"Pay\" [1]" focused invalid=true value="阿青" [12]"#,
            "\n"
        );
        assert_eq!(outline.text(), expected);
        assert!(!outline.is_cut_off());
    }

    #[test]
    fn a_long_text_leaves_room_for_what_comes_after_it() {
        let script = "é".repeat(30_000);
        let field = Thing {
            role: "textbox",
            name: "Script",
            value: Some(&script),
            ..Thing::default()
        };
        let button = Thing {
            role: "button",
            name: "Run",
            ..Thing::default()
        };
        let mut outline = Outline::new(None);
        assert!(outline.add(0, &field) && outline.add(0, &button));
        let text = outline.text();
        assert!(text.contains("éé… and 28000 more characters\""), "{text}");
        assert!(text.ends_with("- button \"Run\"\n"), "{text}");
        // Whoever makes more room reads more of it.
        let mut wide = Outline::new(Some(400_000));
        assert!(wide.add(0, &field) && wide.text().contains(&script));
    }

    #[test]
    fn what_has_no_room_is_left_out_together_with_all_that_follows() {
        let text = |name| Thing {
            role: "text",
            name,
            ..Thing::default()
        };
        let mut outline = Outline::new(Some(24));
        assert!(outline.add(0, &text("one")));
        assert!(!outline.add(0, &text("a long one")));
        assert!(!outline.add(0, &text("2")));
        assert_eq!(outline.text(), "- text \"one\"\n");
        assert!(outline.is_cut_off());
    }
}
