//! The browser that agents and the user see pages with.

use gpui_kit::{component::Disableable as _, prelude::*, *};
use mia_browser::{DownloadError, Program, Source};
use mia_domain::ProjectCommand;

use super::{
    live_line,
    page::{Group, group, page},
    well,
    words::Problem,
};
use crate::{
    ActiveLanguage as _, FormLine, Language, LiveText, browser_setup, button, form, switch,
    window::desk::Desk,
};

pub fn open(desk: &Entity<Desk>, window: &mut Window, cx: &mut App) -> AnyView {
    let program = desk.read(cx).browser_program().clone();
    let mirror = mirror(desk, window, cx);
    cx.new(|cx| {
        cx.observe(desk, |_, _, cx| cx.notify()).detach();
        cx.observe(&program, |_, _, cx| cx.notify()).detach();
        cx.observe(&mirror, |_, _, cx| cx.notify()).detach();
        Page {
            desk: desk.clone(),
            mirror,
        }
    })
    .into()
}

/// Where Chrome for Testing is downloaded from, unless that is Google.
fn mirror(desk: &Entity<Desk>, window: &mut Window, cx: &mut App) -> Entity<LiveText<Problem>> {
    let mirror = desk.read(cx).browser_settings().mirror;
    let desk = desk.clone();
    let use_address = move |address: &str, cx: &mut App| {
        // What comes from there is run, so nobody on the way may exchange it.
        let server = address.strip_prefix("https://");
        if !address.is_empty() && server.is_none_or(|it| it.is_empty() || it.contains(' ')) {
            return Err(Problem::NotSecure);
        }
        let mirror = (!address.is_empty()).then(|| address.to_owned());
        desk.update(cx, |desk, cx| {
            desk.change_browser(|browser| browser.mirror = mirror, cx);
        });
        Ok(())
    };
    LiveText::new(
        mirror.unwrap_or_default(),
        "Google",
        use_address,
        window,
        cx,
    )
}

struct Page {
    desk: Entity<Desk>,
    mirror: Entity<LiveText<Problem>>,
}

impl Page {
    /// Whether the copy that mia has downloaded is the newest. Any other browser is kept up to
    /// date by whoever installed it.
    fn version(&self, l: Language, cx: &App) -> Option<FormLine> {
        let program = self.desk.read(cx).browser_program();
        let state = program.read(cx);
        let is_ours = |found: &Program| matches!(found.source, Source::Downloaded { .. });
        if state.progress().is_some()
            || !state
                .found()
                .is_some_and(|it| it.as_ref().is_ok_and(is_ours))
        {
            return None;
        }
        let name = l.newer_version();
        let look = {
            let label = match state.is_checking() {
                true => l.looking(),
                false => l.look_for_one(),
            };
            let program = program.clone();
            button("check", label)
                .disabled(state.is_checking())
                .on_click(move |_, _, cx| program.update(cx, |it, cx| it.check(cx)))
        };
        let line = FormLine::new(name, look);
        Some(match state.newer() {
            None => line,
            Some(Ok(None)) => line.note(Some(well(l.this_is_the_newest(), cx))),
            Some(Ok(Some(version))) => {
                let program = program.clone();
                let download = button("update", l.download_version(version))
                    .on_click(move |_, _, cx| program.update(cx, |it, cx| it.download(cx)));
                FormLine::new(name, download)
            }
            Some(Err(failure)) => line.problem(Some(l.check_failed(failure))),
        })
    }
}

impl Page {
    /// For each project, whether logins last in it. `None` if there is no project.
    fn logins(&self, l: Language, cx: &App) -> Option<Group> {
        let projects = &self.desk.read(cx).workbench().projects;
        let lines = projects.iter().map(|known| {
            let (desk, project) = (self.desk.clone(), known.id);
            let name = l.lasting_logins_of(&known.name);
            let id = ElementId::Uuid(project.into());
            let toggle = switch(id, name, known.lasting_logins).on_change(move |keep, _, cx| {
                let keep = *keep;
                let command = ProjectCommand::KeepLogins { project, keep };
                desk.update(cx, |desk, cx| desk.send(command, cx));
            });
            FormLine::new(known.name.clone(), toggle).small()
        });
        (!projects.is_empty())
            .then(|| group(l.lasting_logins(), form(lines, cx)).about(l.lasting_logins_about()))
    }
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let in_use = FormLine::new(
            l.browser_in_use(),
            div().w_full().child(browser_setup(&self.desk, cx)),
        )
        .hint(l.another_choice_counts_once_all());
        let mirror =
            live_line(l.browser_mirror(), &self.mirror, l, cx).hint(l.where_chrome_for_testing());
        let lines = [Some(in_use), self.version(l, cx), Some(mirror)];
        let program = form(lines.into_iter().flatten(), cx);
        page(l.browser(), l.agents_open_pages())
            .left([group(l.program(), program)])
            .right(self.logins(l, cx))
    }
}

impl Language {
    fn check_failed(self, failure: &DownloadError) -> SharedString {
        match failure {
            DownloadError::Unreachable(reason) => self.versions_cannot_be_read(reason).into(),
            failure => self.download_failed(failure),
        }
    }

    pub(super) fn browser_in_use(self) -> &'static str {
        self.browser_browser_in_use()
    }

    pub(super) fn browser_mirror(self) -> &'static str {
        self.mirror()
    }
}
