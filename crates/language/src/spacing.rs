//! The spaces that Chinese text has around words and numbers of another script. The catalogues
//! leave them out.

use std::borrow::Cow;

use super::is_cjk;

/// Fluent puts these around whatever stands for a variable.
pub const MARKS: [char; 2] = ['\u{2068}', '\u{2069}'];

/// Sets the spaces in the words of a catalogue.
pub fn within(words: &str) -> Cow<'_, str> {
    set(words, |_| true).into()
}

/// Sets the spaces around what stands for a variable, which itself stays as it is.
pub fn around(said: &str) -> String {
    set(said, |is_at_mark| is_at_mark)
}

fn set(text: &str, is_open: impl Fn(bool) -> bool) -> String {
    let mut spaced = String::with_capacity(text.len());
    let mut is_at_mark = false;
    for next in text.chars() {
        if MARKS.contains(&next) {
            is_at_mark = true;
            continue;
        }
        let last = spaced.chars().next_back();
        if is_open(is_at_mark) && last.is_some_and(|last| are_apart(last, next)) {
            spaced.push(' ');
        }
        spaced.push(next);
        is_at_mark = false;
    }
    spaced
}

fn are_apart(one: char, other: char) -> bool {
    let is_word = |it| is_cjk(it) && !matches!(it, '\u{3000}'..='\u{303F}');
    // Signs that words of another script begin or end with. Those of Markdown are not among them.
    let is_sign = |it| "/~#@$%+&_.".contains(it);
    let is_foreign = |it: char| is_sign(it) || it.is_alphanumeric() && !is_cjk(it);
    is_word(one) && is_foreign(other) || is_foreign(one) && is_word(other)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_of_another_script_are_set_apart() {
        for (written, read) in [
            ("合并到main", "合并到 main"),
            ("mia已经在运行", "mia 已经在运行"),
            ("比如/home/you/project。", "比如 /home/you/project。"),
            ("已经 有了 mia 的", "已经 有了 mia 的"),
            ("看不懂“x”，再试", "看不懂“x”，再试"),
            ("**先弄懂**，读`x`", "**先弄懂**，读`x`"),
            ("用Ctrl K、F6。Escape停下", "用 Ctrl K、F6。Escape 停下"),
        ] {
            assert_eq!(within(written), read);
        }
    }

    #[test]
    fn only_a_foreign_name_is_set_apart() {
        for (name, sentence) in [
            ("阿青", "让阿青继续"),
            ("Celia", "让 Celia 继续"),
            ("小Q", "让小Q 继续"),
            ("Q仔", "让 Q仔继续"),
        ] {
            let [open, close] = MARKS;
            assert_eq!(around(&format!("让{open}{name}{close}继续")), sentence);
        }
        assert_eq!(around("\u{2068}\u{2068}3\u{2069}件\u{2069}"), "3 件");
    }
}
