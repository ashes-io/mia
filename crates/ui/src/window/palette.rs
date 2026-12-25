//! Search and commands in one field: finds anything by name, does what the window can do, and
//! passes a word on to a bot.

use std::{cell::Cell, cmp::Reverse, ops::Range, rc::Rc};

use gpui_kit::{
    component::{
        IndexPath, Sizable as _, StyledExt as _, ThemeMode, WindowExt as _,
        command::{Command as Palette, CommandGroup, CommandItem, CommandState},
    },
    prelude::*,
    *,
};
use jiff::Timestamp;
use mia_domain::{
    Automation, AutomationId, BotCommand, BotId, ChainId, Conversation, ItemId, Matter,
    MissionCommand, MissionId, MissionSettings, Mode, Need, PageId, Party, Presence, Said,
    SessionId, Space, TeamSettings, Workbench,
};
use mia_models::Settings;
use serde::Deserialize as _;

use super::{
    Quit,
    desk::{Desk, Page, Panel, Spot},
    entries::{self, PICTURE, owner},
    keys::Shortcut,
    panes::Edge,
    search::{fit, found},
    words::joined,
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Called, Icon, Language, Measures as _, STRONG, Sign,
    TextSize as _, pt, radius, sign, spoken, user_picture,
    views::{new_item, new_session, settings::places},
};

/// More than anyone reads through; typing another letter is quicker.
const SHOWN: usize = 50;

/// Something the palette or a notice leads to.
#[derive(Clone, Debug, PartialEq)]
pub enum Goal {
    Go(Page),
    /// The Home of a bot.
    Home(BotId),
    Setting(Spot),
    Session(SessionId),
    Mission(MissionId),
    Page(SessionId, PageId),
    Item(ItemId),
    Automation(AutomationId),
    Chain(ChainId),
    Tell(BotId, String),
    NewItem(BotId),
    NewSession,
    NewAutomation,
    Do(Deed),
}

impl From<Matter> for Goal {
    fn from(matter: Matter) -> Self {
        match matter {
            Matter::Session(id) => Self::Session(id),
            Matter::Page(session, page) => Self::Page(session, page),
            Matter::Item(id) => Self::Item(id),
            Matter::Automation(id) => Self::Automation(id),
            Matter::Chain(id) => Self::Chain(id),
            Matter::Mission(id) => Self::Mission(id),
        }
    }
}

/// What the window itself can do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Deed {
    ToggleSide,
    Panel(Panel),
    Divide,
    ClosePane,
    Fill,
    SwitchMode(Mode),
    Appearance(Option<ThemeMode>),
    Speak(Option<Language>),
    Pause(BotId, bool),
    SteerMission(MissionId, bool),
    Quit,
}

impl Goal {
    /// The group in which it stands.
    fn group(&self) -> Group {
        match self {
            Self::Home(_) | Self::Go(Page::Profile(_)) => Group::Bots,
            Self::Session(_)
            | Self::Mission(_)
            | Self::Page(..)
            | Self::Item(_)
            | Self::Automation(_) => Group::Work,
            Self::Chain(_) => Group::Said,
            Self::Go(_) => Group::Places,
            Self::Setting(_) => Group::Settings,
            Self::Tell(..)
            | Self::NewItem(_)
            | Self::NewSession
            | Self::NewAutomation
            | Self::Do(_) => Group::Commands,
        }
    }

    /// The keys that lead there without the palette.
    fn shortcut(&self) -> Option<Shortcut> {
        match self {
            Self::Go(Page::Settings) => Some(Shortcut::Settings),
            Self::Do(Deed::ToggleSide) => Some(Shortcut::SidePanel),
            Self::Do(Deed::Divide) => Some(Shortcut::DivideRight),
            Self::Do(Deed::ClosePane) => Some(Shortcut::ClosePane),
            Self::Do(Deed::Fill) => Some(Shortcut::FillArea),
            Self::Do(Deed::Quit) => Some(Shortcut::Quit),
            _ => None,
        }
    }
}

