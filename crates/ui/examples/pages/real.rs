//! A real browser behind the window, with nothing in between.

use std::{path::PathBuf, sync::Arc};

use gpui_kit::{App, Task, WeakEntity};
use mia_browser::{
    DownloadError, Go, Input, NoBrowser, Page, PageId, Program, Refusal, Screen, Size, View,
};
use mia_domain::SessionId;
use mia_ui::{Browser, BrowserView, TellFetched, Web};

pub struct Real(pub Arc<mia_browser::Browser>);

impl Browser for Real {
    fn watch(&self, web: WeakEntity<Web>, cx: &mut App) -> Task<()> {
        let events = self.0.subscribe();
        cx.spawn(async move |cx| {
            while let Some(event) = events.next().await {
                if web.update(cx, |web, cx| web.hear(event, cx)).is_err() {
                    break;
                }
            }
        })
    }

    fn pages(&self, session: SessionId) -> Vec<Page> {
        self.0.pages(session)
    }

    fn open(
        &self,
        session: SessionId,
        address: Option<&str>,
        cx: &mut App,
    ) -> Task<Result<PageId, Refusal>> {
        let (sender, opened) = async_channel::bounded(1);
        self.0.open(session, address, move |page| {
            // Nobody may want to know any more.
            let _ = sender.try_send(page);
        });
        cx.spawn(async move |_| opened.recv().await.unwrap_or(Err(Refusal::BrowserEnded)))
    }

    fn close(&self, page: PageId) {
        self.0.close(page);
    }

    fn hand_back(&self, page: PageId) {
        self.0.hand_back(page);
    }

    fn view(
        &self,
        page: PageId,
        size: Size,
        _: WeakEntity<Web>,
        _: &mut App,
    ) -> Option<Box<dyn BrowserView>> {
        Some(Box::new(Seen(self.0.view(page, size)?)))
    }

    fn find(&self, _: &mut App) -> Task<Option<Result<Program, NoBrowser>>> {
        Task::ready(Some(self.0.programs().find()))
    }

    fn download(&self, _: TellFetched, _: &mut App) -> Task<()> {
        unreachable!("there is no network here")
    }

    fn check(&self, _: &mut App) -> Task<Result<Option<String>, DownloadError>> {
        unreachable!("there is no network here")
    }
}

struct Seen(View);

impl BrowserView for Seen {
    fn resize(&self, size: Size) {
        self.0.resize(size);
    }

    fn screen(&self) -> Screen {
        self.0.screen()
    }

    fn input(&self, input: Input) {
        self.0.input(input);
    }

    fn offer(&self, text: String) {
        self.0.offer(text);
    }

    fn go(&self, to: Go) {
        self.0.go(to);
    }

    fn take_control(&self) {
        self.0.take_control();
    }

    fn answer(&self, accept: bool, text: Option<String>) {
        self.0.answer(accept, text);
    }

    fn give_files(&self, files: &[PathBuf]) {
        self.0.give_files(files);
    }
}
