use std::collections::BTreeSet;

use gpui_kit::{
    base,
    component::{
        StyledExt as _, WindowExt as _,
        dialog::DialogButtonProps,
        input::{InputEvent, InputState, TextareaState},
    },
    prelude::*,
    *,
};
use jiff::{Timestamp, tz::TimeZone};
use mia_domain::{Bot, BotCommand, BotFile, BotId, Refused, Space, Workbench};

use super::{automations, head};
use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, Icon, KeyboardRing as _, Language,
    Measures as _, Surfaces as _, TextSize as _,
    bot::{Files, Setup, Who, setup_lines},
    button,
    conversation::rounded,
    empty_state, form, form_name, height, icon_button,
    language::amid,
    main_button, problem_note, pt, radius, spoken, switch,
    window::desk::{Desk, Page, Place},
};

/// Below this width the page stands in one column.
const WIDE: f32 = 960.;
/// Below this width tiles stand one below the other.
const NARROW: f32 = 620.;

/// Who the bot of the current session is, in the side panel.
pub fn open(desk: &Entity<Desk>, _: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        cx.observe(desk, |_, _, cx| cx.notify()).detach();
        Panel {
            desk: desk.clone(),
            profile: None,
        }
    })
    .into()
}

/// The same with a page to itself.
pub fn page(bot: BotId, desk: &Entity<Desk>, window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| Profile::new(bot, true, desk, window, cx))
        .into()
}

struct Panel {
    desk: Entity<Desk>,
    profile: Option<Entity<Profile>>,
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let current = self.desk.read(cx).current();
        let Some(bot) = current.and_then(|session| session.bot()) else {
            let title = l.pick("No bot", "没有 bot");
            let hint = l.pick(
                "This session is your own. No bot works here.",
                "这是你自己的会话，没有 bot 在这里工作。",
            );
            return empty_state(title, hint, cx).size_full().into_any_element();
        };
        let known = self.profile.take();
        let profile = known
            .filter(|profile| profile.read(cx).bot == bot)
            .unwrap_or_else(|| cx.new(|cx| Profile::new(bot, false, &self.desk, window, cx)));
        self.profile = Some(profile.clone());
        profile.into_any_element()
    }
}

/// Everything about a bot that the user can change. A change is made at once, except to the text
/// of a file.
struct Profile {
    desk: Entity<Desk>,
    bot: BotId,
    is_page: bool,
    /// The bot as the user has just left it, until mia has taken notice.
    wanted: Option<Bot>,
    name: Entity<InputState>,
    job: Entity<TextareaState>,
    /// What is wrong with the name.
    problem: Option<Refused>,
    files: Entity<Files>,
    /// The topics of the memory that are shown in full.
    unfolded: BTreeSet<String>,
}

