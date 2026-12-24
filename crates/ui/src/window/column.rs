//! What goes on with everyone or with one bot: what needs the user first, then the rest.

use std::collections::{HashMap, HashSet};

use gpui_kit::{
    base::ScrollBounce,
    component::{StyledExt as _, Theme, scroll::Scrollbar},
    prelude::*,
    *,
};
use jiff::Timestamp;
use mia_domain::{
    AutomationId, Bot, BotCommand, BotId, ChainId, ItemId, MessageId, Need, Party, SessionId,
    Space, Wish, Work,
};

use super::{
    desk::{Desk, Page, Place, Shown},
    entries, landing,
    tell::{Tell, To},
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, DecisionCard, Icon, KeyboardRing as _, Language,
    STRONG, TextSize as _, empty_state, height, icon_button, portrait, pt, radius, section_label,
    small_heading, spoken,
    views::{new_item, new_session},
};

pub struct Column {
    desk: Entity<Desk>,
    bot: Option<BotId>,
    lines: Vec<Line>,
    list: ListState,
    unfolded: HashSet<Group>,
    /// Where the user says something to a bot, kept with what they have begun to write.
    tells: HashMap<BotId, Entity<Tell>>,
}

/// What stands below each other in the column.
#[derive(Clone, Debug, PartialEq)]
enum Line {
    Inbox {
        needs: usize,
    },
    Bot(BotId),
    Home(SessionId),
    Decision(ItemId),
    /// The changes of a worker that wait for a decision.
    Changes(SessionId),
    Dialog(SessionId),
    Automation(AutomationId),
    Chain(ChainId),
    Unconfirmed(Party, Vec<MessageId>),
    CutOff(Vec<SessionId>),
    /// What an agent needs in the browser.
    Page(SessionId, Wish),
    Group(Group, usize),
    Item(ItemId, Option<SessionId>),
    /// One of several workers on the item above it.
    Worker(SessionId),
    Session(SessionId),
    Nothing,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Group {
    InProgress,
    Waiting,
    Planned,
    Quiet,
    Closed,
}

impl Group {
    /// What is over or has not begun is folded until the user asks for it.
    fn folds(self) -> bool {
        matches!(self, Self::Planned | Self::Quiet | Self::Closed)
    }
}

impl Column {
    pub fn new(desk: &Entity<Desk>, cx: &mut Context<Self>) -> Self {
        cx.observe(desk, |column, _, cx| {
            column.follow(cx);
            cx.notify();
        })
        .detach();
        // Everything may have another height now.
        cx.observe_global::<Theme>(|column, _| column.list.remeasure())
            .detach();
        let mut column = Self {
            desk: desk.clone(),
            bot: None,
            lines: Vec::new(),
            list: ListState::new(0, ListAlignment::Top, px(400.)),
            unfolded: HashSet::new(),
            tells: HashMap::new(),
        };
        column.follow(cx);
        column
    }

    /// Brings the lines up to date. Those that stay keep their place on the screen.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let bot = self.desk.read(cx).bot().map(|bot| bot.id);
        let lines = self.lines_for(bot, cx);
        if bot != self.bot {
            self.bot = bot;
            self.list.reset(lines.len());
        } else {
            let same = |(old, new): &(&Line, &Line)| old == new;
            let before = self.lines.iter().zip(&lines).take_while(same).count();
            let after = (self.lines[before..].iter().rev())
                .zip(lines[before..].iter().rev())
                .take_while(same)
                .count();
            let old = before..self.lines.len() - after;
            self.list.splice(old, lines.len() - after - before);
            self.list.remeasure();
        }
        self.lines = lines;
    }