/// What stands together under one heading.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Group {
    NeedsYou,
    Bots,
    Work,
    Said,
    Places,
    Commands,
    Settings,
}

impl Language {
    fn heading_of(self, group: Group) -> &'static str {
        match group {
            Group::NeedsYou => self.waits_for_you(),
            Group::Bots => self.bots(),
            Group::Work => self.items_and_sessions(),
            Group::Said => self.what_was_said(),
            Group::Places => self.go_to(),
            Group::Commands => self.commands(),
            Group::Settings => self.page(Page::Settings),
        }
    }
}

/// A goal as it is found and shown.
struct Entry {
    goal: Goal,
    name: SharedString,
    /// Tells it apart from others of the same name.
    about: SharedString,
    /// Words that lead to it without being shown, in both languages, because people type what
    /// comes to mind.
    also: &'static str,
    /// Who said it, and when, if it is something that was said.
    said: Option<(Speaker, Timestamp)>,
}

impl Entry {
    fn new(goal: Goal, name: impl Into<SharedString>, about: impl Into<SharedString>) -> Self {
        Self {
            goal,
            name: name.into(),
            about: about.into(),
            also: "",
            said: None,
        }
    }

    fn also(self, also: &'static str) -> Self {
        Self { also, ..self }
    }
}

/// Who has said something.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Speaker {
    User,
    Agent(Party),
}

/// Opens the palette over the window, ready to type.
pub fn open(desk: &Entity<Desk>, window: &mut Window, cx: &mut App) {
    let state = cx.new(|cx| CommandState::new(window, cx));
    let desk = desk.clone();
    let first = Cell::new(true);
    // The list opens under the mouse, which picks nothing before it is used.
    let resting = Rc::new(Cell::new(Some(window.mouse_position())));
    window.open_dialog(cx, move |dialog, window, cx| {
        if first.replace(false) {
            state.update(cx, |state, cx| state.focus(window, cx));
        }
        let query = state.read(cx).query(cx);
        let l = cx.language();
        let mut goals: Vec<Vec<_>> = Vec::new();
        let groups = entries(&query, &desk, cx)
            .into_iter()
            .map(|(group, entries)| {
                goals.push(entries.iter().map(|entry| entry.goal.clone()).collect());
                let items = entries
                    .into_iter()
                    .map(|it| item(it, group, &query, &desk, l));
                CommandGroup::new().label(l.heading_of(group)).items(items)
            });
        let palette = groups
            .enumerate()
            .fold(Palette::new(&state), |palette, (nth, group)| match nth {
                0 => palette.group(group),
                _ => palette.separator().group(group),
            });
        let desk = desk.clone();
        let palette = palette
            .large()
            .filterable(false)
            .bordered(false)
            .rounded(radius::PANE)
            .max_h(pt(400.))
            .placeholder(l.search_or_tell())
            .aria_label(l.search_or_tell())
            .footer(move |_, _, cx| {
                let p = cx.palette();
                div()
                    .h_flex()
                    .w_full()
                    .px(pt(14.))
                    .py(pt(7.))
                    .bg(p.card)
                    .border_t_1()
                    .border_color(p.line)
                    .label()
                    .text_color(p.faint)
                    .child(spoken(l.palette_keys()))
            })
            .on_query(|_, window, _| window.refresh())
            .on_select({
                let (state, resting) = (state.clone(), resting.clone());
                move |_, window, cx| {
                    let rests = resting.get() == Some(window.mouse_position());
                    if rests && !window.last_input_was_keyboard() {
                        state.update(cx, |state, cx| {
                            state.set_selected_index(Some(IndexPath::default()), window, cx);
                        });
                    }
                }
            })
            .on_confirm(move |index, window, cx| {
                window.close_dialog(cx);
                let goal = goals
                    .get(index.section)
                    .and_then(|group| group.get(index.row));
                if let Some(goal) = goal {
                    pursue(goal.clone(), &desk, window, cx);
                }
            })
            .empty(move |_, _, cx| {
                div()
                    .p(pt(20.))
                    .text_center()
                    .list()
                    .text_color(cx.palette().faint)
                    .child(l.nothing_by_this_name())
            });
        // The list keeps the wheel to itself, so this listens before it does.
        let resting = resting.clone();
        let wheel = canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                window.on_mouse_event(move |_: &ScrollEvent, _, _, _| resting.set(None));
            },
        )
        .absolute();
        dialog
            .close_button(false)
            .margin_top(window.viewport_size().height * 0.12)
            .w(cx.pixels(pt(622.)))
            .p_0()
            .child(wheel)
            .child(palette)
    });
}

