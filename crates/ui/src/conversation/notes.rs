//! What happens around the conversation: how turns end, and what else is worth a line.

use gpui_kit::{base::SelectableText, component::StyledExt as _, prelude::*, *};
use mia_domain::{Crash, Notice, Nudge, Outcome};

use super::Conversation;
use crate::{
    ActiveLanguage as _, ActivePalette as _, Icon, Sign, Surfaces as _, TextSize as _,
    closeup::Place, note, pt, sign, spoken,
};

impl Conversation {
    pub(super) fn notice(&self, place: Place, notice: &Notice, cx: &App) -> AnyElement {
        let words = cx.language().notice(notice);
        let icon = match notice {
            Notice::Compacted => {
                let p = cx.palette();
                let rule = || div().flex_1().h(pt(1.)).bg(p.line);
                return div()
                    .h_flex()
                    .py(pt(12.))
                    .gap(pt(10.))
                    .label()
                    .text_color(p.faint)
                    .child(rule())
                    .children(words.into_iter().map(spoken))
                    .child(rule())
                    .into_any_element();
            }
            Notice::OnTerminal => Icon::Terminal,
            Notice::Crashed(_) => Icon::Problem,
            Notice::Nudged(Nudge::Pages(_)) => Icon::Browser,
            Notice::Remark(_) | Notice::NoSuchCommand(_) | Notice::NoGoal | Notice::Nudged(_) => {
                Icon::Info
            }
        };
        let last_words = match notice {
            Notice::Crashed(crash) => last_words(place, crash, cx),
            _ => None,
        };
        div()
            .v_flex()
            .children(words.into_iter().map(|words| note(icon, words, cx)))
            .children(last_words)
            .into_any_element()
    }

    /// The end of a turn, if it did not end as it should.
    pub(super) fn ended(&self, place: Place, outcome: &Outcome, cx: &App) -> AnyElement {
        let l = cx.language();
        let (state, words, reason) = match outcome {
            Outcome::Completed => return div().into_any_element(),
            Outcome::Interrupted => (Sign::Stopped, l.interrupted(), None),
            Outcome::Failed { reason, .. } => {
                let reason = Some(reason.clone()).filter(|it| !it.trim().is_empty());
                (Sign::Failed, l.step_failed(), reason)
            }
        };
        let p = cx.palette();
        div()
            .id(("end", place.unsigned_abs()))
            .flex()
            .gap(pt(8.))
            .py(pt(5.))
            .detail()
            .text_color(p.soft)
            .child(div().flex_none().pt(pt(1.)).child(sign(state, pt(14.), cx)))
            .child(spoken(words).flex_none())
            .children(reason.map(|reason| {
                div()
                    .id("reason")
                    .role(Role::Label)
                    .aria_label(reason.clone())
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .text_color(p.faint)
                    .child(SelectableText::new("words", reason).in_paint_order())
            }))
            .into_any_element()
    }
}

/// What a program said before it ended.
pub(super) fn last_words(
    place: Place,
    crash: &Crash,
    cx: &App,
) -> Option<impl IntoElement + use<>> {
    let words = SharedString::from(crash.words.trim().to_owned());
    (!words.is_empty()).then(|| {
        div()
            .id(("last words", place.unsigned_abs()))
            .role(Role::Group)
            .aria_label(words.clone())
            .test_support()
            .ml(pt(18.))
            .mb(pt(6.))
            .px(pt(10.))
            .py(pt(6.))
            .well(cx)
            .code()
            .child(SelectableText::new("words", words).in_paint_order())
    })
}
