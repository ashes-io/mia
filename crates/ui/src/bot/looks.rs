use std::rc::Rc;

use gpui_kit::{
    base,
    component::{StyledExt as _, popover::Popover},
    prelude::*,
    *,
};
use mia_domain::{Animal, Character, Person, Portrait};
use uuid::Uuid;

use crate::{
    ActiveLanguage as _, ActivePalette as _, Icon, KeyboardRing as _, Measures as _, TextSize as _,
    height, icon_button, portrait, pt, small_button, small_heading,
};

/// How many characters stand beside each other.
const BESIDE: u16 = 8;

/// Below this width of the window, in points, there is only room for smaller ones.
const NARROW: f32 = 500.;

type OnPick = Rc<dyn Fn(Portrait, &mut Window, &mut App)>;

/// A button that lets the user pick whom a bot looks like. It shows everybody of both sets, and
/// stays open so that several can be tried. `others` are the portraits of the other bots, which
/// chance leaves out.
pub fn looks(
    current: Portrait,
    others: Vec<Portrait>,
    on_pick: impl Fn(Portrait, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Popover {
    let l = cx.language();
    let on_pick: OnPick = Rc::new(on_pick);
    let others: Rc<[Portrait]> = others.into();
    let change = small_button("change-looks", l.change_this())
        .accessibility_label(l.change_looks())
        .bg(cx.palette().card);
    Popover::new("looks")
        .trigger(Styled::rounded(change, height::SMALL / 2.))
        .p(pt(13.))
        .content(move |_, window, cx| {
            let room = cx.points(window.viewport_size().width);
            let size = if room < NARROW {
                pt(34.)
            } else {
                height::DOUBLE
            };
            let popover = cx.entity();
            let close = icon_button("close-looks", Icon::Close.regular(), l.close()).on_click(
                move |_, window, cx| {
                    popover.update(cx, |popover, cx| popover.dismiss(window, cx));
                },
            );
            let chance = {
                let (on_pick, others) = (on_pick.clone(), others.clone());
                small_button("chance", l.anybody())
                    .icon(Icon::Chance.regular())
                    .on_click(move |_, window, cx| {
                        let dice = Uuid::now_v7().as_u128();
                        on_pick(current.another(dice, &others), window, cx);
                    })
            };
            let people = Person::ALL.iter().copied().map(Character::Person).collect();
            let animals = Animal::ALL.iter().copied().map(Character::Animal).collect();
            div()
                .v_flex()
                .gap(pt(6.))
                .text_color(cx.palette().ink)
                .child(
                    div()
                        .h_flex()
                        .gap(pt(6.))
                        .child(small_heading(l.change_looks()).flex_1())
                        .child(chance)
                        .child(close),
                )
                .child(set(
                    "people",
                    l.people(),
                    people,
                    current,
                    size,
                    &on_pick,
                    cx,
                ))
                .child(set(
                    "animals",
                    l.animals(),
                    animals,
                    current,
                    size,
                    &on_pick,
                    cx,
                ))
        })
}

/// Everybody of a set, under its name.
fn set(
    id: &'static str,
    name: &'static str,
    characters: Vec<Character>,
    current: Portrait,
    size: Rems,
    on_pick: &OnPick,
    cx: &App,
) -> impl IntoElement + use<> {
    let l = cx.language();
    let p = cx.palette();
    let characters = characters.into_iter().map(|character| {
        let wanted = Portrait::Drawn(character);
        let is_chosen = wanted == current;
        let on_pick = on_pick.clone();
        base::Radio::new(character.name())
            .accessibility_label(l.character(character.name()))
            .checked(is_chosen)
            .on_change(move |_, _, window, cx| on_pick(wanted, window, cx))
            .keyboard_ring(cx)
            .flex_none()
            .cursor_pointer()
            .p(pt(2.))
            .rounded(pt(13.))
            .border_2()
            .border_color(match is_chosen {
                true => p.blue.sign,
                false => transparent_black().into(),
            })
            .hover(|it| it.bg(p.hover))
            .child(portrait(wanted, size))
    });
    let characters: Vec<_> = characters.collect();
    div()
        .v_flex()
        .gap(pt(4.))
        .child(div().detail().text_color(p.faint).child(name))
        .child(
            base::RadioGroup::new(id)
                .aria_label(name)
                .axis(Axis::Horizontal)
                .grid()
                .grid_cols(BESIDE)
                .gap(pt(4.))
                .children(characters),
        )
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
