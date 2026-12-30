//! What the user sees instead of everything else while mia cannot work with its data.

use std::rc::Rc;

use gpui_kit::{component::StyledExt as _, prelude::*, *};
use mia_domain::{Command, DataError, EnvironmentTarget, Trouble};

use crate::{
    ActiveLanguage as _, ActivePalette as _, Host, Language, TextSize as _, button, main_button,
    mark, pt, spoken,
};

pub fn trouble(trouble: &Trouble, host: Rc<dyn Host>, cx: &App) -> impl IntoElement + use<> {
    let l = cx.language();
    let p = cx.palette();
    let (what, reason, advice) = l.trouble(&trouble.cause);
    let folder = trouble.folder.clone();
    let is_here = host.is_here();
    let local_host = host.clone();
    let quits = host.clone();
    div()
        .id("trouble")
        .role(Role::Alert)
        .aria_label(what)
        .test_support()
        .size_full()
        .overflow_y_scroll()
        .v_flex()
        .items_center()
        .p(pt(20.))
        .child(div().flex_1())
        .child(
            div()
                .v_flex()
                .items_center()
                .max_w(pt(360.))
                .text_center()
                .child(mark(pt(40.)))
                .child(div().heading().mt(pt(12.)).child(what))
                .child(spoken(advice).list().mt(pt(6.)).text_color(p.soft))
                .children(reason.map(|reason| {
                    spoken(reason)
                        .code()
                        .label()
                        .mt(pt(10.))
                        .max_w_full()
                        .text_color(p.faint)
                }))
                .child(
                    div()
                        .h_flex()
                        .flex_wrap()
                        .justify_center()
                        .gap(pt(6.))
                        .mt(pt(16.))
                        .child(
                            main_button("retry", l.try_again())
                                .on_click(move |_, _, cx| host.send(Command::Retry, cx).detach()),
                        )
                        .children((!is_here).then(|| {
                            button("work-here", l.work_on_this_computer()).on_click(
                                move |_, _, cx| {
                                    local_host
                                        .switch_environment(EnvironmentTarget::Local, cx)
                                        .detach();
                                },
                            )
                        }))
                        .children(is_here.then(|| {
                            button("folder", l.open_the_folder())
                                .on_click(move |_, _, cx| cx.open_with_system(&folder))
                        }))
                        .child(button("quit", l.quit()).on_click(move |_, _, cx| quits.quit(cx))),
                ),
        )
        .child(div().flex_1())
}

impl Language {
    /// What is wrong, the reason if there is one, and what to do now.
    fn trouble(self, cause: &DataError) -> (&'static str, Option<String>, &'static str) {
        match cause {
            DataError::InUse => (
                self.mia_is_already_running(),
                None,
                self.how_to_use_the_running_one(),
            ),
            DataError::Newer => (self.mia_is_too_old(), None, self.what_to_do_when_too_old()),
            DataError::Damaged(reason) => (
                self.mias_data_is_damaged(),
                Some(reason.clone()),
                self.what_to_do_when_damaged(),
            ),
            DataError::Unreachable(reason) => (
                self.mia_cannot_reach_its_data(),
                Some(reason.clone()),
                self.what_to_do_when_unreachable(),
            ),
        }
    }
}
