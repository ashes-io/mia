//! What all parts of the window share: what mia knows, and where in it the user is.

use std::{
    collections::{BTreeMap, HashSet},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use gpui_kit::{App, Context, Task, component::ThemeMode};
use jiff::Timestamp;
use mia_domain::{
    Bot, BotId, Command, ItemCommand, ItemId, Mode, ProviderId, Session, SessionCommand, SessionId,
    Workbench,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Language, choose_appearance, choose_language, views};

/// Where what the window remembers is kept among the settings.
const SETTING: &str = "window";

/// Gets whatever the user wants done.
pub type OnCommand = Rc<dyn Fn(Command, &mut App)>;

/// How long the user has to be done with a change before it is kept.
const QUIET: Duration = Duration::from_millis(500);

/// How far a time on screen, such as "4 min", may lag behind.
const TIMES_LAG: Duration = Duration::from_secs(20);

/// How many sessions can be watched at once.
const WATCHED: usize = 4;

/// What the rail and the title bar lead to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Place {
    /// Everything that goes on, beside the open sessions.
    #[default]
    Inbox,
    /// What goes on with one bot, beside the open sessions.
    Bot(BotId),
    /// Something that takes the place of both.
    Page(Page),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Page {
    NewBot,
    Messages,
    Automations,
    Projects,
    Settings,
}

/// Where in the settings the user is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Spot {
    #[default]
    General,
    Providers,
    /// Where a provider is put together before it is added.
    NewProvider,
    Provider(ProviderId),
}

/// What the side panel can show about the current session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Panel {
    #[default]
    Changes,
    Browser,
    Items,
    Profile,
}

impl Panel {
    pub const ALL: [Self; 4] = [Self::Changes, Self::Browser, Self::Items, Self::Profile];
}

/// The place and size of the window on the screen, in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub maximized: bool,
}

/// What is the same when the window is opened again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Memory {
    frame: Option<Frame>,
    /// `None` follows the system, here and below.
    appearance: Option<ThemeMode>,
    language: Option<Language>,
    place: Place,
    settings: Spot,
    /// The open sessions as they stand side by side.
    tabs: Vec<SessionId>,
    /// The same sessions, the last used one first.
    recent: Vec<SessionId>,
    grid: bool,
    panel: Panel,
    side_open: bool,
    column_width: f32,
    side_width: f32,
    /// What finished before this moment is no news.
    news_seen: Timestamp,
}

impl Default for Memory {
    fn default() -> Self {
        Self {
            frame: None,
            appearance: None,
            language: None,
            place: Place::default(),
            settings: Spot::default(),
            tabs: Vec::new(),
            recent: Vec::new(),
            grid: false,
            panel: Panel::default(),
            side_open: false,
            column_width: 310.,
            side_width: 400.,
            news_seen: Timestamp::UNIX_EPOCH,
        }
    }
}

impl Memory {
    fn in_settings(workbench: &Workbench) -> Self {
        let kept = workbench.settings.get(SETTING).cloned();
        // Remembering is a convenience, so what cannot be understood is forgotten.
        kept.and_then(|kept| serde_json::from_value(kept).ok())
            .unwrap_or_default()
    }

    /// Lets go of what no longer exists.
    fn forget_the_gone(&mut self, workbench: &Workbench) {
        self.tabs.retain(|id| workbench.session(*id).is_some());
        self.recent.retain(|id| self.tabs.contains(id));
        if let Place::Bot(id) = self.place
            && workbench.bot(id).is_none()
        {
            self.place = Place::Inbox;
        }
    }
}

/// The parts of the window that have no room of their own now, and so cover the sessions.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Covers {
    pub column: bool,
    pub side: bool,
}

