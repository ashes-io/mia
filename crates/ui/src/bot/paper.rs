use gpui_kit::{
    component::{
        input::{Textarea, TextareaState},
        text::TextViewState,
    },
    prelude::*,
    *,
};

use crate::{
    ActivePalette as _, TextSize as _,
    conversation::{Flow, prose},
    pt, radius,
};

/// A text in Markdown or a script, shown as it is meant until the user wants to change it.
pub struct Paper {
    /// Read out where the text is written.
    name: SharedString,
    text: SharedString,
    is_script: bool,
    view: Entity<TextViewState>,
    editor: Option<Entity<TextareaState>>,
}

impl Paper {
    pub fn new(
        name: impl Into<SharedString>,
        text: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::of(false, name.into(), text.into(), cx)
    }

    /// One with a script, which is Starlark and reads as Python does.
    pub fn script(
        name: impl Into<SharedString>,
        text: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::of(true, name.into(), text.into(), cx)
    }

    fn of(is_script: bool, name: SharedString, text: SharedString, cx: &mut Context<Self>) -> Self {
        let view = cx.new(|cx| TextViewState::markdown("", cx));
        let mut paper = Self {
            name,
            text: SharedString::default(),
            is_script,
            view,
            editor: None,
        };
        paper.replace(text, cx);
        paper
    }

    /// The text with everything that has been typed so far.
    pub fn text(&self, cx: &App) -> SharedString {
        match &self.editor {
            Some(editor) => editor.read(cx).value(),
            None => self.text.clone(),
        }
    }

    pub fn is_edited(&self) -> bool {
        self.editor.is_some()
    }

    /// Puts another text in the place of this one, whether that was being changed or not.
    pub fn replace(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.text = text.into();
        self.editor = None;
        let shown: SharedString = match self.is_script {
            true => fenced(&self.text).into(),
            false => self.text.clone(),
        };
        self.view.update(cx, |view, cx| view.set_text(&shown, cx));
        cx.notify();
    }

    /// Lets the user write.
    pub fn edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let editor = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(8, 400)
                .default_value(self.text.clone())
        });
        editor.update(cx, |editor, cx| editor.focus(window, cx));
        cx.observe(&editor, |_, _, cx| cx.notify()).detach();
        self.editor = Some(editor);
        cx.notify();
    }

    /// Shows what the user has written as it is meant.
    pub fn read(&mut self, cx: &mut Context<Self>) {
        self.replace(self.text(cx), cx);
    }
}

/// A script as a block of code in Markdown, whatever is in it.
fn fenced(script: &str) -> String {
    let runs = script.split(|letter| letter != '`').map(str::len);
    let fence = "`".repeat(runs.max().unwrap_or(0).max(2) + 1);
    format!("{fence}python\n{script}\n{fence}")
}

impl Render for Paper {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette();
        match &self.editor {
            Some(editor) => Textarea::new(editor)
                .aria_label(self.name.clone())
                .code()
                .bg(p.card)
                .p(pt(12.))
                .rounded(radius::CONTROL)
                .into_any_element(),
            None => div()
                .list()
                .line_height(relative(1.6))
                .child(prose(&self.view, Flow::Still, cx))
                .into_any_element(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fenced;

    #[test]
    fn a_script_stays_in_its_block_whatever_is_in_it() {
        assert_eq!(fenced("log(1)"), "```python\nlog(1)\n```");
        assert_eq!(
            fenced("\"\"\"```\n\"\"\""),
            "````python\n\"\"\"```\n\"\"\"\n````"
        );
    }
}
