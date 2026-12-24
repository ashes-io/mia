use std::{any::Any, rc::Rc};

use gpui_kit::{component::StyledExt as _, prelude::*, *};
use mia_browser::{DownloadError, Fetched, NoBrowser, Program, Source};
use mia_domain::BrowserSettings;
use serde_json::json;

use super::Browser;
use crate::{
    ActiveLanguage as _, ActivePalette as _, Language, STRONG, TextSize as _, button, main_button,
    problem_note, pt, spoken, window::desk::Desk,
};

/// Which browser mia uses, and the download of one. There is one of these for each window, so a
/// download goes on wherever the user is.
pub struct BrowserProgram {
    browser: Rc<dyn Browser>,
    found: Result<Program, NoBrowser>,
    download: Option<Download>,
    failure: Option<DownloadError>,
    newer: Option<Result<Option<String>, DownloadError>>,
    checking: Option<Task<()>>,
}

struct Download {
    progress: Fetched,
    /// Dropping these ends it.
    _kept: (Box<dyn Any>, Task<()>),
}

impl BrowserProgram {
    pub fn new(browser: Rc<dyn Browser>) -> Self {
        Self {
            found: browser.find(),
            browser,
            download: None,
            failure: None,
            newer: None,
            checking: None,
        }
    }

    /// The browser that opens the next page if none runs, or why there is none.
    pub fn found(&self) -> &Result<Program, NoBrowser> {
        &self.found
    }

    pub fn look_again(&mut self, cx: &mut Context<Self>) {
        self.found = self.browser.find();
        cx.notify();
    }

    /// Fetches the newest Chrome for Testing.
    pub fn download(&mut self, cx: &mut Context<Self>) {
        if self.download.is_some() {
            return;
        }
        self.failure = None;
        let (sender, news) = async_channel::unbounded();
        let download = self.browser.download(Box::new(move |fetched| {
            // Nobody listens any more once it was canceled.
            let _ = sender.try_send(fetched);
        }));
        let following = cx.spawn(async move |program, cx| {
            while let Ok(fetched) = news.recv().await {
                if program.update(cx, |it, cx| it.hear(fetched, cx)).is_err() {
                    break;
                }
            }
        });
        self.download = Some(Download {
            progress: Fetched::Part { bytes: 0, total: 0 },
            _kept: (download, following),
        });
        cx.notify();
    }

    fn hear(&mut self, fetched: Fetched, cx: &mut Context<Self>) {
        match fetched {
            Fetched::Done(done) => {
                self.failure = done.err();
                self.download = None;
                self.newer = None;
                self.look_again(cx);
            }
            progress => {
                if let Some(download) = &mut self.download {
                    download.progress = progress;
                }
            }
        }
        cx.notify();
    }

    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        self.download = None;
        cx.notify();
    }

    /// How far the download is, while there is one.
    pub fn progress(&self) -> Option<&Fetched> {
        self.download.as_ref().map(|download| &download.progress)
    }

    /// Why the last download has failed.
    pub fn failure(&self) -> Option<&DownloadError> {
        self.failure.as_ref()
    }

    /// Asks whether there is a newer version than the downloaded copy.
    pub fn check(&mut self, cx: &mut Context<Self>) {
        let newer = self.browser.check(cx);
        self.newer = None;
        self.checking = Some(cx.spawn(async move |program, cx| {
            let newer = newer.await;
            program
                .update(cx, |program, cx| {
                    program.newer = Some(newer);
                    program.checking = None;
                    cx.notify();
                })
                .ok();
        }));
        cx.notify();
    }

    pub fn is_checking(&self) -> bool {
        self.checking.is_some()
    }

    /// What came of the last [`check`](Self::check): the version that could be downloaded in place
    /// of the present copy, if there is one.
    pub fn newer(&self) -> Option<&Result<Option<String>, DownloadError>> {
        self.newer.as_ref()
    }
}

/// Says which browser mia uses and where that comes from, or why there is none, and lets the user
/// download or choose one.
pub fn browser_setup(desk: &Entity<Desk>, cx: &App) -> Div {
    let program = desk.read(cx).browser_program();
    match program.read(cx).found() {
        Err(reason) => no_browser(reason, desk, cx),
        Ok(found) => {
            let l = cx.language();
            let path = found.path.display().to_string();
            let path = spoken(path).code().text_color(cx.palette().soft);
            div()
                .v_flex()
                .gap(pt(8.))
                .child(spoken(l.browser_from(&found.source)).list())
                .child(path)
                .child(ways(Ok(&found.source), desk, cx))
        }
    }
}