pub struct Desk {
    workbench: Arc<Workbench>,
    send: OnCommand,
    memory: Memory,
    kept: Memory,
    keeping: Option<Task<()>>,
    /// Items the user has decided on, of which mia has not taken notice yet.
    answered: HashSet<ItemId>,
    /// Settings the user has changed, of which mia has not taken notice yet.
    changed_settings: BTreeMap<&'static str, Value>,
    covers: Covers,
    /// Whether a column that has no room of its own is on screen now.
    column_drawn: bool,
    /// What in the side panel matters now, and so opens it.
    matter: Option<(SessionId, Panel)>,
    side_opened_itself: bool,
}

/// The place and size the window had when it was last open.
pub fn remembered_frame(workbench: &Workbench) -> Option<Frame> {
    Memory::in_settings(workbench).frame
}

impl Desk {
    pub fn new(workbench: Arc<Workbench>, send: OnCommand, cx: &mut Context<Self>) -> Self {
        let mut memory = Memory::in_settings(&workbench);
        memory.forget_the_gone(&workbench);
        choose_appearance(memory.appearance, cx);
        choose_language(memory.language, cx);
        cx.on_release(|desk, cx| desk.keep(cx)).detach();
        cx.spawn(async |desk, cx| {
            while desk.update(cx, |_, cx| cx.notify()).is_ok() {
                cx.background_executor().timer(TIMES_LAG).await;
            }
        })
        .detach();
        let mut desk = Self {
            workbench,
            send,
            kept: memory.clone(),
            memory,
            keeping: None,
            answered: HashSet::new(),
            changed_settings: BTreeMap::new(),
            covers: Covers::default(),
            column_drawn: false,
            matter: None,
            side_opened_itself: false,
        };
        desk.mind_the_side();
        desk
    }

    /// Takes in what mia knows now.
    pub fn show(&mut self, workbench: Arc<Workbench>, cx: &mut Context<Self>) {
        self.workbench = workbench;
        self.answered.clear();
        let known = &self.workbench.settings;
        self.changed_settings
            .retain(|name, value| known.get(*name) != Some(value));
        self.memory.forget_the_gone(&self.workbench);
        self.changed(cx);
    }

    pub fn workbench(&self) -> &Arc<Workbench> {
        &self.workbench
    }

    /// Sends what the user wants done. It leaves once the current change is complete, so that
    /// what comes of it can be shown at once.
    pub fn send(&self, command: impl Into<Command>, cx: &mut App) {
        let (send, command) = (self.send.clone(), command.into());
        cx.defer(move |cx| send(command, cx));
    }

    /// Whether there is nothing yet that the user could look at.
    pub fn is_new(&self) -> bool {
        self.workbench.bots.is_empty() && self.workbench.sessions.is_empty()
    }

    // Decisions

    /// Sends the user's decision, once: until mia has taken notice, the item counts as decided.
    pub fn answer(&mut self, item: ItemId, text: String, cx: &mut Context<Self>) {
        if self.answered.insert(item) {
            self.send(ItemCommand::Answer { item, text }, cx);
            cx.notify();
        }
    }

    pub fn is_answered(&self, item: ItemId) -> bool {
        self.answered.contains(&item)
    }

    // Settings

    /// A named part of the settings as the user has left it.
    pub fn setting(&self, name: &str) -> Option<&Value> {
        let changed = self.changed_settings.get(name);
        changed.or_else(|| self.workbench.settings.get(name))
    }

    pub fn set(&mut self, name: &'static str, value: Value, cx: &mut Context<Self>) {
        self.changed_settings.insert(name, value.clone());
        let name = name.into();
        self.send(Command::Set { name, value }, cx);
        cx.notify();
    }

    /// Where in the settings the user is, or was last.
    pub fn spot(&self) -> &Spot {
        &self.memory.settings
    }

    pub fn open_settings(&mut self, spot: Spot, cx: &mut Context<Self>) {
        self.memory.settings = spot;
        self.go(Place::Page(Page::Settings), cx);
    }

    // Where the user is

    pub fn place(&self) -> Place {
        self.memory.place
    }