impl Profile {
    fn new(
        id: BotId,
        is_page: bool,
        desk: &Entity<Desk>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let l = cx.language();
        let workbench = desk.read(cx).workbench().clone();
        let bot = workbench.bot(id);
        let name = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(bot.map(|bot| bot.name.clone()).unwrap_or_default())
        });
        let job = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 4)
                .submit_on_enter(true)
                .placeholder(l.pick("What it is for, in one sentence", "用一句话说它负责什么"))
                .default_value(bot.map(|bot| bot.job.clone()).unwrap_or_default())
        });
        cx.subscribe(&name, |this, _, event, cx| match event {
            InputEvent::Change => {
                this.problem = None;
                cx.notify();
            }
            InputEvent::PressEnter { .. } | InputEvent::Blur => this.rename(cx),
            InputEvent::Focus => {}
        })
        .detach();
        cx.subscribe(&job, |this, job, event, cx| {
            if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                let job = job.read(cx).value().trim().to_owned();
                this.change(cx, |bot| bot.job = job);
            }
        })
        .detach();
        let files = desk.update(cx, |desk, cx| desk.files(id, cx));
        files.update(cx, Files::look);
        cx.observe(&files, |_, _, cx| cx.notify()).detach();
        cx.observe_in(desk, window, Self::follow).detach();
        let agents = desk.read(cx).agents().clone();
        cx.observe(&agents, |_, _, cx| cx.notify()).detach();
        Self {
            desk: desk.clone(),
            bot: id,
            is_page,
            wanted: None,
            name,
            job,
            problem: None,
            files,
            unfolded: BTreeSet::new(),
        }
    }

    /// Takes in what mia knows now, and what the bot has written meanwhile.
    fn follow(&mut self, desk: Entity<Desk>, window: &mut Window, cx: &mut Context<Self>) {
        self.files.update(cx, Files::look);
        let known = desk.read(cx).workbench().bot(self.bot).cloned();
        if self.wanted == known {
            self.wanted = None;
        }
        let Some(bot) = known.filter(|_| self.wanted.is_none()) else {
            return cx.notify();
        };
        // What is being typed stays.
        if !self.name.focus_handle(cx).is_focused(window) && self.problem.is_none() {
            self.name.update(cx, |name, cx| {
                if name.value() != bot.name {
                    name.set_value(bot.name, window, cx);
                }
            });
        }
        if !self.job.focus_handle(cx).is_focused(window) {
            self.job.update(cx, |job, cx| {
                if job.value() != bot.job {
                    job.set_value(bot.job, window, cx);
                }
            });
        }
        cx.notify();
    }

    fn bot<'a>(&'a self, workbench: &'a Workbench) -> Option<&'a Bot> {
        self.wanted.as_ref().or_else(|| workbench.bot(self.bot))
    }

    fn rename(&mut self, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().trim().to_owned();
        if name.is_empty() {
            self.problem = Some(Refused::Empty);
            return cx.notify();
        }
        self.change(cx, |bot| bot.name = name);
    }

    fn change(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Bot)) {
        let workbench = self.desk.read(cx).workbench().clone();
        let Some(before) = self.bot(&workbench).cloned() else {
            return;
        };
        let mut bot = before.clone();
        change(&mut bot);
        if bot == before {
            return;
        }
        self.wanted = Some(bot.clone());
        let host = self.desk.read(cx).host().clone();
        let changed = host.send(BotCommand::Edit(bot).into(), cx);
        cx.spawn(async move |this, cx| {
            let Err(refused) = changed.await else { return };
            this.update(cx, |this, cx| {
                this.wanted = None;
                if refused == Refused::NameTaken {
                    this.problem = Some(refused);
                } else {
                    this.desk.update(cx, |desk, cx| desk.refuse(refused, cx));
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Has the bot run in another way. A new agent begins a new conversation, so the user is
    /// asked first if there is one already.
    fn set_up(&mut self, setup: Setup, window: &mut Window, cx: &mut Context<Self>) {
        let l = cx.language();
        let workbench = self.desk.read(cx).workbench().clone();
        let Some(bot) = self.bot(&workbench).cloned() else {
            return;
        };
        let has_talked = workbench
            .home(Space::without_project(self.bot))
            .is_some_and(|home| home.native_id.is_some());
        if bot.agent.agent == setup.agent.agent || !has_talked {
            return self.change(cx, |bot| setup.apply(bot));
        }
        let agents = self.desk.read(cx).agents().clone();
        let name = |agent| {
            let profile = agents.read(cx).profile(agent);
            profile.map_or_else(|| agent.0.clone(), |profile| profile.name.clone())
        };
        let (old, new) = (name(&bot.agent.agent), name(&setup.agent.agent));
        let this = cx.weak_entity();
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let (this, setup) = (this.clone(), setup.clone());
            dialog
                .confirm()
                .title(l.change_agent(&bot.name, &new))
                .description(l.new_conversation(&bot.name, &new))
                .button_props(
                    DialogButtonProps::default()
                        .ok_text(l.change_to(&new))
                        .cancel_text(l.keep(&old)),
                )
                .on_ok(move |_, _, cx| {
                    let setup = setup.clone();
                    this.update(cx, |this, cx| this.change(cx, |bot| setup.apply(bot)))
                        .ok();
                    true
                })
        });
    }

    /// Says what goes and what stays before the bot is deleted.
    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let l = cx.language();
        let (desk, id) = (self.desk.clone(), self.bot);
        let workbench = desk.read(cx).workbench().clone();
        let Some(bot) = workbench.bot(id) else {
            return;
        };
        let name = l.bot(bot);
        let goes = l.what_goes(&workbench, id);
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let desk = desk.clone();
            dialog
                .confirm()
                .title(l.delete_question(&name))
                .description(goes.clone())
                .button_props(
                    DialogButtonProps::default()
                        .ok_text(l.delete(&name))
                        .cancel_text(l.keep(&name)),
                )
                .on_ok(move |_, _, cx| {
                    desk.update(cx, |desk, cx| desk.send(BotCommand::Delete(id), cx));
                    true
                })
        });
    }

    /// Its face, its name and what it is for, and whether it is there at all.
    fn who(&self, bot: &Bot, wide: bool, cx: &mut Context<Self>) -> AnyElement {
        let l = cx.language();
        let (id, paused) = (bot.id, bot.paused);
        let pause = {
            let desk = self.desk.clone();
            let (icon, name) = match paused {
                true => (Icon::Play, l.pick("Let it go on", "让它继续")),
                false => (Icon::Pause, l.pick("Pause", "暂停")),
            };
            button("pause", name)
                .icon(icon.regular())
                .on_click(move |_, _, cx| {
                    let command = BotCommand::Pause {
                        bot: id,
                        paused: !paused,
                    };
                    desk.update(cx, |desk, cx| desk.send(command, cx));
                })
        };
        let delete = l.pick("Delete…", "删除…");
        let delete = icon_button("delete", Icon::Remove.regular(), delete)
            .on_click(cx.listener(|this, _, window, cx| this.delete(window, cx)));
        let talk = {
            let desk = self.desk.clone();
            main_button("talk", l.talk_to_it())
                .icon(Icon::Chat.filled())
                .on_click(move |_, _, cx| desk.update(cx, |desk, cx| desk.pick(id, cx)))
        };
        let buttons = div()
            .h_flex()
            .flex_wrap()
            .gap(pt(6.))
            .children(self.is_page.then_some(talk))
            .child(pause)
            .child(delete);
        let this = cx.weak_entity();
        let bots = &self.desk.read(cx).workbench().bots;
        let others = bots.iter().filter(|other| other.id != id);
        let who = Who {
            portrait: bot.portrait,
            others: others.map(|other| other.portrait).collect(),
            name: &self.name,
            problem: self.problem.as_ref(),
            job: &self.job,
        };
        who.show(
            [
                buttons.into_any_element(),
                self.tally(id, cx).into_any_element(),
            ],
            wide,
            move |portrait, _, cx| {
                this.update(cx, |this, cx| {
                    this.change(cx, |bot| bot.portrait = portrait);
                })
                .ok();
            },
            cx,
        )
    }

    /// How much it has done, and what that has cost today.
    fn tally(&self, bot: BotId, cx: &App) -> impl IntoElement + use<> {
        let l = cx.language();
        let p = cx.palette();
        let today = Timestamp::now()
            .to_zoned_datetime(TimeZone::system())
            .date();
        let tally = self.desk.read(cx).workbench().tally(bot, today);
        let part = |number: SharedString, name: &'static str| {
            div()
                .id(name)
                .role(gpui_kit::Role::Label)
                .aria_label(format!("{name}: {number}"))
                .test_support()
                .flex_auto()
                .px(pt(12.))
                .py(pt(9.))
                .card(cx)
                .child(div().heading().child(number))
                .child(
                    div()
                        .second()
                        .whitespace_nowrap()
                        .text_color(p.faint)
                        .child(name),
                )
        };
        div()
            .flex()
            .flex_wrap()
            .gap(pt(8.))
            .child(part(tally.done.to_string().into(), l.items_done()))
            .child(part(tally.in_progress.to_string().into(), l.in_progress()))
            .child(part(rounded(tally.tokens).into(), l.tokens_today()))
    }

    /// Whether it can use the browser.
    fn browser(&self, bot: &Bot, cx: &mut Context<Self>) -> FormLine {
        let l = cx.language();
        let name = l.bot_uses_browser();
        let toggle = switch("browser", name, bot.browser).on_change(cx.listener(
            |this, on: &bool, _, cx| {
                let on = *on;
                this.change(cx, |bot| bot.browser = on);
            },
        ));
        FormLine::new(name, toggle).hint(l.bot_uses_browser_about())
    }

    /// One of the two files that every bot has.
    fn file(
        &self,
        file: &BotFile,
        name: &'static str,
        about: &'static str,
        nothing: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let holds = self.files.read(cx).holds(file, cx);
        let (buttons, text) = self.files.update(cx, |files, cx| {
            (files.buttons(file, cx), files.text(file, cx))
        });
        let is_shown = holds || text.is_none();
        div()
            .v_flex()
            .gap(pt(8.))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_end()
                    .gap(pt(8.))
                    .child(
                        form_name(name, Some(about), cx)
                            .flex_basis(pt(184.))
                            .flex_grow(1.)
                            .min_w_0(),
                    )
                    .children(buttons),
            )
            .children(text.map(|text| match is_shown {
                true => sheet(text, cx),
                false => {
                    sheet(text, cx).child(spoken(nothing).list().text_color(cx.palette().faint))
                }
            }))
    }

    /// What wakes the bot without the user.
    fn automations(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = cx.language();
        let workbench = self.desk.read(cx).workbench().clone();
        let (now, zone) = (Timestamp::now(), TimeZone::system());
        let all = workbench.automations.iter();
        let own = all.filter(|automation| automation.space.bot == self.bot);
        let rows: Vec<_> = own
            .map(|it| automations::row(it, &workbench, now, &zone, &self.desk, cx))
            .collect();
        let (desk, bot) = (self.desk.clone(), self.bot);
        let new = button("new-automation", l.pick("New automation", "新自动化"));
        let new = new.on_click(move |_, _, cx| {
            desk.update(cx, |desk, cx| desk.begin_automation(Some(bot), cx));
        });
        let about = match rows.is_empty() {
            true => l.pick(
                "Nothing wakes it but you and other bots.",
                "只有你和别的 bot 会叫它。",
            ),
            false => l.pick("What wakes it without you.", "不用你开口，它也会被唤醒。"),
        };
        let list = (!rows.is_empty()).then(|| div().v_flex().p(pt(4.)).card(cx).children(rows));
        div()
            .v_flex()
            .gap(pt(8.))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_end()
                    .gap(pt(8.))
                    .child(
                        form_name(l.pick("Automations", "自动化"), Some(about), cx)
                            .flex_basis(pt(184.))
                            .flex_grow(1.)
                            .min_w_0(),
                    )
                    .child(new),
            )
            .children(list)
    }

    /// What the bot has noted about larger subjects, folded.
    fn topics(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let l = cx.language();
        let p = cx.palette();
        let topics: Vec<_> = self.files.read(cx).topics().map(str::to_owned).collect();
        if topics.is_empty() {
            return None;
        }
        let mut list = div().v_flex().card(cx);
        for (nth, topic) in topics.into_iter().enumerate() {
            if nth > 0 {
                list = list.child(div().h(pt(1.)).bg(p.line));
            }
            let is_open = self.unfolded.contains(&topic);
            let icon = match is_open {
                true => Icon::Down,
                false => Icon::Forward,
            };
            let file = BotFile::Topic(topic.clone());
            let toggle = {
                let topic = topic.clone();
                cx.listener(move |this, _: &ClickEvent, _, cx| {
                    if !this.unfolded.remove(&topic) {
                        this.unfolded.insert(topic.clone());
                    }
                    cx.notify();
                })
            };
            let (buttons, text) = match is_open {
                true => self.files.update(cx, |files, cx| {
                    (files.buttons(&file, cx), files.text(&file, cx))
                }),
                false => (None, None),
            };
            let head = base::Button::new(ElementId::Name(topic.clone().into()))
                .accessibility_label(topic.clone())
                .aria_expanded(is_open)
                .keyboard_ring(cx)
                .on_click(toggle)
                .flex_1()
                .min_w_0()
                .justify_start()
                .gap(pt(6.))
                .h(height::SMALL)
                .rounded(radius::CONTROL)
                .child(icon.regular().text_color(p.faint))
                .child(div().list().truncate().child(topic));
            list = list.child(
                div()
                    .v_flex()
                    .px(pt(12.))
                    .py(pt(6.))
                    .gap(pt(6.))
                    .child(div().h_flex().gap(pt(6.)).child(head).children(buttons))
                    .children(text.map(|text| text.pl(pt(18.)).pb(pt(6.)))),
            );
        }
        let about = l.pick(
            "What it has noted about larger subjects. It opens them when it needs them.",
            "它就较大的主题记下的东西，需要时才翻开。",
        );
        Some(
            div()
                .v_flex()
                .gap(pt(8.))
                .child(form_name(l.pick("Topics", "专题"), Some(about), cx))
                .child(list),
        )
    }
}

