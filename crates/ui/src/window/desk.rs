//! What all parts of the window share: what mia knows, and where in it the user is.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::Path,
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use gpui_kit::{
    App, AppContext as _, Context, Entity, EntityId, EventEmitter, Pixels, Point, SharedString,
    Subscription, Task, Window,
    component::{
        ThemeMode,
        menu::{PopupMenu, PopupMenuItem},
    },
};
use jiff::Timestamp;
use mia_domain::{
    AgentCommand, AgentId, AgentSettings, AutomationId, Bot, BotCommand, BotId, BrowserSettings,
    ChainId, Command, Deed, DutyId, Item, ItemId, Matter, MissionId, Mode, Need, NewSession,
    PageId, Presence, ProjectId, Proposal, Refused, Session, SessionCommand, SessionId,
    SessionState, Space, UserSettings, Words, Workbench,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

use super::{
    keys::{self, Chord, Chosen, Keys, Shortcut},
    navigation::PlaceState,
    pane::Content,
    panes::{Edge, PaneId, Panes, Room, Target},
    side_custody::SideCustody,
    warning::{Away, Warning, has_letters},
};
use crate::{
    ActiveLanguage as _, Called, Closeup, Host, Language, TerminalTheme, Zoom,
    agents::Agents,
    asking::Asking,
    bot::{Files, ProjectMemorySaved},
    browser::{BrowserProgram, LookedAgain, Web},
    choose_appearance, choose_language, choose_zoom,
    closeup::Change,
    mission::Wanted,
    views,
};

/// Where what the window remembers is kept among the settings.
const SETTING: &str = "window";

/// How long the user has to be done with a change before it is kept.
const QUIET: Duration = Duration::from_millis(500);

/// How far a time on screen, such as "4 min", may lag behind.
const TIMES_LAG: Duration = Duration::from_secs(20);

/// Something that takes the place of the panes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Page {
    /// Everything that waits for the user.
    Inbox,
    /// Everybody at work, at the same time.
    Overview,
    Messages,
    Automations,
    Projects,
    Settings,
    /// Where the user begins a new task or session.
    Start,
    /// Who a bot is.
    Profile(BotId),
}

/// Where in the settings the user is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Spot {
    /// How the user appears.
    You,
    #[default]
    #[serde(
        alias = "General",
        alias = "Providers",
        alias = "Models",
        alias = "Helpers"
    )]
    Look,
    Notices,
    Keys,
    /// Using mia from another computer, and paired devices.
    Devices,
    /// When mia starts by itself, and which one it is.
    Program,
    Limits,
    /// The browser that agents and the user see pages with.
    Browser,
    Agents,
    Agent(AgentId),
    NewAgent,
    /// Built-in and custom role templates spawned automatically for tasks.
    #[serde(alias = "Teams")]
    Templates,
    NewTemplate,
    DuplicateTemplate(String),
    Template(String),
    NewDuty,
    /// One that the user has added.
    Duty(DutyId),
}

/// What the side panel can show about the active pane.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Panel {
    /// What the bot of the session has to do, or the items of a mission.
    #[default]
    Items,
    Brief,
    Script,
    Changes,
    /// The texts that the bot keeps.
    Files,
    Browser,
}

impl Panel {
    /// What there is to show about a session, which may be one without a bot.
    pub fn of(session: &Session) -> &'static [Self] {
        match (session.bot(), session.project) {
            (Some(_), _) => &[Self::Items, Self::Changes, Self::Files, Self::Browser],
            (None, Some(_)) => &[Self::Changes, Self::Files, Self::Browser],
            (None, None) => &[Self::Changes, Self::Browser],
        }
    }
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
    zoom: Zoom,
    page: Option<Page>,
    settings: Spot,
    panes: Panes<Content>,
    panel: Panel,
    side_open: bool,
    column_folded: bool,
    column_width: f32,
    side_width: f32,
    /// What finished before this moment is no news.
    news_seen: Timestamp,
    /// When the turn ended whose end the user has seen last, for each session.
    seen: HashMap<SessionId, Timestamp>,
    /// The user has been told that mia goes on without its window.
    knows_mia_goes_on: bool,
    /// The user has been told that Chinese cannot be shown.
    knows_that_a_font_is_missing: bool,
    /// The height of letters in a terminal, in points.
    terminal_font: u32,
    /// Whether mia's short keys work in a terminal, too.
    takes_keys: bool,
    /// The shortcuts that have other keys than usual.
    keys: Chosen,
    /// What the user has written in a session, but not sent.
    drafts: HashMap<SessionId, Words>,
    /// What the user has written in a project's unified Room, but not sent.
    room_drafts: HashMap<ProjectId, Words>,
    /// The missions of proposals that the user has changed, but not begun.
    wanted: HashMap<MissionId, Wanted>,
    offered: Vec<Offered>,
}

/// What an agent offered after a slash the last time that it ran in this project.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Offered {
    agent: AgentId,
    project: Option<ProjectId>,
    commands: Vec<AgentCommand>,
}

impl Default for Memory {
    fn default() -> Self {
        Self {
            frame: None,
            appearance: None,
            language: None,
            zoom: Zoom::default(),
            page: None,
            settings: Spot::default(),
            panes: Panes::new(None),
            panel: Panel::default(),
            side_open: false,
            column_folded: false,
            column_width: 232.,
            side_width: 300.,
            news_seen: Timestamp::UNIX_EPOCH,
            seen: HashMap::new(),
            knows_mia_goes_on: false,
            knows_that_a_font_is_missing: false,
            terminal_font: TerminalTheme::FONT_SIZE,
            takes_keys: false,
            keys: Chosen::default(),
            drafts: HashMap::new(),
            room_drafts: HashMap::new(),
            wanted: HashMap::new(),
            offered: Vec::new(),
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
        self.panes.retain(|content| content.is_there(workbench));
        self.seen.retain(|id, _| workbench.session(*id).is_some());
        self.drafts.retain(|id, _| workbench.session(*id).is_some());
        self.room_drafts
            .retain(|id, _| workbench.project(*id).is_some());
        (self.wanted).retain(|id, _| workbench.proposal(*id).is_some());
        self.offered.retain(|it| {
            it.project
                .is_none_or(|project| workbench.project(project).is_some())
        });
        if let Some(Page::Profile(id)) = self.page
            && workbench.bot(id).is_none()
        {
            self.page = None;
        }
    }
}

/// What the page of the automations is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Subject {
    Automation(AutomationId),
    /// One that the user is about to create, for this bot if they have come from there.
    NewAutomation(Option<BotId>),
}

/// The parts of the window that have no room of their own now, and so cover the sessions.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Covers {
    pub column: bool,
    pub side: bool,
}

/// Where a question is shown. The same one can be in both places at once, and is answered in one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shown {
    /// Among everything else that needs the user.
    InList,
    /// With what it is about.
    InPlace,
}

/// A session that is looked at closely.
pub(crate) struct Watched {
    pub(crate) closeup: Entity<Closeup>,
    _watching: Task<()>,
    _changes: Subscription,
}

/// The user wants to find something in this session.
pub struct Finds(pub SessionId);

/// Somebody was led to a page of the settings, perhaps to the one where they were.
pub struct LedToSettings;

impl EventEmitter<Finds> for Desk {}
impl EventEmitter<LedToSettings> for Desk {}

/// The user goes to the next change (1) or to the one before (-1), wherever the keyboard is.
pub struct Steps(pub isize);

impl EventEmitter<Steps> for Desk {}

pub struct Desk {
    workbench: Arc<Workbench>,
    host: Rc<dyn Host>,
    agents: Entity<Agents>,
    browser_program: Entity<BrowserProgram>,
    web: Entity<Web>,
    /// The files of bots that were looked at, for each space.
    files: HashMap<Space, Entity<Files>>,
    /// Project-level shared memory files opened from a Room or botless project session.
    project_files: HashMap<ProjectId, Entity<Files>>,
    /// The item that the user has opened beside a session, or that they have gone back there from
    /// the one it is about to all of its bot.
    item: Option<(SessionId, Option<ItemId>)>,
    place: PlaceState,
    /// A session that is about to begin, and whether to open it beside the active pane.
    awaited: Option<(SessionId, bool)>,
    unsent_to_bot: HashMap<BotId, Words>,
    memory: Memory,
    kept: Memory,
    keeping: Option<Task<()>>,
    /// The sessions of which more is known than the workbench says.
    pub(crate) closeups: HashMap<SessionId, Watched>,
    /// Those that a page shows, by the view that shows them.
    overseen: HashMap<EntityId, HashSet<SessionId>>,
    pub(crate) asking: Asking,
    /// Why the last thing the user wanted was not done.
    refused: Option<Refused>,
    /// The service that does the work is gone.
    away: Option<Away>,
    /// What the user should know about mia itself, until they have read it.
    warnings: Vec<Warning>,
    /// Settings the user has changed, of which mia has not taken notice yet.
    changed_settings: BTreeMap<&'static str, Value>,
    covers: Covers,
    /// The place there is for the panes, once they were drawn.
    room: Option<Room>,
    /// Whether a column that has no room of its own is on screen now.
    column_drawn: bool,
    side: SideCustody,
    /// The worker whose changes the user wants to put into a pull request.
    proposal: Option<SessionId>,
    /// The mission that a bot has proposed, and that the user wants to read.
    sought: Option<MissionId>,
    /// A step into the first (1) or last (-1) change that opened `Changes`.
    pending_step: Option<(SessionId, isize)>,
    /// Where the user went last for something that waited for them.
    led_to: Option<Matter>,
}

/// Whether there is anything in the menu of a session.
pub fn has_session_menu(session: &Session, workbench: &Workbench) -> bool {
    !session.is_worker()
        || workbench.is_session_manageable(session.id)
        || session
            .space()
            .is_some_and(|space| workbench.bot(space.bot).is_some())
}

