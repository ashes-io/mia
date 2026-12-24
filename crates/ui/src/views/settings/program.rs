//! When mia starts by itself, which one it is, and what is in it.

use std::{env, path::PathBuf};

use gpui_kit::{prelude::*, *};

use super::page::{Group, group, page};
use crate::{
    ActiveLanguage as _, FormLine, Language, button, form, spoken, switch, window::desk::Desk,
};

pub fn open(desk: &Entity<Desk>, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        cx.observe(desk, |_, _, cx| cx.notify()).detach();
        Page { desk: desk.clone() }
    })
    .into()
}

struct Page {
    desk: Entity<Desk>,
}

impl Page {
    /// Whether mia starts when the user logs in, if this is the mia that can.
    fn login(&self, l: Language, cx: &App) -> Option<Group> {
        let starts = self.desk.read(cx).starts_at_login()?;
        let (name, desk) = (l.when_you_log_in(), self.desk.clone());
        let toggle = switch("login", name, starts).on_change(move |on, _, cx| {
            desk.update(cx, |desk, cx| desk.start_at_login(*on, cx));
        });
        let line = FormLine::new(name, toggle).hint(l.starts_without_a_window());
        Some(group(l.in_the_background(), form([line.small()], cx)))
    }
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let version = FormLine::new(l.version(), spoken(env!("CARGO_PKG_VERSION")));
        let parts = licences().map(|licences| {
            let open = button("licences", l.show_the_licences())
                .on_click(move |_, _, cx| cx.open_with_system(&licences));
            FormLine::new(l.made_with(), open).hint(l.what_others_have_made())
        });
        let lines = [version.small()].into_iter().chain(parts);
        page(l.start_and_version(), l.starts_and_is())
            .left(self.login(l, cx))
            .right([group(l.this_program(), form(lines, cx))])
    }
}

/// The licences of all that is a part of mia, which are installed along with it.
fn licences() -> Option<PathBuf> {
    let program = env::current_exe().ok()?;
    let installed = program.parent()?.parent()?;
    let licences = installed.join("share/doc/mia/licences.txt");
    licences.is_file().then_some(licences)
}