    fn lines_for(&self, bot: Option<BotId>, cx: &App) -> Vec<Line> {
        let workbench = self.desk.read(cx).workbench();
        let overview = workbench.overview(bot, Timestamp::now());
        let mut lines = vec![match bot {
            Some(bot) => Line::Bot(bot),
            None => Line::Inbox {
                needs: overview.needs_you.len(),
            },
        }];
        lines.extend(overview.needs_you.iter().map(|need| match need {
            Need::Decision { item, .. } => Line::Decision(item.id),
            Need::Changes { worker, .. } => Line::Changes(worker.id),
            Need::Session(session) => Line::Dialog(session.id),
            Need::Automation { automation, .. } => Line::Automation(automation.id),
            Need::Chain { chain, .. } => Line::Chain(chain.id),
            Need::Unconfirmed { to, messages } => {
                Line::Unconfirmed(*to, messages.iter().map(|message| message.id).collect())
            }
            Need::CutOff(workers) => Line::CutOff(workers.iter().map(|worker| worker.id).collect()),
            Need::Page { session, request } => Line::Page(session.id, request.wish.clone()),
        }));
        let spaces = bot.into_iter().flat_map(|bot| workbench.spaces_of(bot));
        let homes = spaces.filter_map(|space| workbench.home(space));
        lines.extend(homes.map(|home| Line::Home(home.id)));

        let work = |works: Vec<Work>| -> Vec<Vec<Line>> {
            let lines = |work| match work {
                Work::Session(session) => vec![Line::Session(session.id)],
                Work::Item { item, workers } => match &workers[..] {
                    [] => vec![Line::Item(item.id, None)],
                    [worker] => vec![Line::Item(item.id, Some(worker.id))],
                    several => std::iter::once(Line::Item(item.id, None))
                        .chain(several.iter().map(|worker| Line::Worker(worker.id)))
                        .collect(),
                },
            };
            works.into_iter().map(lines).collect()
        };
        let closed = |item: &mia_domain::Item| vec![Line::Item(item.id, None)];
        let quiet = |session: &mia_domain::Session| vec![Line::Session(session.id)];
        for (group, entries) in [
            (Group::InProgress, work(overview.in_progress)),
            (Group::Waiting, work(overview.waiting)),
            (Group::Planned, work(overview.planned)),
            (
                Group::Quiet,
                overview.quiet.into_iter().map(quiet).collect(),
            ),
            (
                Group::Closed,
                overview.closed.into_iter().map(closed).collect(),
            ),
        ] {
            if entries.is_empty() {
                continue;
            }
            lines.push(Line::Group(group, entries.len()));
            if !group.folds() || self.unfolded.contains(&group) {
                lines.extend(entries.into_iter().flatten());
            }
        }
        if lines.len() == 1 {
            lines.push(Line::Nothing);
        }
        lines.push(Line::End);
        lines
    }

