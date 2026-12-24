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
        None => line.child(test.on_click(press)).child(
            spoken(l.pick(
                "One short, real call. It costs a few tokens.",
                "发送一次简短的真实请求，会用掉少量 token。",
            ))
            .list()
            .text_color(p.faint),
        ),
        Some(None) => line
            .child(button("stop", l.pick("Stop", "停止")).on_click(press))
            .child(Spinner::new())
            .child(
                spoken(l.pick("Waiting for the answer…", "正在等回答……"))
                    .list()
                    .text_color(p.soft),
            ),
        Some(Some(Ok(time))) => line
            .child(test.on_click(press))
            .child(well(l.answered_in(*time), cx)),
        Some(Some(Err(error))) => line.child(test.on_click(press)).child(
            div()
                .flex_1()
                .min_w(pt(168.))
                .child(problem_note(l.call_error(error), cx)),
        ),
    }
}

impl Language {
    fn answered_in(self, time: Duration) -> SharedString {
        let (count, unit) = match time.as_millis() {
            ..1000 => (time.as_millis().to_string(), self.pick("ms", "毫秒")),
            _ => (format!("{:.1}", time.as_secs_f32()), self.pick("s", "秒")),
        };
        match self {
            Self::English => format!("Answered in {count} {unit}"),
            Self::Chinese => format!("{count} {unit}后收到回答"),
        }
        .into()
    }
}
