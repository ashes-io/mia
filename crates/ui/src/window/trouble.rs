//! What the user sees instead of everything else while mia cannot work with its data.

use std::{path::PathBuf, rc::Rc};

use gpui_kit::{component::StyledExt as _, prelude::*, *};
use mia_domain::Command;

use crate::{
    ActiveLanguage as _, ActivePalette as _, Host, Language, TextSize as _, button, face::sleeper,
    main_button, spoken,
};

/// mia cannot work with its data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trouble {
    pub cause: Cause,
    /// Where the data is.
    pub folder: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cause {
    /// Another mia uses it.
    InUse,
    /// A newer mia has written it.
    Newer,
    /// It cannot be understood, for this reason.
    Damaged(String),
    /// It cannot be read or written, for this reason.
    Unreachable(String),
}

pub fn trouble(trouble: &Trouble, host: Rc<dyn Host>, cx: &App) -> impl IntoElement + use<> {
    let l = cx.language();
    let p = cx.palette();
    let (what, reason, advice) = l.trouble(&trouble.cause);
    let folder = trouble.folder.clone();
    div()
        .id("trouble")
        .role(Role::Alert)
        .aria_label(what)
        .test_support()
        .size_full()
        .overflow_y_scroll()
        .v_flex()
        .items_center()
        .p(px(24.))
        .child(div().flex_1())
        .child(
            div()
                .v_flex()
                .items_center()
                .max_w(px(440.))
                .text_center()
                .child(sleeper(px(56.), cx))
                .child(div().heading().mt(px(14.)).child(what))
                .child(spoken(advice).name().mt(px(6.)).text_color(p.soft))
                .children(reason.map(|reason| {
                    spoken(reason)
                        .code()
                        .label()
                        .mt(px(12.))
                        .max_w_full()
                        .text_color(p.faint)
                }))
                .child(
                    div()
                        .h_flex()
                        .flex_wrap()
                        .justify_center()
                        .gap(px(8.))
                        .mt(px(20.))
                        .child(
                            main_button("retry", l.pick("Try again", "再试一次"))
                                .on_click(move |_, _, cx| host.send(Command::Retry, cx).detach()),
                        )
                        .child(
                            button("folder", l.pick("Open the folder", "打开文件夹"))
                                .on_click(move |_, _, cx| cx.open_with_system(&folder)),
                        )
                        .child(
                            button("quit", l.pick("Quit", "退出")).on_click(|_, _, cx| cx.quit()),
                        ),
                ),
        )
        .child(div().flex_1())
}

impl Language {
    /// What is wrong, the reason if there is one, and what to do now.
    fn trouble(self, cause: &Cause) -> (&'static str, Option<String>, &'static str) {
        match cause {
            Cause::InUse => (
                self.pick("mia is already running", "mia 已经在运行"),
                None,
                self.pick(
                    "Go on in the window that is open. If there is none, end the other mia and \
                     try again.",
                    "请在已经打开的窗口里继续。如果没有窗口，先结束另一个 mia，再试一次。",
                ),
            ),
            Cause::Newer => (
                self.pick("This mia is too old for its data", "这个 mia 比它的数据旧"),
                None,
                self.pick(
                    "A newer mia has been at work here. Install the latest version to go on. \
                     Nothing has been changed.",
                    "这里的数据由更新的 mia 写成。请安装最新版本再打开。数据没有被改动。",
                ),
            ),
            Cause::Damaged(reason) => (
                self.pick("mia's data is damaged", "mia 的数据损坏了"),
                Some(reason.clone()),
                self.pick(
                    "Put a backup of mia.db into the folder and try again, or move the file away \
                     to start anew. Nothing has been changed.",
                    "可以把 mia.db 的备份放回文件夹后再试一次，或者移走这个文件重新开始。\
                     数据没有被改动。",
                ),
            ),
            Cause::Unreachable(reason) => (
                self.pick("mia cannot reach its data", "mia 读写不了自己的数据"),
                Some(reason.clone()),
                self.pick(
                    "Make sure that the disk has room and that the folder belongs to you, then \
                     try again.",
                    "请确认磁盘还有空间、文件夹属于你，然后再试一次。",
                ),
            ),
        }
    }
}
