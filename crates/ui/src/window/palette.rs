//! Search and commands in one field: finds anything by name, does what the window can do, and
//! passes a word on to a bot.

use std::{cell::Cell, cmp::Reverse, rc::Rc};

use gpui_kit::{
    component::{
        IndexPath, StyledExt as _, ThemeMode, WindowExt as _,
        command::{Command as Palette, CommandItem, CommandState},
    },
    prelude::*,
    *,
};
use jiff::Timestamp;
use mia_domain::{
    Automation, AutomationId, BotCommand, BotId, ChainId, Conversation, ItemId, Mode, Need, PageId,
    Presence, SessionId, Space, Wish, Workbench,
};
use mia_models::Settings;
use serde::Deserialize as _;

use super::{
    Quit,
    desk::{Desk, Page, Panel, Place, Spot},
    entries::{self, PICTURE, owner},
    panes::Edge,
    search::fit,
    words::joined,
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Icon, Language, Measures as _, Sign, TextSize as _,
    height,
    language::amid,
    pt, radius, sign,
    views::{messages::subject, new_item, new_session, settings::places},
};

/// More than anyone reads through; typing another letter is quicker.
const SHOWN: usize = 50;

pub fn hint(l: Language) -> &'static str {
    l.pick(
        "Search, or tell a bot what to do",
        "搜索，或让某个 bot 做点什么",
    )
}

/// Something the palette or a notice leads to.
#[derive(Clone, Debug, PartialEq)]
pub enum Goal {
    Go(Place),
    Setting(Spot),
    Session(SessionId),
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

impl Goal {
    /// Where the user can do something about a need.
    pub fn of(need: &Need) -> Self {
        match need {
            Need::Decision { item, .. } => Self::Item(item.id),
            Need::Changes {
                worker: session, ..
            }
            | Need::Session(session) => Self::Session(session.id),
            Need::Page { session, request } => match request.wish {
                Wish::Page { page, .. } => Self::Page(session.id, page),
                Wish::Permit(_) => Self::Session(session.id),
            },
            Need::Automation { automation, .. } => Self::Automation(automation.id),
            Need::Chain { chain, .. } => Self::Chain(chain.id),
            Need::Unconfirmed { messages, .. } => Self::Chain(messages[0].chain),
            Need::CutOff(workers) => Self::Session(workers[0].id),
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
    Quit,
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
        let entries = entries(&query, &desk, cx);
        let goals: Vec<_> = entries.iter().map(|entry| entry.goal.clone()).collect();
        let items = entries.into_iter().map(|entry| item(entry, &desk));
        let l = cx.language();
        let desk = desk.clone();
        let palette = Palette::new(&state)
            .items(items)
            .filterable(false)
            .bordered(false)
            .rounded(radius::CONTROL)
            .max_h(pt(360.))
            .placeholder(hint(l))
            .aria_label(hint(l))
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
                if let Some(goal) = goals.get(index.row) {
                    pursue(goal.clone(), &desk, window, cx);
                }
            })
            .empty(move |_, _, cx| {
                div()
                    .p(pt(20.))
                    .text_center()
                    .list()
                    .text_color(cx.palette().faint)
                    .child(l.pick("Nothing goes by that name.", "没有找到。"))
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
            .margin_top(cx.pixels(pt(48.)))
            .w(cx.pixels(pt(500.)))
            .p_0()
            .child(wheel)
            .child(palette)
    });
}

pub fn pursue(goal: Goal, desk: &Entity<Desk>, window: &mut Window, cx: &mut App) {
    match goal {
        Goal::Go(place) => desk.update(cx, |desk, cx| desk.go(place, cx)),
        Goal::Setting(spot) => desk.update(cx, |desk, cx| desk.open_settings(spot, cx)),
        Goal::Session(session) => desk.update(cx, |desk, cx| desk.open(session, cx)),
        Goal::Page(session, page) => {
            desk.update(cx, |desk, cx| desk.open_page(session, page, cx));
        }
        Goal::Item(item) => desk.update(cx, |desk, cx| desk.open_item(item, cx)),
        Goal::Automation(id) => desk.update(cx, |desk, cx| desk.open_automation(id, cx)),
        Goal::Chain(id) => desk.update(cx, |desk, cx| desk.open_chain(id, cx)),
        Goal::NewAutomation => desk.update(cx, |desk, cx| desk.begin_automation(None, cx)),
        Goal::Tell(bot, text) => {
            desk.update(cx, |desk, cx| desk.tell(bot, text, cx).detach());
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
            Deed::Quit => window.dispatch_action(Box::new(Quit), cx),
        }),
    }
}

