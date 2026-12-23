use std::rc::Rc;

use gpui_kit::{
    assets::IconName,
    base,
    component::{
        Disableable as _, Icon, StyledExt as _,
        animation::ease_out_cubic,
        button::{Button, ButtonCustomVariant, ButtonVariants as _},
    },
    prelude::*,
    *,
};
use jiff::{SignedDuration, Timestamp};
use mia_domain::Decision;

use super::{button::tall_button, spoken};
use crate::{ActivePalette as _, KeyboardRing as _, TextSize as _, theme::MOVE};

type OnAnswer = Rc<dyn Fn(usize, &mut Window, &mut App)>;
type OnOpen = Box<dyn Fn(&mut Window, &mut App)>;

/// Something the user has to decide, answered on the spot. The only place where seal is used
/// for a button.
#[derive(IntoElement)]
pub struct DecisionCard {
    id: ElementId,
    decision: Decision,
    asker: Option<(AnyElement, SharedString)>,
    on_open: Option<OnOpen>,
    command: Option<SharedString>,
    detail: Option<SharedString>,
    disabled: bool,
    slides_in: bool,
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
            on_open: None,
            command: None,
            detail: None,
            disabled: false,
            slides_in: false,
            on_answer: Rc::new(on_answer),
        }
    }

    /// Who asks, as a picture 26 pixels high, and about what. Left out where the card stands in
    /// the asker's own session.
    pub fn asker(mut self, picture: impl IntoElement, about: impl Into<SharedString>) -> Self {
        self.asker = Some((picture.into_any_element(), about.into()));
        self
    }

    /// Lets the user look at what the question is about, through the line that names the asker.
    pub fn on_open(mut self, on_open: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_open = Some(Box::new(on_open));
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

    /// When the question arose. The card slides in while that is news, and not each time it comes
    /// into sight.
    pub fn since(mut self, since: Timestamp) -> Self {
        self.slides_in = Timestamp::now().duration_since(since) < SignedDuration::from_secs(1);
        self
    }

    /// Takes no answer any more, because one is on its way.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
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
                    true => recommended(nth, answer.text.into(), cx),
                    false => tall_button(nth, answer.text.into()),
                };
                let button = match answer.detail {
                    Some(detail) => button.tooltip(detail),
                    None => button,
                };
                button
                    .disabled(self.disabled)
                    .on_click(move |_, window, cx| on_answer(nth, window, cx))
            });
        let asker = self.asker.map(|(picture, about)| {
            let line = div()
                .h_flex()
                .min_w_0()
                .gap(px(8.))
                .list()
                .text_color(p.soft)
                .child(picture)
                .child(div().truncate().child(about.clone()));
            match self.on_open {
                None => line.into_any_element(),
                Some(on_open) => base::Button::new("open")
                    .accessibility_label(about)
                    .on_click(move |_, window, cx| on_open(window, cx))
                    .keyboard_ring(cx)
                    .w_full()
                    .justify_between()
                    .gap(px(8.))
                    .rounded(px(6.))
                    .hover(|line| line.bg(p.hovered(p.seal_tint)))
                    .child(line)
                    .child(
                        Icon::new(IconName::ArrowRight)
                            .size(px(14.))
                            .mr(px(4.))
                            .text_color(p.soft),
                    )
                    .into_any_element(),
            }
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
            .children(asker)
            .child(div().name().font_weight(FontWeight::MEDIUM).child(question))
            .children(self.command.map(|command| spoken(command).code()))
            .children(
                self.detail
                    .map(|detail| spoken(detail).list().text_color(p.soft)),
            )
            .child(div().h_flex().flex_wrap().gap(px(8.)).children(answers))
            .with_animation(
                (id, "arrival"),
                Animation::new(MOVE).with_easing(ease_out_cubic),
                move |card, progress| match self.slides_in {
                    true => card.opacity(progress).top(px(-8. * (1. - progress))),
                    false => card,
                },
            )
    }
}

fn recommended(id: impl Into<ElementId>, label: SharedString, cx: &App) -> Button {
    let p = cx.palette();
    let colors = ButtonCustomVariant::new(cx)
        .foreground(p.on_seal.into())
        .hover(p.hovered(p.seal).into())
        .active(p.pressed(p.seal).into());
    tall_button(id, label)
        .custom(colors)
        .bg(p.seal)
        .border_color(p.seal)
}