    fn line(
        &mut self,
        line: &Line,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let desk = &self.desk.clone();
        let l = cx.language();
        let card = |card: DecisionCard| div().pb(pt(6.)).child(card).into_any_element();
        let line = match line {
            Line::Inbox { needs } => {
                let new = icon_button("new-session", Icon::NewSession, l.new_session());
                let page = |id: &'static str, page: Page, icon: Icon| {
                    let desk = desk.clone();
                    let go = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                        desk.update(cx, |desk, cx| desk.go(Place::Page(page), cx));
                    };
                    icon_button(id, icon.regular(), l.page(page)).on_click(go)
                };
                let overview = page("overview", Page::Overview, Icon::Overview);
                let inbox = page("waits-for-you", Page::Inbox, Icon::Enlarge);
                let desk = desk.clone();
                div()
                    .h_flex()
                    .w_full()
                    .gap(pt(6.))
                    .px(pt(8.))
                    .pt(pt(12.))
                    .pb(pt(6.))
                    .child(small_heading(l.needs_you(*needs)).flex_1().min_w_0())
                    .child(overview)
                    .child(inbox)
                    .child(new.on_click(move |_, window, cx| new_session::open(&desk, window, cx)))
                    .into_any_element()
            }
            Line::Bot(bot) => {
                let bot = desk.read(cx).workbench().bot(*bot)?.clone();
                self.bot_head(&bot, window, cx).into_any_element()
            }
            // The same session may stand above, because it needs the user.
            Line::Home(session) => div()
                .id("home")
                .child(entries::home(desk, *session, cx)?)
                .into_any_element(),
            Line::Decision(item) => {
                let workbench = desk.read(cx).workbench().clone();
                let item = workbench.item(*item)?;
                card(entries::decision(desk, item, Shown::InList, window, cx)?)
            }
            Line::Changes(worker) => card(landing::changes(desk, *worker, cx)?),
            Line::Dialog(session) => card(entries::dialog(desk, *session, window, cx)?),
            Line::Automation(automation) => card(entries::automation(desk, *automation, cx)?),
            Line::Chain(chain) => card(entries::chain(desk, *chain, Shown::InList, cx)?),
            Line::Unconfirmed(to, messages) => card(entries::unconfirmed(desk, *to, messages, cx)?),
            Line::CutOff(workers) => card(entries::cut_off(desk, workers, cx)?),
            Line::Page(session, wish) => card(entries::page(desk, *session, wish, cx)?),
            Line::Group(group, count) if group.folds() => {
                self.fold(*group, *count, cx).into_any_element()
            }
            Line::Group(group, count) => {
                section_label(l.group(*group), *count, cx).into_any_element()
            }
            Line::Item(item, worker) => entries::item(desk, *item, *worker, cx)?.into_any_element(),
            Line::Worker(session) => div()
                .pl(pt(22.))
                .child(entries::worker(desk, *session, cx)?)
                .into_any_element(),
            Line::Session(session) => entries::session(desk, *session, cx)?.into_any_element(),
            Line::Nothing => self.nothing(cx).into_any_element(),
            Line::End => div().h(pt(12.)).into_any_element(),
        };
        Some(line)
    }

    /// Who the bot is, and what the user can give it to do.
    fn bot_head(
        &mut self,
        bot: &Bot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let l = cx.language();
        let p = cx.palette();
        let desk = self.desk.clone();
        let (id, paused) = (bot.id, bot.paused);
        let (icon, name) = match paused {
            true => (Icon::Play, l.pick("Let it go on", "让它继续")),
            false => (Icon::Pause, l.pick("Pause", "暂停")),
        };
        let act = |act: fn(BotId, &Entity<Desk>, &mut Window, &mut App)| {
            let desk = desk.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| act(id, &desk, window, cx)
        };
        let profile = icon_button("profile", Icon::Profile, l.pick("Profile", "档案")).on_click(
            act(|bot, desk, _, cx| {
                let profile = Place::Page(Page::Profile(bot));
                desk.update(cx, |desk, cx| desk.go(profile, cx));
            }),
        );
        let new_item = icon_button("new-item", Icon::Add, l.pick("New item", "新事项")).on_click(
            act(|bot, desk, window, cx| {
                new_item::open(Space::without_project(bot), desk, window, cx);
            }),
        );
        let pause = icon_button("pause", icon, name).on_click({
            let desk = desk.clone();
            move |_, _, cx| {
                let command = BotCommand::Pause {
                    bot: id,
                    paused: !paused,
                };
                desk.update(cx, |desk, cx| desk.send(command, cx));
            }
        });
        let tell = self.tells.entry(id);
        let tell = tell.or_insert_with(|| cx.new(|cx| Tell::new(To::Home(id), &desk, window, cx)));
        div()
            .v_flex()
            .w_full()
            .gap(pt(8.))
            .px(pt(8.))
            .pt(pt(12.))
            .pb(pt(10.))
            .child(
                div()
                    .h_flex()
                    .items_start()
                    .gap(pt(8.))
                    .child(portrait(bot.portrait, pt(28.)))
                    .child(
                        div()
                            .v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(small_heading(l.bot(bot)).truncate())
                            .child(
                                spoken(bot.job.clone())
                                    .list()
                                    .text_color(p.soft)
                                    .line_clamp(2),
                            ),
                    )
                    .child(profile)
                    .child(pause),
            )
            .child(
                div()
                    .h_flex()
                    .items_start()
                    .gap(pt(6.))
                    .child(div().flex_1().min_w_0().child(tell.clone()))
                    .child(new_item),
            )
    }

    /// The head of a group that the user can fold and unfold.
    fn fold(&self, group: Group, count: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let p = cx.palette();
        let unfolded = self.unfolded.contains(&group);
        let icon = match unfolded {
            true => Icon::Down,
            false => Icon::Forward,
        };
        let column = cx.entity();
        div().pt(pt(6.)).child(
            gpui_kit::base::Button::new(ElementId::named_usize("group", group as usize))
                .accessibility_label(format!("{}, {count}", l.group(group)))
                .aria_expanded(unfolded)
                .keyboard_ring(cx)
                .on_click(move |_, _, cx| {
                    column.update(cx, |column, cx| {
                        if !column.unfolded.remove(&group) {
                            column.unfolded.insert(group);
                        }
                        column.follow(cx);
                        cx.notify();
                    });
                })
                .w_full()
                .h(height::SMALL)
                .px(pt(8.))
                .gap(pt(4.))
                .rounded(radius::CONTROL)
                .label()
                .font_weight(STRONG)
                .text_color(p.faint)
                .hover(|fold| fold.bg(p.hover))
                .child(l.group(group))
                .child(icon.regular())
                .child(div().flex_1())
                .child(count.to_string()),
        )
    }

    fn nothing(&self, cx: &App) -> impl IntoElement {
        let l = cx.language();
        let (title, hint) = match self.bot {
            Some(_) => (
                l.pick("Nothing going on", "现在没有事"),
                l.pick(
                    "Give it something to do, and it shows up here.",
                    "交给它一件事，就会出现在这里。",
                ),
            ),
            None => (
                l.pick("All quiet", "一切安静"),
                l.pick(
                    "What your bots work on and what they need from you shows up here.",
                    "bot 在做的事、需要你决定的事，都会出现在这里。",
                ),
            ),
        };
        empty_state(title, hint, cx).w_full().pt(pt(68.))
    }
}