/// What there is to choose from, best first. Without a query, what needs the user comes first.
fn entries(query: &str, desk: &Entity<Desk>, cx: &App) -> Vec<Entry> {
    let l = cx.language();
    let state = desk.read(cx);
    let workbench = state.workbench();
    let query = query.trim();
    if query.is_empty() {
        let needs = workbench.overview(None, Timestamp::now()).needs_you;
        let mut entries: Vec<_> = needs
            .iter()
            .map(|need| match need {
                Need::Decision { item, .. } => l.item_entry(item, workbench),
                Need::Changes {
                    worker: session, ..
                }
                | Need::Session(session) => l.session_entry(session, workbench),
                Need::Automation { automation, .. } => l.automation_entry(automation, workbench),
                Need::Chain { chain, .. } => Entry {
                    goal: Goal::of(need),
                    name: l.at_limit().into(),
                    about: l.bots_in(chain.id, workbench).into(),
                    also: "",
                },
                Need::Unconfirmed { to, messages } => Entry {
                    goal: Goal::of(need),
                    name: l
                        .did_it_arrive(messages.len(), &l.party(*to, workbench))
                        .into(),
                    about: l.page(Page::Messages).into(),
                    also: "",
                },
                Need::CutOff(workers) => Entry {
                    goal: Goal::of(need),
                    name: l.cut_off(workers.len(), &workers[0].title).into(),
                    about: l.pick("Session", "会话").into(),
                    also: "",
                },
                Need::Page { session, request } => Entry {
                    goal: Goal::of(need),
                    name: l.wish(&request.wish).into(),
                    about: l.session(session, workbench).into(),
                    also: "",
                },
            })
            .collect();
        entries.extend(l.bot_entries(workbench));
        entries.extend(l.place_entries());
        entries.extend(l.deed_entries(state));
        return entries;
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
                .map(|conversation| l.conversation_entry(conversation, workbench)),
        )
        .chain(workbench.projects.iter().map(|project| {
            Entry {
                goal: Goal::Go(Place::Page(Page::Projects)),
                name: project.name.clone().into(),
                about: joined([
                    l.pick("Project", "项目"),
                    &project.path.display().to_string(),
                ])
                .into(),
                also: "",
            }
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
    entries
}

/// Whatever can be set, each leading to its place in the settings.
fn settings(desk: &Desk, l: Language, cx: &App) -> impl Iterator<Item = Entry> {
    let models = desk.setting(Settings::NAME).map(Settings::deserialize);
    let models = models.and_then(Result::ok).unwrap_or_default();
    places::all(&models, desk.agents().read(cx).profiles(), l)
        .into_iter()
        .map(|setting| Entry {
            goal: Goal::Setting(setting.spot),
            name: setting.name,
            about: setting.about,
            also: setting.also,
        })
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
        workbench.bots.iter().map(move |bot| Entry {
            goal: Goal::Go(Place::Bot(bot.id)),
            name: self.bot(bot).into(),
            about: joined(["Bot", &bot.job]).into(),
            also: "",
        })
    }

    fn more_about_bots(self, workbench: &Workbench) -> impl Iterator<Item = Entry> {
        workbench.bots.iter().flat_map(move |bot| {
            let name = self.bot(bot);
            let profile = Entry {
                goal: Goal::Go(Place::Page(Page::Profile(bot.id))),
                name: match self {
                    Self::English => format!("Profile of {name}").into(),
                    Self::Chinese => format!("{}的档案", amid(&name).trim_start()).into(),
                },
                about: self
                    .pick("Identity, memory, agent", "身份、记忆、agent")
                    .into(),
                also: "change edit delete model face name 修改 删除 模型 名字",
            };
            let item = Entry {
                goal: Goal::NewItem(bot.id),
                name: self.new_item_for(&name).into(),
                about: self.pick("Command", "命令").into(),
                also: "create add task todo 新建 添加 任务 待办",
            };
            [profile, item]
        })
    }

    fn item_entry(self, item: &mia_domain::Item, workbench: &Workbench) -> Entry {
        let number = format!("#{}", item.number);
        let owner = workbench.bot(item.owner.bot).map(|bot| self.bot(bot));
        Entry {
            goal: Goal::Item(item.id),
            name: item.title.clone().into(),
            about: joined([number].into_iter().chain(owner)).into(),
            also: "",
        }
    }

    fn session_entry(self, session: &mia_domain::Session, workbench: &Workbench) -> Entry {
        let bot = session.bot().and_then(|bot| workbench.bot(bot));
        let project = session.project.and_then(|id| workbench.project(id));
        let about = [
            Some(self.pick("Session", "会话").into()),
            bot.map(|bot| self.bot(bot)),
            project.map(|project| project.name.clone()),
        ];
        Entry {
            goal: Goal::Session(session.id),
            name: self.session(session, workbench).into(),
            about: joined(about.into_iter().flatten()).into(),
            also: "",
        }
    }

    fn automation_entry(self, automation: &Automation, workbench: &Workbench) -> Entry {
        let bot = workbench.bot(automation.space.bot).map(|bot| self.bot(bot));
        let what = self.pick("Automation", "自动化").to_owned();
        Entry {
            goal: Goal::Automation(automation.id),
            name: automation.plan.name.clone().into(),
            about: joined([what].into_iter().chain(bot)).into(),
            also: "",
        }
    }

    fn conversation_entry(self, conversation: &Conversation, workbench: &Workbench) -> Entry {
        let id = conversation.chain.id;
        let what = self.pick("Messages", "消息").to_owned();
        Entry {
            goal: Goal::Chain(id),
            name: subject(conversation),
            about: joined([what, self.bots_in(id, workbench)]).into(),
            also: "",
        }
    }

    fn place_entries(self) -> impl Iterator<Item = Entry> {
        let page = move |page: Page, also| Entry {
            goal: Goal::Go(Place::Page(page)),
            name: self.page(page).into(),
            about: self.pick("Go to", "前往").into(),
            also,
        };
        [
            Entry {
                goal: Goal::Go(Place::Inbox),
                name: self.inbox().into(),
                about: self.pick("Go to", "前往").into(),
                also: "inbox 收件箱",
            },
            Entry {
                goal: Goal::NewSession,
                name: self.pick("New session", "新会话").into(),
                about: self.pick("Command", "命令").into(),
                also: "start open agent direct 开始 打开",
            },
            Entry {
                goal: Goal::NewAutomation,
                name: self.pick("New automation", "新自动化").into(),
                about: self.pick("Command", "命令").into(),
                also: "create schedule cron remind 新建 定时 提醒",
            },
            page(Page::Inbox, "inbox decisions questions 等你 决定 问题"),
            page(Page::NewBot, "new create add bot 新建 添加"),
            page(Page::Overview, "overview all busy work 总览 全部 正在工作"),
            page(Page::Messages, "messages mail 消息"),
            page(Page::Automations, "automations schedule cron 自动化 定时"),
            page(Page::Projects, "projects add folder 项目 添加 文件夹"),
            page(Page::Settings, "settings preferences options 设置 选项"),
        ]
        .into_iter()
    }

    fn deed_entries(self, desk: &Desk) -> Vec<Entry> {
        let deed = |deed, name: SharedString, also| Entry {
            goal: Goal::Do(deed),
            name,
            about: self.pick("Command", "命令").into(),
            also,
        };
        let mut deeds = Vec::new();
        if let Some(bot) = desk.bot() {
            let name = self.bot(bot);
            let name = match (self, bot.paused) {
                (Self::English, false) => format!("Pause {name}"),
                (Self::English, true) => format!("Let {name} go on"),
                (Self::Chinese, false) => format!("暂停 {name}"),
                (Self::Chinese, true) => format!("让{}继续", amid(&name)),
            };
            let also = "pause resume stop continue 暂停 继续";
            deeds.push(deed(Deed::Pause(bot.id, !bot.paused), name.into(), also));
        }
        if let Some(session) = desk.current() {
            let other = session.mode.other();
            let name = match self {
                Self::English => format!("Switch to {}", self.mode(other)),
                Self::Chinese => format!("切换到{}", self.mode(other)),
            };
            let also = "mode chat terminal 模式 聊天 终端";
            deeds.push(deed(Deed::SwitchMode(other), name.into(), also));
            deeds.push(deed(
                Deed::ToggleSide,
                self.pick("Show or hide the side panel", "显示或隐藏侧栏")
                    .into(),
                "side panel 侧栏",
            ));
            deeds.extend(Panel::ALL.map(|panel| {
                let also = "changes diff review browser items profile 改动 浏览器 事项 档案";
                deed(Deed::Panel(panel), self.panel(panel).into(), also)
            }));
        }
        deeds.push(deed(
            Deed::Divide,
            self.divide_the_pane().into(),
            "split pane beside grid 分 格 并排 同时",
        ));
        if !desk.panes().is_alone() {
            let fill = match desk.panes().is_filled() {
                true => self.put_pane_back(),
                false => self.let_pane_fill_the_area(),
            };
            deeds.push(deed(
                Deed::Fill,
                fill.into(),
                "full maximize zoom 占满 放大",
            ));
            deeds.push(deed(
                Deed::ClosePane,
                self.close_pane().into(),
                "close pane 关闭 格",
            ));
        }
        for (mode, name) in [
            (Some(ThemeMode::Light), self.pick("Light theme", "浅色主题")),
            (Some(ThemeMode::Dark), self.pick("Dark theme", "深色主题")),
            (None, self.pick("Theme like the system", "主题跟随系统")),
        ] {
            deeds.push(deed(
                Deed::Appearance(mode),
                name.into(),
                "theme appearance light dark 主题 浅色 深色",
            ));
        }
        for (language, name) in [
            (Some(Language::English), "English"),
            (Some(Language::Chinese), "简体中文"),
            (None, self.pick("Language like the system", "语言跟随系统")),
        ] {
            deeds.push(deed(
                Deed::Speak(language),
                name.into(),
                "language chinese english 语言",
            ));
        }
        deeds.push(deed(
            Deed::Quit,
            self.pick("Quit mia", "退出 mia").into(),
            "quit exit end leave 退出 结束",
        ));
        deeds
    }

    fn tell_entry(self, bot: &mia_domain::Bot, text: &str) -> Entry {
        let name = self.bot(bot);
        Entry {
            goal: Goal::Tell(bot.id, text.into()),
            name: match self {
                Self::English => format!("Tell {name}: {text}"),
                Self::Chinese => format!("告诉{}：{text}", amid(&name).trim_end()),
            }
            .into(),
            about: SharedString::default(),
            also: "",
        }
    }
}

fn item(entry: Entry, desk: &Entity<Desk>) -> CommandItem {
    let desk = desk.clone();
    let label = match entry.about.is_empty() {
        true => entry.name.clone(),
        false => format!("{}, {}", entry.name, entry.about).into(),
    };
    CommandItem::new().label(label).child(move |_, cx| {
        let p = cx.palette();
        div()
            .h_flex()
            .w_full()
            .min_w_0()
            .h(height::SMALL)
            .gap(pt(8.))
            .child(picture(&entry.goal, desk.read(cx), cx))
            .child(div().list().truncate().child(entry.name.clone()))
            .child(div().flex_1())
            .child(
                div()
                    .label()
                    .flex_none()
                    .max_w(relative(0.5))
                    .truncate()
                    .text_color(p.faint)
                    .child(entry.about.clone()),
            )
            .children(state(&entry.goal, desk.read(cx).workbench()).map(|it| sign(it, pt(14.), cx)))
    })
}

/// How the bot or the session that an entry leads to is getting on.
fn state(goal: &Goal, workbench: &Workbench) -> Option<Sign> {
    let now = Timestamp::now();
    let presence = match goal {
        Goal::Go(Place::Bot(id)) => workbench.presence(workbench.bot(*id)?, now),
        Goal::Session(id) => Presence::of(&workbench.session(*id)?.state, now),
        _ => return None,
    };
    Sign::of(presence)
}

fn picture(goal: &Goal, desk: &Desk, cx: &App) -> AnyElement {
    let workbench = desk.workbench();
    let icon = match goal {
        Goal::Go(Place::Bot(id)) | Goal::Tell(id, _) => {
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
        Goal::Item(_) => Icon::Item,
        Goal::Chain(_) => Icon::Messages,
        Goal::NewItem(_) => Icon::Add,
        Goal::NewSession => Icon::NewSession,
        Goal::Automation(_) | Goal::NewAutomation => Icon::Automations,
        Goal::Go(Place::Inbox) => Icon::Inbox,
        Goal::Go(Place::Page(page)) => match page {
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
            Deed::Pause(_, true) => Icon::Pause,
            Deed::Pause(_, false) => Icon::Play,
            Deed::Quit => Icon::Quit,
        },
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(PICTURE)
        .child(icon.regular().text_color(cx.palette().soft))
        .into_any_element()
}
