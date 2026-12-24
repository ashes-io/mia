//! What the user should know about mia itself.

use std::path::PathBuf;

use gpui_kit::{assets::IconName, component::StyledExt as _, prelude::*, *};

use super::desk::Desk;
use crate::{ActiveLanguage as _, Language, SANS, TextSize as _, button, icon_button, spoken};

/// Something about mia itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Warning {
    /// mia came upon a mistake of its own when it last ran. This file says what is known of it.
    Crashed(PathBuf),
    /// This login shell has not told mia the environment that programs have in a terminal.
    SilentShell(String),
    /// The system has no font with Chinese in it.
    NoChinese,
}

/// A band between the title bar and everything else, which covers nothing. It stays until the user
/// has taken notice.
pub fn warning(desk: &Entity<Desk>, cx: &App) -> Option<impl IntoElement + use<>> {
    let l = cx.language();
    let (text, report) = match desk.read(cx).warning()? {
        Warning::Crashed(report) => (l.mia_crashed(), Some(report.clone())),
        Warning::SilentShell(shell) => (l.silent(shell), None),
        // In Chinese nobody could read it.
        Warning::NoChinese => (NO_CHINESE.into(), None),
    };
    let desk = desk.clone();
    Some(
        div()
            .id("warning")
            .role(Role::Alert)
            .flex_none()
            .h_flex()
            .justify_center()
            .gap(px(8.))
            .px(px(14.))
            .pb(px(6.))
            .list()
            .child(spoken(text).min_w_0())
            .children(report.map(|report| {
                button("report", l.pick("Open the report", "打开报告"))
                    .flex_none()
                    .on_click(move |_, _, cx| cx.open_with_system(&report))
            }))
            .child(
                icon_button("close", IconName::X, l.pick("Close", "关闭"))
                    .flex_none()
                    .on_click(move |_, _, cx| desk.update(cx, Desk::dismiss_warning)),
            ),
    )
}

const NO_CHINESE: &str = "This system has no font for Chinese. Install one, such as Noto Sans CJK, \
     and start mia again.";

/// Whether Chinese can be shown.
pub fn has_chinese(cx: &App) -> bool {
    const TEXT: &str = "中";
    let run = TextRun {
        len: TEXT.len(),
        font: font(SANS),
        color: Hsla::default(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let fonts = WindowTextSystem::new(cx.text_system().clone());
    let line = fonts.layout_line(TEXT, px(14.), &[run], None);
    // What no font has is drawn with the first glyph of one, an empty box.
    let mut glyphs = line.runs.iter().flat_map(|run| &run.glyphs);
    glyphs.all(|glyph| glyph.id != GlyphId(0))
}

impl Language {
    fn mia_crashed(self) -> SharedString {
        self.pick(
            "mia came upon a mistake of its own when it last ran. The report about it contains \
             nothing of your work.",
            "mia 上次运行时自己出了错。错误报告里没有你的工作内容。",
        )
        .into()
    }

    fn silent(self, shell: &str) -> SharedString {
        match self {
            Self::English => format!(
                "{shell} did not get through its profile, so mia may not find your agents and \
                 keys. Repair the profile, or start mia in a terminal."
            ),
            Self::Chinese => format!(
                "{shell} 没能执行完自己的配置文件，mia 可能找不到你的 agent 和密钥。请修好配置\
                 文件，或者在终端里启动 mia。"
            ),
        }
        .into()
    }
}
