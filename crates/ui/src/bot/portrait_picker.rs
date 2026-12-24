use std::rc::Rc;

use gpui_kit::{base, prelude::*, *};
use mia_domain::{Character, Portrait};

use crate::{ActiveLanguage as _, ActivePalette as _, KeyboardRing as _, portrait, pt};

/// All characters, of which the bot is one. `on_change` gets the one that the user wants.
pub fn portrait_picker(
    current: Portrait,
    on_change: impl Fn(Portrait, &mut Window, &mut App) + 'static,
    cx: &App,
) -> impl IntoElement {
    let l = cx.language();
    let ring = cx.palette().blue.sign;
    let on_change = Rc::new(on_change);
    let characters = Character::all().map(|character| {
        let wanted = Portrait::Drawn(character);
        let is_chosen = wanted == current;
        let on_change = on_change.clone();
        base::Radio::new(character.name())
            .accessibility_label(l.character(character.name()))
            .checked(is_chosen)
            .on_change(move |_, _, window, cx| on_change(wanted, window, cx))
            .keyboard_ring(cx)
            .flex_none()
            .cursor_pointer()
            .p(pt(2.))
            .rounded(pt(8.))
            .when(is_chosen, |it| it.bg(ring))
            .child(portrait(wanted, pt(26.)))
    });
    base::RadioGroup::new("portraits")
        .aria_label(l.portrait())
        .axis(Axis::Horizontal)
        .flex()
        .flex_wrap()
        .justify_center()
        .gap(pt(1.))
        .children(characters)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use mia_domain::Character;

    use crate::Language;

    #[test]
    fn every_character_has_a_name_of_its_own_in_every_language() {
        for l in Language::ALL {
            let names = Character::all().map(|it| l.character(it.name()));
            let mut names: HashSet<_> = names.collect();
            names.insert(l.character("nobody"));
            assert_eq!(names.len(), 49);
        }
    }
}
