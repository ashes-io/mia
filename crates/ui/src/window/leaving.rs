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
    let state = desk.read(cx);
    let under_way = state.workbench().under_way(Timestamp::now());
    if under_way.is_nothing() || state.knows_mia_goes_on() {
        return true;
    }
    let l = cx.language();
    let (explanation, desk, close) = (l.goes_on(&under_way), desk.clone(), cx.focus_handle());
    // Whoever presses Enter without reading loses nothing.
    let focus = close.clone();
    window.close_all_dialogs(cx);
    window.open_alert_dialog(cx, move |dialog, _, cx| {
        let (desk, host) = (desk.clone(), desk.read(cx).host().clone());
        let quit = button("quit", l.pick("Quit mia", "退出 mia"));
        let close =
            main_button("close", l.pick("Close the window", "关闭窗口")).track_focus(&close);
        dialog
            .title(l.pick("mia keeps working", "mia 会继续工作"))
            .description(explanation.clone())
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
    let under_way = workbench.under_way(Timestamp::now());
    if under_way.at_work.is_empty() {
        return host.quit(cx);
    }
    let l = cx.language();
    let loss = l.cuts_off(&under_way, &workbench);
    window.close_all_dialogs(cx);
    window.open_alert_dialog(cx, move |dialog, _, _| {
        let host = host.clone();
        dialog
            .confirm()
            .title(l.pick("Quit in the middle of work?", "工作还没做完，要退出吗？"))
            .description(loss.clone())
            .button_props(
                DialogButtonProps::default()
                    .ok_text(l.pick("Quit mia", "退出 mia"))
                    .cancel_text(l.pick("Keep working", "继续工作")),
            )
            .on_ok(move |_, _, cx| {
                host.quit(cx);
                true
            })
    });
}

impl Language {
    fn goes_on(self, under_way: &UnderWay) -> SharedString {
        let sessions = under_way.at_work.len() + under_way.waiting.len();
        let automations = under_way.planned.len();
        match self {
            Self::English => {
                let count = |count: usize, one: &str, more: &str| match count {
                    0 => None,
                    1 => Some(one.to_owned()),
                    _ => Some(format!("{count} {more}")),
                };
                let what: Vec<_> = [
                    count(sessions, "one session goes on", "sessions go on"),
                    count(
                        automations,
                        "one automation will run",
                        "automations will run",
                    ),
                ]
                .into_iter()
                .flatten()
                .collect();
                let what = what.join(", and ");
                format!("Without its window too: {what}. To get the window back, start mia again.")
            }
            Self::Chinese => {
                let count =
                    |count: usize, what: &str| (count > 0).then(|| format!("{count} {what}"));
                let what: Vec<_> = [
                    count(sessions, "个会话还没结束"),
                    count(automations, "个自动化照常运行"),
                ]
                .into_iter()
                .flatten()
                .collect();
                let what = what.join("，");
                format!("{what}，所以关掉窗口后 mia 还在运行。想找回窗口，再启动一次 mia 就行。")
            }
        }
        .into()
    }

    fn cuts_off(self, under_way: &UnderWay, workbench: &Workbench) -> SharedString {
        let sessions = &under_way.at_work;
        let named = sessions.iter().take(NAMED);
        let names: Vec<_> = named.map(|it| self.session(it, workbench)).collect();
        let more = sessions.len() - names.len();
        match self {
            Self::English => {
                let names: Vec<_> = names.iter().map(|name| format!("“{name}”")).collect();
                let mut text = names.join(", ");
                if more > 0 {
                    text += &format!(" and {more} more");
                }
                text += match sessions.len() {
                    1 => " is cut off and can go on when mia runs again.",
                    _ => " are cut off and can go on when mia runs again.",
                };
                if !under_way.planned.is_empty() {
                    text += " Until then no automation runs.";
                }
                text
            }
            Self::Chinese => {
                let names: Vec<_> = names.iter().map(|name| format!("“{name}”")).collect();
                let mut text = names.join("、");
                if more > 0 {
                    text += &format!("等 {} 个会话", sessions.len());
                }
                text += "会中断，下次打开 mia 后可以继续。";
                if !under_way.planned.is_empty() {
                    text += "在那之前，自动化不会运行。";
                }
                text
            }
        }
        .into()
    }
}
