//! English in other letters and half as long again. In a window that speaks it, a text that is not
//! in the catalogues stands out, and so does a place that is too narrow for a longer language.

use std::borrow::Cow;

/// Doubles every second letter. What follows a `%` is for a program to read.
pub fn stretch(words: &str) -> Cow<'_, str> {
    let mut stretched = String::with_capacity(words.len() * 3);
    let (mut letters, mut is_code) = (0, false);
    for letter in words.chars() {
        if is_code || !letter.is_ascii_alphabetic() {
            stretched.push(letter);
            is_code = letter == '%' || is_code && letter == '-';
            continue;
        }
        let strange = strange(letter);
        stretched.push(strange);
        letters += 1;
        if letters % 2 == 0 {
            stretched.push(strange);
        }
    }
    stretched.into()
}

/// A letter that reads like this one and is another.
fn strange(letter: char) -> char {
    const STRANGE: [(&str, &str); 2] = [
        ("abcdefghijklmnopqrstuvwxyz", "áƀçđéƒĝĥíĵķĺɱñóþɋŕšţúṽŵẋýž"),
        ("ABCDEFGHIJKLMNOPQRSTUVWXYZ", "ÁƁÇĐÉƑĜĤÍĴĶĹṀÑÓÞɊŔŠŢÚṼŴẊÝŽ"),
    ];
    let pairs = STRANGE
        .iter()
        .flat_map(|(known, strange)| known.chars().zip(strange.chars()));
    let found = pairs.into_iter().find(|(known, _)| *known == letter);
    found.map_or(letter, |(_, strange)| strange)
}

#[cfg(test)]
mod tests {
    use crate::Language;

    #[test]
    fn a_text_gets_longer_and_what_stands_in_it_stays() {
        let l = Language::PSEUDO;
        assert_eq!(l.theme_dark(), "Đááŕķķ");
        assert_eq!(l.merge_into("main"), "Ṁééŕĝĝé ííñţţó main");
    }
}
