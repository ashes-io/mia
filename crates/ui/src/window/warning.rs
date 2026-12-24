//! What the user should know about mia itself.

use std::path::PathBuf;

use gpui_kit::{
    component::{StyledExt as _, button::Button},
    prelude::*,
    *,
};
use mia_domain::Command;

use super::desk::Desk;
use crate::{
    ActiveLanguage as _, Icon, Language, SANS, TextSize as _, button, icon_button, pt, spoken,
};

/// Something about mia itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Warning {
    /// mia came upon a mistake of its own when it last ran. This file says what is known of it.
    Crashed(PathBuf),
    /// The service was gone and is there again.
    Returned,
    /// This login shell has not told mia the environment that programs have in a terminal.
    SilentShell(String),
    /// The system has no font with Chinese in it.
    NoChinese,
}

/// What becomes of a service that is gone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Away {
    /// It is being started again.
    Returning,
    /// It was started again and is gone once more.
    Again,
    /// It could not be started, for this reason.
    Lost(String),
}

/// A band between the title bar and everything else, which covers nothing. It stays until the
/// user has taken notice, or for as long as the service is gone.
pub fn warning(desk: &Entity<Desk>, cx: &App) -> Option<impl IntoElement + use<>> {
    let l = cx.language();
    let state = desk.read(cx);
    let (text, way_on): (SharedString, _) = match state.away() {
        Some(Away::Returning) => (l.service_returns().into(), None),
        Some(Away::Again) => (l.service_stops_again().into(), Some(try_again(desk, l))),
        Some(Away::Lost(reason)) => (l.service_lost(reason).into(), Some(try_again(desk, l))),
        None => match state.warning()? {
            Warning::Crashed(report) => {
                (l.mia_crashed().into(), Some(open_report(report.clone(), l)))
            }
            Warning::Returned => (l.service_is_back().into(), None),
            Warning::SilentShell(shell) => (l.silent_shell(shell).into(), None),
            // In Chinese nobody could read it.
            Warning::NoChinese => (NO_CHINESE.into(), None),
        },
    };
    let close = state.away().is_none().then(|| {
        let desk = desk.clone();
        icon_button("close", Icon::Close.regular(), l.pick("Close", "关闭"))
            .flex_none()
            .on_click(move |_, _, cx| desk.update(cx, Desk::dismiss_warning))
    });
    Some(
        div()
            .id("warning")
            .role(Role::Alert)
            .flex_none()
            .h_flex()
            .justify_center()
            .gap(pt(8.))
            .px(pt(14.))
            .pb(pt(6.))
            .list()
            .child(spoken(text).min_w_0())
            .children(way_on)
            .children(close),
    )
}

fn open_report(report: PathBuf, l: Language) -> Button {
    button("report", l.open_the_report())
        .flex_none()
        .on_click(move |_, _, cx| cx.open_with_system(&report))
}

fn try_again(desk: &Entity<Desk>, l: Language) -> Button {
    let desk = desk.clone();
    button("again", l.pick("Try again", "再试一次"))
        .flex_none()
        .on_click(move |_, _, cx| desk.update(cx, |desk, cx| desk.send(Command::Retry, cx)))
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