fn sheet(text: Stateful<Div>, cx: &App) -> Stateful<Div> {
    text.px(pt(14.)).py(pt(12.)).card(cx)
}

impl Render for Profile {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let workbench = self.desk.read(cx).workbench().clone();
        let Some(bot) = self.bot(&workbench).cloned() else {
            return div().into_any_element();
        };
        let room = cx.points(window.viewport_size().width);
        let wide = self.is_page && room >= WIDE;
        let narrow = !self.is_page || room < NARROW;
        let lines = {
            let this = cx.weak_entity();
            setup_lines(
                &self.desk,
                &Setup::from(&bot),
                narrow,
                move |setup, window, cx| {
                    this.update(cx, |this, cx| this.set_up(setup, window, cx))
                        .ok();
                },
                window,
                cx,
            )
        };
        let browser = self.browser(&bot, cx);
        let who = self.who(&bot, wide, cx);
        let (beside, above) = match wide {
            true => (Some(who), None),
            false => (None, Some(who)),
        };
        let identity = self.file(
            &BotFile::Identity,
            l.pick("Identity", "身份"),
            l.pick(
                "Who it is, how it works and what it must never do. It reads this before \
                 everything else.",
                "它是谁、怎么做事、绝不能做什么。它会先读这个，再读别的。",
            ),
            l.pick("Nothing yet.", "还是空的。"),
            cx,
        );
        let memory = self.file(
            &BotFile::Memory,
            l.pick("Memory", "记忆"),
            l.pick(
                "What it has noted for later. It writes this itself, and you may correct it.",
                "它记下来以后要用的事。它自己写，你也可以改。",
            ),
            l.pick("It has not noted anything yet.", "它还没有记下什么。"),
            cx,
        );
        let topics = self.topics(cx);
        let problem = self.files.read(cx).problem().map(|it| l.refused(it));
        let (desk, id) = (self.desk.clone(), self.bot);
        let as_page = (!self.is_page).then(|| {
            div().absolute().top(pt(18.)).right(pt(18.)).child(
                icon_button(
                    "as-page",
                    Icon::Enlarge.regular(),
                    l.pick("Open as a page", "用整页打开"),
                )
                .on_click(move |_, _, cx| {
                    desk.update(cx, |desk, cx| {
                        desk.go(Place::Page(Page::Profile(id)), cx);
                    });
                }),
            )
        });
        let content = div()
            .relative()
            .v_flex()
            .w_full()
            .gap(pt(12.))
            .map(|it| match self.is_page {
                true => it.px(pt(16.)).pb(pt(32.)),
                false => it.p(pt(12.)),
            })
            .children(above)
            .children(as_page)
            .child(form_name(l.pick("How it works", "怎么运行"), None, cx))
            .child(form(lines.into_iter().chain([browser]), cx))
            .child(self.automations(cx))
            .children(problem.map(|problem| problem_note(problem, cx)))
            .child(identity)
            .child(memory)
            .children(topics);
        let profile = div()
            .id("profile")
            .flex()
            .flex_1()
            .min_h_0()
            .children(beside)
            .child(
                div()
                    .id("details")
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_y_scroll()
                    .child(content),
            );
        let head = self.is_page.then(|| {
            let page = l.page(Page::Profile(self.bot));
            head(page, l.changes_count_at_once(), cx)
        });
        div()
            .v_flex()
            .size_full()
            .children(head)
            .child(profile)
            .into_any_element()
    }
}