impl Render for Column {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A frame can come before the news of the change. What it showed of the place the user has
        // left would take the keyboard and be gone with it in the next one.
        if self.desk.read(cx).bot().map(|bot| bot.id) != self.bot {
            self.follow(cx);
        }
        let column = cx.weak_entity();
        let lines = list(self.list.clone(), move |nth, window, cx| {
            let line = column.update(cx, |column, cx| {
                let line = column.lines.get(nth)?.clone();
                column.line(&line, window, cx)
            });
            line.ok()
                .flatten()
                .unwrap_or_else(|| div().into_any_element())
        });
        div()
            .id("column")
            .role(Role::Region)
            .aria_label(cx.language().pick("Overview", "概览"))
            .test_support()
            .relative()
            .size_full()
            .on_key_down(|event, window, cx| match event.keystroke.key.as_str() {
                "down" => window.focus_next(cx),
                "up" => window.focus_prev(cx),
                _ => {}
            })
            .child(
                ScrollBounce::new("bounce", &self.list, lines.size_full().px(pt(6.)))
                    .enabled(false),
            )
            .child(Scrollbar::vertical(&self.list))
    }
}

impl Language {
    fn group(self, group: Group) -> &'static str {
        match group {
            Group::InProgress => self.pick("In progress", "进行中"),
            Group::Waiting => self.pick("Waiting", "等待外部"),
            Group::Planned => self.pick("Planned", "计划中"),
            Group::Quiet => self.pick("Other sessions", "其他会话"),
            Group::Closed => self.pick("Closed", "已结束"),
        }
    }
}
