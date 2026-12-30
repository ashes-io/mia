use std::{mem, path::PathBuf, sync::Arc};

use mia_domain::{
    Automation, AutomationId, Bot, BotId, Chain, ChainId, Event, Item, ItemId, Message, MessageId,
    Mission, MissionId, Picture, PictureId, Post, Project, ProjectId, Proposal, Run, Session,
    SessionId, SharedList, Space, Workbench,
};
use mia_store::{Change, Error, Page, Position, ProjectFolder, SpaceFolder, Store};
use serde_json::Value;

/// Everything mia knows, in memory and on the disk. A change is made in memory first, and
/// [`commit`](Self::commit) saves all that have come together. There is no other way to change
/// anything, so nothing can be forgotten.
pub struct Ledger {
    store: Store,
    workbench: Arc<Workbench>,
    /// What to write again, in the order in which it first changed.
    changed: Vec<Key>,
    settings: Vec<String>,
    events: Vec<(SessionId, Event)>,
    runs: Vec<Run>,
    deleted: Vec<Change<'static>>,
}

/// What has reached the disk.
#[derive(Default)]
pub struct Saved {
    /// Whether the workbench is another one now.
    pub workbench: bool,
    /// What is new in the transcripts.
    pub events: Vec<(SessionId, Event)>,
}

/// Something the workbench has a list of.
pub trait Record: Clone {
    type Id: Copy;
    type List: List<Self>;
    fn id(&self) -> Self::Id;
    fn key(id: Self::Id) -> Key;
    fn list(workbench: &mut Workbench) -> &mut Self::List;
}

macro_rules! records {
    ($($record:ident($id:ident) in $list:ident: $kind:ident,)*) => {
        #[derive(Clone, Copy, PartialEq)]
        pub enum Key {
            $($record($id),)*
        }

        impl Key {
            fn change(self, workbench: &Workbench) -> Option<Change<'_>> {
                match self {
                    $(Self::$record(id) => workbench
                        .$list
                        .iter()
                        .find(|record| record.id == id)
                        .map(Change::$record),)*
                }
            }
        }

        $(impl Record for $record {
            type Id = $id;
            type List = $kind<$record>;

            fn id(&self) -> $id {
                self.id
            }

            fn key(id: $id) -> Key {
                Key::$record(id)
            }

            fn list(workbench: &mut Workbench) -> &mut Self::List {
                &mut workbench.$list
            }
        })*
    };
}

/// A list of the workbench.
pub trait List<T> {
    fn add(&mut self, record: T);
    fn edit(&mut self, is: impl Fn(&T) -> bool) -> Option<&mut T>;
}

impl<T> List<T> for Vec<T> {
    fn add(&mut self, record: T) {
        self.push(record);
    }

    fn edit(&mut self, is: impl Fn(&T) -> bool) -> Option<&mut T> {
        self.iter_mut().find(|record| is(record))
    }
}

impl<T: Clone> List<T> for SharedList<T> {
    fn add(&mut self, record: T) {
        self.push(record);
    }

    fn edit(&mut self, is: impl Fn(&T) -> bool) -> Option<&mut T> {
        self.edit(is)
    }
}

records! {
    Project(ProjectId) in projects: Vec,
    Bot(BotId) in bots: Vec,
    Session(SessionId) in sessions: Vec,
    Item(ItemId) in items: Vec,
    Chain(ChainId) in chains: SharedList,
    Message(MessageId) in messages: SharedList,
    Post(MessageId) in posts: SharedList,
    Automation(AutomationId) in automations: Vec,
    Mission(MissionId) in missions: Vec,
    Proposal(MissionId) in proposals: Vec,
}

impl Ledger {
    pub fn new(store: Store, workbench: Workbench) -> Self {
        Self {
            store,
            workbench: Arc::new(workbench),
            changed: Vec::new(),
            settings: Vec::new(),
            events: Vec::new(),
            runs: Vec::new(),
            deleted: Vec::new(),
        }
    }

    pub fn workbench(&self) -> &Arc<Workbench> {
        &self.workbench
    }

    /// The record itself, to be changed in place.
    pub fn edit<T: Record>(&mut self, id: T::Id) -> Option<&mut T> {
        let key = T::key(id);
        // Looking first keeps the workbench from being copied for nothing.
        key.change(&self.workbench)?;
        self.touch(key);
        let list = T::list(Arc::make_mut(&mut self.workbench));
        list.edit(|record| T::key(record.id()) == key)
    }

    pub fn add<T: Record>(&mut self, record: T) {
        self.touch(T::key(record.id()));
        T::list(Arc::make_mut(&mut self.workbench)).add(record);
    }

    /// A number for a new item, as the user sees it.
    pub fn next_item_number(&mut self) -> u32 {
        self.store.next_item_number()
    }

    pub fn next_message_id(&mut self) -> MessageId {
        self.store.next_message_id()
    }