impl Language {
    fn change_agent(self, bot: &str, agent: &str) -> String {
        match self {
            Self::English => format!("Run {bot} with {agent}?"),
            Self::Chinese => format!("让{}改用{}？", amid(bot), amid(agent).trim_end()),
        }
    }

    fn new_conversation(self, bot: &str, agent: &str) -> String {
        match self {
            Self::English => format!(
                "{agent} knows nothing of your conversation with {bot} so far, so a new one \
                 begins. The old one stays readable, and {bot} keeps its identity and memory."
            ),
            Self::Chinese => format!(
                "{agent} 不知道你和{bot}聊过什么，所以会开始一段新对话。之前的内容还能看，\
                 {bot}的身份和记忆也都在。"
            ),
        }
    }

    fn change_to(self, agent: &str) -> String {
        match self {
            Self::English => format!("Change to {agent}"),
            Self::Chinese => format!("改用{}", amid(agent).trim_end()),
        }
    }

    fn keep(self, name: &str) -> String {
        match self {
            Self::English => format!("Keep {name}"),
            Self::Chinese => format!("保留{}", amid(name).trim_end()),
        }
    }

    fn delete(self, bot: &str) -> String {
        match self {
            Self::English => format!("Delete {bot}"),
            Self::Chinese => format!("删除{}", amid(bot).trim_end()),
        }
    }

