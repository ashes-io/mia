use std::{
    collections::BTreeMap,
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, atomic::AtomicU32},
    thread::JoinHandle,
};

use mia_domain::SessionId;
use serde_json::{Value, json};

use crate::{
    Action, Answer, Control, Event, Events, Page, PageId, Programs, Refusal, Rules, Size, View,
    address::{complete, is_web},
    downloads::Downloads,
    events::{Followers, lock},
    protocol::dialog_answer,
    run::{House, Place, Run, spawn},
    session::Sessions,
    visit::Visit,
};

/// The browser and all its pages. The program starts with the first page. It ends after the last,
/// and at the latest when this is dropped.
///
/// Only dropping it takes time. What else does is told to a callback, on a thread of its own.
pub struct Browser(Arc<Core>);

pub struct Core {
    pub house: Arc<House>,
    programs: Programs,
    /// The last run of the program, which may be over.
    run: Mutex<Option<Arc<Run>>>,
    /// Held while the program starts.
    starts: Mutex<Starts>,
}

#[derive(Default)]
struct Starts {
    /// Is done once the last run is over.
    keeper: Option<JoinHandle<()>>,
    /// The program is not started any more.
    closed: bool,
}

impl Browser {
    /// Keeps everything in `folder`: the lasting profile, downloads, and mia's own copy of a
    /// browser. Nobody else may use it meanwhile.
    pub fn new(folder: PathBuf) -> Self {
        let programs = Programs::new(folder.join("programs"));
        let house = House {
            downloads: Downloads::new(folder.join("downloads")),
            folder,
            sessions: Sessions::default(),
            followers: Followers::default(),
            last_page: AtomicU32::new(0),
        };
        Self(Arc::new(Core {
            house: Arc::new(house),
            programs,
            run: Mutex::default(),
            starts: Mutex::default(),
        }))
    }

    pub fn subscribe(&self) -> Events {
        self.0.house.followers.add()
    }

    /// Which browser is used, and where to get one.
    pub fn programs(&self) -> &Programs {
        &self.0.programs
    }

    /// Reads the bytes of a file that a page of `session` has downloaded.
    pub fn read_download(&self, session: SessionId, path: &Path) -> io::Result<Vec<u8>> {
        self.0.house.downloads.read_completed(session, path)
    }

    /// Says what a session may do from now on. Until then it has the strictest rules.
    pub fn set_rules(&self, session: SessionId, rules: Rules) {
        self.0.house.sessions.set_rules(session, rules);
    }

    /// Carries out what the agent of a session wants to do.
    pub fn act(
        &self,
        session: SessionId,
        action: Action,
        reply: impl FnOnce(Result<Answer, Refusal>) + Send + 'static,
    ) {
        let core = self.0.clone();
        spawn("browser action", move || reply(core.act(session, action)));
    }

    /// Closes the pages of a session, and deletes its downloads and all else that is known of it.
    pub fn end_session(&self, session: SessionId) {
        let core = self.0.clone();
        spawn("browser session", move || {
            if let Some(run) = core.run() {
                run.end_session(session);
            }
            core.house.sessions.forget(session);
            core.house.downloads.delete(session);
        });
    }

    /// The pages of a session, oldest first.
    pub fn pages(&self, session: SessionId) -> Vec<Page> {
        let Some(run) = self.0.run() else {
            return Vec::new();
        };
        let state = run.state();
        state.of(session).map(|page| page.page.clone()).collect()
    }

    /// The pages of all sessions that have any, each oldest first.
    pub fn all_pages(&self) -> BTreeMap<SessionId, Vec<Page>> {
        let mut all = BTreeMap::<_, Vec<_>>::new();
        if let Some(run) = self.0.run() {
            for page in run.state().pages.values() {
                all.entry(page.owner).or_default().push(page.page.clone());
            }
        }
        all
    }

    /// Opens what the user typed as an address, or an empty page, for the user. The reply comes
    /// before the page has loaded.
    pub fn open(
        &self,
        session: SessionId,
        address: Option<&str>,
        reply: impl FnOnce(Result<PageId, Refusal>) + Send + 'static,
    ) {
        let core = self.0.clone();
        let address = address.map(complete);
        spawn("browser page", move || {
            let place = match core.place() {
                Ok(place) => place,
                Err(refusal) => return reply(Err(refusal)),
            };
            let opened = place.new_page(session, Control::User { asked: None });
            reply(opened.clone());
            if let (Ok(page), Some(address)) = (opened, address) {
                place.go_to(page, &address);
            }
        });
    }

    /// Closes a page, whoever has control of it.
    pub fn close(&self, page: PageId) {
        if let Some(run) = self.0.run() {
            spawn("browser page", move || {
                // It is gone at the latest with the browser.
                let _ = run.close(page);
            });
        }
    }