pub fn pursue(goal: Goal, desk: &Entity<Desk>, window: &mut Window, cx: &mut App) {
    match goal {
        Goal::Go(page) => desk.update(cx, |desk, cx| desk.go(page, cx)),
        Goal::Home(bot) => desk.update(cx, |desk, cx| desk.pick(bot, false, cx)),
        Goal::Setting(spot) => desk.update(cx, |desk, cx| desk.open_settings(spot, cx)),
        Goal::Session(session) => desk.update(cx, |desk, cx| desk.open(session, cx)),
        Goal::Mission(mission) => desk.update(cx, |desk, cx| desk.open(mission, cx)),
        Goal::Page(session, page) => {
            desk.update(cx, |desk, cx| desk.open_page(session, page, cx));
        }
        Goal::Item(item) => desk.update(cx, |desk, cx| desk.open_item(item, cx)),
        Goal::Automation(id) => desk.update(cx, |desk, cx| desk.open_automation(id, cx)),
        Goal::Chain(id) => desk.update(cx, |desk, cx| desk.open_chain(id, cx)),
        Goal::NewAutomation => desk.update(cx, |desk, cx| desk.begin_automation(None, cx)),
        Goal::Tell(bot, text) => {
            desk.update(cx, |desk, cx| desk.tell(bot, text.into(), cx).detach());
        }
        Goal::NewItem(bot) => new_item::open(Space::without_project(bot), desk, window, cx),
        Goal::NewSession => new_session::open(desk, window, cx),
        Goal::Do(deed) => desk.update(cx, |desk, cx| match deed {
            Deed::ToggleSide => desk.toggle_side(cx),
            Deed::Panel(panel) => desk.open_side(panel, cx),
            Deed::Divide => {
                let pane = desk.panes().active();
                desk.divide(pane, [Edge::Right, Edge::Bottom], cx);
            }
            Deed::ClosePane => {
                desk.arrange(|panes, _| panes.close(panes.active()), cx);
            }
            Deed::Fill => {
                desk.arrange(|panes, _| panes.toggle_filled(), cx);
            }
            Deed::SwitchMode(mode) => {
                if let Some(session) = desk.current().map(|session| session.id) {
                    desk.switch_mode(session, mode, cx);
                }
            }
            Deed::Appearance(mode) => desk.set_appearance(mode, cx),
            Deed::Speak(language) => desk.set_language(language, cx),
            Deed::Pause(bot, paused) => desk.send(BotCommand::Pause { bot, paused }, cx),
            Deed::SteerMission(id, pause) => {
                let command = match pause {
                    true => MissionCommand::Stop(id),
                    false => MissionCommand::Continue(id),
                };
                desk.send(command, cx);
            }
            Deed::Quit => window.dispatch_action(Box::new(Quit), cx),
        }),
    }
}

