use std::time::Duration;

use gpui_kit::{
    component::{StyledExt as _, button::Button, spinner::Spinner},
    *,
};
use mia_domain::ProviderId;

use super::{setup::Setup, well};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Language, TextSize as _, button, height, problem_note,
    pt, spoken,
};

/// Tries a model with one real call, and says what came of it. An error that belongs to a field
/// is said there as well.
pub fn trial(
    provider: ProviderId,
    model: usize,
    label: impl Into<SharedString>,
    setup: &Entity<Setup>,
    dress: impl FnOnce(Button) -> Button,
    cx: &App,
) -> Div {
    let l = cx.language();
    let p = cx.palette();
    let outcome = setup
        .read(cx)
        .trial(provider, model)
        .map(|call| &call.outcome);
    let press = {
        let setup = setup.clone();
        let running = outcome.is_some_and(Option::is_none);
        move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            setup.update(cx, |setup, cx| match running {
                true => setup.end_trial(cx),
                false => setup.try_model(provider, model, cx),
            });
        }
    };
    let line = div().h_flex().flex_wrap().gap(pt(8.)).min_h(height::SMALL);
    let test = dress(button("test", label));
    match outcome {
        None => line
            .child(test.on_click(press))
            .child(spoken(l.what_a_test_does()).list().text_color(p.faint)),
        Some(None) => line
            .child(button("stop", l.stop()).on_click(press))
            .child(Spinner::new())
            .child(spoken(l.waiting_for_the_answer()).list().text_color(p.soft)),
        Some(Some(Ok(time))) => line
            .child(test.on_click(press))
            .child(well(l.answer_took(*time), cx)),
        Some(Some(Err(error))) => line.child(test.on_click(press)).child(
            div()
                .flex_1()
                .min_w(pt(168.))
                .child(problem_note(l.call_error(error), cx)),
        ),
    }
}

impl Language {
    fn answer_took(self, time: Duration) -> String {
        let time = match time.as_millis() {
            milliseconds @ ..1000 => self.milliseconds(milliseconds as u64),
            _ => self.seconds((time.as_secs_f64() * 10.).round() / 10.),
        };
        self.answered_in(&time)
    }
}