    fn delete_question(self, bot: &str) -> String {
        match self {
            Self::English => format!("Delete {bot}?"),
            Self::Chinese => format!("删除{}？", amid(bot).trim_end()),
        }
    }

    /// What is lost with a bot, and what is not.
    fn what_goes(self, workbench: &Workbench, bot: BotId) -> String {
        let sessions = workbench.sessions.iter();
        let sessions = sessions
            .filter(|session| session.bot() == Some(bot))
            .count();
        let automations = workbench.automations.iter();
        let automations = automations.filter(|it| it.space.bot == bot).count();
        let items = workbench.items.iter();
        let items = items
            .filter(|item| item.owner.bot == bot && !item.is_closed())
            .count();
        let count = |count: usize, one: &str, many: &str| match count {
            1 => format!("1 {one}"),
            _ => format!("{count} {many}"),
        };
        match self {
            Self::English => {
                let mut goes = Vec::new();
                if sessions > 0 {
                    let sessions = count(sessions, "session", "sessions");
                    goes.push(format!(
                        "{sessions} with everything said there will be deleted."
                    ));
                }
                if automations > 0 {
                    let automations = count(automations, "automation", "automations");
                    goes.push(format!("{automations} will be deleted."));
                }
                if items > 0 {
                    let items = count(items, "open item", "open items");
                    goes.push(format!("{items} will be canceled."));
                }
                goes.push(
                    "Its folder with its identity and memory stays, and so does work of its \
                     workers that has not been merged."
                        .into(),
                );
                goes.join(" ")
            }
            Self::Chinese => {
                let mut goes = Vec::new();
                if sessions > 0 {
                    goes.push(format!("{sessions} 个会话和里面的全部内容"));
                }
                if automations > 0 {
                    goes.push(format!("{automations} 个自动化"));
                }
                let mut words = String::new();
                if !goes.is_empty() {
                    words += &format!("会删除 {}。", goes.join("、"));
                }
                if items > 0 {
                    words += &format!("{items} 个没结束的事项会被取消。");
                }
                words + "存着身份和记忆的文件夹会留下，worker 还没合并的改动也会留下。"
            }
        }
    }
}
