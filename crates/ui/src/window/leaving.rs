//! What is said before the window closes while mia goes on, and before mia ends in the middle of
//! work.

use gpui_kit::{
    component::{
        WindowExt as _,
        dialog::{DialogButtonProps, DialogFooter},
    },
    prelude::*,
    *,
};
use jiff::Timestamp;
use mia_domain::{UnderWay, Workbench};

use super::desk::Desk;
use crate::{ActiveLanguage as _, Language, button, main_button};

/// How many sessions are named before the others are only counted.
const NAMED: usize = 3;

/// Whether the window may close at once. If the user does not know yet that mia then goes on,
/// they are told first.
pub fn may_close(desk: &Entity<Desk>, window: &mut Window, cx: &mut App) -> bool {
    let now = Timestamp::now();
    {
        let state = desk.read(cx);
        if state.workbench().under_way(now).is_nothing() || state.knows_mia_goes_on() {
            return true;
        }
    }
    let (desk, close) = (desk.clone(), cx.focus_handle());
    // Whoever presses Enter without reading loses nothing.
    let focus = close.clone();
    window.close_all_dialogs(cx);
    window.open_alert_dialog(cx, move |dialog, _, cx| {
        let l = cx.language();
        let (desk, host) = (desk.clone(), desk.read(cx).host().clone());
        let explanation = l.goes_on(&desk.read(cx).workbench().under_way(now));
        let quit = button("quit", l.quit_mia());
        let close = main_button("close", l.close_the_window()).track_focus(&close);
        dialog
            .title(l.mia_keeps_working())
            .description(explanation)
            .footer(
                DialogFooter::new()
                    .child(quit.on_click(move |_, _, cx| host.quit(cx)))
                    .child(close.on_click(move |_, window, cx| {
                        desk.update(cx, Desk::learn_that_mia_goes_on);
                        window.remove_window();
                    })),
            )
    });
    focus.focus(window, cx);
    false
}

/// Ends mia. If that cuts something off, the user is asked first.
pub fn quit(desk: &Entity<Desk>, window: &mut Window, cx: &mut App) {
    let (workbench, host) = (
        desk.read(cx).workbench().clone(),
        desk.read(cx).host().clone(),
    );
    let now = Timestamp::now();
    if workbench.under_way(now).at_work.is_empty() {
        return host.quit(cx);
    }
    window.close_all_dialogs(cx);
    window.open_alert_dialog(cx, move |dialog, _, cx| {
        let l = cx.language();
        let host = host.clone();
        let loss = l.cuts_off(&workbench.under_way(now), &workbench);
        dialog
            .confirm()
            .title(l.quit_in_the_middle_of_work())
            .description(loss)
            .button_props(
                DialogButtonProps::default()
                    .ok_text(l.quit_mia())
                    .cancel_text(l.keep_working()),
            )
            .on_ok(move |_, _, cx| {
                host.quit(cx);
                true
            })
    });
}

impl Language {
    fn goes_on(self, under_way: &UnderWay) -> String {
        let sessions = under_way.at_work.len() + under_way.waiting.len();
        let automations = under_way.planned.len();
        let mut said = Vec::new();
        if sessions > 0 {
            said.push(self.sessions_go_on(sessions));
        }
        if automations > 0 {
            said.push(self.automations_still_run(automations));
        }
        said.push(self.how_to_get_the_window_back().into());
        self.sentences(&said)
    }

    fn cuts_off(self, under_way: &UnderWay, workbench: &Workbench) -> String {
        let sessions = &under_way.at_work;
        let named = sessions.iter().take(NAMED);
        let names: Vec<_> = named.map(|it| self.session(it, workbench)).collect();
        let more = sessions.len() - names.len();
        let names: Vec<_> = names.iter().map(|name| self.quoted(name)).collect();
        let names = match more {
            0 => self.list(&names),
            _ => self.sessions_and_more(more, &self.row(&names)),
        };
        let mut said = vec![self.sessions_are_cut_off(sessions.len(), &names)];
        if !under_way.planned.is_empty() {
            said.push(self.until_then_no_automation_runs().into());
        }
        self.sentences(&said)
    }
}
