//! Uses the window as a user does with the mouse and the keyboard. The window draws after each
//! step, because what the next one meets depends on that.

use gpui_kit::{
    App, InputEvent as _, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput, Point, ScrollDelta,
    ScrollEvent, Window, point, px, test::TestWindowExt as _,
};

fn tell(window: &mut Window, event: PlatformInput, cx: &mut App) {
    window.dispatch_event(event, cx);
    window.render_frame(cx);
}

pub fn point_at(
    window: &mut Window,
    position: Point<Pixels>,
    pressed_button: Option<MouseButton>,
    cx: &mut App,
) {
    let event = MouseMoveEvent {
        position,
        pressed_button,
        modifiers: Modifiers::default(),
    };
    tell(window, event.to_platform_input(), cx);
}

pub fn click(
    window: &mut Window,
    at: Point<Pixels>,
    button: MouseButton,
    times: u32,
    cx: &mut App,
) {
    point_at(window, at, None, cx);
    for nth in 1..=times {
        press_button(window, at, button, nth, cx);
        release_button(window, at, button, nth, cx);
    }
}

pub fn drag(
    window: &mut Window,
    from: Point<Pixels>,
    to: Point<Pixels>,
    button: MouseButton,
    cx: &mut App,
) {
    /// What is dragged begins to move after a few pixels, and what it is dragged over wants to
    /// see it come.
    const STEPS: u8 = 8;
    point_at(window, from, None, cx);
    press_button(window, from, button, 1, cx);
    for step in 1..=STEPS {
        let way = f32::from(step) / f32::from(STEPS);
        let position = point(
            from.x + (to.x - from.x) * way,
            from.y + (to.y - from.y) * way,
        );
        point_at(window, position, Some(button), cx);
    }
    release_button(window, to, button, 1, cx);
}

fn press_button(
    window: &mut Window,
    position: Point<Pixels>,
    button: MouseButton,
    nth: u32,
    cx: &mut App,
) {
    let event = MouseDownEvent {
        button,
        position,
        modifiers: Modifiers::default(),
        click_count: nth as usize,
        first_mouse: false,
    };
    tell(window, event.to_platform_input(), cx);
}

fn release_button(
    window: &mut Window,
    position: Point<Pixels>,
    button: MouseButton,
    nth: u32,
    cx: &mut App,
) {
    let event = MouseUpEvent {
        button,
        position,
        modifiers: Modifiers::default(),
        click_count: nth as usize,
    };
    tell(window, event.to_platform_input(), cx);
}

pub fn scroll(window: &mut Window, position: Point<Pixels>, down: f32, cx: &mut App) {
    point_at(window, position, None, cx);
    let event = ScrollEvent {
        position,
        delta: ScrollDelta::Pixels(point(px(0.), px(-down))),
        ..Default::default()
    };
    tell(window, event.to_platform_input(), cx);
}

pub fn press(window: &mut Window, key: Keystroke, cx: &mut App) {
    // As from a real keyboard, these two do not come as text as well.
    if matches!(&*key.key, "enter" | "tab") {
        let event = KeyDownEvent {
            keystroke: key.clone(),
            is_held: false,
            prefer_character_input: false,
        };
        window.dispatch_event(event.to_platform_input(), cx);
    } else {
        window.dispatch_keystroke(key.clone(), cx);
    }
    // Buttons do their work when the key comes up.
    let event = KeyUpEvent { keystroke: key };
    tell(window, event.to_platform_input(), cx);
}

/// Writes where the keyboard is, all at once as an input method does.
pub fn write(window: &mut Window, text: &str, cx: &mut App) {
    let text = Keystroke {
        key_char: Some(text.into()),
        ..Default::default()
    };
    window.dispatch_keystroke(text, cx);
    window.render_frame(cx);
}

/// Reads a key with its modifiers, by the names that web pages have for them: `Enter`,
/// `Control+Shift+ArrowDown`, `a`.
pub fn key(text: &str) -> Option<Keystroke> {
    let mut modifiers = Modifiers::default();
    let mut name = text;
    while let Some((modifier, rest)) = name.split_once('+')
        && !rest.is_empty()
    {
        match modifier {
            "Alt" => modifiers.alt = true,
            "Control" => modifiers.control = true,
            "Meta" => modifiers.platform = true,
            "Shift" => modifiers.shift = true,
            _ => return None,
        }
        name = rest;
    }
    let mut key_char = None;
    let key = match name {
        "Enter" | "Tab" | "Escape" | "Backspace" | "Delete" | "Insert" | "Home" | "End"
        | "PageUp" | "PageDown" | "Space" => name.to_lowercase(),
        "ArrowUp" | "ArrowDown" | "ArrowLeft" | "ArrowRight" => name[5..].to_lowercase(),
        _ if name.chars().count() == 1 => {
            let key = name.to_lowercase();
            modifiers.shift |= key != name;
            let types = !(modifiers.alt || modifiers.control || modifiers.platform);
            key_char = types.then(|| name.into());
            key
        }
        _ => {
            let number: u8 = name.strip_prefix('F')?.parse().ok()?;
            (1..=12).contains(&number).then(|| format!("f{number}"))?
        }
    };
    Some(Keystroke {
        modifiers,
        key,
        key_char,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_have_the_names_that_web_pages_know() {
        let read = |text| key(text).map(|key| key.unparse(gpui_kit::OperatingSystem::Linux));
        for (name, expected) in [
            ("Enter", "enter"),
            ("ArrowDown", "down"),
            ("Control+Shift+ArrowUp", "ctrl-shift-up"),
            ("Control+a", "ctrl-a"),
            ("A", "shift-a"),
            ("Alt+F4", "alt-f4"),
            ("Control++", "ctrl-+"),
        ] {
            assert_eq!(read(name).as_deref(), Some(expected), "{name}");
        }
        assert_eq!(key("中").unwrap().key_char.as_deref(), Some("中"));
        assert_eq!(key("A").unwrap().key_char.as_deref(), Some("A"));
        assert_eq!(key("Control+a").unwrap().key_char, None);
        for wrong in ["", "Return", "Strg+a", "F13", "Control+"] {
            assert_eq!(key(wrong), None, "{wrong}");
        }
    }
}