/// What can be done with a session, for the menu of its row and of its pane.
pub fn session_menu(
    mut menu: PopupMenu,
    desk: &Entity<Desk>,
    session: SessionId,
    l: Language,
    cx: &App,
) -> PopupMenu {
    let state = desk.read(cx);
    let workbench = state.workbench();
    let Some(known) = workbench.session(session) else {
        return menu;
    };
    let panes = state.panes();
    if state.shown().is_some() && panes.pane_of(&session.into()).is_none() {
        let desk = desk.clone();
        let beside = PopupMenuItem::new(l.open_beside());
        menu = menu.item(beside.on_click(move |_, _, cx| {
            desk.update(cx, |desk, cx| desk.open_beside(session, cx));
        }));
    }
    let bot = known
        .space()
        .and_then(|space| Some((space, workbench.bot(space.bot)?)));
    if let Some((space, bot)) = bot {
        let desk = desk.clone();
        let new = PopupMenuItem::new(l.new_session_with(&l.bot(bot)));
        menu = menu.item(new.on_click(move |_, _, cx| {
            desk.update(cx, |desk, cx| desk.start_bot_session(space, false, cx));
        }));
    }
    if !known.is_worker() {
        let desk = desk.clone();
        let current = l.session(known, workbench);
        let rename = PopupMenuItem::new(l.rename());
        menu = menu.item(rename.on_click(move |_, window, cx| {
            let host = desk.read(cx).host().clone();
            let save = move |title, cx: &mut App| {
                host.send(SessionCommand::Rename { session, title }.into(), cx)
            };
            let called = |l: Language| l.title_of_the_session();
            views::rename::open(&desk, called, current.clone(), save, window, cx);
        }));
    }
    if workbench.is_session_manageable(session) {
        let archived = known.archived;
        let archive = PopupMenuItem::new(match archived {
            true => l.unarchive_session(),
            false => l.archive_session(),
        });
        let (archives, deletes) = (desk.clone(), desk.clone());
        menu = menu
            .item(archive.on_click(move |_, _, cx| {
                archives.update(cx, |desk, cx| desk.archive_session(session, !archived, cx));
            }))
            .item(
                PopupMenuItem::new(l.delete_session()).on_click(move |_, window, cx| {
                    confirm_delete_session(&deletes, session, window, cx)
                }),
            );
    }
    menu
}

/// Asks once before permanently deleting a session, naming it and what will be lost.
pub fn confirm_delete_session(
    desk: &Entity<Desk>,
    session: SessionId,
    window: &mut Window,
    cx: &mut App,
) {
    let workbench = desk.read(cx).workbench().clone();
    if !workbench.is_session_manageable(session) {
        return;
    }
    let Some(found) = workbench.session(session).cloned() else {
        return;
    };
    let has_worktree = found.is_undecided() || found.worktree.is_some();
    let desk = desk.clone();
    views::settings::ask_once(
        move |l| {
            let name = Called::session(&found, &workbench, *l).spoken();
            let loss = match has_worktree {
                true => l.delete_session_with_worktree_loss(),
                false => l.delete_session_loss(),
            };
            (l.delete_session_question(&name), loss, l.delete_for_good())
        },
        move |_, cx| {
            desk.update(cx, |desk, cx| {
                desk.send(SessionCommand::Delete(session), cx)
            });
        },
        window,
        cx,
    );
}

/// The place and size the window had when it was last open.
pub fn remembered_frame(workbench: &Workbench) -> Option<Frame> {
    Memory::in_settings(workbench).frame
}

fn merge_words(mut first: Words, second: Words) -> Words {
    if !second.text.trim().is_empty() {
        if !first.text.is_empty() {
            first.text.push('\n');
        }
        first.text += &second.text;
    }
    first.pictures.extend(second.pictures);
    first
}

fn agent_settings(kept: Option<&Value>) -> AgentSettings {
    kept.and_then(|kept| AgentSettings::deserialize(kept).ok())
        .unwrap_or_default()
}

impl Desk {
    pub fn new(workbench: Arc<Workbench>, host: Rc<dyn Host>, cx: &mut Context<Self>) -> Self {
        let mut memory = Memory::in_settings(&workbench);
        memory.forget_the_gone(&workbench);
        let initial_now = host.now();
        if !workbench.overview(None, initial_now).needs_you.is_empty() {
            memory.page = Some(Page::Inbox);
        }
        keys::change(&Chosen::default(), &memory.keys, cx);
        choose_appearance(memory.appearance, cx);
        choose_language(memory.language, cx);
        choose_zoom(memory.zoom, cx);
        let mut warnings = Vec::new();
        if !memory.knows_that_a_font_is_missing && !has_letters(cx.language(), cx) {
            warnings.push(Warning::NoFont);
        }
        cx.on_release(|desk, cx| desk.keep(cx)).detach();
        cx.spawn(async |desk, cx| {
            while desk.update(cx, |_, cx| cx.notify()).is_ok() {
                cx.background_executor().timer(TIMES_LAG).await;
            }
        })
        .detach();
        let browser = host.browser();
        let is_here = host.is_here();
        let web = cx.new(|cx| Web::new(browser.clone(), is_here, cx));
        cx.observe(&web, |desk, _, cx| {
            let before = (desk.side(), desk.memory.panes.clone());
            desk.mind_the_pages(cx);
            desk.mind_the_side(cx);
            if (desk.side(), &desk.memory.panes) != (before.0, &before.1) {
                cx.notify();
            }
        })
        .detach();
        let browser_program = cx.new(|cx| BrowserProgram::new(browser, cx));
        cx.subscribe(&browser_program, |desk, _, _: &LookedAgain, cx| {
            desk.web.update(cx, Web::forget_refusals);
        })
        .detach();
        let agent_settings = agent_settings(workbench.settings.get(AgentSettings::NAME));
        let place = PlaceState::new(memory.page, memory.settings.clone());
        let side = SideCustody::new(memory.panel, memory.side_open);
        let mut desk = Self {
            workbench,
            browser_program,
            web,
            agents: cx.new(|_| Agents::new(host.clone(), agent_settings)),
            files: HashMap::new(),
            project_files: HashMap::new(),
            item: None,
            place,
            awaited: None,
            unsent_to_bot: HashMap::new(),
            host,
            kept: memory.clone(),
            memory,
            keeping: None,
            closeups: HashMap::new(),
            overseen: HashMap::new(),
            asking: Asking::default(),
            refused: None,
            away: None,
            warnings,
            changed_settings: BTreeMap::new(),
            covers: Covers::default(),
            room: None,
            column_drawn: false,
            side,
            proposal: None,
            sought: None,
            pending_step: None,
            led_to: None,
        };
        desk.mind_the_pages(cx);
        desk.mind_the_side(cx);
        desk.sync_memory();
        desk.mind_the_closeups(cx);
        desk
    }

    /// Takes in what mia knows now.
    pub fn show(&mut self, workbench: Arc<Workbench>, cx: &mut Context<Self>) {
        let known = self.workbench.settings.get(BrowserSettings::NAME);
        if known != workbench.settings.get(BrowserSettings::NAME) {
            (self.browser_program).update(cx, BrowserProgram::look_again);
        }
        self.workbench = workbench;
        self.place.on_workbench(&self.workbench);
        if let Some((session, beside)) = self.awaited
            && self.workbench.session(session).is_some()
        {
            self.awaited = None;
            match beside {
                true => self.open_beside(session, cx),
                false => self.open(session, cx),
            }
        }
        // Whatever mia thinks of the answer, it knows it by now.
        self.asking.on_workbench();
        let known = &self.workbench.settings;
        self.changed_settings
            .retain(|name, value| known.get(*name) != Some(value));
        self.mind_the_agents(cx);
        self.sync_memory();
        self.memory.forget_the_gone(&self.workbench);
        self.mind_the_replies(cx);
        self.changed(cx);
    }

    pub fn workbench(&self) -> &Arc<Workbench> {
        &self.workbench
    }

    pub fn host(&self) -> &Rc<dyn Host> {
        &self.host
    }

    /// What is known about the agents that mia can run.
    pub fn agents(&self) -> &Entity<Agents> {
        &self.agents
    }

    /// Which browser there is.
    pub fn browser_program(&self) -> &Entity<BrowserProgram> {
        &self.browser_program
    }

    /// The pages of the sessions.
    pub fn web(&self) -> &Entity<Web> {
        &self.web
    }

    /// Goes to a page of a session, to its pane or beside the session.
    pub fn open_page(&mut self, session: SessionId, page: PageId, cx: &mut Context<Self>) {
        let content = Content::Page(session, page);
        if self.memory.panes.pane_of(&content).is_some() {
            return self.open(content, cx);
        }
        self.web.update(cx, |web, cx| web.show(session, page, cx));
        self.open(session, cx);
        self.open_side(Panel::Browser, cx);
    }

    /// Who works or talks in a session: an auto-spawned role, the member of a mission whose it is,
    /// its bot, or the agent itself if it has none of those.
    pub fn who(&self, session: &Session, cx: &App) -> SharedString {
        let l = cx.language();
        if let mia_domain::Role::Home(space) = session.role
            && let Some(bot) = self.workbench.bot(space.bot)
        {
            if session.portrait.is_some() || session.position.is_some() {
                return Called::home_bot(bot, session.template.as_deref(), *l)
                    .spoken()
                    .into();
            }
            return l.bot(bot).into();
        }
        if self.has_own_name(session) {
            return Called::session(session, &self.workbench, *l)
                .spoken()
                .into();
        }
        let bot = session.bot().and_then(|bot| self.workbench.bot(bot));
        if let Some(bot) = bot {
            return l.bot(bot).into();
        }
        let agent = &session.agent.agent;
        let profile = self.agents.read(cx).profile(agent);
        profile.map_or(&agent.0, |profile| &profile.name).into()
    }

