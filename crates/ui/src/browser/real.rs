use std::{any::Any, sync::Arc};

use gpui_kit::{App, Task};
use mia_browser::{DownloadError, Fetched, NoBrowser, Program};

use super::Browser;

impl Browser for Arc<mia_browser::Browser> {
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