    /// The bot whose overview is on screen.
    pub fn bot(&self) -> Option<&Bot> {
        match self.memory.place {
            Place::Bot(id) => self.workbench.bot(id),
            _ => None,
        }
    }

    pub fn go(&mut self, place: Place, cx: &mut Context<Self>) {
        // A second press on the same place puts a drawn column away again.
        let again = self.column_drawn && self.memory.place == place;
        self.column_drawn = self.covers.column && !again;
        self.memory.place = place;
        self.changed(cx);
    }

    /// Has parts that cover the sessions open only when the user asks for them.
    pub fn set_covers(&mut self, covers: Covers, cx: &mut Context<Self>) {
        if self.covers != covers {
            self.covers = covers;
            self.column_drawn &= covers.column;
            cx.notify();
        }
    }

    pub fn is_column_drawn(&self) -> bool {
        self.column_drawn
    }

    pub fn put_column_away(&mut self, cx: &mut Context<Self>) {
        if self.column_drawn {
            self.column_drawn = false;
            cx.notify();
        }
    }

    // Open sessions

    /// The open sessions as they stand side by side.
    pub fn tabs(&self) -> impl Iterator<Item = &Session> {
        let session = |id: &SessionId| self.workbench.session(*id);
        self.memory.tabs.iter().filter_map(session)
    }

    /// The session the user is in.
    pub fn current(&self) -> Option<&Session> {
        self.workbench.session(*self.memory.recent.first()?)
    }

    pub fn is_current(&self, session: SessionId) -> bool {
        self.memory.recent.first() == Some(&session)
    }

    /// The sessions on the stage: the current one, or in the grid the last used ones.
    pub fn watched(&self) -> Vec<&Session> {
        let count = if self.memory.grid { WATCHED } else { 1 };
        let last_used = &self.memory.recent[..count.min(self.memory.recent.len())];
        self.tabs()
            .filter(|session| last_used.contains(&session.id))
            .collect()
    }

    pub fn is_grid(&self) -> bool {
        self.memory.grid
    }

    pub fn toggle_grid(&mut self, cx: &mut Context<Self>) {
        self.memory.grid = !self.memory.grid;
        self.changed(cx);
    }

    /// Brings a session to the stage. It is a matter of looking: nothing starts.
    pub fn open(&mut self, session: SessionId, cx: &mut Context<Self>) {
        if !self.memory.tabs.contains(&session) {
            self.memory.tabs.push(session);
        }
        self.memory.recent.retain(|id| *id != session);
        self.memory.recent.insert(0, session);
        if let Place::Page(_) = self.memory.place {
            self.memory.place = Place::Inbox;
        }
        self.column_drawn = false;
        self.changed(cx);
    }

    /// Goes to where the work on an item can be followed.
    pub fn open_item(&mut self, item: ItemId, cx: &mut Context<Self>) {
        let Some(item) = self.workbench.item(item) else {
            return;
        };
        match self.workbench.session_of(item).map(|session| session.id) {
            Some(session) => self.open(session, cx),
            None => self.go(Place::Bot(item.owner), cx),
        }
    }

    /// Takes a session off the stage. It goes on as before.
    pub fn close(&mut self, session: SessionId, cx: &mut Context<Self>) {
        self.memory.tabs.retain(|id| *id != session);
        self.memory.recent.retain(|id| *id != session);
        self.changed(cx);
    }

    /// Goes `steps` tabs to the right, and from the last one to the first.
    pub fn turn(&mut self, steps: isize, cx: &mut Context<Self>) {
        let tabs = &self.memory.tabs;
        if let Some(current) = tabs.iter().position(|id| self.is_current(*id)) {
            let next = (current as isize + steps).rem_euclid(tabs.len() as isize);
            self.open(tabs[next as usize], cx);
        }
    }