    /// Whether a worker is somebody in its own right, and not just a worker of its bot.
    pub fn has_own_name(&self, session: &Session) -> bool {
        session.portrait.is_some()
            || session.position.is_some()
            || self.workbench.mission_of(session.id).is_some()
    }

    /// The files of a bot, with what the user is writing into them. That is kept while the user
    /// is elsewhere.
    pub fn files(&mut self, space: Space, cx: &mut Context<Self>) -> Entity<Files> {
        self.files
            .retain(|other, files| *other == space || !files.read(cx).is_settled(cx));
        let host = self.host.clone();
        if let Some(existing) = self.files.get(&space) {
            return existing.clone();
        }
        let entity = cx.new(|cx| Files::new(host, space, cx));
        cx.subscribe(&entity, |desk, _, saved: &ProjectMemorySaved, cx| {
            desk.refresh_project_memory(saved.0, cx);
        })
        .detach();
        self.files.insert(space, entity.clone());
        entity
    }

    /// The shared memory files of a project, for Room and botless project sessions.
    pub fn project_files(&mut self, project: ProjectId, cx: &mut Context<Self>) -> Entity<Files> {
        self.project_files
            .retain(|other, files| *other == project || !files.read(cx).is_settled(cx));
        let host = self.host.clone();
        if let Some(existing) = self.project_files.get(&project) {
            return existing.clone();
        }
        let entity = cx.new(|cx| Files::for_project(host, project, cx));
        cx.subscribe(&entity, |desk, _, saved: &ProjectMemorySaved, cx| {
            desk.refresh_project_memory(saved.0, cx);
        })
        .detach();
        self.project_files.insert(project, entity.clone());
        entity
    }

    /// Refreshes all cached space and project file sheets sharing `project` after a project memory
    /// write.
    pub fn refresh_project_memory(&self, project: ProjectId, cx: &mut Context<Self>) {
        let spaces: Vec<Entity<Files>> = self
            .files
            .iter()
            .filter(|(space, _)| space.project == Some(project))
            .map(|(_, files)| files.clone())
            .collect();
        for files in spaces {
            files.update(cx, Files::look);
        }
        if let Some(files) = self.project_files.get(&project).cloned() {
            files.update(cx, Files::look);
        }
    }

    /// How the user runs their agents.
    pub fn agent_settings(&self) -> AgentSettings {
        agent_settings(self.setting(AgentSettings::NAME))
    }

    /// How the user appears.
    pub fn user(&self) -> UserSettings {
        self.part(UserSettings::NAME)
    }

    pub fn change_user(&mut self, change: impl FnOnce(&mut UserSettings), cx: &mut Context<Self>) {
        let mut user = self.user();
        change(&mut user);
        self.set(UserSettings::NAME, json!(user), cx);
    }

    fn mind_the_agents(&self, cx: &mut Context<Self>) {
        let settings = self.agent_settings();
        self.agents
            .update(cx, |agents, cx| agents.heed(settings, cx));
    }

    /// Current time on the service's timeline, counted with this window's clock.
    pub fn now(&self) -> Timestamp {
        self.host.now()
    }

    /// Has something done that the user wants.
    pub fn send(&self, command: impl Into<Command>, cx: &mut Context<Self>) {
        self.order(command, cx).detach();
    }

    /// Sends a command and returns its raw outcome without recording a global refusal toast.
    pub fn try_command(
        &self,
        command: impl Into<Command>,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), Refused>> {
        self.host.send(command.into(), cx)
    }

    /// Has something done that the user wants, and tells whether it was. If not, the window says
    /// why. It leaves once the current change is complete, so that what comes of it can be shown
    /// at once.
    pub fn order(&self, command: impl Into<Command>, cx: &mut Context<Self>) -> Task<bool> {
        let (host, command) = (self.host.clone(), command.into());
        cx.spawn(async move |desk, cx| {
            let answer = cx.update(|cx| host.send(command, cx)).await;
            if let Err(refused) = answer {
                desk.update(cx, |desk, cx| desk.refuse(refused, cx)).ok();
                return false;
            }
            true
        })
    }

    /// Tells the user why something was not done.
    pub fn refuse(&mut self, refused: Refused, cx: &mut Context<Self>) {
        self.asking.clear_answered();
        self.changed_settings.clear();
        self.mind_the_agents(cx);
        self.refused = Some(refused);
        cx.notify();
    }

    /// Why the last thing the user wanted was not done, until they have taken notice.
    pub fn refused(&self) -> Option<&Refused> {
        self.refused.as_ref()
    }

    pub fn take_notice(&mut self, cx: &mut Context<Self>) {
        if self.refused.take().is_some() {
            cx.notify();
        }
    }

    pub fn miss_service(&mut self, away: Option<Away>, cx: &mut Context<Self>) {
        self.away = away;
        if self.away.is_none() {
            (self.browser_program).update(cx, BrowserProgram::look_again);
        }
        cx.notify();
    }

    pub fn away(&self) -> Option<&Away> {
        self.away.as_ref()
    }

    /// Tells the user something about mia itself.
    pub fn warn(&mut self, warning: Warning, cx: &mut Context<Self>) {
        self.warnings.push(warning);
        cx.notify();
    }

    /// Something about mia itself that the user has not read yet.
    pub fn warning(&self) -> Option<&Warning> {
        self.warnings.first()
    }

    /// The user has read what mia said about itself.
    pub fn dismiss_warning(&mut self, cx: &mut Context<Self>) {
        let warning = self.warnings.remove(0);
        self.memory.knows_that_a_font_is_missing |= warning == Warning::NoFont;
        self.changed(cx);
    }

    /// Whether there is nothing yet that the user could look at.
    pub fn is_new(&self) -> bool {
        self.workbench.bots.is_empty()
            && self.workbench.sessions.is_empty()
            && self.shown().is_none()
    }

    /// Whether the window shows the start page in place of an empty single pane.
    pub fn shows_start(&self) -> bool {
        self.shown().is_none() && self.panes().is_alone()
    }

    /// Whether the Start view is currently on screen (either explicitly or in an empty single pane).
    pub fn is_on_start(&self) -> bool {
        self.place
            .is_on_start(self.shown(), self.panes().is_alone())
    }

    /// Opens the start page with `project` selected.
    pub fn start_in(&mut self, project: ProjectId, cx: &mut Context<Self>) {
        self.column_drawn = false;
        self.side.set_wide(false);
        self.place.start_in(project);
        self.changed(cx);
    }

    /// Authoritative project chosen for Start (explicit selection, active pane's project, or first
    /// trusted project).
    pub fn start_project(&self) -> Option<ProjectId> {
        self.place.start_project(&self.workbench, self.shown())
    }

    /// Authoritative trusted project ready for task dispatch on Start.
    pub fn trusted_start_project(&self) -> Option<ProjectId> {
        self.place
            .trusted_start_project(&self.workbench, self.shown())
    }

    /// Monotonic counter bumped whenever Start is explicitly opened or given a project.
    pub fn start_revision(&self) -> u64 {
        self.place.start_revision()
    }

    pub fn select_start_project(&mut self, project: Option<ProjectId>, cx: &mut Context<Self>) {
        if self.place.select_start_project(project) {
            cx.notify();
        }
    }

    // A closer look at some sessions

    /// A closeup of a session. It goes on for as long as the session has a tab or asks something.
    pub fn closeup(&mut self, session: SessionId, cx: &mut Context<Self>) -> Entity<Closeup> {
        let watched = self.closeups.entry(session).or_insert_with(|| {
            let closeup = cx.new(|_| Closeup::default());
            let changes = cx.subscribe(&closeup, |desk, _, change, cx| {
                if *change == Change::Inquiries {
                    desk.mind_the_replies(cx);
                    cx.notify();
                }
            });
            Watched {
                _watching: self.host.watch(session, closeup.downgrade(), cx),
                _changes: changes,
                closeup,
            }
        });
        watched.closeup.clone()
    }

    /// Looks closely at these sessions too, until the same view names others here.
    pub fn oversee(
        &mut self,
        view: EntityId,
        sessions: HashSet<SessionId>,
        cx: &mut Context<Self>,
    ) {
        for session in &sessions {
            self.closeup(*session, cx);
        }
        match sessions.is_empty() {
            true => self.overseen.remove(&view),
            false => self.overseen.insert(view, sessions),
        };
        self.mind_the_closeups(cx);
    }

    /// The closeup of a session, if there is one.
    pub fn close_look(&self, session: SessionId) -> Option<&Entity<Closeup>> {
        Some(&self.closeups.get(&session)?.closeup)
    }

    /// Looks closely at the sessions that ask something, to know what it is.
    fn mind_the_closeups(&mut self, cx: &mut Context<Self>) {
        let asks = |session: &Session| matches!(session.state, SessionState::Asking(_));
        let sessions = self.workbench.sessions.iter();
        let asking: Vec<_> = sessions.filter(|it| asks(it)).map(|it| it.id).collect();
        let mut closeups = std::mem::take(&mut self.closeups);
        closeups.retain(|session, _| {
            self.is_open(*session)
                || asking.contains(session)
                || self.overseen.values().any(|it| it.contains(session))
        });
        self.closeups = closeups;
        for session in asking {
            self.closeup(session, cx);
        }
    }

    /// Closes the panes whose page has gone.
    fn mind_the_pages(&mut self, cx: &App) {
        let web = self.web.read(cx);
        self.memory.panes.retain(|content| match content {
            Content::Session(_) | Content::Mission { .. } | Content::Room { .. } => true,
            Content::Page(_, page) => web.find(*page).is_some(),
        });
    }

