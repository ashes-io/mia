use std::rc::Rc;

use gpui_kit::{component::StyledExt as _, prelude::*, *};
use mia_browser::{DownloadError, Fetched, NoBrowser, Program, Source};
use mia_domain::BrowserSettings;
use serde_json::json;

use super::Browser;
use crate::{
    ActiveLanguage as _, ActivePalette as _, Language, STRONG, TextSize as _, button, main_button,
    problem_note, pt, remote_picker, spoken, window::desk::Desk,
};

/// Which browser mia uses, and the download of one. There is one of these for each window, so a
/// download goes on wherever the user is.
pub struct BrowserProgram {
    browser: Rc<dyn Browser>,
    /// `None` until mia has looked for one.
    found: Option<Result<Program, NoBrowser>>,
    looking: Option<Task<()>>,
    download: Option<Download>,
    failure: Option<DownloadError>,
    newer: Option<Result<Option<String>, DownloadError>>,
    checking: Option<Task<()>>,
}

/// mia has looked for a browser once more, so what could not be done before may work now.
pub struct LookedAgain;

impl EventEmitter<LookedAgain> for BrowserProgram {}

struct Download {
    progress: Fetched,
    /// Dropping this ends it.
    _kept: Task<()>,
}

impl BrowserProgram {
    pub fn new(browser: Rc<dyn Browser>, cx: &mut Context<Self>) -> Self {
        let mut program = Self {
            browser,
            found: None,
            looking: None,
            download: None,
            failure: None,
            newer: None,
            checking: None,
        };
        program.look_again(cx);
        program
    }

    /// The browser that opens the next page if none runs, or why there is none. `None` until mia
    /// has looked for one.
    pub fn found(&self) -> Option<&Result<Program, NoBrowser>> {
        self.found.as_ref()
    }

    pub fn look_again(&mut self, cx: &mut Context<Self>) {
        let found = self.browser.find(cx);
        self.looking = Some(cx.spawn(async move |program, cx| {
            let found = found.await;
            program
                .update(cx, |program, cx| {
                    program.found = found.or(program.found.take());
                    program.looking = None;
                    cx.emit(LookedAgain);
                    cx.notify();
                })
                .ok();
        }));
    }

    /// Fetches the newest Chrome for Testing.
    pub fn download(&mut self, cx: &mut Context<Self>) {
        if self.download.is_some() {
            return;
        }
        self.failure = None;
        let program = cx.weak_entity();
        let tell = move |fetched, cx: &mut App| {
            program.update(cx, |it, cx| it.hear(fetched, cx)).ok();
        };
        self.download = Some(Download {
            progress: Fetched::Part { bytes: 0, total: 0 },
            _kept: self.browser.download(Box::new(tell), cx),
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
        None => div(),
        Some(Err(reason)) => no_browser(reason, desk, cx),
        Some(Ok(found)) => {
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
pub fn no_browser(reason: &NoBrowser, desk: &Entity<Desk>, cx: &App) -> Div {
    let l = cx.language();
    let p = cx.palette();
    let details = match reason {
        NoBrowser::NoSandbox { said } | NoBrowser::Failed { said } => vec![said.trim().to_owned()],
        NoBrowser::ChosenMissing(path) => vec![path.display().to_string()],
        NoBrowser::NotFound { looked_for } => looked_for.clone(),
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
        let label = l.download_chrome_for_testing();
        main_button("download", label)
            .on_click(move |_, _, cx| program.update(cx, BrowserProgram::download))
    });
    let choose = {
        let desk = desk.clone();
        button("choose", l.choose_a_browser())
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
        button("search", l.let_mia_find_one()).on_click(search)
    });
    let look = found.is_err().then(|| {
        button("look", l.look_again())
            .on_click(move |_, _, cx| program.update(cx, BrowserProgram::look_again))
    });
    let about = can_download.then(|| {
        let about = l.download_is_kept_apart();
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
    let cancel = button("cancel", l.cancel())
        .on_click(move |_, _, cx| program.update(cx, BrowserProgram::cancel));
    div().v_flex().gap(pt(8.)).pt(pt(4.)).child(bar).child(
        div()
            .h_flex()
            .gap(pt(12.))
            .child(spoken(words).flex_1().list().text_color(p.soft))
            .child(cancel),
    )
}

/// Lets the user pick the program: in the system's own dialog on the same machine, or on the
/// service's machine when connected from elsewhere.
fn choose(desk: &Entity<Desk>, window: &mut Window, cx: &mut App) {
    let host = desk.read(cx).host().clone();
    if !host.is_here() {
        let desk = desk.clone();
        remote_picker::open(
            host,
            true,
            move |path, _, cx| {
                desk.update(cx, |desk, cx| {
                    desk.change_browser(|it| it.program = Some(path), cx);
                });
            },
            window,
            cx,
        );
        return;
    }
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
        self.part(BrowserSettings::NAME)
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
            Source::Chosen => self.browser_is_your_choice(),
            Source::Installed => self.browser_is_installed(),
            Source::Downloaded { version } => {
                return self.browser_is_downloaded(version).into();
            }
        }
        .into()
    }

    fn no_browser(self, reason: &NoBrowser) -> &'static str {
        match reason {
            NoBrowser::NotFound { .. } => self.no_browser_found(),
            NoBrowser::ChosenMissing(_) => self.chosen_browser_is_gone(),
            NoBrowser::NoSandbox { .. } => self.browser_cannot_isolate_pages(),
            NoBrowser::Failed { .. } => self.browser_did_not_start(),
        }
    }

    fn what_to_do(self, reason: &NoBrowser) -> &'static str {
        match reason {
            NoBrowser::NotFound { .. } => self.mia_looked_for_these_browsers(),
            NoBrowser::ChosenMissing(_) => self.browser_was_here(),
            NoBrowser::NoSandbox { .. } => self.no_sandbox_for_the_browser(),
            NoBrowser::Failed { .. } => self.browser_said(),
        }
    }

    fn downloading(self, progress: &Fetched) -> SharedString {
        const MB: u64 = 1_000_000;
        match progress {
            Fetched::Part { total: 0, .. } => self.asking_for_the_newest_version().into(),
            Fetched::Part { bytes, total } => {
                let (here, all) = (bytes / MB, total / MB);
                self.megabytes_so_far(all, here).into()
            }
            Fetched::Unpacking | Fetched::Done(_) => self.unpacking().into(),
        }
    }

    pub fn download_failed(self, failure: &DownloadError) -> SharedString {
        match failure {
            DownloadError::Unreachable(reason) => self.download_did_not_work(reason).into(),
            DownloadError::NotOffered => self.google_does_not_make_it().into(),
            DownloadError::Storage(reason) => self.download_cannot_be_stored(reason).into(),
        }
    }
}