/// What there is to choose from, best first. Without a query, what needs the user comes first.
fn entries(query: &str, desk: &Entity<Desk>, cx: &App) -> Vec<(Group, Vec<Entry>)> {
    let l = cx.language();
    let state = desk.read(cx);
    let workbench = state.workbench();
    let query = query.trim();
    if query.is_empty() {
        let needs = workbench.overview(None, Timestamp::now()).needs_you;
        let needs: Vec<_> = needs
            .iter()
            .map(|need| match need {
                Need::Decision { item, .. } => l.item_entry(item, workbench),
                Need::Changes {
                    worker: session, ..
                }
                | Need::Session(session) => l.session_entry(session, workbench),
                Need::Automation { automation, .. } => l.automation_entry(automation, workbench),
                Need::Chain { chain, .. } => Entry::new(
                    need.matter().into(),
                    l.at_limit(),
                    l.bots_in(chain.id, workbench),
                ),
                Need::Mission { mission, .. } => Entry::new(
                    need.matter().into(),
                    l.mission_needs_you(mission, workbench),
                    l.party(Party::Bot(mission.space), workbench),
                ),
                Need::Proposal(proposal) => Entry::new(
                    need.matter().into(),
                    l.proposal(proposal, workbench),
                    l.party(Party::Bot(proposal.space), workbench),
                ),
                Need::Unconfirmed { to, messages } => {
                    let question = l.did_it_arrive(messages.len(), &l.party(*to, workbench));
                    Entry::new(need.matter().into(), question, l.page(Page::Messages))
                }
                Need::CutOff(workers) => {
                    let name = l.cut_off(workers.len(), &workers[0].title);
                    Entry::new(need.matter().into(), name, "")
                }
                Need::Page { session, request } => Entry::new(
                    need.matter().into(),
                    l.wish(&request.wish),
                    l.session(session, workbench),
                ),
            })
            .collect();
        let others = l.bot_entries(workbench).chain(l.place_entries());
        let others = grouped(others.chain(l.deed_entries(state)));
        let needs = (!needs.is_empty()).then_some((Group::NeedsYou, needs));
        return needs.into_iter().chain(others).collect();
    }

    let mut entries: Vec<_> = l
        .bot_entries(workbench)
        .chain(l.more_about_bots(workbench))
        .chain(l.place_entries())
        .chain(
            workbench
                .items
                .iter()
                .map(|item| l.item_entry(item, workbench)),
        )
        .chain(
            workbench
                .missions
                .iter()
                .map(|mission| l.mission_entry(mission, workbench)),
        )
        .chain(
            workbench
                .sessions
                .iter()
                .map(|session| l.session_entry(session, workbench)),
        )
        .chain(
            workbench
                .automations
                .iter()
                .map(|automation| l.automation_entry(automation, workbench)),
        )
        .chain(
            workbench
                .conversations()
                .iter()
                .filter_map(|conversation| l.said_entry(query, conversation, workbench)),
        )
        .chain(workbench.projects.iter().map(|project| {
            let path = project.path.display().to_string();
            Entry::new(Goal::Go(Page::Projects), project.name.clone(), path)
                .also(l.to_find_a_project())
        }))
        .chain(l.deed_entries(state))
        .chain(settings(state, l, cx))
        .filter_map(|entry| {
            let about = format!("{} {}", entry.about, entry.also);
            Some((fit(query, &entry.name, &about)?, entry))
        })
        .collect();
    // Of two that fit alike, the one with less besides what was typed is meant. Settings are
    // changed more seldom than anything else is done.
    entries.sort_by_key(|(fit, entry)| {
        let is_setting = matches!(entry.goal, Goal::Setting(_));
        (Reverse(*fit), is_setting, entry.name.chars().count())
    });
    entries.truncate(SHOWN);

    let mut entries: Vec<_> = entries.into_iter().map(|(_, entry)| entry).collect();
    match addressed(query, state.bots_to_tell(), l) {
        // Whoever begins with the name of a bot speaks to it.
        Some((bot, text)) => entries.insert(0, l.tell_entry(bot, text)),
        None => entries.extend(workbench.bots.iter().map(|bot| l.tell_entry(bot, query))),
    }
    grouped(entries)
}