    pub fn switch_mode(&self, mode: Mode, cx: &mut App) {
        if let Some(session) = self.current().filter(|session| session.mode != mode) {
            let session = session.id;
            self.send(SessionCommand::SwitchMode { session, mode }, cx);
        }
    }

    // The side panel

    /// The open tab of the side panel, unless the panel is closed.
    pub fn side(&self) -> Option<Panel> {
        let open = self.memory.side_open || self.side_opened_itself && !self.covers.side;
        open.then_some(self.memory.panel)
    }

    pub fn open_side(&mut self, panel: Panel, cx: &mut Context<Self>) {
        self.memory.panel = panel;
        self.memory.side_open = true;
        self.side_opened_itself = false;
        self.changed(cx);
    }

    pub fn toggle_side(&mut self, cx: &mut Context<Self>) {
        self.memory.side_open = self.side().is_none();
        self.side_opened_itself = false;
        self.changed(cx);
    }

    /// Closes the side panel if it covers the sessions.
    pub fn uncover_sessions(&mut self, cx: &mut Context<Self>) {
        if self.covers.side && self.side().is_some() {
            self.toggle_side(cx);
        }
    }

    /// Opens the side panel when something in it begins to matter, and closes it when that is
    /// over. What the user did meanwhile stays.
    fn mind_the_side(&mut self) {
        let matter = self.current().and_then(|session| {
            let panel = views::panel_that_matters(&self.workbench, session)?;
            Some((session.id, panel))
        });
        if matter == self.matter {
            return;
        }
        self.matter = matter;
        match matter {
            Some((_, panel)) if !self.memory.side_open => {
                self.memory.panel = panel;
                self.side_opened_itself = true;
            }
            _ => self.side_opened_itself = false,
        }
    }

    // What is remembered

    pub fn appearance(&self) -> Option<ThemeMode> {
        self.memory.appearance
    }

    pub fn set_appearance(&mut self, appearance: Option<ThemeMode>, cx: &mut Context<Self>) {
        self.memory.appearance = appearance;
        choose_appearance(appearance, cx);
        self.changed(cx);
    }

    pub fn language(&self) -> Option<Language> {
        self.memory.language
    }

    pub fn set_language(&mut self, language: Option<Language>, cx: &mut Context<Self>) {
        self.memory.language = language;
        choose_language(language, cx);
        self.changed(cx);
    }

    pub fn column_width(&self) -> f32 {
        self.memory.column_width
    }

    pub fn set_column_width(&mut self, width: f32, cx: &mut Context<Self>) {
        self.memory.column_width = width;
        self.changed(cx);
    }

    pub fn side_width(&self) -> f32 {
        self.memory.side_width
    }

    pub fn set_side_width(&mut self, width: f32, cx: &mut Context<Self>) {
        self.memory.side_width = width;
        self.changed(cx);
    }

    pub fn set_frame(&mut self, frame: Frame, cx: &mut Context<Self>) {
        let frame = match self.memory.frame {
            // This is what it returns to.
            Some(before) if frame.maximized => Frame {
                maximized: true,
                ..before
            },
            _ => frame,
        };
        self.memory.frame = Some(frame);
        self.changed(cx);
    }

    pub fn news_seen(&self) -> Timestamp {
        self.memory.news_seen
    }

    pub fn see_news(&mut self, now: Timestamp, cx: &mut Context<Self>) {
        self.memory.news_seen = now;
        self.changed(cx);
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.mind_the_side();
        if self.memory != self.kept {
            self.keeping = Some(cx.spawn(async |desk, cx| {
                cx.background_executor().timer(QUIET).await;
                desk.update(cx, |desk, cx| desk.keep(cx)).ok();
            }));
        }
        cx.notify();
    }

