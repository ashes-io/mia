use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

use mia_display::{Awake, WindowId};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    Control, Event, Key, Modifiers, PageId, Point, Pointer, Screen, Size,
    address::complete,
    events::lock,
    protocol::{Link, dialog_answer},
    run::{House, Run, spawn},
};

/// One page in front of the user. The page draws while one of these lives, unless a page that
/// shares its window is viewed as well: of those, only the last one that was opened or pressed
/// draws.
///
/// Whatever the user does to a page takes control of it, except moving the mouse and turning the
/// wheel.
pub struct View {
    run: Arc<Run>,
    house: Arc<House>,
    page: PageId,
    link: Link,
    window: WindowId,
    /// What was seen last, for while the window shows another page.
    seen: Mutex<Screen>,
    _awake: Awake,
}

/// What the user does with mouse, keyboard and input method.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Input {
    /// The mouse does something at this point, while these keys are held.
    Pointer(Point, Pointer, Modifiers),
    /// A key goes down, or repeats.
    KeyDown(Key),
    KeyUp(Key),
    /// This text is being composed at the text cursor, with the input method's own cursor behind
    /// so many characters of it.
    Compose {
        text: String,
        cursor: usize,
    },
    /// Text is finished, whether it was composed or not.
    Text(String),
}

/// Where the user goes from a page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Go {
    /// To what they typed as an address.
    To(String),
    Back,
    Forward,
    Reload,
    /// Nowhere: the page stops loading.
    Stop,
}

impl View {
    pub fn new(run: Arc<Run>, house: Arc<House>, page: PageId, size: Size) -> Option<Self> {
        let (link, window) = {
            let state = run.state();
            let page = state.pages.get(&page)?;
            (page.link.clone(), page.window?)
        };
        run.display.resize(window, size);
        run.change(|state| state.viewed.entry(window).or_default().push(page));
        run.show_viewed(window);
        Some(Self {
            _awake: run.display.wake(window),
            seen: Mutex::new(Screen::default()),
            run,
            house,
            page,
            link,
            window,
        })
    }

    pub fn resize(&self, size: Size) {
        self.run.display.resize(self.window, size);
    }

    /// What the page looks like now, or did before it showed a dialog: the browser draws one of its
    /// own over it.
    pub fn screen(&self) -> Screen {
        let mut seen = lock(&self.seen);
        let is_covered = seen.picture.is_some() && self.shows_dialog();
        if !is_covered
            && self.is_in_front()
            && let Some(screen) = self.run.display.screen(self.window)
        {
            *seen = screen;
        }
        seen.clone()
    }

    fn shows_dialog(&self) -> bool {
        let state = self.run.state();
        let page = state.pages.get(&self.page);
        page.is_some_and(|page| page.page.dialog.is_some())
    }

    pub fn input(&self, input: Input) {
        match &input {
            Input::Pointer(_, Pointer::Move | Pointer::Wheel { .. } | Pointer::Release(_), _)
            | Input::KeyUp(_) => {}
            _ => self.take_control(),
        }
        match input {
            Input::Pointer(at, pointer, held) => {
                if self.is_in_front() {
                    self.run.display.point(self.window, at, pointer, held);
                } else if matches!(pointer, Pointer::Press(_)) {
                    self.come_to_front();
                }
            }
            Input::KeyDown(key) => {
                if key.name == "Escape" {
                    // Ends the full screen of a page, as in any browser.
                    let script = "document.fullscreenElement && document.exitFullscreen()";
                    self.post("Runtime.evaluate", json!({ "expression": script }));
                }
                let has_menu = !self.screen().popups.is_empty();
                match key.in_menu().filter(|_| has_menu) {
                    Some(key) => self.run.display.press(self.window, key),
                    None => self.type_in("Input.dispatchKeyEvent", key.event(true)),
                }
            }
            Input::KeyUp(key) => self.type_in("Input.dispatchKeyEvent", key.event(false)),
            Input::Compose { text, cursor } => {
                // The browser counts as JavaScript does.
                let cursor: usize = text.chars().take(cursor).map(char::len_utf16).sum();
                let params = json!({
                    "text": text,
                    "selectionStart": cursor,
                    "selectionEnd": cursor,
                });
                self.type_in("Input.imeSetComposition", params);
            }
            Input::Text(text) => self.type_in("Input.insertText", json!({ "text": text })),
        }
    }

