//! Keys by the names that web pages know them by.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{MenuKey, Modifiers};

/// A key as a page learns of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Key {
    /// What the page sees in `KeyboardEvent.key`: `Enter`, `ArrowDown`, or the character that
    /// the key types with these modifiers.
    pub name: String,
    pub modifiers: Modifiers,
}

const NAMED: [(&str, u32, Option<MenuKey>); 14] = [
    ("Backspace", 8, None),
    ("Tab", 9, None),
    ("Enter", 13, Some(MenuKey::Enter)),
    ("Escape", 27, Some(MenuKey::Escape)),
    ("PageUp", 33, Some(MenuKey::PageUp)),
    ("PageDown", 34, Some(MenuKey::PageDown)),
    ("End", 35, Some(MenuKey::End)),
    ("Home", 36, Some(MenuKey::Home)),
    ("ArrowLeft", 37, Some(MenuKey::Left)),
    ("ArrowUp", 38, Some(MenuKey::Up)),
    ("ArrowRight", 39, Some(MenuKey::Right)),
    ("ArrowDown", 40, Some(MenuKey::Down)),
    ("Insert", 45, None),
    ("Delete", 46, None),
];

impl Key {
    /// Reads a key with its modifiers, such as `Control+Shift+ArrowDown`, `a` or `Control++`.
    /// `None` if there is no such key.
    pub fn parse(text: &str) -> Option<Self> {
        let mut modifiers = Modifiers::default();
        let mut name = text;
        while let Some((modifier, rest)) = name.split_once('+')
            && !rest.is_empty()
        {
            match modifier {
                "Alt" => modifiers.alt = true,
                "Control" => modifiers.control = true,
                "Meta" => modifiers.meta = true,
                "Shift" => modifiers.shift = true,
                _ => return None,
            }
            name = rest;
        }
        let name = if name == "Space" { " " } else { name };
        let is_character = name.chars().count() == 1;
        let key = Self {
            name: name.to_owned(),
            modifiers,
        };
        (is_character || key.number() != 0).then_some(key)
    }

    /// What lists and menus make of this key.
    pub(crate) fn in_menu(&self) -> Option<MenuKey> {
        let named = NAMED.iter().find(|(name, ..)| *name == self.name);
        named.and_then(|(_, _, key)| *key)
    }

    /// The parameters with which the browser is told that the key goes down or up.
    pub(crate) fn event(&self, down: bool) -> Value {
        let Modifiers {
            alt,
            control,
            meta,
            shift,
        } = self.modifiers;
        let types = !(alt || control || meta);
        let text = match self.name.as_str() {
            "Enter" => "\r",
            name if types && name.chars().count() == 1 => name,
            _ => "",
        };
        let kind = match (down, text) {
            (false, _) => "keyUp",
            (true, "") => "rawKeyDown",
            (true, _) => "keyDown",
        };
        json!({
            "type": kind,
            "key": self.name,
            "code": self.code(),
            "windowsVirtualKeyCode": self.number(),
            "text": if down { text } else { "" },
            "modifiers": u8::from(alt) + 2 * u8::from(control) + 4 * u8::from(meta) + 8 * u8::from(shift),
        })
    }

    /// The number that Windows gave the key, which pages and the browser's editor still use.
    /// 0 if there is none.
    fn number(&self) -> u32 {
        if let Some((_, number, _)) = NAMED.iter().find(|(name, ..)| *name == self.name) {
            return *number;
        }
        if let Some(number) = self.function() {
            return 111 + number;
        }
        match self.name.as_bytes() {
            [key] if key.is_ascii_alphanumeric() || *key == b' ' => key.to_ascii_uppercase().into(),
            _ => 0,
        }
    }

    /// Where the key is on a US keyboard, as far as that can be told from its name.
    fn code(&self) -> String {
        match self.name.as_bytes() {
            [b' '] => "Space".into(),
            [key] if key.is_ascii_alphabetic() => {
                format!("Key{}", key.to_ascii_uppercase() as char)
            }
            [key] if key.is_ascii_digit() => format!("Digit{}", *key as char),
            [_] => String::new(),
            _ => self.name.clone(),
        }
    }

    /// 1 to 12 for F1 to F12.
    fn function(&self) -> Option<u32> {
        let number = self.name.strip_prefix('F')?.parse().ok()?;
        (1..=12).contains(&number).then_some(number)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_read_with_their_modifiers() {
        let read = |text| Key::parse(text).map(|key| (key.name, key.modifiers));
        let none = Modifiers::default();
        let control = Modifiers {
            control: true,
            ..none
        };
        let both = Modifiers {
            shift: true,
            ..control
        };
        assert_eq!(read("Enter"), Some(("Enter".into(), none)));
        assert_eq!(read("Control+a"), Some(("a".into(), control)));
        assert_eq!(read("Control+Shift+End"), Some(("End".into(), both)));
        assert_eq!(read("Control++"), Some(("+".into(), control)));
        assert_eq!(read("+"), Some(("+".into(), none)));
        assert_eq!(read("中"), Some(("中".into(), none)));
        for wrong in ["", "Return", "Strg+a", "F13", "Control+"] {
            assert_eq!(read(wrong), None, "{wrong}");
        }
    }
}
