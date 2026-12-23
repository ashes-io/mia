use std::rc::Rc;

use gpui_kit::{
    component::{
        StyledExt as _,
        animation::ease_out_cubic,
        button::{Button, ButtonCustomVariant, ButtonVariants as _},
    },
    prelude::*,
    *,
};
use mia_domain::{Decision, Face};

use super::button;
use crate::{ActivePalette as _, BotFace, Eyes, TextSize as _, theme::MOVE};

type OnAnswer = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// Something the user has to decide, answered on the spot. The only place where seal is used
/// for a button.
#[derive(IntoElement)]
pub struct DecisionCard {
    id: ElementId,
    decision: Decision,
    asker: Option<(Face, Eyes, SharedString)>,
    command: Option<SharedString>,
    detail: Option<SharedString>,
    on_answer: OnAnswer,
}

impl DecisionCard {
    /// `on_answer` is told which of the decision's answers was chosen.
    pub fn new(
        id: impl Into<ElementId>,
        decision: Decision,
        on_answer: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            decision,
            asker: None,
            command: None,
            detail: None,
            on_answer: Rc::new(on_answer),
        }
    }

    /// Who asks, and about what. Left out where the card stands in the asker's own session.
    pub fn asker(mut self, face: Face, eyes: Eyes, about: impl Into<SharedString>) -> Self {
        self.asker = Some((face, eyes, about.into()));
        self
    }

    /// The command the user is asked to allow, shown as it will run.
    pub fn command(mut self, command: impl Into<SharedString>) -> Self {
        self.command = Some(command.into());
        self
    }

    /// What helps to decide.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }
}

impl RenderOnce for DecisionCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.palette();
        let id = self.id;
        let question = SharedString::from(self.decision.question);
        let answers = self
            .decision
            .answers
            .into_iter()
            .enumerate()
            .map(|(nth, answer)| {
                let on_answer = self.on_answer.clone();
                let button = match answer.recommended {
                    true => recommended(nth, answer.text, cx),
                    false => button(nth, answer.text),
                };
                button.on_click(move |_, window, cx| on_answer(nth, window, cx))
            });

        div()
            .id(id.clone())
            .role(Role::Group)
            .aria_label(question.clone())
            .test_support()
            .relative()
            .v_flex()
            .gap(px(10.))
            .p(px(14.))
            .rounded(px(10.))
            .bg(p.seal_tint)
            .text_color(p.ink)
            .children(self.asker.map(|(face, eyes, about)| {
                div()
                    .h_flex()
                    .gap(px(8.))
                    .child(BotFace::new("face", face, eyes, px(26.)))
                    .child(div().truncate().list().text_color(p.soft).child(about))
            }))
            .child(div().name().font_weight(FontWeight::MEDIUM).child(question))
            .children(self.command.map(|command| div().code().child(command)))
            .children(
                self.detail
                    .map(|detail| div().list().text_color(p.soft).child(detail)),
            )
            .child(div().h_flex().flex_wrap().gap(px(8.)).children(answers))
            .with_animation(
                (id, "arrival"),
                Animation::new(MOVE).with_easing(ease_out_cubic),
                |card, progress| card.opacity(progress).top(px(-8. * (1. - progress))),
            )
    }
}

fn recommended(id: impl Into<ElementId>, label: impl Into<SharedString>, cx: &App) -> Button {
    let p = cx.palette();
    let colors = ButtonCustomVariant::new(cx)
        .foreground(p.on_seal.into())
        .hover(p.hovered(p.seal).into())
        .active(p.pressed(p.seal).into());
    button(id, label)
        .custom(colors)
        .bg(p.seal)
        .border_color(p.seal)
}
