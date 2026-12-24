use std::{any::Any, path::PathBuf, sync::Arc};

use gpui_kit::{App, Task, WeakEntity};
use mia_browser::{
    DownloadError, Fetched, Go, Input, NoBrowser, Page, PageId, Program, Refusal, Screen, Size,
    View,
};
use mia_domain::SessionId;

use super::{Browser, BrowserView, Web};

impl Browser for Arc<mia_browser::Browser> {
    fn watch(&self, web: WeakEntity<Web>, cx: &mut App) -> Task<()> {
        let events = self.subscribe();
        cx.spawn(async move |cx| {
            while let Some(event) = events.next().await {
                if web.update(cx, |web, cx| web.hear(event, cx)).is_err() {
                    break;
                }
            }
        })
    }

    fn pages(&self, session: SessionId) -> Vec<Page> {
        self.as_ref().pages(session)
    }

    fn open(
        &self,
        session: SessionId,
        address: Option<&str>,
        cx: &mut App,
    ) -> Task<Result<PageId, Refusal>> {
        let (sender, opened) = async_channel::bounded(1);
        self.as_ref().open(session, address, move |page| {
            // Nobody may want to know any more.
            let _ = sender.try_send(page);
        });
        cx.spawn(async move |_| opened.recv().await.unwrap_or(Err(Refusal::BrowserEnded)))
    }

    fn close(&self, page: PageId) {
        self.as_ref().close(page);
    }

    fn hand_back(&self, page: PageId) {
        self.as_ref().hand_back(page);
    }

    fn view(&self, page: PageId, size: Size) -> Option<Box<dyn BrowserView>> {
        Some(Box::new(self.as_ref().view(page, size)?))
    }

    fn find(&self) -> Result<Program, NoBrowser> {
        self.programs().find()
    }

    fn download(&self, tell: Box<dyn FnMut(Fetched) + Send>) -> Box<dyn Any> {
        Box::new(self.programs().download(tell))
    }

    fn check(&self, cx: &mut App) -> Task<Result<Option<String>, DownloadError>> {
        let (sender, checked) = async_channel::bounded(1);
        self.programs().check(move |newer| {
            // Nobody may want to know any more.
            let _ = sender.try_send(newer);
        });
        cx.spawn(async move |_| {
            let ended = || Err(DownloadError::Unreachable("mia is ending".into()));
            checked.recv().await.unwrap_or_else(|_| ended())
        })
    }
}

impl BrowserView for View {
    fn resize(&self, size: Size) {
        self.resize(size);
    }

    fn screen(&self) -> Screen {
        self.screen()
    }

    fn input(&self, input: Input) {
        self.input(input);
    }

    fn offer(&self, text: String) {
        self.offer(text);
    }

    fn go(&self, to: Go) {
        self.go(to);
    }

    fn take_control(&self) {
        self.take_control();
    }

    fn answer(&self, accept: bool, text: Option<String>) {
        self.answer(accept, text);
    }

    fn give_files(&self, files: &[PathBuf]) {
        self.give_files(files);
    }
}