    // Settings

    /// A named part of the settings as the user has left it.
    pub fn setting(&self, name: &str) -> Option<&Value> {
        let changed = self.changed_settings.get(name);
        changed.or_else(|| self.workbench.settings.get(name))
    }

    /// The same, or its usual values if the user has not set it. What cannot be read has no effect
    /// in the engine either.
    pub fn part<T: DeserializeOwned + Default>(&self, name: &str) -> T {
        let kept = self.setting(name).cloned();
        kept.and_then(|kept| serde_json::from_value(kept).ok())
            .unwrap_or_default()
    }

    pub fn set(&mut self, name: &'static str, value: Value, cx: &mut Context<Self>) {
        self.changed_settings.insert(name, value.clone());
        self.mind_the_agents(cx);
        let name = name.into();
        self.send(Command::Set { name, value }, cx);
        cx.notify();
    }

    /// Where in the settings the user is, or was last.
    pub fn spot(&self) -> &Spot {
        self.place.spot()
    }

    pub fn open_settings(&mut self, spot: Spot, cx: &mut Context<Self>) {
        self.column_drawn = false;
        self.side.set_wide(false);
        self.place.open_settings(spot);
        cx.emit(LedToSettings);
        self.changed(cx);
    }

    pub fn is_searching_settings(&self) -> bool {
        self.place.is_searching_settings()
    }

    pub fn set_searching_settings(&mut self, searching: bool, cx: &mut Context<Self>) {
        if self.place.set_searching_settings(searching) {
            cx.notify();
        }
    }

    /// What the user has chosen on the page of the automations, as long as it is there.
    pub fn subject(&self) -> Option<Subject> {
        self.place.subject(&self.workbench)
    }

    pub fn open_automation(&mut self, id: AutomationId, cx: &mut Context<Self>) {
        self.column_drawn = false;
        self.side.set_wide(false);
        self.place.open_automation(id);
        self.changed(cx);
    }

    pub fn begin_automation(&mut self, bot: Option<BotId>, cx: &mut Context<Self>) {
        self.column_drawn = false;
        self.side.set_wide(false);
        self.place.begin_automation(bot);
        self.changed(cx);
    }

    /// Goes back to the list.
    pub fn leave_automation(&mut self, cx: &mut Context<Self>) {
        self.place.leave_automation();
        cx.notify();
    }

    /// The conversation that the user has chosen on the page of the messages.
    pub fn chain(&self) -> Option<ChainId> {
        self.place.chain()
    }

    pub fn open_chain(&mut self, id: ChainId, cx: &mut Context<Self>) {
        self.column_drawn = false;
        self.side.set_wide(false);
        self.place.open_chain(id);
        self.changed(cx);
    }

    /// Goes back to the list.
    pub fn leave_chain(&mut self, cx: &mut Context<Self>) {
        self.place.leave_chain();
        cx.notify();
    }

    // Where the user is

    /// The page that is open, if one takes the place of the panes.
    pub fn page(&self) -> Option<Page> {
        self.place.page()
    }

    /// The bot whose sessions the side column has open: that of the session or the mission where the
    /// user is.
    pub fn bot(&self) -> Option<&Bot> {
        self.workbench.bot(self.space()?.bot)
    }

    /// The space of that bot in which the user is.
    pub fn space(&self) -> Option<Space> {
        match self.shown()? {
            Content::Mission { mission } => Some(self.workbench.mission(mission)?.space),
            Content::Session(_) | Content::Page(..) => self.current()?.space(),
            Content::Room { .. } => None,
        }
    }

    /// Whether everything around the panes belongs to the same bot, so that nobody has to say
    /// whose it is.
    pub fn is_about_one_bot(&self) -> bool {
        self.place.page().is_none() && self.bot().is_some()
    }

    pub fn go(&mut self, page: Page, cx: &mut Context<Self>) {
        self.column_drawn = false;
        self.side.set_wide(false);
        self.place.go(page);
        self.changed(cx);
    }

    /// Goes to a page, or from there back to the panes.
    pub fn go_or_leave(&mut self, page: Page, cx: &mut Context<Self>) {
        self.column_drawn = false;
        self.side.set_wide(false);
        self.place.go_or_leave(page);
        self.changed(cx);
    }

    /// Of the Homes of a bot, the one to which the user goes with it: where it waits for them, or
    /// else where something has happened last.
    pub fn home_of(&self, bot: BotId) -> Option<SessionId> {
        let now = self.now();
        self.workbench
            .spaces_of(bot)
            .flat_map(|space| {
                let space_needs = self.workbench.presence_in(space, now) == Presence::NeedsYou;
                self.workbench.homes(space).map(move |home| {
                    let needs_user = home.state.needs_user(now) || space_needs;
                    (
                        (home.state.needs_user(now), needs_user, home.since),
                        home.id,
                    )
                })
            })
            .max_by_key(|(order, _)| *order)
            .map(|(_, home)| home)
    }

    /// Starts a fresh concurrent Home session for the bot in `space` and opens it once ready.
    pub fn start_bot_session(
        &mut self,
        space: Space,
        beside: bool,
        cx: &mut Context<Self>,
    ) -> SessionId {
        let id: SessionId = uuid::Uuid::now_v7().into();
        match beside {
            true => self.await_session_beside(id, cx),
            false => self.await_session(id, cx),
        }
        let ordered = self.order(BotCommand::StartSession { id, space }, cx);
        cx.spawn(async move |desk, cx| {
            if !ordered.await {
                desk.update(cx, |desk, _| desk.cancel_awaited(id)).ok();
            }
        })
        .detach();
        id
    }

    /// Begins a task in a trusted project on the start page (or opens its unified Room beside the
    /// active pane when `beside` is true), or goes to the Projects page if it is not trusted yet.
    pub fn pick_project(&mut self, project: ProjectId, beside: bool, cx: &mut Context<Self>) {
        let is_trusted = self
            .workbench
            .project(project)
            .is_some_and(|proj| proj.trusted);
        if !is_trusted {
            return self.go(Page::Projects, cx);
        }
        match beside {
            true => self.open_beside(Content::Room { project }, cx),
            false => self.start_in(project, cx),
        }
    }

    /// Goes to the Home of a bot, or puts it into a pane beside the others.
    pub fn pick(&mut self, bot: BotId, beside: bool, cx: &mut Context<Self>) {
        let Some(home) = self.home_of(bot) else {
            return self.go(Page::Profile(bot), cx);
        };
        match beside {
            true => self.open_beside(home, cx),
            false => self.open(home, cx),
        }
    }

    /// Has parts that cover the sessions open only when the user asks for them.
    pub fn set_covers(&mut self, covers: Covers, cx: &mut Context<Self>) {
        if self.covers != covers {
            self.covers = covers;
            self.column_drawn &= covers.column;
            cx.notify();
        }
    }

    pub fn note_covers(desk: &Entity<Self>, covers: Covers, cx: &mut App) {
        if desk.read(cx).covers != covers {
            desk.update(cx, |desk, cx| desk.set_covers(covers, cx));
        }
    }

    pub fn is_column_drawn(&self) -> bool {
        self.column_drawn
    }

    /// Whether the side column has a room of its own now.
    pub fn has_column(&self) -> bool {
        !self.covers.column && !self.memory.column_folded
    }

    /// Folds the side column away or brings it back. Where there is no room for it, it lies over
    /// the rest until something in it is picked.
    pub fn toggle_column(&mut self, cx: &mut Context<Self>) {
        match self.covers.column {
            true => self.column_drawn = !self.column_drawn,
            false => self.memory.column_folded = !self.memory.column_folded,
        }
        self.changed(cx);
    }

    pub fn put_column_away(&mut self, cx: &mut Context<Self>) {
        if self.column_drawn {
            self.column_drawn = false;
            cx.notify();
        }
    }

    // The panes

    pub fn panes(&self) -> &Panes<Content> {
        &self.memory.panes
    }

    /// What the active pane shows, unless it asks what to show.
    pub fn shown(&self) -> Option<Content> {
        let panes = &self.memory.panes;
        panes.shown(panes.active()).copied()
    }

    /// The session in the active pane, or whose page is there.
    pub fn current(&self) -> Option<&Session> {
        self.workbench.session(self.shown()?.session()?)
    }

    /// Whether a session has a pane, or one of its pages.
    pub fn is_open(&self, session: SessionId) -> bool {
        let panes = self.memory.panes.all();
        let mut shown = panes.iter().filter_map(|(_, content)| *content);
        shown.any(|content| content.session() == Some(session))
    }

    pub fn is_current(&self, session: SessionId) -> bool {
        self.current().is_some_and(|current| current.id == session)
    }

    /// The sessions that have a pane.
    pub fn watched(&self) -> Vec<&Session> {
        let panes = self.memory.panes.all().into_iter();
        panes
            .filter_map(|(_, content)| match content? {
                Content::Session(session) => self.workbench.session(*session),
                Content::Page(..) | Content::Mission { .. } | Content::Room { .. } => None,
            })
            .collect()
    }

    /// Takes note of the place there is for the panes.
    pub fn set_room(&mut self, room: Room) {
        self.room = Some(room);
    }

    pub fn note_room(desk: &Entity<Self>, room: Room, cx: &mut App) {
        if desk.read(cx).room != Some(room) {
            desk.update(cx, |desk, _| desk.set_room(room));
        }
    }

    /// Changes the arrangement, unless there is no room for what comes of it.
    pub fn arrange(
        &mut self,
        change: impl FnOnce(&mut Panes<Content>, &Room),
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(room) = self.room else { return false };
        let mut panes = self.memory.panes.clone();
        change(&mut panes, &room);
        // An arrangement that has too little room already may change as well as any other.
        let fits = panes.has_room(&room) || !self.memory.panes.has_room(&room);
        if fits {
            self.memory.panes = panes;
            self.show_panes(cx);
        }
        fits
    }