    fn keep(&mut self, cx: &mut App) {
        if self.memory == self.kept {
            return;
        }
        self.kept = self.memory.clone();
        let value = serde_json::to_value(&self.memory).expect("it consists of plain values");
        self.send(
            Command::Set {
                name: SETTING.into(),
                value,
            },
            cx,
        );
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui_kit::{AppContext as _, Entity, TestAppContext};
    use mia_domain::{AgentChoice, AgentId, Decision, Face, Item, PermissionMode, Role};
    use uuid::Uuid;

    use super::*;

    type Sent = Rc<RefCell<Vec<Command>>>;

    fn id<T: From<Uuid>>(n: u128) -> T {
        Uuid::from_u128(n).into()
    }

    fn agent() -> AgentChoice {
        AgentChoice {
            agent: AgentId("pi".into()),
            selection: Default::default(),
        }
    }

    /// A bot with seven workers. The seventh works on an item that needs a decision.
    fn workbench() -> Workbench {
        let session = |n| {
            let role = Role::Worker {
                bot: id(1),
                item: (n == 7).then_some(id(1)),
            };
            Session {
                title: format!("Job {n}"),
                state: mia_domain::SessionState::Idle(None),
                ..Session::new(id(n), role, agent(), Timestamp::UNIX_EPOCH)
            }
        };
        let now = Timestamp::UNIX_EPOCH;
        let mut item = Item::new(id(1), 1, "Merge".into(), String::new(), id(1), now);
        let decision = Decision {
            question: "Merge now?".into(),
            ..Decision::default()
        };
        item.ask(decision, now).unwrap();
        Workbench {
            bots: vec![Bot {
                id: id(1),
                name: "Celia".into(),
                job: String::new(),
                face: Face::default(),
                agent: agent(),
                mode: None,
                permission: PermissionMode::Ask,
                paused: false,
            }],
            sessions: (1..=7).map(session).collect(),
            items: vec![item],
            ..Default::default()
        }
    }

    fn desk(workbench: Workbench, cx: &mut TestAppContext) -> (Entity<Desk>, Sent) {
        let sent = Sent::default();
        let send = {
            let sent = sent.clone();
            Rc::new(move |command, _: &mut App| sent.borrow_mut().push(command))
        };
        let desk = cx.update(|cx| {
            crate::init(cx);
            cx.new(|cx| Desk::new(Arc::new(workbench), send, cx))
        });
        (desk, sent)
    }

    fn open(
        desk: &Entity<Desk>,
        sessions: impl IntoIterator<Item = u128>,
        cx: &mut TestAppContext,
    ) {
        for n in sessions {
            desk.update(cx, |desk, cx| desk.open(id(n), cx));
        }
    }

    fn numbers<'a>(sessions: impl IntoIterator<Item = &'a Session>) -> Vec<u128> {
        let number = |session: &Session| Uuid::from(session.id).as_u128();
        sessions.into_iter().map(number).collect()
    }

    #[gpui_kit::test]
    async fn an_open_session_gets_one_tab_and_closing_it_returns_to_the_last_used(
        cx: &mut TestAppContext,
    ) {
        let (desk, sent) = desk(workbench(), cx);
        open(&desk, [1, 2, 3, 1], cx);
        desk.update(cx, |desk, cx| {
            assert_eq!(numbers(desk.tabs()), [1, 2, 3]);
            assert_eq!(numbers(desk.current()), [1]);
            desk.close(id(1), cx);
            assert_eq!(numbers(desk.tabs()), [2, 3]);
            assert_eq!(numbers(desk.current()), [3]);
            desk.close(id(3), cx);
            desk.close(id(2), cx);
            assert_eq!(numbers(desk.current()), []);
        });
        assert_eq!(*sent.borrow(), []);
    }

    #[gpui_kit::test]
    async fn turning_goes_round_the_tabs(cx: &mut TestAppContext) {
        let (desk, _) = desk(workbench(), cx);
        desk.update(cx, |desk, cx| desk.turn(1, cx));
        open(&desk, [1, 2, 3], cx);
        desk.update(cx, |desk, cx| {
            for (steps, current) in [(1, 1), (1, 2), (-1, 1), (-1, 3)] {
                desk.turn(steps, cx);
                assert_eq!(numbers(desk.current()), [current]);
            }
        });
    }