    /// Gives a page back to its agent.
    pub fn hand_back(&self, page: PageId) {
        let Some(run) = self.0.run() else { return };
        let owner = run.change(|state| {
            let page = state.pages.get_mut(&page)?;
            let before = std::mem::replace(&mut page.page.control, Control::Agent);
            (before != Control::Agent).then_some(page.owner)
        });
        if let Some(owner) = owner {
            let followers = &self.0.house.followers;
            followers.tell(Event::HandedBack(owner, page));
            followers.tell(Event::Pages(owner));
        }
    }

    /// Puts a page in front of the user. `None` if it has gone.
    pub fn view(&self, page: PageId, size: Size) -> Option<View> {
        View::new(self.0.run()?, self.0.house.clone(), page, size)
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        let mut starts = lock(&self.0.starts);
        starts.closed = true;
        if let Some(run) = self.0.run() {
            run.leave();
        }
        if let Some(keeper) = starts.keeper.take() {
            // Fails if it panicked, and then there is nothing left to wait for.
            let _ = keeper.join();
        }
    }
}

impl Core {
    fn run(&self) -> Option<Arc<Run>> {
        lock(&self.run).clone()
    }

    /// The running browser, with room for one more page. Starts it if need be.
    fn place(&self) -> Result<Place, Refusal> {
        let mut starts = lock(&self.starts);
        if starts.closed {
            return Err(Refusal::BrowserEnded);
        }
        if let Some(place) = self.run().and_then(|run| run.place()) {
            return Ok(place);
        }
        if let Some(keeper) = starts.keeper.take() {
            // The profile can only be used once the last run has let go of it.
            let _ = keeper.join();
        }
        self.programs.tidy();
        let program = self.programs.find().map_err(Refusal::NoBrowser)?;
        let (place, keeper) =
            Run::start(&program, self.house.clone()).map_err(Refusal::NoBrowser)?;
        starts.keeper = Some(keeper);
        *lock(&self.run) = Some((*place).clone());
        Ok(place)
    }

    pub fn visit(&self, session: SessionId, page: PageId, acts: bool) -> Result<Visit, Refusal> {
        let run = self.run().ok_or(Refusal::NoSuchPage(page))?;
        Visit::new(run, self.house.clone(), session, page, acts)
    }

    pub fn open_for_agent(
        &self,
        session: SessionId,
        address: &str,
        page: Option<PageId>,
    ) -> Result<Value, Refusal> {
        if !is_web(address) {
            return Err(Refusal::OtherProgram(address.to_owned()));
        }
        self.house.sessions.check_host(session, address)?;
        if let Some(page) = page {
            let run = self.run().ok_or(Refusal::NoSuchPage(page))?;
            run.change(|state| {
                let page = state.find(session, page)?;
                page.held_by_agent()?;
                // It starts again with the new address.
                page.page.crashed = false;
                Ok(())
            })?;
            run.end_scripts(page);
            return self.visit(session, page, true)?.open(address);
        }
        let place = self.place()?;
        let page = place.new_page(session, Control::Agent)?;
        let opened = self.visit(session, page, true)?.open(address);
        // The agent gets no page to deal with if it does not get the one it wanted.
        if let Err(Refusal::NotOpened { .. } | Refusal::NeedsPermit(_) | Refusal::OtherProgram(_)) =
            opened
        {
            let _ = place.close(page);
        }
        opened
    }

    pub fn close_for_agent(&self, session: SessionId, page: PageId) -> Result<Value, Refusal> {
        let run = self.run().ok_or(Refusal::NoSuchPage(page))?;
        run.state().find(session, page)?.held_by_agent()?;
        run.close(page)?;
        Ok(json!({ "closed": page }))
    }

    pub fn answer_dialog(
        &self,
        session: SessionId,
        page: PageId,
        accept: bool,
        text: Option<String>,
    ) -> Result<Value, Refusal> {
        let run = self.run().ok_or(Refusal::NoSuchPage(page))?;
        let link = {
            let mut state = run.state();
            let page = state.find(session, page)?;
            page.held_by_agent()?;
            page.page.dialog.as_ref().ok_or(Refusal::NoDialog)?;
            page.link.clone()
        };
        let (method, params) = dialog_answer(accept, text);
        run.call(&link, method, params)?;
        self.visit(session, page, true)?.finish(json!({}))
    }

    pub fn hand_over(
        &self,
        session: SessionId,
        page: PageId,
        reason: String,
    ) -> Result<Value, Refusal> {
        let run = self.run().ok_or(Refusal::NoSuchPage(page))?;
        let brief = run.change(|state| {
            let page = state.find(session, page)?;
            page.held_by_agent()?;
            page.page.control = Control::User {
                asked: Some(reason.clone()),
            };
            Ok(page.brief())
        })?;
        let followers = &self.house.followers;
        followers.tell(Event::HandedOver(session, page, reason));
        followers.tell(Event::Pages(session));
        Ok(json!({ "page": brief }))
    }

    pub fn pages_of(&self, session: SessionId) -> Value {
        let run = self.run();
        let pages = run.map(|run| {
            let state = run.state();
            state
                .of(session)
                .map(|page| page.brief())
                .collect::<Vec<_>>()
        });
        json!({ "pages": pages.unwrap_or_default() })
    }
}
