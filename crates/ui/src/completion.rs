//! Draws what can complete the word at the cursor.

use std::rc::Rc;

use gpui_kit::{
    base,
    component::{Icon as Drawing, StyledExt as _, input::TextareaState},
    prelude::*,
    *,
};
use mia_language::completion::{Begun, MentionCandidate, Offer};

use crate::{ActivePalette as _, Icon, STRONG, TextSize as _, portrait, pt, radius};

type Mentions = Rc<dyn Fn(&App) -> Vec<MentionCandidate>>;
type Files = Rc<dyn Fn(&mut App) -> Task<Vec<String>>>;

/// Where a field gets what it offers after `@`.
#[derive(Clone, Default)]
pub struct Sources {
    pub mentions: Option<Mentions>,
    pub files: Option<Files>,
}

/// What the user has begun to write. `None` if there is nothing to complete at the cursor.
pub fn begun_in(state: &TextareaState) -> Option<Begun> {
    if !state.is_editable() || state.is_composing() || !state.selected_range().is_empty() {
        return None;
    }
    Begun::at(&state.value(), state.cursor())
}

fn picture(offer: &Offer, cx: &App) -> Option<AnyElement> {
    let p = cx.palette();
    let sign = |icon: Drawing| {
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(pt(18.))
            .rounded(pt(18.) * 0.24)
            .bg(p.quiet)
            .child(icon.size(pt(12.)).text_color(p.soft))
            .into_any_element()
    };
    Some(match offer {
        Offer::Somebody(MentionCandidate {
            portrait: Some(whose),
            ..
        }) => portrait(*whose, pt(18.)).into_any_element(),
        Offer::Somebody(_) => sign(Icon::People.regular()),
        Offer::File(_) => sign(Icon::Read.regular()),
        Offer::Command(_) => return None,
    })
}

/// One line of what is offered. Whoever shows it says what a click does.
pub fn line(offer: &Offer, nth: usize, is_selected: bool, cx: &App) -> base::Button {
    let p = cx.palette();
    let is_command = matches!(offer, Offer::Command(_));
    let (label, hint) = (offer.label(), offer.hint().map(str::to_owned));
    let name = hint
        .iter()
        .fold(label.clone(), |name, hint| name + " " + hint);
    let spoken = match offer.detail() {
        Some(detail) => format!("{name} ({detail})"),
        None => name,
    };
    let label = div()
        .min_w_0()
        .truncate()
        .list()
        .font_weight(STRONG)
        .text_color(p.ink)
        .child(label);
    let label = div()
        .h_flex()
        .min_w_0()
        .gap(pt(6.))
        // All descriptions begin at the same place.
        .when(is_command, |it| it.flex_none().w(pt(190.)))
        .child(label.when(is_command, |label| label.flex_none()))
        .children(hint.map(|hint| {
            let hint = div().min_w_0().truncate().child(hint);
            hint.second().text_color(p.faint)
        }));
    let detail = offer.detail().map(|detail| {
        let detail = div().min_w_0().truncate().child(detail.to_owned());
        let detail = detail.second().text_color(p.faint);
        match offer {
            Offer::Somebody(_) => detail.ml_auto().max_w(pt(120.)),
            Offer::File(_) => detail.ml_auto(),
            Offer::Command(_) => detail.flex_1(),
        }
    });
    base::Button::new(("completion", nth))
        .role(Role::ListBoxOption)
        .accessibility_label(spoken)
        .aria_selected(is_selected)
        .w_full()
        .justify_start()
        .flex_none()
        .h(pt(28.))
        .px(pt(8.))
        .gap(pt(8.))
        .rounded(radius::CONTROL)
        .when(is_selected, |row| row.bg(p.quiet))
        .hover(|row| row.bg(p.quiet))
        .children(picture(offer, cx))
        .child(label)
        .children(detail)
}
