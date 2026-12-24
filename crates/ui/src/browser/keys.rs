use gpui_kit::{Keystroke, Modifiers, MouseButton};
use mia_browser::{Button, Key};

/// The key as a page knows it. `None` if pages know no such key.
pub fn key_of(keystroke: &Keystroke) -> Option<Key> {
    let modifiers = modifiers_of(keystroke.modifiers);
    let name = match keystroke.key.as_str() {
        "space" => " ",
        "enter" => "Enter",
        "tab" => "Tab",
        "backspace" => "Backspace",
        "escape" => "Escape",
        "up" => "ArrowUp",
        "down" => "ArrowDown",
        "left" => "ArrowLeft",
        "right" => "ArrowRight",
        "home" => "Home",
        "end" => "End",
        "pageup" => "PageUp",
        "pagedown" => "PageDown",
        "insert" => "Insert",
        "delete" => "Delete",
        key => {
            let is_character = |text: &str| text.chars().count() == 1;
            let typed = keystroke
                .key_char
                .as_deref()
                .filter(|text| is_character(text));
            let name = match typed {
                Some(typed) => typed.to_owned(),
                None if modifiers.shift && is_character(key) => key.to_uppercase(),
                None if is_character(key) => key.to_owned(),
                None => function(key)?,
            };
            return Some(Key { name, modifiers });
        }
    };
    let name = name.to_owned();
    Some(Key { name, modifiers })
}

/// F1 to F12, which pages write large.
fn function(key: &str) -> Option<String> {
    let number: u32 = key.strip_prefix('f')?.parse().ok()?;
    (1..=12).contains(&number).then(|| format!("F{number}"))
}

pub fn modifiers_of(modifiers: Modifiers) -> mia_browser::Modifiers {
    let Modifiers {
        shift,
        alt,
        control,
        platform,
        ..
    } = modifiers;
    mia_browser::Modifiers {
        shift,
        alt,
        control,
        meta: platform,
    }
}

pub fn button_of(button: MouseButton) -> Option<Button> {
    match button {
        MouseButton::Left => Some(Button::Left),
        MouseButton::Middle => Some(Button::Middle),
        MouseButton::Right => Some(Button::Right),
        MouseButton::Navigate(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_learns_what_a_key_types_and_which_were_held() {
        let read = |text: &'static str, types: Option<&str>| {
            let mut keystroke = Keystroke::parse(text).unwrap();
            keystroke.key_char = types.map(str::to_owned);
            let key = key_of(&keystroke)?;
            let held = key.modifiers;
            Some((key.name, held.control, held.shift))
        };
        let key = |name: &str, control, shift| Some((name.to_owned(), control, shift));
        assert_eq!(read("a", Some("a")), key("a", false, false));
        assert_eq!(read("shift-a", Some("A")), key("A", false, true));
        assert_eq!(read("e", Some("é")), key("é", false, false));
        assert_eq!(read("ctrl-a", None), key("a", true, false));
        assert_eq!(read("ctrl-shift-t", None), key("T", true, true));
        assert_eq!(read("space", Some(" ")), key(" ", false, false));
        assert_eq!(read("pagedown", None), key("PageDown", false, false));
        assert_eq!(read("f5", None), key("F5", false, false));
        assert_eq!(read("f13", None), None);
    }
}