/// Why no page can be opened, and what the user can do about it.
fn no_browser(reason: &NoBrowser, desk: &Entity<Desk>, cx: &App) -> Div {
    let l = cx.language();
    let p = cx.palette();
    let details = match reason {
        NoBrowser::NoSandbox { said } | NoBrowser::Failed { said } => vec![said.trim().to_owned()],
        NoBrowser::ChosenMissing(path) => vec![path.display().to_string()],
        NoBrowser::NotFound { looked_for } => looked_for.iter().map(|it| it.to_string()).collect(),
    };
    let details = details.into_iter().map(|it| spoken(it).min_w_0());
    let details = div()
        .flex()
        .flex_wrap()
        .gap_x(pt(16.))
        .code()
        .text_color(p.faint)
        .children(details);
    div()
        .v_flex()
        .gap(pt(8.))
        .child(spoken(l.no_browser(reason)).list().font_weight(STRONG))
        .child(spoken(l.what_to_do(reason)).list().text_color(p.soft))
        .child(details)
        .child(ways(Err(reason), desk, cx))
}

/// What the user can do about the browser that was found, or about there being none.
fn ways(found: Result<&Source, &NoBrowser>, desk: &Entity<Desk>, cx: &App) -> Div {
    let l = cx.language();
    let program = desk.read(cx).browser_program().clone();
    let state = program.read(cx);
    if let Some(progress) = state.progress() {
        return downloading(progress, &program, cx);
    }
    let failure = state.failure();
    let failure = failure.map(|failure| problem_note(l.download_failed(failure), cx));
    // mia would go on with any other browser, whatever it has downloaded.
    let can_download = matches!(found, Err(NoBrowser::NotFound { .. }));
    let download = can_download.then(|| {
        let program = program.clone();
        let label = l.pick("Download Chrome for Testing", "下载 Chrome for Testing");
        main_button("download", label)
            .on_click(move |_, _, cx| program.update(cx, BrowserProgram::download))
    });
    let choose = {
        let desk = desk.clone();
        button("choose", l.pick("Choose a browser…", "选择浏览器…"))
            .on_click(move |_, window, cx| choose(&desk, window, cx))
    };
    let is_chosen = matches!(found, Ok(Source::Chosen) | Err(NoBrowser::ChosenMissing(_)));
    let search = is_chosen.then(|| {
        let desk = desk.clone();
        let search = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            desk.update(cx, |desk, cx| {
                desk.change_browser(|browser| browser.program = None, cx);
            });
        };
        button("search", l.pick("Let mia find one", "让 mia 自己找")).on_click(search)
    });
    let look = found.is_err().then(|| {
        button("look", l.pick("Look again", "再找一次"))
            .on_click(move |_, _, cx| program.update(cx, BrowserProgram::look_again))
    });
    let about = can_download.then(|| {
        let about = l.pick(
            "About 210 MB. It is kept apart from your own browser.",
            "约 210 MB，和你自己的浏览器互不影响。",
        );
        spoken(about).label().text_color(cx.palette().faint)
    });
    let buttons = div()
        .flex()
        .flex_wrap()
        .gap(pt(8.))
        .children(download)
        .child(choose)
        .children(search)
        .children(look);
    div()
        .v_flex()
        .gap(pt(8.))
        .pt(pt(4.))
        .children(failure)
        .child(buttons)
        .children(about)
}

fn downloading(progress: &Fetched, program: &Entity<BrowserProgram>, cx: &App) -> Div {
    let l = cx.language();
    let p = cx.palette();
    let share = match progress {
        Fetched::Part { bytes, total } if *total > 0 => *bytes as f32 / *total as f32,
        Fetched::Part { .. } => 0.,
        Fetched::Unpacking | Fetched::Done(_) => 1.,
    };
    let words = l.downloading(progress);
    let bar = div()
        .id("progress")
        .role(Role::ProgressIndicator)
        .aria_label(words.clone())
        .test_support()
        .h(pt(4.))
        .rounded_full()
        .bg(p.line)
        .child(
            div()
                .h_full()
                .w(relative(share))
                .rounded_full()
                .bg(p.blue.sign),
        );
    let program = program.clone();
    let cancel = button("cancel", l.pick("Cancel", "取消"))
        .on_click(move |_, _, cx| program.update(cx, BrowserProgram::cancel));
    div().v_flex().gap(pt(8.)).pt(pt(4.)).child(bar).child(
        div()
            .h_flex()
            .gap(pt(12.))
            .child(spoken(words).flex_1().list().text_color(p.soft))
            .child(cancel),
    )
}