    /// Makes a pane that asks what to show, at the first of these sides that has room for it.
    pub fn divide(&mut self, pane: PaneId, edges: [Edge; 2], cx: &mut Context<Self>) {
        edges.into_iter().any(|edge| {
            let divide = |panes: &mut Panes<Content>, _: &Room| {
                panes.divide(pane, edge);
            };
            self.arrange(divide, cx)
        });
    }

    /// Where something that is dragged goes if it is dropped here.
    pub fn target(&self, at: Point<Pixels>) -> Option<Target> {
        self.memory.panes.target(at, self.room.as_ref()?)
    }

    /// Goes from a page back to the panes.
    pub fn show_panes(&mut self, cx: &mut Context<Self>) {
        self.place.show_panes();
        self.column_drawn = false;
        self.side.set_wide(false);
        self.changed(cx);
    }

    /// Goes to the pane of a session or a page. What has none takes the place of what the active
    /// pane shows. It is a matter of looking: nothing starts.
    pub fn open(&mut self, content: impl Into<Content>, cx: &mut Context<Self>) {
        self.memory.panes.open(content.into());
        self.show_panes(cx);
    }

    /// Goes to the pane of a session or a page. What has none gets a pane beside the active one,
    /// or below it, or takes its place where there is no room for either.
    pub fn open_beside(&mut self, content: impl Into<Content>, cx: &mut Context<Self>) {
        let content = content.into();
        if self.shown().is_none() || self.memory.panes.pane_of(&content).is_some() {
            return self.open(content, cx);
        }
        let divided = [Edge::Right, Edge::Bottom].into_iter().any(|edge| {
            let bring = |panes: &mut Panes<Content>, _: &Room| {
                panes.bring(content, Target::Beside(panes.active(), edge));
            };
            self.arrange(bring, cx)
        });
        if !divided {
            self.open(content, cx);
        }
    }

    /// Goes to the pane of a session. If it has none it takes that of one of these `others`, so
    /// that the user can look at one after the other beside what they come from. If none of them
    /// has a pane either, it gets one of its own.
    pub fn open_in_turn(
        &mut self,
        session: SessionId,
        others: &[SessionId],
        cx: &mut Context<Self>,
    ) {
        let content = Content::from(session);
        let panes = &self.memory.panes;
        let has_pane = panes.pane_of(&content).is_some();
        let mut others = others.iter();
        let other = others.find_map(|other| panes.pane_of(&(*other).into()));
        match other.filter(|_| !has_pane) {
            Some(pane) => {
                self.arrange(|panes, _| panes.bring(content, Target::Into(pane)), cx);
            }
            None => self.open_beside(content, cx),
        }
    }

    /// Goes to where the work on an item can be followed, with the item beside it.
    pub fn open_item(&mut self, id: ItemId, cx: &mut Context<Self>) {
        self.follow_item(id, Self::open, cx);
    }

    /// The same, with what the active pane shows left where it is.
    pub fn open_item_beside(&mut self, id: ItemId, cx: &mut Context<Self>) {
        self.follow_item(id, Self::open_beside, cx);
    }

    fn follow_item(
        &mut self,
        id: ItemId,
        open: fn(&mut Self, SessionId, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) {
        let Some(item) = self.workbench.item(id) else {
            return;
        };
        if let Some(mission) = self
            .workbench
            .mission_with(item)
            .filter(|mission| mission.terms.goal == id)
        {
            return self.open(mission.id, cx);
        }
        let Some(session) = self.workbench.session_of(item) else {
            let fallback = item
                .session
                .and_then(|sid| self.workbench.session(sid))
                .or_else(|| self.workbench.homes(item.owner).max_by_key(|s| s.since))
                .map(|home| home.id);
            return match fallback {
                Some(home) => self.open(home, cx),
                None => self.go(Page::Profile(item.owner.bot), cx),
            };
        };
        let (session, is_only_here) = (session.id, session.item() != Some(id));
        open(self, session, cx);
        self.item = Some((session, Some(id)));
        // In the Home of its bot nothing else speaks of it.
        if is_only_here {
            self.open_side(Panel::Items, cx);
        }
    }

    /// The item that the side panel is about: the one that was opened, or else the one that is
    /// worked on in the current session.
    pub fn item(&self) -> Option<&Item> {
        let current = self.current()?;
        let opened = self.item.filter(|(session, _)| *session == current.id);
        let item = opened.map_or(current.item(), |(_, item)| item);
        self.workbench.item(item?)
    }

    /// Goes back from one item to all of its bot.
    pub fn leave_item(&mut self, cx: &mut Context<Self>) {
        self.item = self.current().map(|session| (session.id, None));
        cx.notify();
    }

    /// Opens a session as soon as it is there.
    pub fn await_session(&mut self, session: SessionId, cx: &mut Context<Self>) {
        match self.workbench.session(session) {
            Some(_) => self.open(session, cx),
            None => self.awaited = Some((session, false)),
        }
    }

    /// Opens a session beside the active pane as soon as it is there.
    pub fn await_session_beside(&mut self, session: SessionId, cx: &mut Context<Self>) {
        match self.workbench.session(session) {
            Some(_) => self.open_beside(session, cx),
            None => self.awaited = Some((session, true)),
        }
    }

    /// Stops waiting for a session whose creation was refused.
    pub fn cancel_awaited(&mut self, session: SessionId) {
        self.awaited.take_if(|(id, _)| *id == session);
    }

    /// Begins a session of the user's own, opens it and gives its agent the first words. Tells
    /// whether it has begun. Words that did not arrive wait in the field of the session.
    pub fn begin(
        &mut self,
        session: NewSession,
        words: Words,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        let id = session.id;
        self.await_session(id, cx);
        let started = self.order(SessionCommand::Start(session), cx);
        cx.spawn(async move |desk, cx| {
            let has_begun = started.await;
            if !has_begun || words.is_empty() {
                return has_begun;
            }
            let say = SessionCommand::Say {
                session: id,
                words: words.clone(),
                steer: false,
            };
            let said = desk.update(cx, |desk, cx| desk.order(say, cx));
            if let Ok(said) = said
                && !said.await
            {
                desk.update(cx, |desk, cx| desk.set_draft(id, words, cx))
                    .ok();
            }
            true
        })
    }

    /// The bots that can be told something.
    pub fn bots_to_tell(&self) -> impl Iterator<Item = &Bot> {
        self.workbench.bots.iter()
    }

    fn keep_for_bot(&mut self, bot: BotId, words: Words) {
        if words.is_empty() {
            return;
        }
        match self.unsent_to_bot.remove(&bot) {
            Some(earlier) => {
                self.unsent_to_bot.insert(bot, merge_words(earlier, words));
            }
            None => {
                self.unsent_to_bot.insert(bot, words);
            }
        }
    }

    /// Passes the user's words on to a bot, and goes to where it answers. Tells whether it has
    /// got them.
    pub fn tell(&mut self, bot: BotId, words: Words, cx: &mut Context<Self>) -> Task<bool> {
        let space = Space::without_project(bot);
        let is_known = self.workbench.bot(bot).is_some();
        let command = BotCommand::Tell {
            space,
            words: words.clone(),
        };
        let told = self.try_command(command, cx);
        cx.spawn(async move |desk, cx| {
            let answer = told.await;
            let is_told = answer.is_ok();
            desk.update(cx, |desk, cx| match answer {
                Ok(()) => {
                    if let Some(home) = desk.workbench.home(space).map(|home| home.id) {
                        desk.open(home, cx);
                    }
                }
                Err(refused) => {
                    if let Some(home) = desk.workbench.home(space).map(|home| home.id) {
                        let draft = merge_words(words, desk.draft(home));
                        desk.set_draft(home, draft, cx);
                        desk.open(home, cx);
                        desk.refuse(refused, cx);
                    } else {
                        desk.keep_for_bot(bot, words);
                        if is_known {
                            desk.refuse(refused, cx);
                        }
                    }
                }
            })
            .ok();
            is_told
        })
    }

    /// Has the user find something in the current session.
    pub fn find(&mut self, cx: &mut Context<Self>) {
        if let Some(session) = self.current().map(|session| session.id) {
            cx.emit(Finds(session));
        }
    }

    pub fn switch_mode(&self, session: SessionId, mode: Mode, cx: &mut Context<Self>) {
        let session = self.workbench.session(session);
        if let Some(session) = session.filter(|session| session.mode != mode) {
            let session = session.id;
            self.send(SessionCommand::SwitchMode { session, mode }, cx);
        }
    }

    /// Archives or unarchives a session, closing any pane showing it when archived.
    pub fn archive_session(&mut self, session: SessionId, archived: bool, cx: &mut Context<Self>) {
        let ordered = self.order(SessionCommand::Archive { session, archived }, cx);
        if !archived {
            return ordered.detach();
        }
        cx.spawn(async move |desk, cx| {
            if ordered.await {
                desk.update(cx, |desk, cx| {
                    desk.memory
                        .panes
                        .retain(|content| content.session() != Some(session));
                    desk.changed(cx);
                })
                .ok();
            }
        })
        .detach();
    }

    // The side panel

    /// The session whose changes belong in the side panel: that of the active session, the
    /// landing session of an active mission, or the latest changed session in an active Room.
    pub fn changes_session(&self) -> Option<&Session> {
        SideCustody::changes_session(self.shown(), &self.workbench)
    }

    /// The panels that the side panel can offer for what is in the active pane.
    pub fn offered_panels(&self) -> &'static [Panel] {
        SideCustody::offered_panels(self.shown(), &self.workbench)
    }

