//! What the user should know about mia itself.

use std::path::PathBuf;

use gpui_kit::{
    component::{StyledExt as _, button::Button},
    prelude::*,
    *,
};
use mia_domain::{Command, ConnectError, EnvironmentTarget};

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
    /// The system has no font with the characters of the language.
    NoFont,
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
    /// A remote service refused or could not be verified.
    RemoteLost(ConnectError),
}

/// A band above everything else, which covers nothing. It stays until the user has taken notice,
/// or for as long as the service is gone.
pub fn warning(desk: &Entity<Desk>, cx: &App) -> Option<impl IntoElement + use<>> {
    let l = cx.language();
    let state = desk.read(cx);
    let remote = state.host().remote_line();
    let waiting = state.host().waiting_to_send();
    let host_for_local = state.host().clone();
    let (text, way_on, extra): (SharedString, Option<Button>, Option<Button>) =
        match (remote, state.away()) {
            (Some(line), Some(Away::Returning)) => {
                let words = if waiting > 0 {
                    l.remote_reconnecting_waiting(waiting, &line.service_name)
                } else {
                    l.remote_reconnecting(&line.service_name)
                };
                let local = button("work-here", l.work_on_this_computer())
                    .flex_none()
                    .on_click(move |_, _, cx| {
                        host_for_local
                            .switch_environment(EnvironmentTarget::Local, cx)
                            .detach();
                    });
                (words.into(), None, Some(local))
            }
            (Some(line), Some(Away::Again)) => {
                let local = button("work-here", l.work_on_this_computer())
                    .flex_none()
                    .on_click(move |_, _, cx| {
                        host_for_local
                            .switch_environment(EnvironmentTarget::Local, cx)
                            .detach();
                    });
                (
                    l.remote_lost(&line.service_name, l.service_stops_again())
                        .into(),
                    Some(try_again(desk, l)),
                    Some(local),
                )
            }
            (Some(line), Some(Away::Lost(reason))) => {
                let local = button("work-here", l.work_on_this_computer())
                    .flex_none()
                    .on_click(move |_, _, cx| {
                        host_for_local
                            .switch_environment(EnvironmentTarget::Local, cx)
                            .detach();
                    });
                (
                    l.remote_lost(&line.service_name, reason).into(),
                    Some(try_again(desk, l)),
                    Some(local),
                )
            }
            (Some(line), Some(Away::RemoteLost(error))) => {
                let local = button("work-here", l.work_on_this_computer())
                    .flex_none()
                    .on_click(move |_, _, cx| {
                        host_for_local
                            .switch_environment(EnvironmentTarget::Local, cx)
                            .detach();
                    });
                (
                    l.remote_lost(&line.service_name, &l.connect_error(error))
                        .into(),
                    Some(try_again(desk, l)),
                    Some(local),
                )
            }
            (None, Some(Away::Returning)) => (l.service_returns().into(), None, None),
            (None, Some(Away::Again)) => (
                l.service_stops_again().into(),
                Some(try_again(desk, l)),
                None,
            ),
            (None, Some(Away::Lost(reason))) => (
                l.service_lost(reason).into(),
                Some(try_again(desk, l)),
                None,
            ),
            (None, Some(Away::RemoteLost(error))) => (
                l.service_lost(&l.connect_error(error)).into(),
                Some(try_again(desk, l)),
                None,
            ),
            (_, None) => match state.warning()? {
                Warning::Crashed(report) => (
                    l.mia_crashed().into(),
                    Some(open_report(report.clone(), l)),
                    None,
                ),
                Warning::Returned => (l.service_is_back().into(), None, None),
                Warning::SilentShell(shell) => (l.silent_shell(shell).into(), None, None),
                // In that language nobody could read it.
                Warning::NoFont => (NO_FONT.into(), None, None),
            },
        };
    let close = state.away().is_none().then(|| {
        let desk = desk.clone();
        icon_button("close", Icon::Close.regular(), l.close())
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
            .children(extra)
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
    button("again", l.try_again())
        .flex_none()
        .on_click(move |_, _, cx| desk.update(cx, |desk, cx| desk.send(Command::Retry, cx)))
}

const NO_FONT: &str = "This system has no font with the characters of your language. Install one, \
     such as Noto Sans CJK, and start mia again.";

/// Whether the system can show the characters of a language: those of its own name.
pub fn has_letters(language: Language, cx: &App) -> bool {
    let text = language.language_name();
    let run = TextRun {
        len: text.len(),
        font: font(SANS),
        color: Hsla::default(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let fonts = WindowTextSystem::new(cx.text_system().clone());
    let line = fonts.layout_line(text, px(14.), &[run], None);
    // What no font has is drawn with the first glyph of one, an empty box.
    let mut glyphs = line.runs.iter().flat_map(|run| &run.glyphs);
    glyphs.all(|glyph| glyph.id != GlyphId(0))
}