    #[gpui_kit::test]
    async fn the_grid_shows_the_last_four_used_in_the_order_of_their_tabs(cx: &mut TestAppContext) {
        let (desk, _) = desk(workbench(), cx);
        open(&desk, [1, 2, 3, 4, 5], cx);
        desk.update(cx, |desk, cx| {
            assert_eq!(numbers(desk.watched()), [5]);
            desk.toggle_grid(cx);
            assert_eq!(numbers(desk.watched()), [2, 3, 4, 5]);
            desk.open(id(1), cx);
            assert_eq!(numbers(desk.watched()), [1, 3, 4, 5]);
        });
    }

    #[gpui_kit::test]
    async fn the_side_panel_opens_itself_only_while_something_in_it_matters(
        cx: &mut TestAppContext,
    ) {
        let (desk, _) = desk(workbench(), cx);
        desk.update(cx, |desk, cx| {
            desk.open(id(1), cx);
            assert_eq!(desk.side(), None);
            desk.open(id(7), cx);
            assert_eq!(desk.side(), Some(Panel::Items));
            desk.open(id(1), cx);
            assert_eq!(desk.side(), None);

            // Closed by the user, it does not open again for the same matter.
            desk.open(id(7), cx);
            desk.toggle_side(cx);
            desk.show(Arc::new(workbench()), cx);
            assert_eq!(desk.side(), None);

            // Opened by the user, it stays as it is.
            desk.open(id(1), cx);
            desk.open_side(Panel::Profile, cx);
            desk.open(id(7), cx);
            assert_eq!(desk.side(), Some(Panel::Profile));
            desk.open(id(1), cx);
            assert_eq!(desk.side(), Some(Panel::Profile));
        });
    }

    #[gpui_kit::test]
    async fn a_side_panel_that_covers_the_sessions_opens_only_when_asked(cx: &mut TestAppContext) {
        let (desk, _) = desk(workbench(), cx);
        let narrow = Covers {
            side: true,
            ..Covers::default()
        };
        desk.update(cx, |desk, cx| {
            desk.set_covers(narrow, cx);
            desk.open(id(7), cx);
            assert_eq!(desk.side(), None);
            desk.toggle_side(cx);
            assert_eq!(desk.side(), Some(Panel::Items));
            desk.toggle_side(cx);
            assert_eq!(desk.side(), None);

            // What opened by itself where there was room steps back when the room is gone.
            desk.set_covers(Covers::default(), cx);
            desk.open(id(1), cx);
            desk.open(id(7), cx);
            assert_eq!(desk.side(), Some(Panel::Items));
            desk.set_covers(narrow, cx);
            assert_eq!(desk.side(), None);
        });
    }

    #[gpui_kit::test]
    async fn a_decision_is_sent_once_until_there_is_news(cx: &mut TestAppContext) {
        let (desk, sent) = desk(workbench(), cx);
        desk.update(cx, |desk, cx| {
            desk.answer(id(1), "Merge".into(), cx);
            desk.answer(id(1), "Wait".into(), cx);
            assert!(desk.is_answered(id(1)));
            desk.show(Arc::new(workbench()), cx);
            assert!(!desk.is_answered(id(1)));
        });
        let expected = ItemCommand::Answer {
            item: id(1),
            text: "Merge".into(),
        };
        assert_eq!(*sent.borrow(), [expected.into()]);
    }