    /// What the side panel shows, unless it is closed or there is nothing to show beside the pane.
    pub fn side(&self) -> Option<Panel> {
        self.side
            .shown(self.shown(), self.covers.side, &self.workbench)
    }

    pub fn open_side(&mut self, panel: Panel, cx: &mut Context<Self>) {
        self.side.open(panel);
        self.changed(cx);
    }

    pub fn toggle_side(&mut self, cx: &mut Context<Self>) {
        self.side
            .toggle(self.shown(), self.covers.side, &self.workbench);
        self.changed(cx);
    }

    /// Whether the side panel has no room of its own.
    pub fn is_side_covering(&self) -> bool {
        self.covers.side
    }

    /// Whether the side panel has all the room beside the side column.
    pub fn is_side_wide(&self) -> bool {
        self.side
            .is_wide(self.shown(), self.covers.side, &self.workbench)
    }

    pub fn toggle_side_width(&mut self, cx: &mut Context<Self>) {
        self.side.toggle_wide();
        cx.notify();
    }

    pub fn set_side_wide(&mut self, wide: bool, cx: &mut Context<Self>) {
        if self.side.set_wide(wide) {
            cx.notify();
        }
    }

    /// Goes to the next (1) or previous (-1) change, opening `Changes` first if the active
    /// session has changes and the panel is not open yet.
    pub fn step_change(&mut self, steps: isize, cx: &mut Context<Self>) {
        if self.page().is_some() {
            return;
        }
        if self.side() == Some(Panel::Changes) {
            cx.emit(Steps(steps));
            return;
        }
        let worker = self
            .changes_session()
            .filter(|it| it.has_place_for_changes())
            .map(|it| it.id);
        if let Some(worker) = worker
            && self.offered_panels().contains(&Panel::Changes)
        {
            self.pending_step = Some((worker, steps));
            self.open_side(Panel::Changes, cx);
        }
    }

    /// Any change step that opened `Changes` for `worker`, told once.
    pub fn take_pending_step(&mut self, worker: SessionId) -> Option<isize> {
        self.pending_step
            .take_if(|(id, _)| *id == worker)
            .map(|(_, steps)| steps)
    }

    /// Shows what a worker or a mission has changed, beside its session or mission pane.
    pub fn show_changes(&mut self, worker: SessionId, cx: &mut Context<Self>) {
        match self
            .workbench
            .landed_mission(worker)
            .map(|mission| mission.id)
        {
            Some(mission) => self.open(mission, cx),
            None => self.open(worker, cx),
        }
        self.open_side(Panel::Changes, cx);
    }

    /// Shows a mission where a bot has proposed it, from its beginning.
    pub fn read_proposal(&mut self, proposal: &Proposal, cx: &mut Context<Self>) {
        self.sought = Some(proposal.id);
        self.open(proposal.session, cx);
    }

    /// Whether the user wants to read this mission. It is told once.
    pub fn take_sought(&mut self, proposal: MissionId) -> bool {
        self.sought.take_if(|it| *it == proposal).is_some()
    }

    /// Shows what a worker has changed, ready to be put into a pull request.
    pub fn propose(&mut self, worker: SessionId, cx: &mut Context<Self>) {
        self.proposal = Some(worker);
        self.show_changes(worker, cx);
    }

    /// Whether the user wants to open a pull request for this worker. It is told once.
    pub fn take_proposal(&mut self, worker: SessionId) -> bool {
        self.proposal.take_if(|it| *it == worker).is_some()
    }