/// The group of the first entry comes first, so that the best one stays at the top.
fn grouped(entries: impl IntoIterator<Item = Entry>) -> Vec<(Group, Vec<Entry>)> {
    let mut groups: Vec<(Group, Vec<Entry>)> = Vec::new();
    for entry in entries {
        let group = entry.goal.group();
        match groups.iter_mut().find(|(it, _)| *it == group) {
            Some((_, entries)) => entries.push(entry),
            None => groups.push((group, vec![entry])),
        }
    }
    groups
}

/// Whatever can be set, each leading to its place in the settings.
fn settings(desk: &Desk, l: Language, cx: &App) -> impl Iterator<Item = Entry> {
    let models = desk.setting(Settings::NAME).map(Settings::deserialize);
    let models = models.and_then(Result::ok).unwrap_or_default();
    let teams = desk.part(TeamSettings::NAME);
    let own: MissionSettings = desk.part(MissionSettings::NAME);
    let agents = desk.agents().read(cx);
    places::all(&models, agents.profiles(), &teams, &own.duties, l)
        .into_iter()
        .map(|it| Entry::new(Goal::Setting(it.spot), it.name, it.about).also(it.also))
}

/// The bot whose name the query begins with, and what follows the name.
fn addressed<'a, 'q>(
    query: &'q str,
    mut bots: impl Iterator<Item = &'a mia_domain::Bot>,
    l: Language,
) -> Option<(&'a mia_domain::Bot, &'q str)> {
    let query = query.strip_prefix('@').unwrap_or(query);
    bots.find_map(|bot| {
        let name = l.bot(bot);
        let end = query
            .char_indices()
            .nth(name.chars().count())
            .map(|(end, _)| end)?;
        let (begin, rest) = query.split_at(end);
        let text = rest.trim_start_matches([' ', ',', ':', '，', '：', '、']);
        let named = begin.to_lowercase() == name.to_lowercase();
        (named && text.len() < rest.len() && !text.is_empty()).then_some((bot, text))
    })
}

impl Language {
    fn bot_entries(self, workbench: &Workbench) -> impl Iterator<Item = Entry> {
        let bots = workbench.bots.iter();
        bots.map(move |bot| {
            let name = Called::bot(bot, self).spoken();
            Entry::new(Goal::Home(bot.id), name, bot.job.clone())
        })
    }

    fn more_about_bots(self, workbench: &Workbench) -> impl Iterator<Item = Entry> {
        workbench.bots.iter().flat_map(move |bot| {
            let name = self.bot(bot);
            let about = self.what_a_profile_holds();
            let profile = Entry::new(
                Goal::Go(Page::Profile(bot.id)),
                self.profile_of(&name),
                about,
            )
            .also(self.to_find_a_profile());
            let item = Entry::new(Goal::NewItem(bot.id), self.new_item_for(&name), "")
                .also(self.to_find_a_new_item());
            [profile, item]
        })
    }

    fn item_entry(self, item: &mia_domain::Item, workbench: &Workbench) -> Entry {
        let number = format!("#{}", item.number);
        let owner = workbench.bot(item.owner.bot).map(|bot| self.bot(bot));
        let about = joined([number].into_iter().chain(owner));
        Entry::new(Goal::Item(item.id), item.title.clone(), about)
    }

    fn mission_entry(self, mission: &mia_domain::Mission, workbench: &Workbench) -> Entry {
        let about = self.about_mission(mission, workbench);
        Entry::new(
            Goal::Mission(mission.id),
            self.mission(mission, workbench),
            joined([self.a_mission(), &about]),
        )
    }

    fn session_entry(self, session: &mia_domain::Session, workbench: &Workbench) -> Entry {
        let bot = session.bot().and_then(|bot| workbench.bot(bot));
        let about = [
            bot.map(|bot| self.bot(bot)),
            workbench.project_name(session.project),
        ];
        let about = joined(about.into_iter().flatten());
        let name = Called::session(session, workbench, self).spoken();
        Entry::new(Goal::Session(session.id), name, about).also(self.to_find_a_session())
    }