/// Lets the user pick the program in the system's own dialog.
fn choose(desk: &Entity<Desk>, window: &mut Window, cx: &mut App) {
    let chosen = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: None,
    });
    let desk = desk.clone();
    window
        .spawn(cx, async move |cx| {
            let Ok(Ok(Some(mut paths))) = chosen.await else {
                return;
            };
            desk.update(cx, |desk, cx| {
                desk.change_browser(|it| it.program = paths.pop(), cx);
            });
        })
        .detach();
}

impl Desk {
    pub fn browser_settings(&self) -> BrowserSettings {
        let known = self.setting(BrowserSettings::NAME).cloned();
        known
            .and_then(|known| serde_json::from_value(known).ok())
            .unwrap_or_default()
    }

    /// What is changed holds from the next start of the browser or the next download on.
    pub fn change_browser(
        &mut self,
        change: impl FnOnce(&mut BrowserSettings),
        cx: &mut Context<Self>,
    ) {
        let mut settings = self.browser_settings();
        change(&mut settings);
        self.set(BrowserSettings::NAME, json!(settings), cx);
    }
}

impl Language {
    fn browser_from(self, source: &Source) -> SharedString {
        match source {
            Source::Chosen => self.pick("The browser you have chosen", "你选择的浏览器"),
            Source::Installed => self.pick("Installed on this machine", "这台电脑上已安装的浏览器"),
            Source::Downloaded { version } => {
                return match self {
                    Self::English => format!("Chrome for Testing {version}, downloaded by mia"),
                    Self::Chinese => format!("Chrome for Testing {version}，由 mia 下载"),
                }
                .into();
            }
        }
        .into()
    }

    fn no_browser(self, reason: &NoBrowser) -> &'static str {
        match reason {
            NoBrowser::NotFound { .. } => self.pick("No browser found", "没有找到浏览器"),
            NoBrowser::ChosenMissing(_) => self.pick(
                "The browser you have chosen is gone",
                "你选择的浏览器不见了",
            ),
            NoBrowser::NoSandbox { .. } => self.pick(
                "The browser cannot isolate its pages",
                "浏览器无法把网页隔离起来",
            ),
            NoBrowser::Failed { .. } => self.pick("The browser did not start", "浏览器没有启动"),
        }
    }

    fn what_to_do(self, reason: &NoBrowser) -> &'static str {
        match reason {
            NoBrowser::NotFound { .. } => self.pick(
                "mia shows pages with Chrome, Chromium or a relative. It looked for these:",
                "mia 用 Chrome、Chromium 或同类浏览器显示网页。它找过这些：",
            ),
            NoBrowser::ChosenMissing(_) => self.pick("It was here:", "它原来在这里："),
            NoBrowser::NoSandbox { .. } => self.pick(
                "This system does not let it build a sandbox, and without one a page could reach \
                 your files. So mia does not start it. A Chrome installed from Google's package \
                 usually works; otherwise the administrator has to allow it. The browser said:",
                "系统不允许它建立沙箱，而没有沙箱，网页就可能碰到你的文件，所以 mia 不会启动它。\
                 用 Google 官方安装包装的 Chrome 通常可以用；否则需要管理员放行。浏览器的说明：",
            ),
            NoBrowser::Failed { .. } => self.pick("The browser said:", "浏览器的说明："),
        }
    }

    fn downloading(self, progress: &Fetched) -> SharedString {
        const MB: u64 = 1_000_000;
        match progress {
            Fetched::Part { total: 0, .. } => self
                .pick("Asking for the newest version…", "正在查询最新版本…")
                .into(),
            Fetched::Part { bytes, total } => {
                let (here, all) = (bytes / MB, total / MB);
                match self {
                    Self::English => format!("{here} of {all} MB"),
                    Self::Chinese => format!("{here} / {all} MB"),
                }
                .into()
            }
            Fetched::Unpacking | Fetched::Done(_) => self.pick("Unpacking…", "正在解压…").into(),
        }
    }

    pub fn download_failed(self, failure: &DownloadError) -> SharedString {
        match failure {
            DownloadError::Unreachable(reason) => match self {
                Self::English => format!("The download failed: {reason}"),
                Self::Chinese => format!("下载失败：{reason}"),
            }
            .into(),
            DownloadError::NotOffered => self
                .pick(
                    "Google does not make it for this kind of machine",
                    "Google 没有为这种机器提供它",
                )
                .into(),
            DownloadError::Storage(reason) => match self {
                Self::English => format!("The download could not be stored: {reason}"),
                Self::Chinese => format!("下载的文件无法保存：{reason}"),
            }
            .into(),
        }
    }
}