    /// Puts the user's clipboard at the page's disposal, for when they paste.
    pub fn offer(&self, text: String) {
        self.run.display.focus(self.window);
        self.run.display.offer(text);
    }

    pub fn go(&self, to: Go) {
        self.take_control();
        let entry = |forward: bool| {
            let state = self.run.state();
            let page = state.pages.get(&self.page)?;
            if forward { page.forward } else { page.back }
        };
        let through_history = |entry: Option<i64>| {
            if let Some(entry) = entry {
                self.post("Page.navigateToHistoryEntry", json!({ "entryId": entry }));
            }
        };
        match to {
            Go::To(typed) => {
                let (run, page) = (self.run.clone(), self.page);
                spawn("browser page", move || run.go_to(page, &complete(&typed)));
            }
            Go::Back => through_history(entry(false)),
            Go::Forward => through_history(entry(true)),
            Go::Reload => self.post("Page.reload", json!({})),
            Go::Stop => self.post("Page.stopLoading", json!({})),
        }
    }

    /// Answers the dialog that the page shows. `text` is for a prompt.
    pub fn answer(&self, accept: bool, text: Option<String>) {
        self.take_control();
        let (method, params) = dialog_answer(accept, text);
        self.post(method, params);
    }

    /// Gives the page the files that it wants. None at all means that it gets none.
    pub fn give_files(&self, files: &[PathBuf]) {
        self.take_control();
        let field = self.run.change(|state| {
            let page = state.pages.get_mut(&self.page)?;
            let field = page.file_field.take();
            page.files_given();
            field
        });
        if let Some((link, node)) = field
            && !files.is_empty()
        {
            let params = json!({ "files": files, "backendNodeId": node });
            self.run.post(&link, "DOM.setFileInputFiles", params);
        }
        self.tell();
    }

    /// Stores uploaded file contents from another computer for [`Self::give_files`].
    pub fn keep_upload(&self, name: &str, content: &[u8]) -> std::io::Result<PathBuf> {
        self.run.house.downloads.keep_upload(name, content)
    }

    /// The window may show another page while the agent acts on that.
    fn is_in_front(&self) -> bool {
        self.run.state().fronts.get(&self.window) == Some(&self.page)
    }

    /// Shows the page in place of another one that the user views in this window.
    fn come_to_front(&self) {
        self.run.change(|state| {
            let viewed = state.viewed.entry(self.window).or_default();
            if let Some(place) = viewed.iter().position(|page| *page == self.page) {
                viewed[place..].rotate_left(1);
            }
        });
        self.run.show_viewed(self.window);
    }

    /// The user wants to act on the page, though they have done nothing with it yet.
    pub fn take_control(&self) {
        let taken = self.run.change(|state| {
            let page = state.pages.get_mut(&self.page);
            let page = page.filter(|page| page.page.control == Control::Agent);
            page.map(|page| page.page.control = Control::User { asked: None })
        });
        if taken.is_some() {
            self.tell();
        }
    }

    fn tell(&self) {
        let owner = self
            .run
            .state()
            .pages
            .get(&self.page)
            .map(|page| page.owner);
        if let Some(owner) = owner {
            self.house.followers.tell(Event::Pages(owner));
        }
    }

    /// Passes on what the user types. It takes another way than the mouse and the clipboard, and
    /// must not overtake them.
    fn type_in(&self, method: &'static str, params: Value) {
        self.run.display.focus(self.window);
        let (run, link) = (Arc::downgrade(&self.run), self.link.clone());
        self.run.display.then(self.window, move || {
            if let Some(run) = run.upgrade() {
                run.post(&link, method, params);
            }
        });
    }

    fn post(&self, method: &str, params: Value) {
        self.run.post(&self.link, method, params);
    }
}

impl Drop for View {
    fn drop(&mut self) {
        self.run.change(|state| {
            let viewed = state.viewed.entry(self.window).or_default();
            if let Some(place) = viewed.iter().position(|page| *page == self.page) {
                viewed.remove(place);
            }
        });
        self.run.show_viewed(self.window);
    }
}