    #[gpui_kit::test]
    async fn a_setting_is_as_the_user_left_it_though_mia_lags_behind(cx: &mut TestAppContext) {
        let (desk, sent) = desk(workbench(), cx);
        let known = |value: &str| {
            let mut workbench = workbench();
            workbench.settings.insert("size".into(), value.into());
            Arc::new(workbench)
        };
        desk.update(cx, |desk, cx| {
            assert_eq!(desk.setting("size"), None);
            desk.set("size", "small".into(), cx);
            desk.set("size", "large".into(), cx);
            desk.show(known("small"), cx);
            assert_eq!(desk.setting("size"), Some(&"large".into()));
            desk.show(known("large"), cx);
            desk.show(known("huge"), cx);
            assert_eq!(desk.setting("size"), Some(&"huge".into()));
        });
        let set = |value: &str| Command::Set {
            name: "size".into(),
            value: value.into(),
        };
        assert_eq!(*sent.borrow(), [set("small"), set("large")]);
    }

    #[gpui_kit::test]
    async fn the_window_is_remembered_once_the_user_is_done_changing_it(cx: &mut TestAppContext) {
        let (first, sent) = desk(workbench(), cx);
        open(&first, [1, 2, 3], cx);
        first.update(cx, |desk, cx| {
            desk.open(id(2), cx);
            desk.set_appearance(Some(ThemeMode::Dark), cx);
            desk.set_language(Some(Language::Chinese), cx);
            for width in [320., 330., 340.] {
                desk.set_column_width(width, cx);
            }
            desk.go(Place::Bot(id(1)), cx);
        });
        assert_eq!(*sent.borrow(), []);
        cx.executor().advance_clock(QUIET);
        cx.run_until_parked();
        let [Command::Set { name, value }] = &sent.borrow()[..] else {
            panic!("{sent:?}");
        };

        let mut later = workbench();
        later.settings.insert(name.clone(), value.clone());
        later.sessions.remove(2);
        let (second, _) = desk(later.clone(), cx);
        second.read_with(cx, |desk, _| {
            assert_eq!(numbers(desk.tabs()), [1, 2]);
            assert_eq!(numbers(desk.current()), [2]);
            assert_eq!(desk.appearance(), Some(ThemeMode::Dark));
            assert_eq!(desk.language(), Some(Language::Chinese));
            assert_eq!(desk.column_width(), 340.);
            assert_eq!(desk.place(), Place::Bot(id(1)));
        });

        later.bots.clear();
        let (third, _) = desk(later, cx);
        third.read_with(cx, |desk, _| assert_eq!(desk.place(), Place::Inbox));
    }

    #[gpui_kit::test]
    async fn a_maximized_window_remembers_what_it_returns_to(cx: &mut TestAppContext) {
        let (desk, _) = desk(workbench(), cx);
        let small = Frame {
            x: 10.,
            y: 20.,
            width: 800.,
            height: 600.,
            maximized: false,
        };
        let maximized = Frame {
            x: 0.,
            y: 0.,
            width: 1920.,
            height: 1080.,
            maximized: true,
        };
        desk.update(cx, |desk, cx| {
            desk.set_frame(small, cx);
            desk.set_frame(maximized, cx);
            let expected = Frame {
                maximized: true,
                ..small
            };
            assert_eq!(desk.memory.frame, Some(expected));
            desk.set_frame(small, cx);
            assert_eq!(desk.memory.frame, Some(small));
        });
    }

    #[gpui_kit::test]
    async fn closing_the_window_keeps_what_was_just_changed(cx: &mut TestAppContext) {
        let (desk, sent) = desk(workbench(), cx);
        open(&desk, [1], cx);
        drop(desk);
        cx.update(|_| {});
        assert_eq!(sent.borrow().len(), 1);
    }

    #[gpui_kit::test]
    async fn a_memory_that_makes_no_sense_is_forgotten(cx: &mut TestAppContext) {
        let mut workbench = workbench();
        workbench
            .settings
            .insert(SETTING.into(), serde_json::json!({ "tabs": "all" }));
        let (desk, _) = desk(workbench, cx);
        desk.read_with(cx, |desk, _| assert_eq!(numbers(desk.tabs()), []));
    }
}