    pub fn delete_project(&mut self, id: ProjectId) {
        self.delete::<Project>(id, Change::DeleteProject(id));
    }

    pub fn delete_bot(&mut self, id: BotId) {
        self.delete::<Bot>(id, Change::DeleteBot(id));
    }

    /// Takes the transcript along.
    pub fn delete_session(&mut self, id: SessionId) {
        self.delete::<Session>(id, Change::DeleteSession(id));
    }

    pub fn delete_automation(&mut self, id: AutomationId) {
        self.delete::<Automation>(id, Change::DeleteAutomation(id));
    }

    /// Takes along what stands on its board.
    pub fn delete_mission(&mut self, id: MissionId) {
        let posts = &mut Arc::make_mut(&mut self.workbench).posts;
        posts.retain(|post| post.mission != id);
        self.delete::<Mission>(id, Change::DeleteMission(id));
    }

    pub fn delete_proposal(&mut self, id: MissionId) {
        self.delete::<Proposal>(id, Change::DeleteProposal(id));
    }

    fn delete<T: Record<List = Vec<T>>>(&mut self, id: T::Id, change: Change<'static>) {
        let key = T::key(id);
        let list = T::list(Arc::make_mut(&mut self.workbench));
        list.retain(|record| T::key(record.id()) != key);
        self.deleted.push(change);
    }

    pub fn set(&mut self, name: String, value: Value) {
        let settings = &mut Arc::make_mut(&mut self.workbench).settings;
        settings.insert(name.clone(), value);
        self.settings.push(name);
    }

    /// Adds to a session's transcript.
    pub fn record(&mut self, session: SessionId, event: Event) {
        self.events.push((session, event));
    }

    /// Writes a run into the history of its automation, in place of what was there about it.
    pub fn keep(&mut self, run: Run) {
        self.runs.push(run);
    }

    /// Whether anything has changed since the last commit.
    pub fn has_changes(&self) -> bool {
        self.workbench_changed() || !self.events.is_empty()
    }

    fn workbench_changed(&self) -> bool {
        let is_same = self.changed.is_empty()
            && self.settings.is_empty()
            && self.runs.is_empty()
            && self.deleted.is_empty();
        !is_same
    }

    /// Saves everything that has changed. If that fails, it is all kept for the next time.
    pub fn commit(&mut self) -> Result<Saved, Error> {
        if !self.has_changes() {
            return Ok(Saved::default());
        }
        let workbench = &self.workbench;
        let mut events = Vec::new();
        for (session, event) in &self.events {
            // What an agent still says after its session was deleted has no place to go.
            if workbench.session(*session).is_some() {
                events.push((*session, serde_json::to_value(event)?));
            }
        }
        let records = self.changed.iter().filter_map(|key| key.change(workbench));
        let settings = self
            .settings
            .iter()
            .map(|name| Change::Setting(name, &workbench.settings[name]));
        let events = events
            .iter()
            .map(|(session, event)| Change::Event(*session, event));
        let runs = self.runs.iter();
        let runs = runs.filter(|run| workbench.automation(run.automation).is_some());
        let changes: Vec<_> = records
            .chain(settings)
            .chain(events)
            .chain(runs.map(Change::Run))
            .chain(self.deleted.iter().copied())
            .collect();
        self.store.save(&changes)?;

        let saved = Saved {
            workbench: self.workbench_changed(),
            events: mem::take(&mut self.events),
        };
        self.changed.clear();
        self.settings.clear();
        self.runs.clear();
        self.deleted.clear();
        Ok(saved)
    }

    /// Up to `limit` entries of a transcript, as far as they are saved.
    pub fn transcript(
        &self,
        session: SessionId,
        before: Option<Position>,
        limit: u32,
    ) -> Result<Page, Error> {
        self.store.transcript(session, before, limit)
    }

    /// The last runs of an automation, as far as they are saved. The newest comes first.
    pub fn runs(&self, automation: AutomationId, limit: u32) -> Result<Vec<Run>, Error> {
        self.store.runs(automation, limit)
    }

    pub fn space_folder(&self, space: Space) -> std::io::Result<SpaceFolder> {
        self.store.space_folder(space)
    }

    pub fn project_folder(&self, project: ProjectId) -> std::io::Result<ProjectFolder> {
        self.store.project_folder(project)
    }

    pub fn keep_picture(&self, id: PictureId, picture: &Picture) -> std::io::Result<()> {
        self.store.keep_picture(id, picture)
    }

    pub fn has_picture(&self, picture: PictureId) -> bool {
        self.store.has_picture(picture)
    }

    pub fn pictures(&self) -> PathBuf {
        self.store.pictures()
    }

    fn touch(&mut self, key: Key) {
        if !self.changed.contains(&key) {
            self.changed.push(key);
        }
    }
}
