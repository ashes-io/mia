use std::rc::Rc;

use gpui_kit::{base, component::StyledExt as _, prelude::*, *};
use mia_domain::{Face, Hue, Presence, Shape};

use crate::{
    ActiveLanguage as _, ActivePalette as _, BotFace, KeyboardRing as _, Language,
    colors::hue_color, pt, radius,
};

/// Changes the ears and the hue of a face. `on_change` gets the face as the user wants it.
pub fn face_picker(
    face: Face,
    on_change: impl Fn(Face, &mut Window, &mut App) + 'static,
    cx: &App,
) -> impl IntoElement {
    let l = cx.language();
    let p = cx.palette();
    let on_change = Rc::new(on_change);
    let option = |id: ElementId, name: &'static str, wanted: Face, chosen: bool| {
        let on_change = on_change.clone();
        base::Radio::new(id)
            .accessibility_label(name)
            .checked(chosen)
            .on_change(move |_, _, window, cx| on_change(wanted, window, cx))
            .keyboard_ring(cx)
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
    };
    let shapes = Shape::ALL.map(|shape| {
        let chosen = face.shape == shape;
        let wanted = Face { shape, ..face };
        let id = ElementId::named_usize("shape", shape as usize);
        option(id.clone(), l.ears(shape), wanted, chosen)
            .size(pt(32.))
            .rounded(radius::CONTROL)
            .map(|it| match chosen {
                true => it.bg(p.selected),
                false => it.hover(|it| it.bg(p.hover)),
            })
            .child(BotFace::new((id, "face"), wanted, Presence::Idle, pt(24.)))
    });
    let hues = Hue::ALL.map(|hue| {
        let chosen = face.hue == hue;
        let id = ElementId::named_usize("hue", hue as usize);
        let color = hue_color(hue);
        // The ring around the chosen one leaves a gap, so that it shows beside its own colour.
        option(id, l.hue(hue), Face { hue, ..face }, chosen)
            .size(pt(22.))
            .rounded_full()
            .border_2()
            .border_color(if chosen { p.blue.sign } else { p.ink.alpha(0.) })
            .child(div().size(pt(15.)).rounded_full().bg(color))
    });
    div()
        .v_flex()
        .items_center()
        .gap(pt(6.))
        .child(
            base::RadioGroup::new("shapes")
                .aria_label(l.pick("Ears", "耳朵"))
                .axis(Axis::Horizontal)
                .flex()
                .gap(pt(3.))
                .children(shapes),
        )
        .child(
            base::RadioGroup::new("hues")
                .aria_label(l.pick("Colour", "颜色"))
                .axis(Axis::Horizontal)
                .flex()
                .gap(pt(3.))
                .children(hues),
        )
}

impl Language {
    fn ears(self, shape: Shape) -> &'static str {
        match shape {
            Shape::Pointed => self.pick("Pointed ears", "尖耳朵"),
            Shape::Round => self.pick("Round ears", "圆耳朵"),
            Shape::Tall => self.pick("Tall ears", "长耳朵"),
            Shape::Folded => self.pick("Folded ears", "垂耳朵"),
        }
    }

    fn hue(self, hue: Hue) -> &'static str {
        match hue {
            Hue::Celadon => self.pick("Celadon", "青瓷"),
            Hue::Amber => self.pick("Amber", "琥珀"),
            Hue::Periwinkle => self.pick("Periwinkle", "长春花"),
            Hue::Lilac => self.pick("Lilac", "丁香"),
            Hue::Moss => self.pick("Moss", "苔藓"),
            Hue::Lagoon => self.pick("Lagoon", "湖水"),
            Hue::Sand => self.pick("Sand", "沙土"),
            Hue::Pebble => self.pick("Pebble", "卵石"),
        }
    }
}