    /// Does something with the changes of a worker. What stands in the way of that can be seen
    /// at the changes.
    pub fn land(&mut self, worker: SessionId, deed: Deed, cx: &mut Context<Self>) {
        let done = self.host.send(Command::Changes { worker, deed }, cx);
        cx.spawn(async move |desk, cx| {
            let Err(refused) = done.await else { return };
            desk.update(cx, |desk, cx| {
                if let Refused::Landing(_) = refused {
                    desk.show_changes(worker, cx);
                }
                desk.refuse(refused, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Closes the side panel if it covers the sessions.
    pub fn uncover_sessions(&mut self, cx: &mut Context<Self>) {
        if self.covers.side && self.side().is_some() {
            self.toggle_side(cx);
        }
    }

    /// Opens the side panel when something in it begins to matter, and closes it when that is
    /// over. What the user did meanwhile stays.
    fn mind_the_side(&mut self, cx: &App) {
        let active = self.shown();
        let is_alone = self.memory.panes.is_alone();
        let web = self.web.read(cx);
        self.side
            .mind(active, is_alone, &self.workbench, |session| {
                !web.pages(session).is_empty()
            });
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
        let mut templates: mia_domain::TemplateSettings =
            self.part(mia_domain::TemplateSettings::NAME);
        if templates.language.take().is_some() {
            let value = serde_json::to_value(templates).expect("plain values");
            self.set(mia_domain::TemplateSettings::NAME, value, cx);
        }
        self.changed(cx);
    }

    pub fn zoom(&self) -> Zoom {
        self.memory.zoom
    }

    pub fn set_zoom(&mut self, zoom: Zoom, cx: &mut Context<Self>) {
        self.memory.zoom = zoom;
        choose_zoom(zoom, cx);
        self.changed(cx);
    }

    /// Where mia keeps its data.
    pub fn folder(&self) -> &Path {
        self.host.folder()
    }

    pub fn terminal_font(&self) -> u32 {
        self.memory.terminal_font
    }

    pub fn set_terminal_font(&mut self, size: u32, cx: &mut Context<Self>) {
        self.memory.terminal_font = size;
        self.changed(cx);
    }

    /// Whether mia's short keys work in a terminal, too. The programs there do without them then.
    pub fn takes_keys(&self) -> bool {
        self.memory.takes_keys
    }

    pub fn set_takes_keys(&mut self, takes_keys: bool, cx: &mut Context<Self>) {
        self.memory.takes_keys = takes_keys;
        self.changed(cx);
    }

    pub fn starts_at_login(&self) -> Option<bool> {
        self.host.starts_at_login()
    }

    pub fn start_at_login(&mut self, starts: bool, cx: &mut Context<Self>) {
        self.refused = self.host.start_at_login(starts).err();
        cx.notify();
    }

    /// The keys for a shortcut as the user has them.
    pub fn keys(&self, shortcut: Shortcut) -> Keys {
        shortcut.keys(&self.memory.keys)
    }

    /// The keys that trigger `shortcut` where the user currently is.
    pub fn active_chord(&self, shortcut: Shortcut) -> Option<Chord> {
        let in_program = self.page().is_none()
            && match self.shown() {
                Some(Content::Page(..)) => true,
                Some(Content::Session(id)) => {
                    !self.takes_keys()
                        && self
                            .workbench
                            .session(id)
                            .is_some_and(|session| session.mode == Mode::Terminal)
                }
                _ => false,
            };
        let keys = self.keys(shortcut);
        match in_program {
            true => keys.anywhere,
            false => keys.first().cloned(),
        }
    }

    /// Names what a control does together with the keys that currently do it.
    pub fn tip_with_keys(&self, name: &str, shortcut: Shortcut, l: Language) -> SharedString {
        match self.active_chord(shortcut) {
            Some(keys) => l.with_keys(&keys.to_string(), name).into(),
            None => name.to_owned().into(),
        }
    }

    /// Pauses every bot, or lets every bot go on.
    pub fn pause_all(&self, paused: bool, cx: &mut Context<Self>) {
        let bots: Vec<BotId> = self.workbench.bots.iter().map(|bot| bot.id).collect();
        for bot in bots {
            self.send(BotCommand::Pause { bot, paused }, cx);
        }
    }

    pub fn chosen_keys(&self) -> &Chosen {
        &self.memory.keys
    }

    pub fn choose_keys(&mut self, shortcut: Shortcut, keys: Keys, cx: &mut Context<Self>) {
        let before = self.memory.keys.clone();
        match keys == shortcut.usual() {
            true => self.memory.keys.remove(&shortcut),
            false => self.memory.keys.insert(shortcut, keys),
        };
        keys::change(&before, &self.memory.keys, cx);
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

    /// Whether a turn has ended in a session while the user was looking elsewhere. Of workers and
    /// of those in a mission, whoever leads them takes notice.
    pub fn has_news(&self, session: &Session) -> bool {
        let seen = self.memory.seen.get(&session.id);
        session.finished.is_some_and(|it| seen != Some(&it))
            && !session.is_worker()
            && !session.archived
            && self.workbench.mission_of(session.id).is_none()
    }

    /// Where to go for the next thing that waits for the user, the oldest first, or else for the
    /// next session with news.
    pub fn next_for_you(&mut self) -> Option<Matter> {
        let needs = self.workbench.overview(None, self.now()).needs_you;
        let needs: Vec<_> = needs.iter().map(Need::matter).collect();
        let last = needs.iter().position(|it| Some(*it) == self.led_to);
        let after = last.map_or(0, |at| at + 1);
        let next = needs.get(after).or(needs.first()).copied();
        self.led_to = next.or_else(|| {
            let mut sessions = self.workbench.sessions.iter();
            let news = sessions.find(|session| self.has_news(session));
            news.map(|session| Matter::Session(session.id))
        });
        self.led_to
    }

    /// The user sees the end of every turn in a pane before them.
    fn mind_the_news(&mut self) {
        if self.place.page().is_some() {
            return;
        }
        let open = self.watched().into_iter();
        let seen: Vec<_> = open.filter_map(|it| Some((it.id, it.finished?))).collect();
        self.memory.seen.extend(seen);
    }

    pub fn knows_mia_goes_on(&self) -> bool {
        self.memory.knows_mia_goes_on
    }

    pub fn learn_that_mia_goes_on(&mut self, cx: &mut Context<Self>) {
        self.memory.knows_mia_goes_on = true;
        self.changed(cx);
    }

    /// What this agent offers after a slash in this project, as far as it has ever run there.
    pub fn commands(&self, agent: &AgentId, project: Option<ProjectId>) -> &[AgentCommand] {
        let mut offered = self.memory.offered.iter();
        let offered = offered.find(|it| it.agent == *agent && it.project == project);
        offered.map_or(&[], |it| &it.commands)
    }

    /// Keeps what the agent of a session offers after a slash.
    pub fn keep_commands(
        &mut self,
        session: SessionId,
        commands: Vec<AgentCommand>,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.workbench.session(session) else {
            return;
        };
        let (agent, project) = (session.agent.agent.clone(), session.project);
        let offered = &mut self.memory.offered;
        offered.retain(|it| it.agent != agent || it.project != project);
        offered.push(Offered {
            agent,
            project,
            commands,
        });
        self.changed(cx);
    }

    /// The files that can be named in a project, or by a worker of it. None if they cannot be
    /// found out, because then there is nothing that the user could do here.
    pub fn list_files(
        desk: &Entity<Self>,
        project: Option<ProjectId>,
        session: Option<SessionId>,
        cx: &mut App,
    ) -> Task<Vec<String>> {
        let Some(project) = project else {
            return Task::ready(Vec::new());
        };
        let host = desk.read(cx).host.clone();
        let files = host.list_files(project, session, cx);
        cx.spawn(async move |_| files.await.unwrap_or_default())
    }

    /// What the user has written in a session, but not sent.
    pub fn draft(&self, session: SessionId) -> Words {
        self.memory
            .drafts
            .get(&session)
            .cloned()
            .unwrap_or_default()
    }

    /// Nobody else shows it, so nothing is drawn again.
    pub fn set_draft(&mut self, session: SessionId, words: Words, cx: &mut Context<Self>) {
        if words == Words::default() {
            self.memory.drafts.remove(&session);
        } else {
            self.memory.drafts.insert(session, words);
        }
        self.keep_soon(cx);
    }

    /// What the user has written in a project's unified Room, but not sent.
    pub fn room_draft(&self, project: ProjectId) -> Words {
        self.memory
            .room_drafts
            .get(&project)
            .cloned()
            .unwrap_or_default()
    }

    pub fn set_room_draft(&mut self, project: ProjectId, words: Words, cx: &mut Context<Self>) {
        if words == Words::default() {
            self.memory.room_drafts.remove(&project);
        } else {
            self.memory.room_drafts.insert(project, words);
        }
        self.keep_soon(cx);
    }

    /// The mission of a proposal as the user has it by now.
    pub fn wanted(&self, proposal: &Proposal) -> Wanted {
        let changed = self.memory.wanted.get(&proposal.id).cloned();
        changed.unwrap_or_else(|| Wanted::as_proposed(proposal, self.workbench()))
    }

    /// Nobody else shows it, so nothing is drawn again.
    pub fn set_wanted(&mut self, proposal: MissionId, wanted: Wanted, cx: &mut Context<Self>) {
        self.memory.wanted.insert(proposal, wanted);
        self.keep_soon(cx);
    }

    fn sync_memory(&mut self) {
        self.memory.page = self.place.page();
        self.memory.settings = self.place.spot().clone();
        self.memory.panel = self.side.remembered_panel();
        self.memory.side_open = self.side.is_pinned_open();
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.mind_the_news();
        self.mind_the_side(cx);
        self.mind_the_closeups(cx);
        self.keep_soon(cx);
        cx.notify();
    }

    fn keep_soon(&mut self, cx: &mut Context<Self>) {
        self.sync_memory();
        if self.memory != self.kept {
            self.keeping = Some(cx.spawn(async |desk, cx| {
                cx.background_executor().timer(QUIET).await;
                desk.update(cx, |desk, cx| desk.keep(cx)).ok();
            }));
        }
    }

    fn keep(&mut self, cx: &mut App) {
        self.sync_memory();
        if self.memory == self.kept {
            return;
        }
        self.kept = self.memory.clone();
        let set = Command::Set {
            name: SETTING.into(),
            value: serde_json::to_value(&self.memory).expect("it consists of plain values"),
        };
        let host = self.host.clone();
        cx.defer(move |cx| host.send(set, cx).detach());
    }

    /// Writes any unsaved window memory synchronously onto the current host before switching away
    /// to another environment. Returns the send task so the caller can briefly await delivery.
    pub fn flush_memory(&mut self, cx: &mut App) -> Option<Task<Result<(), Refused>>> {
        self.keeping = None;
        self.sync_memory();
        if self.memory == self.kept || self.away.is_some() {
            return None;
        }
        self.kept = self.memory.clone();
        let set = Command::Set {
            name: SETTING.into(),
            value: serde_json::to_value(&self.memory).expect("it consists of plain values"),
        };
        Some(self.host.send(set, cx))
    }

    /// Restores default shortcut bindings before this desk is replaced by another environment.
    pub fn clear_keys(&self, cx: &mut App) {
        keys::change(&self.memory.keys, &Chosen::default(), cx);
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, collections::BTreeMap, path::PathBuf};

    use gpui_kit::{Bounds, TestAppContext, WeakEntity, point, px, size};
    use mia_browser::{DownloadError, NoBrowser, Program, Refusal, Size};
    use mia_domain::{
        AgentChoice, AgentId, BotFile, ChangedFile, Decision, Installation, Item, ItemCommand,
        Loss, ModelSpec, Obstacle, PermissionMode, Picture, PictureId, Portrait, Profile, Role,
        Run, Written,
    };
    use mia_models::{Draft, Helper};
    use uuid::Uuid;

    use super::*;
    use crate::{Browser, BrowserView, TellFetched, TellReview, asking::Asked};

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
                space: Space::without_project(id(1)),
                item: (n == 7).then_some(id(1)),
                parent: None,
            };
            Session {
                title: format!("Job {n}"),
                state: mia_domain::SessionState::Idle(None),
                ..Session::new(id(n), role, agent(), Timestamp::UNIX_EPOCH)
            }
        };
        let now = Timestamp::UNIX_EPOCH;
        let owner = Space::without_project(id(1));
        let mut item = Item::new(id(1), 1, "Merge".into(), String::new(), owner, now);
        let decision = Decision {
            question: "Merge now?".into(),
            ..Decision::default()
        };
        item.ask(decision, now).unwrap();
        Workbench {
            bots: vec![Bot {
                id: id(1),
                name: "Celia".into(),
                position: String::new(),
                job: String::new(),
                portrait: Portrait::for_new_bot(None, &[]),
                agent: agent(),
                mode: None,
                permission: PermissionMode::Ask,
                paused: false,
                paused_in: Default::default(),
                browser: true,
                template: None,
            }],
            sessions: (1..=7).map(session).collect(),
            items: vec![item],
            ..Default::default()
        }
    }

    /// No page is ever opened here.
    struct Nowhere;

    impl Browser for Nowhere {
        fn watch(&self, _: WeakEntity<Web>, _: &mut App) -> Task<()> {
            Task::ready(())
        }

        fn pages(&self, _: SessionId) -> Vec<mia_browser::Page> {
            Vec::new()
        }

        fn open(
            &self,
            _: SessionId,
            _: Option<&str>,
            _: &mut App,
        ) -> Task<Result<PageId, Refusal>> {
            Task::ready(Err(Refusal::BrowserEnded))
        }

        fn close(&self, _: PageId) {}

        fn hand_back(&self, _: PageId) {}

        fn view(
            &self,
            _: PageId,
            _: Size,
            _: WeakEntity<Web>,
            _: &mut App,
        ) -> Option<Box<dyn BrowserView>> {
            None
        }

        fn find(&self, _: &mut App) -> Task<Option<Result<Program, NoBrowser>>> {
            Task::ready(None)
        }

        fn download(&self, _: TellFetched, _: &mut App) -> Task<()> {
            unreachable!("nobody wants a browser")
        }

        fn check(&self, _: &mut App) -> Task<Result<Option<String>, DownloadError>> {
            unreachable!("there is no browser")
        }
    }

    /// Notes what the user wants, and knows nothing more about any session.
    struct Clerk(Sent);

    impl Host for Clerk {
        fn send(&self, command: Command, _: &mut App) -> Task<Result<(), Refused>> {
            self.0.borrow_mut().push(command);
            Task::ready(Ok(()))
        }

        fn quit(&self, _: &mut App) {}

        fn watch(&self, _: SessionId, _: WeakEntity<Closeup>, _: &mut App) -> Task<()> {
            Task::ready(())
        }

        fn starts_at_login(&self) -> Option<bool> {
            None
        }

        fn start_at_login(&self, _: bool) -> Result<(), Refused> {
            Ok(())
        }

        fn folder(&self) -> &Path {
            Path::new("/")
        }

        fn keep_picture(
            &self,
            _: SessionId,
            _: PictureId,
            _: Picture,
            _: &mut App,
        ) -> Task<Result<PathBuf, Refused>> {
            unreachable!("nobody shows a picture")
        }

        fn picture(
            &self,
            _: Option<SessionId>,
            _: PictureId,
            _: &mut App,
        ) -> Task<Result<Picture, Refused>> {
            unreachable!("nobody looks at a picture")
        }

        fn agents(&self, _: &AgentSettings) -> Vec<Profile> {
            Vec::new()
        }

        fn find(&self, _: &AgentId, _: &mut App) -> Task<Result<Installation, Obstacle>> {
            unreachable!("there are no agents")
        }

        fn models(&self, _: &AgentId, _: &mut App) -> Task<Result<Vec<ModelSpec>, Refused>> {
            unreachable!("there are no agents")
        }

        fn store_variable(
            &self,
            _: &AgentId,
            _: &str,
            _: mia_domain::Secret,
            _: &mut App,
        ) -> Task<Result<(), Refused>> {
            unreachable!("there are no secrets")
        }

        fn delete_variable(&self, _: &AgentId, _: &str, _: &mut App) -> Task<Result<(), Refused>> {
            unreachable!("there are no secrets")
        }

        fn follow_review(&self, _: SessionId, _: TellReview, _: &mut App) -> Task<()> {
            Task::ready(())
        }

        fn compare(
            &self,
            _: SessionId,
            _: &ChangedFile,
            _: &mut App,
        ) -> Task<Result<String, Refused>> {
            unreachable!("there are no changes")
        }

        fn loss(&self, _: SessionId, _: &mut App) -> Task<Result<Loss, Refused>> {
            unreachable!("there are no changes")
        }

        fn draft_about_changes(
            &self,
            _: SessionId,
            _: Helper,
            _: &mut App,
        ) -> Task<Result<Draft, Refused>> {
            unreachable!("there are no changes")
        }

        fn runs(&self, _: AutomationId, _: u32, _: &mut App) -> Task<Result<Vec<Run>, Refused>> {
            unreachable!("there are no automations")
        }

        fn files(
            &self,
            _: Space,
            _: &mut App,
        ) -> Task<Result<BTreeMap<BotFile, Written>, Refused>> {
            Task::ready(Ok(BTreeMap::new()))
        }

        fn browser(&self) -> Rc<dyn Browser> {
            Rc::new(Nowhere)
        }
    }

    fn desk(workbench: Workbench, cx: &mut TestAppContext) -> (Entity<Desk>, Sent) {
        let sent = Sent::default();
        let host = Rc::new(Clerk(sent.clone()));
        let desk = cx.update(|cx| {
            crate::init(cx);
            cx.new(|cx| Desk::new(Arc::new(workbench), host, cx))
        });
        (desk, sent)
    }

    fn open(
        desk: &Entity<Desk>,
        sessions: impl IntoIterator<Item = u128>,
        cx: &mut TestAppContext,
    ) {
        for n in sessions {
            desk.update(cx, |desk, cx| desk.open(id::<SessionId>(n), cx));
        }
    }

    fn numbers<'a>(sessions: impl IntoIterator<Item = &'a Session>) -> Vec<u128> {
        let number = |session: &Session| Uuid::from(session.id).as_u128();
        sessions.into_iter().map(number).collect()
    }

    /// Room for two panes side by side and three below each other.
    fn room() -> Room {
        Room {
            area: Bounds::new(point(px(0.), px(0.)), size(px(800.), px(700.))),
            gap: px(8.),
            least: size(px(280.), px(180.)),
        }
    }

    #[gpui_kit::test]
    async fn a_session_goes_to_its_pane_or_takes_the_place_of_the_active_one(
        cx: &mut TestAppContext,
    ) {
        let (desk, sent) = desk(workbench(), cx);
        open(&desk, [1, 2], cx);
        desk.update(cx, |desk, cx| {
            desk.set_room(room());
            assert_eq!(numbers(desk.watched()), [2]);
            desk.open_beside(id::<SessionId>(3), cx);
            assert_eq!(numbers(desk.watched()), [2, 3]);
            desk.open(id::<SessionId>(2), cx);
            assert_eq!(numbers(desk.watched()), [2, 3]);
            assert_eq!(numbers(desk.current()), [2]);
            desk.open(id::<SessionId>(4), cx);
            assert_eq!(numbers(desk.watched()), [4, 3]);
            desk.arrange(|panes, _| panes.close(panes.active()), cx);
            assert_eq!(numbers(desk.current()), [3]);
            desk.arrange(|panes, _| panes.close(panes.active()), cx);
            assert_eq!(numbers(desk.current()), []);
        });
        assert_eq!(*sent.borrow(), []);
    }

    #[gpui_kit::test]
    async fn a_session_gets_a_pane_beside_the_others_as_long_as_there_is_room(
        cx: &mut TestAppContext,
    ) {
        let (desk, _) = desk(workbench(), cx);
        open(&desk, [1], cx);
        desk.update(cx, |desk, cx| {
            desk.set_room(room());
            for session in 2..=4 {
                desk.open_beside(id::<SessionId>(session), cx);
            }
            // Beside the first, then twice below the second.
            assert_eq!(numbers(desk.watched()), [1, 2, 3, 4]);
            let places = desk.panes().layout(&room()).panes;
            assert!(places.iter().all(|(_, place)| place.size.width == px(396.)));
            desk.open_beside(id::<SessionId>(5), cx);
            assert_eq!(numbers(desk.watched()), [1, 2, 3, 5]);
        });
    }

    #[gpui_kit::test]
    async fn the_side_panel_opens_itself_only_while_something_in_it_matters(
        cx: &mut TestAppContext,
    ) {
        let (desk, _) = desk(workbench(), cx);
        desk.update(cx, |desk, cx| {
            desk.open(id::<SessionId>(1), cx);
            assert_eq!(desk.side(), None);
            desk.open(id::<SessionId>(7), cx);
            assert_eq!(desk.side(), Some(Panel::Items));
            desk.open(id::<SessionId>(1), cx);
            assert_eq!(desk.side(), None);

            // Closed by the user, it does not open again for the same matter.
            desk.open(id::<SessionId>(7), cx);
            desk.toggle_side(cx);
            desk.show(Arc::new(workbench()), cx);
            assert_eq!(desk.side(), None);

            // Opened by the user, it stays as it is.
            desk.open(id::<SessionId>(1), cx);
            desk.open_side(Panel::Files, cx);
            desk.open(id::<SessionId>(7), cx);
            assert_eq!(desk.side(), Some(Panel::Files));
            desk.open(id::<SessionId>(1), cx);
            assert_eq!(desk.side(), Some(Panel::Files));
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
            desk.open(id::<SessionId>(7), cx);
            assert_eq!(desk.side(), None);
            desk.toggle_side(cx);
            assert_eq!(desk.side(), Some(Panel::Items));
            desk.toggle_side(cx);
            assert_eq!(desk.side(), None);

            // What opened by itself where there was room steps back when the room is gone.
            desk.set_covers(Covers::default(), cx);
            desk.open(id::<SessionId>(1), cx);
            desk.open(id::<SessionId>(7), cx);
            assert_eq!(desk.side(), Some(Panel::Items));
            desk.set_covers(narrow, cx);
            assert_eq!(desk.side(), None);
        });
    }

    #[gpui_kit::test]
    async fn a_decision_is_sent_once_until_there_is_news(cx: &mut TestAppContext) {
        let (desk, sent) = desk(workbench(), cx);
        let asked = Asked::ByItem(id(1));
        desk.update(cx, |desk, cx| {
            desk.decide(id(1), "Merge".into(), cx).detach();
            desk.decide(id(1), "Wait".into(), cx).detach();
            assert!(desk.is_answered(&asked));
            desk.show(Arc::new(workbench()), cx);
            assert!(desk.is_answered(&asked));
        });
        cx.run_until_parked();
        desk.update(cx, |desk, cx| {
            assert!(desk.is_answered(&asked));
            desk.show(Arc::new(workbench()), cx);
            assert!(!desk.is_answered(&asked));
        });
        let expected = ItemCommand::Answer {
            item: id(1),
            words: "Merge".into(),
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
        cx.run_until_parked();
        let set = |value: &str| Command::Set {
            name: "size".into(),
            value: value.into(),
        };
        cx.run_until_parked();
        assert_eq!(*sent.borrow(), [set("small"), set("large")]);
    }

    #[gpui_kit::test]
    async fn the_window_is_remembered_once_the_user_is_done_changing_it(cx: &mut TestAppContext) {
        let (first, sent) = desk(workbench(), cx);
        first.update(cx, |desk, cx| {
            desk.set_room(room());
            desk.open(id::<SessionId>(1), cx);
            desk.open_beside(id::<SessionId>(2), cx);
            desk.open_beside(id::<SessionId>(3), cx);
            desk.open(id::<SessionId>(2), cx);
            desk.set_appearance(Some(ThemeMode::Dark), cx);
            desk.set_language(Some(Language::ZH_HANS), cx);
            desk.set_zoom(Zoom::default().larger(), cx);
            for width in [320., 330., 340.] {
                desk.set_column_width(width, cx);
            }
            desk.go(Page::Profile(id(1)), cx);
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
        let (opened, _) = desk(later.clone(), cx);
        opened.read_with(cx, |desk, _| {
            assert_eq!(
                desk.page(),
                Some(Page::Inbox),
                "something waits for the user"
            );
        });

        later.items.clear();
        let (second, _) = desk(later.clone(), cx);
        second.read_with(cx, |desk, _| {
            assert_eq!(numbers(desk.watched()), [1, 2]);
            assert_eq!(numbers(desk.current()), [2]);
            assert_eq!(desk.appearance(), Some(ThemeMode::Dark));
            assert_eq!(desk.language(), Some(Language::ZH_HANS));
            assert_eq!(desk.zoom(), Zoom::default().larger());
            assert_eq!(desk.column_width(), 340.);
            assert_eq!(desk.page(), Some(Page::Profile(id(1))));
        });

        later.bots.clear();
        let (third, _) = desk(later, cx);
        third.read_with(cx, |desk, _| assert_eq!(desk.page(), None));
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
            .insert(SETTING.into(), serde_json::json!({ "panes": "all" }));
        let (desk, _) = desk(workbench, cx);
        desk.read_with(cx, |desk, _| assert_eq!(numbers(desk.watched()), []));
    }
}
