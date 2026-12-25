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
    Subscription, Task, Window, component::ThemeMode,
};
use jiff::Timestamp;
use mia_domain::{
    AgentId, AgentSettings, AutomationId, Bot, BotCommand, BotId, BrowserSettings, ChainId,
    Command, Decision, Deed, DutyId, InquiryId, Item, ItemCommand, ItemId, ItemState, MissionId,
    Mode, NewSession, PageId, Presence, Proposal, ProviderId, Refused, Response, Session,
    SessionCommand, SessionId, SessionState, Space, UserSettings, Words, Workbench,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

use super::{
    keys::{self, Chosen, Keys, Shortcut},
    pane::Content,
    panes::{Edge, PaneId, Panes, Room, Target},
    warning::{Away, Warning, has_letters},
};
use crate::{
    ActiveLanguage as _, Closeup, Host, Language, Replied, Reply, TerminalTheme, Zoom,
    agents::Agents,
    album::in_text,
    bot::Files,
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
    NewBot,
    Messages,
    Automations,
    Projects,
    Settings,
    /// Who a bot is.
    Profile(BotId),
}

/// Where in the settings the user is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Spot {
    /// How the user appears.
    You,
    #[default]
    #[serde(alias = "General")]
    Look,
    Notices,
    Keys,
    /// Using mia from another computer, and paired devices.
    Devices,
    /// When mia starts by itself, and which one it is.
    Program,
    Providers,
    /// Where a provider is put together before it is added.
    NewProvider,
    Provider(ProviderId),
    Models,
    /// Where models of a provider are added.
    AddModels(ProviderId),
    /// A model by its number among those of its provider.
    Model(ProviderId, usize),
    Helpers,
    Limits,
    /// The browser that agents and the user see pages with.
    Browser,
    Agents,
    Agent(AgentId),
    NewAgent,
    /// Who does which duty in a mission.
    Teams,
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
        match session.bot() {
            Some(_) => &[Self::Items, Self::Changes, Self::Files, Self::Browser],
            None => &[Self::Changes, Self::Browser],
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
    /// The missions of proposals that the user has changed, but not begun.
    wanted: HashMap<MissionId, Wanted>,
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
            knows_mia_goes_on: false,
            knows_that_a_font_is_missing: false,
            terminal_font: TerminalTheme::FONT_SIZE,
            takes_keys: false,
            keys: Chosen::default(),
            drafts: HashMap::new(),
            wanted: HashMap::new(),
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
        self.drafts.retain(|id, _| workbench.session(*id).is_some());
        (self.wanted).retain(|id, _| workbench.proposal(*id).is_some());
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

/// Something that waits for an answer from the user.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Asked {
    ByItem(ItemId),
    BySession(SessionId, InquiryId),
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
struct Watched {
    closeup: Entity<Closeup>,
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
    /// The item that the user has opened beside a session, or that they have gone back there from
    /// the one it is about to all of its bot.
    item: Option<(SessionId, Option<ItemId>)>,
    subject: Option<Subject>,
    /// The template that the user has picked for a new bot, by its number.
    template: Option<usize>,
    /// The conversation between bots and workers that the user has opened.
    chain: Option<ChainId>,
    /// A session that is about to begin, and is opened then.
    awaited: Option<SessionId>,
    /// The bot that the user has just created, until mia knows it.
    coming: Option<Bot>,
    coming_failed: bool,
    unsent_to_bot: HashMap<BotId, Words>,
    searching_settings: bool,
    memory: Memory,
    kept: Memory,
    keeping: Option<Task<()>>,
    /// The sessions of which more is known than the workbench says.
    closeups: HashMap<SessionId, Watched>,
    /// Those that a page shows, by the view that shows them.
    overseen: HashMap<EntityId, HashSet<SessionId>>,
    /// What the user is about to answer.
    replies: HashMap<(Asked, Shown), (Entity<Reply>, Subscription)>,
    /// What the user has answered, but mia has not taken notice of yet.
    answered: HashSet<Asked>,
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
    /// What in the side panel matters now, and so opens it.
    matter: Option<(Content, Panel)>,
    side_opened_itself: bool,
    /// The user wants the side panel to have all the room, until they go somewhere else.
    side_is_wide: bool,
    /// The worker whose changes the user wants to put into a pull request.
    proposal: Option<SessionId>,
}

/// The place and size the window had when it was last open.
pub fn remembered_frame(workbench: &Workbench) -> Option<Frame> {
    Memory::in_settings(workbench).frame
}

/// Several answers to one question.
fn together(answers: Vec<Words>) -> Words {
    let texts = answers.iter().map(|it| &*it.text);
    let texts: Vec<_> = texts.filter(|text| !text.is_empty()).collect();
    Words {
        text: texts.join("\n"),
        pictures: answers
            .iter()
            .flat_map(|it| &it.pictures)
            .copied()
            .collect(),
        ..Words::default()
    }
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
        let initial_now = Timestamp::now() + host.clock_offset();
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
        let mut desk = Self {
            workbench,
            browser_program,
            web,
            agents: cx.new(|_| Agents::new(host.clone(), agent_settings)),
            files: HashMap::new(),
            item: None,
            subject: None,
            template: None,
            chain: None,
            awaited: None,
            coming: None,
            coming_failed: false,
            unsent_to_bot: HashMap::new(),
            searching_settings: false,
            host,
            kept: memory.clone(),
            memory,
            keeping: None,
            closeups: HashMap::new(),
            overseen: HashMap::new(),
            replies: HashMap::new(),
            answered: HashSet::new(),
            refused: None,
            away: None,
            warnings,
            changed_settings: BTreeMap::new(),
            covers: Covers::default(),
            room: None,
            column_drawn: false,
            matter: None,
            side_opened_itself: false,
            side_is_wide: false,
            proposal: None,
        };
        desk.mind_the_pages(cx);
        desk.mind_the_side(cx);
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
        if let Some(session) = self.awaited
            && self.workbench.session(session).is_some()
        {
            self.awaited = None;
            self.open(session, cx);
        }
        let workbench = &self.workbench;
        self.coming.take_if(|bot| workbench.bot(bot.id).is_some());
        // Whatever mia thinks of the answer, it knows it by now.
        self.answered
            .retain(|asked| matches!(asked, Asked::BySession(..)));
        let known = &self.workbench.settings;
        self.changed_settings
            .retain(|name, value| known.get(*name) != Some(value));
        self.mind_the_agents(cx);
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

    /// Who works or talks in a session: the member of a mission whose it is, its bot, or the agent
    /// itself if it has neither.
    pub fn who(&self, session: &Session, cx: &App) -> SharedString {
        if self.workbench.mission_of(session.id).is_some() {
            return cx.language().session(session, &self.workbench).into();
        }
        let bot = session.bot().and_then(|bot| self.workbench.bot(bot));
        if let Some(bot) = bot {
            return cx.language().bot(bot).into();
        }
        let agent = &session.agent.agent;
        let profile = self.agents.read(cx).profile(agent);
        profile.map_or(&agent.0, |profile| &profile.name).into()
    }

    /// The files of a bot, with what the user is writing into them. That is kept while the user
    /// is elsewhere.
    pub fn files(&mut self, space: Space, cx: &mut Context<Self>) -> Entity<Files> {
        self.files
            .retain(|other, files| *other == space || !files.read(cx).is_settled(cx));
        let host = self.host.clone();
        let files = self.files.entry(space);
        files
            .or_insert_with(|| cx.new(|cx| Files::new(host, space, cx)))
            .clone()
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
        Timestamp::now() + self.host.clock_offset()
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
        self.answered.clear();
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
        self.workbench.bots.is_empty() && self.workbench.sessions.is_empty()
    }

    // Decisions

    /// The questions with what the user is about to answer, which is kept until there is nothing
    /// more to answer.
    pub fn reply(
        &mut self,
        asked: Asked,
        shown: Shown,
        questions: &[Decision],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<Reply> {
        let key = (asked.clone(), shown);
        if let Some((reply, _)) = self.replies.get(&key)
            && reply.read(cx).is_to(questions)
        {
            return reply.clone();
        }
        let host = self.host.clone();
        let reply = cx.new(|cx| Reply::new(questions.to_vec(), &host, window, cx));
        let given = cx.subscribe(&reply, move |desk, _, replied, cx| {
            match (replied, &asked) {
                (Replied::Refused(refused), _) => desk.refuse(refused.clone(), cx),
                (Replied::Answers(answers), Asked::ByItem(item)) => {
                    desk.decide(*item, together(answers.concat()), cx).detach();
                }
                (Replied::Answers(answers), Asked::BySession(session, inquiry)) => {
                    desk.answer(*session, inquiry, answers.clone(), cx).detach();
                }
            }
        });
        self.replies.insert(key, (reply.clone(), given));
        reply
    }

    /// Sends the user's decision, once: until mia has taken notice, the item counts as decided.
    fn decide(&mut self, item: ItemId, words: Words, cx: &mut Context<Self>) -> Task<bool> {
        if !self.answered.insert(Asked::ByItem(item)) {
            return Task::ready(false);
        }
        cx.notify();
        self.order(ItemCommand::Answer { item, words }, cx)
    }

    /// Answers questions of an agent, for each in turn. That can only be text, so it names the
    /// files of the pictures.
    fn answer(
        &mut self,
        session: SessionId,
        inquiry: &InquiryId,
        answers: Vec<Vec<Words>>,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        let (host, inquiry) = (self.host.clone(), inquiry.clone());
        let texts = cx.spawn(async move |_, cx| {
            let mut texts = Vec::new();
            for answer in answers {
                let mut told = Vec::new();
                for words in answer {
                    told.push(in_text(words, session, &host, cx).await?);
                }
                texts.push(told);
            }
            Ok(texts)
        });
        cx.spawn(async move |desk, cx| match texts.await {
            Ok(texts) => match desk.update(cx, |desk, cx| {
                desk.respond(session, &inquiry, Response::Answers(texts), cx)
            }) {
                Ok(sent) => sent.await,
                Err(_) => false,
            },
            Err(refused) => {
                desk.update(cx, |desk, cx| desk.refuse(refused, cx)).ok();
                false
            }
        })
    }

    /// Answers an agent, once.
    pub fn respond(
        &mut self,
        session: SessionId,
        inquiry: &InquiryId,
        response: Response,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        let inquiry = inquiry.clone();
        if !(self.answered).insert(Asked::BySession(session, inquiry.clone())) {
            return Task::ready(false);
        }
        let answer = SessionCommand::Answer {
            session,
            inquiry,
            response,
        };
        cx.notify();
        self.order(answer, cx)
    }

    /// Whether the question standing above the field offers choices of its own.
    pub fn reply_has_choices(&self, asked: &Asked, cx: &App) -> bool {
        self.replies
            .get(&(asked.clone(), Shown::InPlace))
            .is_some_and(|(reply, _)| reply.read(cx).has_choices(cx))
    }

    /// Gives `words` from the conversation's field to the question standing above it.
    pub fn answer_in_words(
        &mut self,
        asked: &Asked,
        words: Words,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        if self.is_answered(asked) {
            return Task::ready(false);
        }
        let Some((reply, _)) = self.replies.get(&(asked.clone(), Shown::InPlace)) else {
            return Task::ready(false);
        };
        let reply = reply.clone();
        let Some((nth, answers)) = reply.update(cx, |reply, cx| reply.say(words, window, cx))
        else {
            return Task::ready(false);
        };
        let Some(answers) = answers else {
            return Task::ready(true);
        };
        let sent = match asked {
            Asked::ByItem(item) => self.decide(*item, together(answers.concat()), cx),
            Asked::BySession(session, inquiry) => self.answer(*session, inquiry, answers, cx),
        };
        cx.spawn_in(window, async move |_, cx| {
            let ok = sent.await;
            if !ok {
                cx.update(|window, cx| {
                    reply.update(cx, |reply, cx| reply.clear_written(nth, window, cx));
                })
                .ok();
            }
            ok
        })
    }

    /// What the agent of a session has stopped for. While it works, no question to the user is in
    /// its way.
    pub fn question(&self, session: SessionId, cx: &App) -> Option<Asked> {
        let closeup = self.close_look(session);
        let inquiry = closeup.and_then(|it| it.read(cx).live().inquiries.first());
        if let Some(inquiry) = inquiry {
            return Some(Asked::BySession(session, inquiry.id.clone()));
        }
        if self.workbench.session(session)?.state.is_running() {
            return None;
        }
        Some(Asked::ByItem(self.workbench.asked_by(session)?.id))
    }

    /// Gives the answer with this number to a question that is shown in its place.
    pub fn answer_by_number(&mut self, asked: &Asked, number: usize, cx: &mut Context<Self>) {
        if self.is_answered(asked) {
            return;
        }
        if let Asked::BySession(session, id) = asked {
            let closeup = self.close_look(*session);
            let inquiry = closeup.and_then(|it| it.read(cx).inquiry(id));
            if let Some(mia_domain::Subject::Tool { approvals, .. }) = inquiry.map(|it| &it.subject)
            {
                let approval = number.checked_sub(1).and_then(|nth| approvals.get(nth));
                if let Some(response) = approval.map(|it| Response::Approval(it.id.clone())) {
                    self.respond(*session, id, response, cx).detach();
                }
                return;
            }
        }
        if let Some((reply, _)) = self.replies.get(&(asked.clone(), Shown::InPlace)) {
            let reply = reply.clone();
            reply.update(cx, |reply, cx| reply.pick_by_number(number, cx));
        }
    }

    pub fn is_answered(&self, asked: &Asked) -> bool {
        self.answered.contains(asked)
    }

    /// Forgets answers to what is no longer asked.
    fn mind_the_replies(&mut self, cx: &App) {
        let is_open = |asked: &Asked| match asked {
            Asked::ByItem(item) => (self.workbench.item(*item))
                .is_some_and(|item| matches!(item.state(), ItemState::NeedsYou(_))),
            Asked::BySession(session, inquiry) => (self.closeups.get(session))
                .is_some_and(|it| it.closeup.read(cx).inquiry(inquiry).is_some()),
        };
        self.replies.retain(|(asked, _), _| is_open(asked));
        self.answered.retain(|asked| is_open(asked));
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
            Content::Session(_) | Content::Mission { .. } => true,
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
        &self.memory.settings
    }

    pub fn open_settings(&mut self, spot: Spot, cx: &mut Context<Self>) {
        self.memory.settings = spot;
        self.searching_settings = false;
        cx.emit(LedToSettings);
        self.go(Page::Settings, cx);
    }

    pub fn is_searching_settings(&self) -> bool {
        self.searching_settings
    }

    pub fn set_searching_settings(&mut self, searching: bool, cx: &mut Context<Self>) {
        if self.searching_settings != searching {
            self.searching_settings = searching;
            cx.notify();
        }
    }

    /// What the user has chosen on the page of the automations, as long as it is there.
    pub fn subject(&self) -> Option<Subject> {
        self.subject.filter(|subject| match subject {
            Subject::Automation(id) => self.workbench.automation(*id).is_some(),
            Subject::NewAutomation(_) => true,
        })
    }

    pub fn open_automation(&mut self, id: AutomationId, cx: &mut Context<Self>) {
        self.subject = Some(Subject::Automation(id));
        self.go(Page::Automations, cx);
    }

    pub fn begin_automation(&mut self, bot: Option<BotId>, cx: &mut Context<Self>) {
        self.subject = Some(Subject::NewAutomation(bot));
        self.go(Page::Automations, cx);
    }

    /// Goes to where a bot is created, which begins with this template.
    pub fn begin_bot(&mut self, template: usize, cx: &mut Context<Self>) {
        self.template = Some(template);
        self.go(Page::NewBot, cx);
    }

    /// The template that the user has picked, for the page of the new bot.
    pub fn take_template(&mut self) -> Option<usize> {
        self.template.take()
    }

    /// Goes back to the list.
    pub fn leave_automation(&mut self, cx: &mut Context<Self>) {
        self.subject = None;
        cx.notify();
    }

    /// The conversation that the user has chosen on the page of the messages.
    pub fn chain(&self) -> Option<ChainId> {
        self.chain
    }

    pub fn open_chain(&mut self, id: ChainId, cx: &mut Context<Self>) {
        self.chain = Some(id);
        self.go(Page::Messages, cx);
    }

    /// Goes back to the list.
    pub fn leave_chain(&mut self, cx: &mut Context<Self>) {
        self.chain = None;
        cx.notify();
    }

    // Where the user is

    /// The page that is open, if one takes the place of the panes.
    pub fn page(&self) -> Option<Page> {
        self.memory.page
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
        }
    }

    /// Whether everything around the panes belongs to the same bot, so that nobody has to say
    /// whose it is.
    pub fn is_about_one_bot(&self) -> bool {
        self.memory.page.is_none() && self.bot().is_some()
    }

    pub fn go(&mut self, page: Page, cx: &mut Context<Self>) {
        self.column_drawn = false;
        self.side_is_wide = false;
        if page != Page::Settings {
            self.searching_settings = false;
        }
        self.memory.page = Some(page);
        self.changed(cx);
    }

    /// Goes to a page, or from there back to the panes.
    pub fn go_or_leave(&mut self, page: Page, cx: &mut Context<Self>) {
        match self.memory.page == Some(page) {
            true => self.show_panes(cx),
            false => self.go(page, cx),
        }
    }

    /// Of the Homes of a bot, the one to which the user goes with it: where it waits for them, or
    /// else where something has happened last.
    pub fn home_of(&self, bot: BotId) -> Option<SessionId> {
        let now = Timestamp::now();
        let spaces = self.workbench.spaces_of(bot);
        let homes = spaces.filter_map(|space| {
            let needs_user = self.workbench.presence_in(space, now) == Presence::NeedsYou;
            let home = self.workbench.home(space)?;
            Some(((needs_user, home.since), home.id))
        });
        homes.max_by_key(|(order, _)| *order).map(|(_, home)| home)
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
                Content::Page(..) | Content::Mission { .. } => None,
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
        self.memory.page = None;
        self.column_drawn = false;
        self.side_is_wide = false;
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
            return match self.workbench.home(item.owner).map(|home| home.id) {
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
            None => self.awaited = Some(session),
        }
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

    /// The user has created this bot. `None` if nothing comes of it.
    pub fn await_bot(&mut self, bot: Option<Bot>) {
        self.coming = bot;
        self.coming_failed = false;
    }

    /// Creating the awaited bot was refused, though the user may still be finishing a sentence to
    /// it in the palette before renaming it.
    pub fn fail_bot(&mut self) {
        self.coming_failed = true;
    }

    /// The bots that can be told something. One that the user has just created is among them: mia
    /// does one thing after the other, and so knows it by then.
    pub fn bots_to_tell(&self) -> impl Iterator<Item = &Bot> {
        self.workbench.bots.iter().chain(&self.coming)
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

    /// Sends anything the user already said to `bot` while an earlier attempt to create it had not
    /// succeeded yet.
    pub fn tell_waiting(&mut self, bot: BotId, cx: &mut Context<Self>) {
        if let Some(words) = self.unsent_to_bot.remove(&bot) {
            self.tell(bot, words, cx).detach();
        }
    }

    /// Passes the user's words on to a bot, and goes to where it answers. Tells whether it has
    /// got them.
    pub fn tell(&mut self, bot: BotId, words: Words, cx: &mut Context<Self>) -> Task<bool> {
        if self.coming.as_ref().is_some_and(|coming| coming.id == bot) && self.coming_failed {
            self.keep_for_bot(bot, words);
            return Task::ready(false);
        }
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

    // The side panel

    /// The session whose changes belong in the side panel: that of the active session, or the
    /// landing session of an active mission.
    pub fn changes_session(&self) -> Option<&Session> {
        match self.shown()? {
            Content::Mission { mission } => {
                let landing = self.workbench.mission(mission)?.landing?;
                self.workbench.session(landing)
            }
            Content::Session(_) | Content::Page(..) => self.current(),
        }
    }

    /// The panels that the side panel can offer for what is in the active pane.
    pub fn offered_panels(&self) -> &'static [Panel] {
        use mia_domain::Formation;
        match self.shown() {
            Some(Content::Mission { mission }) => {
                let Some(mission) = self.workbench.mission(mission) else {
                    return &[];
                };
                let has_landing = mission
                    .landing
                    .and_then(|id| self.workbench.session(id))
                    .is_some();
                match (mission.terms.formation, has_landing) {
                    (Formation::Teamwork, false) => &[Panel::Brief],
                    (Formation::Teamwork, true) => &[Panel::Brief, Panel::Changes],
                    (Formation::Workflow, false) => &[Panel::Script],
                    (Formation::Workflow, true) => &[Panel::Script, Panel::Changes],
                    (_, false) => &[Panel::Items],
                    (_, true) => &[Panel::Items, Panel::Changes],
                }
            }
            _ => self.current().map_or(&[], Panel::of),
        }
    }

    /// What the side panel shows, unless it is closed or there is nothing to show beside the pane.
    pub fn side(&self) -> Option<Panel> {
        let open = self.memory.side_open || self.side_opened_itself && !self.covers.side;
        let offered = self.offered_panels();
        let last = offered.iter().find(|panel| **panel == self.memory.panel);
        last.or(offered.first()).copied().filter(|_| open)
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
        self.side_is_wide = false;
        self.changed(cx);
    }

    /// Whether the side panel has no room of its own.
    pub fn is_side_covering(&self) -> bool {
        self.covers.side
    }

    /// Whether the side panel has all the room beside the side column.
    pub fn is_side_wide(&self) -> bool {
        self.side_is_wide && self.side().is_some()
    }

    pub fn toggle_side_width(&mut self, cx: &mut Context<Self>) {
        self.side_is_wide = !self.side_is_wide;
        cx.notify();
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
        use mia_domain::Formation;
        // Beside several panes it stays as the user has it.
        let matter = match self.shown().filter(|_| self.memory.panes.is_alone()) {
            Some(content @ Content::Session(session)) => {
                self.workbench.session(session).and_then(|session| {
                    let panel = views::panel_that_matters(session, self, cx)?;
                    Some((content, panel))
                })
            }
            Some(content @ Content::Mission { mission }) => {
                self.workbench.mission(mission).and_then(|mission| {
                    let undecided_landing = mission
                        .landing
                        .and_then(|landing| self.workbench.session(landing))
                        .is_some_and(Session::is_undecided);
                    if undecided_landing {
                        return Some((content, Panel::Changes));
                    }
                    match mission.terms.formation {
                        Formation::Swarm => Some((content, Panel::Items)),
                        Formation::Teamwork if mission.terms.brief.is_some() => {
                            Some((content, Panel::Brief))
                        }
                        Formation::Workflow if mission.terms.script.is_some() => {
                            Some((content, Panel::Script))
                        }
                        _ => None,
                    }
                })
            }
            _ => None,
        };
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

    pub fn knows_mia_goes_on(&self) -> bool {
        self.memory.knows_mia_goes_on
    }

    pub fn learn_that_mia_goes_on(&mut self, cx: &mut Context<Self>) {
        self.memory.knows_mia_goes_on = true;
        self.changed(cx);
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

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.mind_the_side(cx);
        self.mind_the_closeups(cx);
        self.keep_soon(cx);
        cx.notify();
    }

    fn keep_soon(&mut self, cx: &mut Context<Self>) {
        if self.memory != self.kept {
            self.keeping = Some(cx.spawn(async |desk, cx| {
                cx.background_executor().timer(QUIET).await;
                desk.update(cx, |desk, cx| desk.keep(cx)).ok();
            }));
        }
    }

    fn keep(&mut self, cx: &mut App) {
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
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, collections::BTreeMap, path::PathBuf};

    use gpui_kit::{Bounds, TestAppContext, WeakEntity, point, px, size};
    use mia_browser::{DownloadError, NoBrowser, Program, Refusal, Size};
    use mia_domain::{
        AgentChoice, AgentId, BotFile, ChangedFile, Installation, Item, Loss, ModelSpec, Obstacle,
        PermissionMode, Picture, PictureId, Portrait, Profile, Role, Run, Written,
    };
    use mia_models::{CallError, Draft, Helper, Model, Provider};
    use uuid::Uuid;

    use super::*;
    use crate::{Browser, BrowserView, TellFetched, TellReview};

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

        fn store_key(
            &self,
            _: &Provider,
            _: mia_domain::Secret,
            _: &mut App,
        ) -> Task<Result<(), CallError>> {
            unreachable!("there are no providers")
        }

        fn delete_key(&self, _: &Provider, _: &mut App) -> Task<Result<(), CallError>> {
            unreachable!("there are no providers")
        }

        fn check_key(&self, _: &Provider, _: &mut App) -> Task<Result<(), CallError>> {
            unreachable!("there are no providers")
        }

        fn list_models(
            &self,
            _: &Provider,
            _: mia_domain::Cancel,
            _: &mut App,
        ) -> Task<Result<Vec<Model>, CallError>> {
            unreachable!("there are no providers")
        }

        fn test_model(
            &self,
            _: &Provider,
            _: &Model,
            _: &BTreeMap<String, mia_domain::OptionValue>,
            _: mia_domain::Cancel,
            _: &mut App,
        ) -> Task<Result<Duration, CallError>> {
            unreachable!("there are no providers")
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
        desk.update(cx, |desk, cx| {
            let asked = Asked::ByItem(id(1));
            desk.decide(id(1), "Merge".into(), cx).detach();
            desk.decide(id(1), "Wait".into(), cx).detach();
            assert!(desk.is_answered(&asked));
            desk.show(Arc::new(workbench()), cx);
            assert!(!desk.is_answered(&asked));
        });
        cx.run_until_parked();
        let expected = ItemCommand::Answer {
            item: id(1),
            words: "Merge".into(),
        };
        cx.run_until_parked();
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
