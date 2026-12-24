use std::ops::Range;

use gpui_kit::{
    component::{
        StyledExt as _,
        input::{Escape, InputEvent, InputState},
    },
    prelude::*,
    *,
};

use super::{icon_button, spoken, text_field};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Icon, Language, Palette, Surfaces as _, TextSize as _,
    pt,
};

/// The field that finds text in what is below it, and goes from one place to the next. Where the
/// newest is at the bottom, looking further means going up.
pub struct FindBar {
    input: Entity<InputState>,
    text: SharedString,
    result: SharedString,
    /// Enter goes on to what comes later.
    goes_down: bool,
    _changes: Subscription,
}

/// What the user wants found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Find {
    /// Another text, which can be empty.
    Text(SharedString),
    Earlier,
    Later,
    /// Nothing any more.
    Close,
}

impl EventEmitter<Find> for FindBar {}

impl FindBar {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.language().pick("Find", "查找");
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(name));
        let changes = cx.subscribe(&input, |bar, input, event: &InputEvent, cx| match event {
            InputEvent::Change => {
                // This is reported when Enter is pressed, too.
                let text = input.read(cx).value();
                if text != bar.text {
                    bar.text = text.clone();
                    cx.emit(Find::Text(text));
                }
            }
            InputEvent::PressEnter { shift, .. } => cx.emit(match bar.goes_down != *shift {
                true => Find::Later,
                false => Find::Earlier,
            }),
            InputEvent::Focus | InputEvent::Blur => {}
        });
        Self {
            input,
            text: SharedString::default(),
            result: SharedString::default(),
            goes_down: false,
            _changes: changes,
        }
    }

    /// For a text that is read from its top.
    pub fn downwards(mut self) -> Self {
        self.goes_down = true;
        self
    }

    /// Gives it the keyboard, ready for another text.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    }

    /// Says what has been found. `None` is nothing.
    pub fn found(&mut self, found: Option<impl Into<SharedString>>, cx: &mut Context<Self>) {
        self.result = match found {
            Some(found) => found.into(),
            None if self.text.is_empty() => SharedString::default(),
            None => cx.language().pick("Not found", "没有找到").into(),
        };
        cx.notify();
    }
}

impl Render for FindBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let p = cx.palette();
        let result = (!self.result.is_empty()).then(|| {
            let result = spoken(self.result.clone()).label();
            result.flex_none().px(pt(4.)).text_color(p.faint)
        });
        div()
            .h_flex()
            .occlude()
            .w(pt(300.))
            .max_w_full()
            .gap(pt(2.))
            .p(pt(2.))
            .floating(cx)
            .on_action(cx.listener(|_, _: &Escape, _, cx| cx.emit(Find::Close)))
            .child(
                text_field(&self.input, l.pick("Find", "查找"), cx)
                    .appearance(false)
                    .flex_1(),
            )
            .children(result)
            .child(
                icon_button("earlier", Icon::Up.regular(), l.pick("Earlier", "往前找"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Find::Earlier))),
            )
            .child(
                icon_button("later", Icon::Down.regular(), l.pick("Later", "往后找"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Find::Later))),
            )
            .child(
                icon_button("close", Icon::Close.regular(), l.pick("Close", "关闭"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Find::Close))),
            )
    }
}

/// What to look for, without regard to upper and lower case.
#[derive(Default)]
pub(crate) struct Needle(Vec<char>);

impl Needle {
    pub fn new(text: &str) -> Self {
        Self(text.chars().map(plain).collect())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Where it stands in a text. The marks may stand anywhere between its letters.
    pub fn find_in(&self, text: &str, marks: &str) -> impl Iterator<Item = Range<usize>> {
        let mut from = 0;
        std::iter::from_fn(move || {
            let first = self.0.first()?;
            let starts = text[from..]
                .char_indices()
                .map(|(at, char)| (from + at, char));
            let mut starts = starts.filter(|(_, char)| plain(*char) == *first);
            let hit = starts.find_map(|(start, _)| {
                let len = self.begins(&text[start..], marks)?;
                Some(start..start + len)
            })?;
            from = hit.end;
            Some(hit)
        })
    }

    /// How much of the text it takes up, if the text begins with it.
    fn begins(&self, text: &str, marks: &str) -> Option<usize> {
        let mut chars = text.char_indices();
        let mut end = 0;
        for wanted in &self.0 {
            let (at, char) =
                chars.find(|(_, char)| plain(*char) == *wanted || !marks.contains(*char))?;
            if plain(char) != *wanted {
                return None;
            }
            end = at + char.len_utf8();
        }
        Some(end)
    }
}

fn plain(char: char) -> char {
    match char {
        '\n' => ' ',
        _ => char.to_lowercase().next().unwrap_or(char),
    }
}

/// Behind a hit, and of its letters where they need another colour.
pub(crate) fn hit_colors(is_current: bool, p: &Palette) -> (Hsla, Option<Hsla>) {
    match is_current {
        true => (p.blue.sign.into(), Some(p.pane.into())),
        false => (p.blue.sign.alpha(0.22).into(), None),
    }
}

impl Language {
    /// Which of the hits it is. If not everything `is_whole`, there can be more of them.
    pub(crate) fn found(self, nth: usize, count: usize, is_whole: bool) -> String {
        let more = if is_whole { "" } else { " …" };
        match self {
            Self::English => format!("{nth} of {count}{more}"),
            Self::Chinese => format!("第 {nth} 处，共 {count} 处{more}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Needle;

    fn found<'a>(needle: &str, text: &'a str, marks: &str) -> Vec<&'a str> {
        let needle = Needle::new(needle);
        let found = needle.find_in(text, marks).map(|range| &text[range]);
        found.collect()
    }

    #[test]
    fn text_is_found_in_any_case_and_across_lines() {
        assert_eq!(found("ab", "Abc AB a b", ""), ["Ab", "AB"]);
        assert_eq!(found("aa", "aaaaa", ""), ["aa", "aa"]);
        assert_eq!(found("the end", "to the\nend", ""), ["the\nend"]);
        assert_eq!(
            found("解码器", "修好解码器，解码器", ""),
            ["解码器", "解码器"]
        );
        assert!(found("", "anything", "").is_empty());
    }

    #[test]
    fn marks_do_not_come_between_letters() {
        assert_eq!(
            found("odd thing", "the **odd** thing", "*"),
            ["odd** thing"]
        );
        assert!(found("odd thing", "the **odd** thing", "").is_empty());
        assert_eq!(found("a*b", "a*b", "*"), ["a*b"]);
    }
}
