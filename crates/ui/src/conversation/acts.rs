//! What an agent has done with mia's own tools: a line for each kind, in which the names of items,
//! workers and whoever got a message lead there.

use gpui_kit::{base, component::StyledExt as _, prelude::*, *};
use mia_domain::Matter;
use mia_language::acts::{Acts, Name, Piece};

use super::{Conversation, find::Part, steps::in_card};
use crate::{
    ActivePalette as _, Icon, KeyboardRing as _, Sign, TextSize as _, height, pill, pt, radius,
    sign,
    window::{desk::Desk, entries::picture},
    work_icon,
};

impl Conversation {
    pub(super) fn acts(&mut self, acts: Acts, cx: &mut Context<Self>) -> AnyElement {
        let p = cx.palette();
        let mut places = acts.places().iter().copied();
        let found = places.find(|place| self.is_found(*place, Part::Title));
        let bring = found.and_then(|place| self.bring(place, Part::Title));
        let name = |(nth, name): (usize, &Name)| {
            let text = SharedString::from(name.text.clone());
            let Some(goal) = name.goal else {
                return div().min_w_0().truncate().child(text).into_any_element();
            };
            base::Button::new(("name", nth))
                .accessibility_label(text.clone())
                .min_w_0()
                .rounded(radius::CONTROL)
                .keyboard_ring(cx)
                .child(pill(picture_of(goal, self.desk.read(cx), cx), text, cx))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.desk.update(cx, |desk, cx| open(goal, desk, cx));
                }))
                .into_any_element()
        };
        let piece = |(nth, piece)| {
            let piece = match piece {
                Piece::Words(words) => vec![div().flex_none().child(words).into_any_element()],
                Piece::Names(names) => names.iter().enumerate().map(name).collect(),
            };
            div().id(nth).h_flex().min_w_0().gap(pt(6.)).children(piece)
        };
        let pieces = acts.sentence().pieces().into_iter().enumerate();
        in_card(div())
            .id(("acts", acts.places()[0].unsigned_abs()))
            .role(Role::Group)
            .aria_label(acts.sentence().text())
            .test_support()
            .relative()
            .children(bring)
            .h_flex()
            .min_h(height::CONTROL)
            .rounded(radius::CONTROL)
            .detail()
            .text_color(p.soft)
            .when(found.is_some(), |line| line.bg(p.quiet))
            .child(work_icon(acts.work(), cx).flex_none())
            .children(pieces.map(piece))
            .into_any_element()
    }
}

fn picture_of(goal: Matter, desk: &Desk, cx: &App) -> AnyElement {
    let icon = match goal {
        Matter::Item(item) => {
            let item = desk.workbench().item(item);
            let state = item.map_or(Sign::Unknown, |item| item.state().into());
            return sign(state, pt(13.), cx);
        }
        Matter::Session(session) => match desk.workbench().session(session) {
            Some(session) => return picture(session, desk.workbench(), pt(16.), cx),
            None => Icon::Agent,
        },
        Matter::Page(..) => Icon::Browser,
        Matter::Chain(_) => Icon::Messages,
        Matter::Automation(_) => Icon::Automations,
        Matter::Mission(_) => Icon::Team,
    };
    let icon = icon.regular().text_color(cx.palette().soft);
    icon.into_any_element()
}

fn open(goal: Matter, desk: &mut Desk, cx: &mut Context<Desk>) {
    match goal {
        Matter::Item(item) => desk.open_item(item, cx),
        Matter::Session(session) => desk.open(session, cx),
        Matter::Page(session, page) => desk.open_page(session, page, cx),
        Matter::Chain(chain) => desk.open_chain(chain, cx),
        Matter::Automation(automation) => desk.open_automation(automation, cx),
        Matter::Mission(mission) => desk.open(mission, cx),
    }
}
