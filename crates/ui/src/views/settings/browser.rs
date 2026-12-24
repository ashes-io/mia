//! The browser that agents and the user see pages with.

use gpui_kit::{
    component::{Disableable as _, StyledExt as _},
    prelude::*,
    *,
};
use mia_browser::{DownloadError, Program, Source};
use mia_domain::ProjectCommand;

use super::{head, live_line, well, words::Problem};
use crate::{
    ActiveLanguage as _, FormLine, Language, LiveText, browser_setup, button, form, form_name, pt,
    switch, window::desk::Desk,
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
        if state.progress().is_some() || !state.found().as_ref().is_ok_and(is_ours) {
            return None;
        }
        let name = l.pick("Newer version", "新版本");
        let look = {
            let label = match state.is_checking() {
                true => l.pick("Looking…", "正在查找…"),
                false => l.pick("Look for one", "查找"),
            };
            let program = program.clone();
            button("check", label)
                .disabled(state.is_checking())
                .on_click(move |_, _, cx| program.update(cx, |it, cx| it.check(cx)))
        };
        let line = FormLine::new(name, look);
        Some(match state.newer() {
            None => line,
            Some(Ok(None)) => line.note(Some(well(
                l.pick("This is the newest.", "已经是最新版。"),
                cx,
            ))),
            Some(Ok(Some(version))) => {
                let program = program.clone();
                let label = match l {
                    Language::English => format!("Download {version}"),
                    Language::Chinese => format!("下载 {version}"),
                };
                let download = button("update", label)
                    .on_click(move |_, _, cx| program.update(cx, |it, cx| it.download(cx)));
                FormLine::new(name, download)
            }
            Some(Err(failure)) => line.problem(Some(l.check_failed(failure))),
        })
    }
}

impl Page {
    /// For each project, whether logins last in it. `None` if there is no project.
    fn logins(&self, l: Language, cx: &App) -> Option<Div> {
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
            FormLine::new(known.name.clone(), toggle)
        });
        let about = Some(l.lasting_logins_about());
        (!projects.is_empty()).then(|| {
            div()
                .v_flex()
                .gap(pt(14.))
                .child(form_name(l.lasting_logins(), about, cx))
                .child(form(lines, cx))
        })
    }
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let in_use = FormLine::new(
            l.browser_in_use(),
            div().w_full().child(browser_setup(&self.desk, cx)),
        )
        .hint(l.pick(
            "Another choice counts once all pages are closed.",
            "换了浏览器，等网页都关掉后才生效。",
        ));
        let mirror = live_line(l.browser_mirror(), &self.mirror, l, cx).hint(l.pick(
            "Where Chrome for Testing is downloaded from: the address of a copy of Google's list \
             of versions.",
            "从哪里下载 Chrome for Testing：Google 版本列表的一份副本的地址。",
        ));
        let lines = [Some(in_use), self.version(l, cx), Some(mirror)];
        div()
            .v_flex()
            .gap(pt(14.))
            .child(head(
                l.pick("Browser", "浏览器"),
                l.pick(
                    "Agents open pages in it, and you see them in mia. What it keeps is apart \
                     from the browser you use yourself.",
                    "agent 在其中打开网页，你在 mia 里看到它们。它保存的东西和你自己用的浏览器分开。",
                ),
                cx,
            ))
            .child(form(lines.into_iter().flatten(), cx))
            .children(self.logins(l, cx))
    }
}

impl Language {
    fn check_failed(self, failure: &DownloadError) -> SharedString {
        match (self, failure) {
            (Self::English, DownloadError::Unreachable(reason)) => {
                format!("The list of versions cannot be read: {reason}").into()
            }
            (Self::Chinese, DownloadError::Unreachable(reason)) => {
                format!("读不到版本列表：{reason}").into()
            }
            (_, failure) => self.download_failed(failure),
        }
    }

    pub(super) fn browser_in_use(self) -> &'static str {
        self.pick("Browser in use", "使用的浏览器")
    }

    pub(super) fn browser_mirror(self) -> &'static str {
        self.pick("Mirror", "镜像")
    }
}