    fn automation_entry(self, automation: &Automation, workbench: &Workbench) -> Entry {
        let bot = workbench.bot(automation.space.bot);
        let bot = bot.map(|bot| self.bot(bot)).unwrap_or_default();
        let name = automation.plan.name.clone();
        Entry::new(Goal::Automation(automation.id), name, bot).also(self.to_find_an_automation())
    }

    /// The last thing said in a conversation that has the words of the query in it.
    fn said_entry(
        self,
        query: &str,
        conversation: &Conversation,
        workbench: &Workbench,
    ) -> Option<Entry> {
        let mut said = conversation.said.iter().rev();
        let (said, about) = said.find_map(|said| {
            let text = match said {
                Said::Word(word) => &word.words.text,
                Said::Message(message) => &message.text,
            };
            Some((said, around(query, text)?))
        })?;
        let (speaker, name) = match said {
            Said::Word(_) => (Speaker::User, self.you().to_owned()),
            Said::Message(it) => (Speaker::Agent(it.from), self.party(it.from, workbench)),
        };
        Some(Entry {
            said: Some((speaker, said.at())),
            ..Entry::new(Goal::Chain(conversation.chain.id), name, about)
        })
    }

    fn place_entries(self) -> impl Iterator<Item = Entry> {
        let page =
            move |page: Page, also| Entry::new(Goal::Go(page), self.page(page), "").also(also);
        [
            page(Page::Inbox, self.to_find_the_inbox()),
            page(Page::Overview, self.to_find_the_overview()),
            page(Page::Messages, self.to_find_messages()),
            page(Page::Automations, self.to_find_automations()),
            page(Page::NewBot, self.to_find_a_new_bot()),
            page(Page::Projects, self.to_find_projects()),
            page(Page::Settings, self.to_find_the_settings()),
            Entry::new(Goal::NewSession, self.new_session(), "").also(self.to_find_a_new_session()),
            Entry::new(Goal::NewAutomation, self.new_automation(), "")
                .also(self.to_find_a_new_automation()),
        ]
        .into_iter()
    }

    fn deed_entries(self, desk: &Desk) -> Vec<Entry> {
        let deed = |deed, name: SharedString, also| Entry::new(Goal::Do(deed), name, "").also(also);
        let mut deeds = Vec::new();
        if let Some(bot) = desk.bot() {
            let name = self.bot(bot);
            let name = match bot.paused {
                false => self.pause_named(&name),
                true => self.let_named_go_on(&name),
            };
            let also = self.to_find_a_pause();
            deeds.push(deed(Deed::Pause(bot.id, !bot.paused), name.into(), also));
        }
        if let Some(session) = desk.current() {
            let other = session.mode.other();
            let name = self.switch_to(self.mode(other));
            let also = self.to_find_the_mode();
            deeds.push(deed(Deed::SwitchMode(other), name.into(), also));
        }
        let offered_panels = desk.offered_panels();
        if !offered_panels.is_empty() {
            deeds.push(deed(
                Deed::ToggleSide,
                self.show_or_hide_side_panel().into(),
                self.to_find_the_side_panel(),
            ));
            deeds.extend(offered_panels.iter().map(|&panel| {
                let also = self.to_find_a_panel();
                deed(Deed::Panel(panel), self.panel(panel).into(), also)
            }));
        }
        let open_mission = match desk.shown() {
            Some(super::pane::Content::Mission { mission }) => desk.workbench().mission(mission),
            Some(super::pane::Content::Session(session)) => desk.workbench().mission_of(session),
            _ => None,
        };
        if let Some(mission) = open_mission.filter(|it| !it.is_over()) {
            let pause = mission.is_at_work();
            let label = match pause {
                true => self.pause_the_mission(),
                false => self.let_the_mission_go_on(),
            };
            let also = self.to_find_steering_a_mission();
            deeds.push(deed(
                Deed::SteerMission(mission.id, pause),
                label.into(),
                also,
            ));
        }
        deeds.push(deed(
            Deed::Divide,
            self.divide_the_pane().into(),
            self.to_find_dividing(),
        ));
        if !desk.panes().is_alone() {
            let fill = match desk.panes().is_filled() {
                true => self.put_pane_back(),
                false => self.let_pane_fill_the_area(),
            };
            deeds.push(deed(
                Deed::Fill,
                fill.into(),
                self.to_find_filling_the_area(),
            ));
            deeds.push(deed(
                Deed::ClosePane,
                self.close_pane().into(),
                self.to_find_closing_a_pane(),
            ));
        }
        for (mode, name) in [
            (Some(ThemeMode::Light), self.light_theme()),
            (Some(ThemeMode::Dark), self.dark_theme()),
            (None, self.theme_like_the_system()),
        ] {
            deeds.push(deed(
                Deed::Appearance(mode),
                name.into(),
                self.to_find_a_theme(),
            ));
        }
        let languages = Language::all().map(|it| (Some(it), it.language_name()));
        let system = (None, self.language_as_the_system());
        for (language, name) in languages.chain([system]) {
            deeds.push(deed(
                Deed::Speak(language),
                name.into(),
                self.to_find_a_language(),
            ));
        }
        deeds.push(deed(
            Deed::Quit,
            self.quit_mia().into(),
            self.to_find_quitting(),
        ));
        deeds
    }

