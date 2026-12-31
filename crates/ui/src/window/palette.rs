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
    Automation, AutomationId, BotCommand, BotId, ChainId, Conversation, EnvironmentTarget, ItemId,
    Matter, MissionCommand, MissionId, MissionSettings, Mode, Need, PageId, Party, Presence,
    ProjectId, Said, SessionId, Space, TemplateSettings, Workbench,
};

use super::{
    Quit,
    desk::{Desk, Page, Panel, Spot},
    entries::{self, PICTURE, owner},
    keys::{Chord, Shortcut, place_chord},
    pane::Content,
    panes::Edge,
    search::{fit, found},
    words::joined,
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Called, Icon, Language, Measures as _, STRONG, Sign,
    TextSize as _, Zoom, pt, radius, sign, spoken, user_picture,
    views::{connect, new_item, settings::places},
};

/// More than anyone reads through; typing another letter is quicker.
const SHOWN: usize = 50;

/// Something the palette or a notice leads to.
#[derive(Clone, Debug, PartialEq)]
pub enum Goal {
    Go(Page),
    /// The unified Room of a project (or Projects page if untrusted).
    Project(ProjectId),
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
    NewBotSession(BotId),
    NewSession,
    NewAutomation,
    SwitchEnvironment(EnvironmentTarget),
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
    ToggleColumn,
    ToggleSide,
    Panel(Panel),
    Divide,
    DivideDown,
    ClosePane,
    Fill,
    Larger,
    Smaller,
    UsualSize,
    SwitchMode(Mode),
    Appearance(Option<ThemeMode>),
    Speak(Option<Language>),
    Pause(BotId, bool),
    PauseAll(bool),
    ShowInstructions,
    SteerMission(MissionId, bool),
    ConnectEnvironment,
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
            Self::Go(_) | Self::Project(_) => Group::Places,
            Self::Setting(_) => Group::Settings,
            Self::Tell(..)
            | Self::NewItem(_)
            | Self::NewBotSession(_)
            | Self::NewSession
            | Self::NewAutomation
            | Self::SwitchEnvironment(_)
            | Self::Do(_) => Group::Commands,
        }
    }

    /// The keys that lead there without the palette.
    fn shortcut(&self) -> Option<Shortcut> {
        match self {
            Self::Go(Page::Settings) => Some(Shortcut::Settings),
            Self::Go(Page::Start) => Some(Shortcut::NewSession),
            Self::Do(Deed::ToggleColumn) => Some(Shortcut::SideColumn),
            Self::Do(Deed::ToggleSide) => Some(Shortcut::SidePanel),
            Self::Do(Deed::Divide) => Some(Shortcut::DivideRight),
            Self::Do(Deed::DivideDown) => Some(Shortcut::DivideDown),
            Self::Do(Deed::ClosePane) => Some(Shortcut::ClosePane),
            Self::Do(Deed::Fill) => Some(Shortcut::FillArea),
            Self::Do(Deed::Larger) => Some(Shortcut::Larger),
            Self::Do(Deed::Smaller) => Some(Shortcut::Smaller),
            Self::Do(Deed::UsualSize) => Some(Shortcut::UsualSize),
            Self::Do(Deed::Quit) => Some(Shortcut::Quit),
            _ => None,
        }
    }

    /// The keys for one of the numbered places (`Ctrl 1` for what waits, `Ctrl 2..9` for projects).
    fn place_keys(&self, workbench: &Workbench) -> Option<Chord> {
        match self {
            Self::Go(Page::Inbox) => place_chord(0),
            Self::Project(project) => {
                let nth = workbench.projects.iter().position(|it| it.id == *project)?;
                place_chord(nth + 1)
            }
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
        let (found_groups, auto_select) = entries(&query, &desk, cx);
        let mut goals: Vec<Vec<_>> = Vec::new();
        let groups = found_groups.into_iter().map(|(group, entries)| {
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
        let goals = Rc::new(goals);
        let desk_confirm = desk.clone();
        let goals_confirm = goals.clone();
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
            .on_query({
                let (state, desk) = (state.clone(), desk.clone());
                move |query, window, cx| {
                    let (_, auto_select) = entries(query, &desk, cx);
                    if !auto_select {
                        state.update(cx, |state, cx| {
                            state.set_selected_index(None, window, cx);
                        });
                    } else if state.read(cx).selected_index().is_none() {
                        let state = state.clone();
                        window.defer(cx, move |window, cx| {
                            state.update(cx, |state, cx| {
                                if state.selected_index().is_none() {
                                    state.set_selected_index(
                                        Some(IndexPath::default()),
                                        window,
                                        cx,
                                    );
                                }
                            });
                        });
                    }
                    window.refresh();
                }
            })
            .on_select({
                let (state, resting) = (state.clone(), resting.clone());
                move |_, window, cx| {
                    let rests = resting.get() == Some(window.mouse_position());
                    if rests && !window.last_input_was_keyboard() {
                        let pick = auto_select.then(IndexPath::default);
                        state.update(cx, |state, cx| {
                            state.set_selected_index(pick, window, cx);
                        });
                    }
                }
            })
            .on_confirm(move |index, window, cx| {
                window.close_dialog(cx);
                let goal = goals_confirm
                    .get(index.section)
                    .and_then(|group| group.get(index.row));
                if let Some(goal) = goal {
                    pursue_with(goal.clone(), false, &desk_confirm, window, cx);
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
        let beside_state = state.clone();
        let beside_goals = goals.clone();
        let beside_desk = desk.clone();
        let palette = div()
            .w_full()
            .capture_key_down(move |event, window, cx| {
                let mods = event.keystroke.modifiers;
                if (mods.control || mods.platform) && event.keystroke.key == "enter" {
                    let selected = beside_state.read(cx).selected_index();
                    let goal = selected.and_then(|index| {
                        beside_goals
                            .get(index.section)
                            .and_then(|group| group.get(index.row))
                            .cloned()
                    });
                    if let Some(goal) = goal {
                        cx.stop_propagation();
                        window.close_dialog(cx);
                        pursue_with(goal, true, &beside_desk, window, cx);
                    }
                }
            })
            .child(palette);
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
    pursue_with(goal, false, desk, window, cx);
}

fn pursue_with(goal: Goal, beside: bool, desk: &Entity<Desk>, window: &mut Window, cx: &mut App) {
    match goal {
        Goal::Go(page) => desk.update(cx, |desk, cx| desk.go(page, cx)),
        Goal::Project(project) => {
            desk.update(cx, |desk, cx| desk.pick_project(project, beside, cx));
        }
        Goal::Home(bot) => desk.update(cx, |desk, cx| desk.pick(bot, beside, cx)),
        Goal::Setting(spot) => desk.update(cx, |desk, cx| desk.open_settings(spot, cx)),
        Goal::Session(session) => desk.update(cx, |desk, cx| match beside {
            true => desk.open_beside(session, cx),
            false => desk.open(session, cx),
        }),
        Goal::Mission(mission) => desk.update(cx, |desk, cx| match beside {
            true => desk.open_beside(mission, cx),
            false => desk.open(mission, cx),
        }),
        Goal::Page(session, page) => desk.update(cx, |desk, cx| match beside {
            true => desk.open_beside(Content::Page(session, page), cx),
            false => desk.open_page(session, page, cx),
        }),
        Goal::Item(item) => desk.update(cx, |desk, cx| match beside {
            true => desk.open_item_beside(item, cx),
            false => desk.open_item(item, cx),
        }),
        Goal::Automation(id) => desk.update(cx, |desk, cx| desk.open_automation(id, cx)),
        Goal::Chain(id) => desk.update(cx, |desk, cx| desk.open_chain(id, cx)),
        Goal::NewAutomation => desk.update(cx, |desk, cx| desk.begin_automation(None, cx)),
        Goal::Tell(bot, text) => {
            desk.update(cx, |desk, cx| desk.tell(bot, text.into(), cx).detach());
        }
        Goal::NewItem(bot) => new_item::open(Space::without_project(bot), desk, window, cx),
        Goal::NewBotSession(bot) => desk.update(cx, |desk, cx| {
            let active_project = match desk.shown() {
                Some(Content::Room { project }) => Some(project),
                Some(Content::Mission { mission }) => desk
                    .workbench()
                    .mission(mission)
                    .and_then(|m| m.space.project),
                Some(Content::Session(_) | Content::Page(..)) => {
                    desk.current().and_then(|s| s.project)
                }
                None => None,
            };
            let space = active_project
                .map(|project| Space::in_project(bot, project))
                .filter(|space| desk.workbench().has_space(*space))
                .or_else(|| {
                    desk.workbench()
                        .spaces_of(bot)
                        .find(|space| space.project.is_some())
                })
                .unwrap_or_else(|| Space::without_project(bot));
            desk.start_bot_session(space, beside, cx);
        }),
        Goal::NewSession => desk.update(cx, |desk, cx| desk.go(Page::Start, cx)),
        Goal::SwitchEnvironment(target) => {
            let host = desk.read(cx).host().clone();
            host.switch_environment(target, cx).detach();
        }
        Goal::Do(Deed::ConnectEnvironment) => connect::open(desk, window, cx),
        Goal::Do(Deed::ShowInstructions) => {
            let session = desk.read(cx).current().map(|session| session.id);
            if let Some(session) = session {
                crate::bot::show_instructions(desk, session, window, cx);
            }
        }
        Goal::Do(deed) => desk.update(cx, |desk, cx| match deed {
            Deed::ToggleColumn => desk.toggle_column(cx),
            Deed::ToggleSide => {
                if desk.page().is_some() {
                    desk.show_panes(cx);
                }
                desk.toggle_side(cx);
            }
            Deed::Panel(panel) => {
                if desk.page().is_some() {
                    desk.show_panes(cx);
                }
                desk.open_side(panel, cx);
            }
            Deed::Divide => {
                let pane = desk.panes().active();
                desk.divide(pane, [Edge::Right, Edge::Bottom], cx);
            }
            Deed::DivideDown => {
                let pane = desk.panes().active();
                desk.divide(pane, [Edge::Bottom, Edge::Right], cx);
            }
            Deed::ClosePane => {
                desk.arrange(|panes, _| panes.close(panes.active()), cx);
            }
            Deed::Fill => {
                desk.arrange(|panes, _| panes.toggle_filled(), cx);
            }
            Deed::Larger => desk.set_zoom(desk.zoom().larger(), cx),
            Deed::Smaller => desk.set_zoom(desk.zoom().smaller(), cx),
            Deed::UsualSize => desk.set_zoom(Zoom::default(), cx),
            Deed::SwitchMode(mode) => {
                if let Some(session) = desk.current().map(|session| session.id) {
                    desk.switch_mode(session, mode, cx);
                }
            }
            Deed::Appearance(mode) => desk.set_appearance(mode, cx),
            Deed::Speak(language) => desk.set_language(language, cx),
            Deed::Pause(bot, paused) => desk.send(BotCommand::Pause { bot, paused }, cx),
            Deed::PauseAll(paused) => desk.pause_all(paused, cx),
            Deed::ShowInstructions | Deed::ConnectEnvironment => {}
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

/// What there is to choose from, best first, and whether `Enter` should act on the first item
/// right away. Without a query, what needs the user comes first.
fn entries(query: &str, desk: &Entity<Desk>, cx: &App) -> (Vec<(Group, Vec<Entry>)>, bool) {
    let l = cx.language();
    let state = desk.read(cx);
    let workbench = state.workbench();
    let query = query.trim();
    if query.is_empty() {
        let needs = workbench.overview(None, state.now()).needs_you;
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
        let projects = workbench.projects.iter().map(|project| {
            let path = project.path.display().to_string();
            Entry::new(Goal::Project(project.id), project.name.clone(), path)
                .also(l.to_find_a_project())
        });
        let others = projects
            .chain(l.bot_entries(workbench))
            .chain(l.place_entries());
        let others = grouped(others.chain(l.deed_entries(state)));
        let needs = (!needs.is_empty()).then_some((Group::NeedsYou, needs));
        return (needs.into_iter().chain(others).collect(), true);
    }

    let prefixed = query.starts_with(['@', '>']);
    let search_query = query
        .strip_prefix('>')
        .map(str::trim_start)
        .filter(|rest| !rest.is_empty())
        .unwrap_or(query);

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
                .filter(|session| !session.archived)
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
                .filter_map(|conversation| l.said_entry(search_query, conversation, workbench)),
        )
        .chain(workbench.projects.iter().map(|project| {
            let path = project.path.display().to_string();
            Entry::new(Goal::Project(project.id), project.name.clone(), path)
                .also(l.to_find_a_project())
        }))
        .chain(l.deed_entries(state))
        .chain(settings(state, l, cx))
        .filter_map(|entry| {
            let about = format!("{} {}", entry.about, entry.also);
            Some((fit(search_query, &entry.name, &about)?, entry))
        })
        .collect();
    let has_shortcut_command = entries
        .iter()
        .any(|(_, entry)| entry.goal.shortcut().is_some());
    let has_panel_command = entries
        .iter()
        .any(|(_, entry)| matches!(entry.goal, Goal::Do(Deed::Panel(_))));
    // Of two that fit alike, the one with less besides what was typed is meant. Settings are
    // changed more seldom than anything else is done, and the keys of a command that already
    // fits stand behind the command itself.
    entries.sort_by_key(|(fit, entry)| {
        let is_setting = matches!(entry.goal, Goal::Setting(_));
        let rebinds_matched = has_shortcut_command
            && matches!(entry.goal, Goal::Setting(Spot::Keys))
            && entry.about.as_ref() != l.settings();
        let behind_panel = has_panel_command && is_setting && *fit < 180;
        (
            rebinds_matched,
            behind_panel,
            Reverse(*fit),
            is_setting,
            entry.name.chars().count(),
        )
    });
    entries.truncate(SHOWN);

    let mut entries: Vec<_> = entries.into_iter().map(|(_, entry)| entry).collect();
    let has_matches = !entries.is_empty();
    let explicit_tell = match addressed(query, state.bots_to_tell(), l) {
        // Whoever begins with the name of a bot speaks to it.
        Some((bot, text)) => {
            entries.insert(0, l.tell_entry(bot, text));
            true
        }
        None => {
            let words = query
                .strip_prefix(['@', '>'])
                .map(str::trim_start)
                .filter(|rest| !rest.is_empty())
                .unwrap_or(query);
            entries.extend(workbench.bots.iter().map(|bot| l.tell_entry(bot, words)));
            prefixed
        }
    };
    let auto_select = has_matches || explicit_tell;
    (grouped(entries), auto_select)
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
    let templates: TemplateSettings = desk.part(TemplateSettings::NAME);
    let own: MissionSettings = desk.part(MissionSettings::NAME);
    let agents = desk.agents().read(cx);
    places::all(agents.profiles(), &templates, &own.duties, l)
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
            Entry::new(Goal::Home(bot.id), name, self.job_of(bot))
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
            let new_session = Entry::new(
                Goal::NewBotSession(bot.id),
                self.new_session_with(&name),
                "",
            )
            .also(self.to_find_a_new_session());
            [profile, item, new_session]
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
        let bot_label = bot.map(|bot| match session.role {
            mia_domain::Role::Home(_) if self.home_task_title(session, bot).is_some() => {
                Called::home_bot(bot, session.template.as_deref(), self)
                    .spoken()
                    .to_string()
            }
            _ => self.bot(bot),
        });
        let about = [bot_label, workbench.project_name(session.project)];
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
            page(Page::Projects, self.to_find_projects()),
            page(Page::Settings, self.to_find_the_settings()),
            Entry::new(
                Goal::Setting(Spot::Templates),
                self.bot_templates(),
                self.page(Page::Settings),
            )
            .also(self.to_find_bot_templates()),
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
        if !desk.workbench().bots.is_empty() {
            let are_paused = desk.workbench().bots.iter().all(|bot| bot.paused);
            let label = match are_paused {
                true => self.let_all_bots_go_on(),
                false => self.pause_all_bots(),
            };
            deeds.push(deed(
                Deed::PauseAll(!are_paused),
                label.into(),
                self.to_find_pausing_all(),
            ));
        }
        if let Some(session) = desk.current() {
            let other = session.mode.other();
            let name = self.switch_to(self.mode(other));
            let also = self.to_find_the_mode();
            deeds.push(deed(Deed::SwitchMode(other), name.into(), also));
            deeds.push(deed(
                Deed::ShowInstructions,
                self.show_session_instructions().into(),
                self.to_find_session_instructions(),
            ));
        }
        deeds.push(deed(
            Deed::ToggleColumn,
            self.show_or_hide_side_column().into(),
            self.to_find_the_side_column(),
        ));
        let offered_panels = desk.offered_panels();
        if !offered_panels.is_empty() {
            deeds.push(deed(
                Deed::ToggleSide,
                self.show_or_hide_side_panel().into(),
                self.to_find_the_side_panel(),
            ));
            deeds.extend(offered_panels.iter().map(|&panel| {
                let also = self.panel_words(panel);
                deed(Deed::Panel(panel), self.panel(panel).into(), also)
            }));
        }
        let open_mission = match desk.shown() {
            Some(Content::Mission { mission }) => desk.workbench().mission(mission),
            Some(Content::Session(session)) => desk.workbench().mission_of(session),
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
        deeds.push(deed(
            Deed::DivideDown,
            self.divide_pane_down().into(),
            self.to_find_dividing_down(),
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
        for (zoom, name, also) in [
            (
                Deed::Larger,
                self.make_mia_larger(),
                self.to_find_making_larger(),
            ),
            (
                Deed::Smaller,
                self.make_mia_smaller(),
                self.to_find_making_smaller(),
            ),
            (
                Deed::UsualSize,
                self.usual_size(),
                self.to_find_usual_size(),
            ),
        ] {
            deeds.push(deed(zoom, name.into(), also));
        }
        for (mode, name, also) in [
            (
                Some(ThemeMode::Light),
                self.light_theme(),
                self.to_find_light_theme(),
            ),
            (
                Some(ThemeMode::Dark),
                self.dark_theme(),
                self.to_find_dark_theme(),
            ),
            (
                None,
                self.theme_like_the_system(),
                self.to_find_system_theme(),
            ),
        ] {
            deeds.push(deed(Deed::Appearance(mode), name.into(), also));
        }
        let languages = Language::all().map(|it| (Some(it), it.language_name()));
        let system = (None, self.language_as_the_system());
        for (language, name) in languages.chain([system]) {
            let also = self.language_words(language);
            deeds.push(deed(Deed::Speak(language), name.into(), also));
        }
        deeds.push(deed(
            Deed::ConnectEnvironment,
            self.connect_to_another_computer().into(),
            self.to_find_connecting_environment(),
        ));
        let host = desk.host();
        let envs = host.environments();
        let is_here = host.is_here();
        if !is_here {
            deeds.push(
                Entry::new(
                    Goal::SwitchEnvironment(EnvironmentTarget::Local),
                    self.switch_to_environment(self.this_computer()),
                    self.local_service(),
                )
                .also(self.to_find_environments()),
            );
        }
        let active_remote_id = host.remote_line().map(|line| line.device_id);
        for remote in envs.remotes {
            if !is_here && active_remote_id == Some(remote.device_id) {
                continue;
            }
            deeds.push(
                Entry::new(
                    Goal::SwitchEnvironment(EnvironmentTarget::Remote(remote.device_id)),
                    self.switch_to_environment(&remote.service_name),
                    remote.address,
                )
                .also(self.to_find_environments()),
            );
        }
        deeds.push(deed(
            Deed::Quit,
            self.quit_mia().into(),
            self.to_find_quitting(),
        ));
        deeds
    }

    fn panel_words(self, panel: Panel) -> &'static str {
        match panel {
            Panel::Items => self.to_find_items_panel(),
            Panel::Changes => self.to_find_changes_panel(),
            Panel::Files => self.to_find_files_panel(),
            Panel::Browser => self.to_find_browser_panel(),
            Panel::Brief => self.to_find_brief_panel(),
            Panel::Script => self.to_find_script_panel(),
        }
    }

    fn language_words(self, language: Option<Language>) -> &'static str {
        match language.map(|it| it.tag()) {
            Some("en") => self.to_find_english(),
            Some("zh-Hans") => self.to_find_simplified_chinese(),
            Some("zh-Hant") => self.to_find_traditional_chinese(),
            Some("ja") => self.to_find_japanese(),
            _ => self.to_find_system_language(),
        }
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
        let now = state.now();
        let time = entry.said.map(|(_, at)| l.elapsed(now.duration_since(at)));
        let keys = entry
            .goal
            .shortcut()
            .and_then(|shortcut| state.active_chord(shortcut))
            .or_else(|| entry.goal.place_keys(state.workbench()))
            .map(|keys| keys.to_string());
        let sign_of = sign_of(&entry.goal, state.workbench(), now);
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
                spoken(end)
                    .flex_none()
                    .label()
                    .tabular()
                    .text_color(p.faint)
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
fn sign_of(goal: &Goal, workbench: &Workbench, now: Timestamp) -> Option<Sign> {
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
            Speaker::Agent(Party::Session(id) | Party::Worker(id)) => {
                workbench.session(id).and_then(|it| it.bot())
            }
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
        Goal::Project(_) => Icon::Projects,
        Goal::NewItem(_) => Icon::Add,
        Goal::NewBotSession(_) | Goal::NewSession => Icon::NewSession,
        Goal::Automation(_) | Goal::NewAutomation => Icon::Automations,
        Goal::SwitchEnvironment(EnvironmentTarget::Local) => Icon::Home,
        Goal::SwitchEnvironment(EnvironmentTarget::Remote(_)) => Icon::Provider,
        Goal::Go(page) => match page {
            Page::Inbox => Icon::Inbox,
            Page::Overview => Icon::Overview,
            Page::Messages => Icon::Messages,
            Page::Automations => Icon::Automations,
            Page::Projects => Icon::Projects,
            Page::Settings => Icon::Settings,
            Page::Start => Icon::NewSession,
            Page::Profile(_) => Icon::Profile,
        },
        Goal::Setting(_) => Icon::Settings,
        Goal::Do(deed) => match deed {
            Deed::ToggleColumn => Icon::SideColumn,
            Deed::ToggleSide | Deed::Panel(_) => Icon::SidePane,
            Deed::Divide | Deed::DivideDown => Icon::SplitRight,
            Deed::ClosePane => Icon::Close,
            Deed::Fill | Deed::Larger | Deed::UsualSize => Icon::Enlarge,
            Deed::Smaller => Icon::Shrink,
            Deed::SwitchMode(_) => Icon::Terminal,
            Deed::Appearance(_) => Icon::Appearance,
            Deed::Speak(_) => Icon::Language,
            Deed::Pause(_, true) | Deed::PauseAll(true) | Deed::SteerMission(_, true) => {
                Icon::Pause
            }
            Deed::Pause(_, false) | Deed::PauseAll(false) | Deed::SteerMission(_, false) => {
                Icon::Play
            }
            Deed::ShowInstructions => Icon::Read,
            Deed::ConnectEnvironment => Icon::Provider,
            Deed::Quit => Icon::Quit,
        },
    };
    center()
        .size(PICTURE)
        .child(icon.regular().text_color(cx.palette().soft))
        .into_any_element()
}