    fn tell_entry(self, bot: &mia_domain::Bot, text: &str) -> Entry {
        let name = self.bot(bot);
        Entry::new(
            Goal::Tell(bot.id, text.into()),
            self.tell_named(&name, text),
            "",
        )
    }
}

/// The line of the text in which all words of the query stand. A long one begins shortly before
/// them, so that they are seen.
fn around(query: &str, text: &str) -> Option<String> {
    const BEFORE: usize = 24;

    let words = query.split_whitespace();
    let has_all = |line: &&str| words.clone().all(|word| !found(word, line).is_empty());
    let line = text.lines().find(has_all)?.trim();
    let begin = found(query, line).first()?.start;
    let before = line[..begin].char_indices().rev();
    Some(match before.map(|(at, _)| at).nth(BEFORE) {
        Some(at) => format!("…{}", &line[at..]),
        None => line.to_owned(),
    })
}

/// 35 high: the picture, the name, what tells it apart, and at the end when it was said, how it is
/// getting on, or the keys that do the same.
fn item(entry: Entry, group: Group, query: &str, desk: &Entity<Desk>, l: Language) -> CommandItem {
    let desk = desk.clone();
    let more = match entry.about.is_empty() {
        true => l.heading_of(group),
        false => &*entry.about,
    };
    let label = format!("{}, {more}", entry.name);
    let [in_name, in_about] = [&entry.name, &entry.about].map(|text| found(query, text));
    CommandItem::new().label(label).child(move |_, cx| {
        let p = cx.palette();
        let state = desk.read(cx);
        let now = Timestamp::now();
        let time = entry.said.map(|(_, at)| l.elapsed(now.duration_since(at)));
        let keys = entry.goal.shortcut().map(|shortcut| state.keys(shortcut));
        let keys = keys.and_then(|keys| keys.first().map(ToString::to_string));
        let sign_of = sign_of(&entry.goal, state.workbench());
        div()
            .h_flex()
            .w_full()
            .min_w_0()
            .h(pt(23.))
            .gap(pt(10.))
            .child(picture(&entry, state, cx))
            .child(
                div()
                    .flex_none()
                    .max_w(relative(0.7))
                    .truncate()
                    .list()
                    .font_weight(STRONG)
                    .child(marked(&entry.name, &in_name, cx)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .list()
                    .text_color(p.faint)
                    .child(marked(&entry.about, &in_about, cx)),
            )
            .children(time.or(keys).map(|end| {
                div()
                    .flex_none()
                    .label()
                    .tabular()
                    .text_color(p.faint)
                    .child(end)
            }))
            .children(sign_of.map(|it| sign(it, pt(14.), cx)))
    })
}

/// A text with those parts of it in colour that the user has typed.
fn marked(text: &SharedString, parts: &[Range<usize>], cx: &App) -> StyledText {
    let style = HighlightStyle {
        color: Some(cx.palette().blue.text.into()),
        ..HighlightStyle::default()
    };
    let parts = parts.iter().map(|part| (part.clone(), style));
    StyledText::new(text.clone()).with_highlights(parts)
}

/// How the bot or the session that an entry leads to is getting on.
fn sign_of(goal: &Goal, workbench: &Workbench) -> Option<Sign> {
    let now = Timestamp::now();
    let presence = match goal {
        Goal::Home(id) => workbench.presence(workbench.bot(*id)?, now),
        Goal::Session(id) => Presence::of(&workbench.session(*id)?.state, now),
        _ => return None,
    };
    Sign::of(presence)
}

fn picture(entry: &Entry, desk: &Desk, cx: &App) -> AnyElement {
    let workbench = desk.workbench();
    if let Some((speaker, _)) = entry.said {
        let bot = match speaker {
            Speaker::User => {
                let user = desk.user();
                let name = user.name.unwrap_or_else(|| cx.language().you().into());
                return user_picture(&name, user.picture, PICTURE, cx).into_any_element();
            }
            Speaker::Agent(Party::Bot(space)) => Some(space.bot),
            Speaker::Agent(Party::Worker(id)) => workbench.session(id).and_then(|it| it.bot()),
        };
        return owner(bot.and_then(|bot| workbench.bot(bot))).into_any_element();
    }
    let center = || div().flex().flex_none().items_center().justify_center();
    let icon = match &entry.goal {
        Goal::Home(id) | Goal::Tell(id, _) => {
            let bot = desk.bots_to_tell().find(|bot| bot.id == *id);
            return owner(bot).into_any_element();
        }
        Goal::Session(id) => {
            return match workbench.session(*id) {
                Some(session) => entries::picture(session, workbench, PICTURE, cx),
                None => Empty.into_any_element(),
            };
        }
        Goal::Page(..) => Icon::Browser,
        Goal::Mission(_) => Icon::Team,
        Goal::Item(id) => {
            let item = workbench.item(*id);
            let state = item.map(|item| sign(item.state(), pt(14.), cx));
            return center().size(PICTURE).children(state).into_any_element();
        }
        Goal::Chain(_) => Icon::Messages,
        Goal::NewItem(_) => Icon::Add,
        Goal::NewSession => Icon::NewSession,
        Goal::Automation(_) | Goal::NewAutomation => Icon::Automations,
        Goal::Go(page) => match page {
            Page::Inbox => Icon::Inbox,
            Page::NewBot => Icon::Add,
            Page::Overview => Icon::Overview,
            Page::Messages => Icon::Messages,
            Page::Automations => Icon::Automations,
            Page::Projects => Icon::Projects,
            Page::Settings => Icon::Settings,
            Page::Profile(_) => Icon::Profile,
        },
        Goal::Setting(_) => Icon::Settings,
        Goal::Do(deed) => match deed {
            Deed::ToggleSide | Deed::Panel(_) => Icon::SidePane,
            Deed::Divide => Icon::SplitRight,
            Deed::ClosePane => Icon::Close,
            Deed::Fill => Icon::Enlarge,
            Deed::SwitchMode(_) => Icon::Terminal,
            Deed::Appearance(_) => Icon::Appearance,
            Deed::Speak(_) => Icon::Language,
            Deed::Pause(_, true) | Deed::SteerMission(_, true) => Icon::Pause,
            Deed::Pause(_, false) | Deed::SteerMission(_, false) => Icon::Play,
            Deed::Quit => Icon::Quit,
        },
    };
    center()
        .size(PICTURE)
        .child(icon.regular().text_color(cx.palette().soft))
        .into_any_element()
}
