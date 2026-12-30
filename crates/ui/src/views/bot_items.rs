//! What goes on with a bot in one of its spaces: what waits for the user first, then the rest in groups.

use std::collections::HashSet;

use gpui_kit::{
    base::{self, ScrollBounce},
    component::{StyledExt as _, Theme, scroll::Scrollbar},
    prelude::*,
    *,
};
use jiff::tz::TimeZone;
use mia_domain::{
    AutomationId, Bot, BotCommand, ChainId, ItemId, MessageId, MissionId, Need, Party, SessionId,
    Space, Wish, Work,
};

use super::{automations, new_item};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Banner, Called, DecisionCard, Icon, KeyboardRing as _,
    Language, STRONG, Stands, TextSize as _, Tones,
    asking::Asked,
    bot::pause_in,
    button, empty_state, height, icon_button, pt, radius, section_label,
    window::{
        desk::{Desk, Page, Shown},
        entries, landing,
        words::joined,
    },
};

pub struct BotItems {
    desk: Entity<Desk>,
    space: Space,
    session: SessionId,
    lines: Vec<Line>,
    list: ListState,
    unfolded: HashSet<Group>,
}

/// What stands below each other.
#[derive(Clone, Debug, PartialEq)]
enum Line {
    /// Who the bot is.
    Bot,
    /// How many things wait for the user.
    Needs(usize),
    Decision(ItemId),
    /// The changes of a worker that wait for a decision.
    Changes(SessionId),
    Dialog(SessionId),
    /// What an agent needs in the browser.
    Page(SessionId, Wish),
    /// An automation that keeps failing.
    Failing(AutomationId),
    Chain(ChainId),
    /// A mission that has stopped by itself.
    Mission(MissionId),
    Proposal(MissionId),
    Unconfirmed(Party, Vec<MessageId>),
    CutOff(Vec<SessionId>),
    Group(Group, usize),
    Item(ItemId, Option<SessionId>),
    /// One of several workers on the item above it.
    Worker(SessionId),
    Session(SessionId),
    Automation(AutomationId),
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
    Automations,
}

impl Group {
    /// What is over or has not begun is folded until the user asks for it.
    fn folds(self) -> bool {
        matches!(self, Self::Planned | Self::Quiet | Self::Closed)
    }
}

impl BotItems {
    pub fn new(
        space: Space,
        session: SessionId,
        desk: &Entity<Desk>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(desk, |items, _, cx| {
            items.follow(cx);
            cx.notify();
        })
        .detach();
        // Everything may have another height now.
        cx.observe_global::<Theme>(|items, _| items.list.remeasure())
            .detach();
        let mut items = Self {
            desk: desk.clone(),
            space,
            session,
            lines: Vec::new(),
            list: ListState::new(0, ListAlignment::Top, px(400.)),
            unfolded: HashSet::new(),
        };
        items.follow(cx);
        items
    }

    pub fn key(&self) -> (Space, SessionId) {
        (self.space, self.session)
    }

    /// Brings the lines up to date. Those that stay keep their place on the screen.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let lines = self.lines_now(cx);
        let same = |(old, new): &(&Line, &Line)| old == new;
        let before = self.lines.iter().zip(&lines).take_while(same).count();
        let after = (self.lines[before..].iter().rev())
            .zip(lines[before..].iter().rev())
            .take_while(same)
            .count();
        let old = before..self.lines.len() - after;
        self.list.splice(old, lines.len() - after - before);
        self.list.remeasure();
        self.lines = lines;
    }

    fn lines_now(&self, cx: &App) -> Vec<Line> {
        let state = self.desk.read(cx);
        let workbench = state.workbench();
        let overview = workbench.overview_for_session(self.session, state.now());
        let mut lines = vec![Line::Bot];
        let needs = overview.needs_you.len();
        lines.extend((needs > 0).then_some(Line::Needs(needs)));
        lines.extend(overview.needs_you.iter().map(|need| match need {
            Need::Decision { item, .. } => Line::Decision(item.id),
            Need::Changes { worker, .. } => Line::Changes(worker.id),
            Need::Session(session) => Line::Dialog(session.id),
            Need::Page { session, request } => Line::Page(session.id, request.wish.clone()),
            Need::Automation { automation, .. } => Line::Failing(automation.id),
            Need::Chain { chain, .. } => Line::Chain(chain.id),
            Need::Mission { mission, .. } => Line::Mission(mission.id),
            Need::Proposal(proposal) => Line::Proposal(proposal.id),
            Need::Unconfirmed { to, messages } => {
                Line::Unconfirmed(*to, messages.iter().map(|message| message.id).collect())
            }
            Need::CutOff(workers) => Line::CutOff(workers.iter().map(|worker| worker.id).collect()),
        }));

        let is_in_mission = |work: &Work| match work {
            Work::Session(session) => workbench
                .mission_of(session.id)
                .is_some_and(|mission| !mission.is_over()),
            Work::Item { item, .. } => workbench
                .mission_with(item)
                .is_some_and(|mission| mission.terms.goal != item.id),
        };
        let work = |works: Vec<Work>| -> Vec<Vec<Line>> {
            let lines = |work| match work {
                Work::Session(session) => vec![Line::Session(session.id)],
                Work::Item { item, workers } => {
                    if workbench
                        .mission_with(item)
                        .is_some_and(|mission| mission.terms.goal == item.id)
                    {
                        return vec![Line::Item(item.id, None)];
                    }
                    match &workers[..] {
                        [] => vec![Line::Item(item.id, None)],
                        [worker] => vec![Line::Item(item.id, Some(worker.id))],
                        several => std::iter::once(Line::Item(item.id, None))
                            .chain(several.iter().map(|worker| Line::Worker(worker.id)))
                            .collect(),
                    }
                }
            };
            works
                .into_iter()
                .filter(|it| !is_in_mission(it))
                .map(lines)
                .collect()
        };
        let is_part = |item: &&mia_domain::Item| {
            item.part
                .as_ref()
                .is_some_and(|part| part.scope != mia_domain::Scope::Goal)
        };
        let closed = |item: &mia_domain::Item| vec![Line::Item(item.id, None)];
        let mut seen_quiet = HashSet::new();
        let quiet_entries: Vec<Vec<Line>> = overview
            .quiet
            .into_iter()
            .chain(
                workbench
                    .homes(self.space)
                    .filter(|home| home.id != self.session),
            )
            .filter(|session| seen_quiet.insert(session.id))
            .map(|session| vec![Line::Session(session.id)])
            .collect();
        let automations = workbench.automations.iter();
        let automations = automations.filter(|it| it.space == self.space);
        let automations = automations.map(|it| vec![Line::Automation(it.id)]);
        for (group, entries) in [
            (Group::InProgress, work(overview.in_progress)),
            (Group::Waiting, work(overview.waiting)),
            (Group::Planned, work(overview.planned)),
            (Group::Quiet, quiet_entries),
            (
                Group::Closed,
                overview
                    .closed
                    .into_iter()
                    .filter(|item| !is_part(item))
                    .map(closed)
                    .collect(),
            ),
            (Group::Automations, automations.collect()),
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
        let active_in_chat = {
            let state = desk.read(cx);
            state
                .current()
                .filter(|session| session.mode == mia_domain::Mode::Chat)
                .and_then(|session| state.question(session.id, cx))
        };
        let card = |card: DecisionCard| div().pb(pt(6.)).child(card).into_any_element();
        let line = match line {
            Line::Bot => {
                let bot = desk.read(cx).workbench().bot(self.space.bot)?.clone();
                self.head(&bot, cx).into_any_element()
            }
            Line::Needs(count) => section_label(l.waits_for_you(), *count, cx)
                .justify_between()
                .into_any_element(),
            Line::Decision(item) => {
                if active_in_chat == Some(Asked::ByItem(*item)) {
                    self.collapsed_decision(*item, cx)?
                } else {
                    let workbench = desk.read(cx).workbench().clone();
                    let item = workbench.item(*item)?;
                    card(entries::decision(desk, item, Shown::InList, window, cx)?)
                }
            }
            Line::Changes(worker) => card(landing::changes(desk, *worker, cx)?),
            Line::Dialog(session) => {
                if matches!(&active_in_chat, Some(Asked::BySession(active, _)) if active == session)
                {
                    self.collapsed_dialog(*session, cx)?
                } else {
                    card(entries::dialog(desk, *session, window, cx)?)
                }
            }
            Line::Page(session, wish) => card(entries::page(desk, *session, wish, cx)?),
            Line::Failing(automation) => card(entries::automation(desk, *automation, cx)?),
            Line::Chain(chain) => card(entries::chain(desk, *chain, Shown::InList, cx)?),
            Line::Mission(mission) => card(entries::mission(desk, *mission, Shown::InList, cx)?),
            Line::Proposal(proposal) => card(entries::proposal(desk, *proposal, cx)?),
            Line::Unconfirmed(to, messages) => card(entries::unconfirmed(desk, *to, messages, cx)?),
            Line::CutOff(workers) => card(entries::cut_off(desk, workers, cx)?),
            Line::Group(group, count) if group.folds() => {
                self.fold(*group, *count, cx).into_any_element()
            }
            Line::Group(group, count) => {
                let label = section_label(l.group(*group), *count, cx);
                label.justify_between().into_any_element()
            }
            Line::Item(item, worker) => entries::item(desk, *item, *worker, cx)?.into_any_element(),
            Line::Worker(session) => div()
                .pl(pt(22.))
                .child(entries::worker(desk, *session, cx)?)
                .into_any_element(),
            Line::Session(session) => entries::session(desk, *session, cx)?.into_any_element(),
            Line::Automation(automation) => {
                let state = desk.read(cx);
                let workbench = state.workbench();
                let automation = workbench.automation(*automation)?;
                let (now, zone) = (state.now(), TimeZone::system());
                automations::row(automation, workbench, now, &zone, desk, cx).into_any_element()
            }
            Line::Nothing => self.nothing(cx).into_any_element(),
            Line::End => div().h(pt(12.)).into_any_element(),
        };
        Some(line)
    }

    /// Who the bot is, with the ways to its profile, to a new item and to a pause.
    fn head(&self, bot: &Bot, cx: &App) -> impl IntoElement + use<> {
        let l = cx.language();
        let tones = Tones::of(bot.portrait.tones(), cx.palette());
        let soft = tones.soft_on_banner();
        let (id, paused, space) = (bot.id, bot.paused, self.space);
        let project = self.desk.read(cx).workbench().project_name(space.project);
        let profile = {
            let desk = self.desk.clone();
            base::Button::new("profile")
                .accessibility_label(l.page(Page::Profile(id)))
                .keyboard_ring(cx)
                .on_click(move |_, _, cx| {
                    desk.update(cx, |desk, cx| desk.go(Page::Profile(id), cx));
                })
                .w_full()
                .min_w_0()
                .justify_start()
                .child(Called::bot(bot, l).drawn(soft).title())
        };
        let new_session = {
            let desk = self.desk.clone();
            icon_button(
                "new-bot-session",
                Icon::NewSession,
                l.new_session_with(&l.bot(bot)),
            )
            .on_click(move |event, _, cx| {
                let beside = event.modifiers().secondary(cx);
                desk.update(cx, |desk, cx| {
                    desk.start_bot_session(space, beside, cx);
                });
            })
        };
        let new_item = {
            let desk = self.desk.clone();
            icon_button("new-item", Icon::Add, l.new_item())
                .on_click(move |_, window, cx| new_item::open(space, &desk, window, cx))
        };
        let pause = match space.project {
            // Only what the bot does there.
            Some(_) if !paused => pause_in(space, &self.desk, cx),
            _ => {
                let desk = self.desk.clone();
                let (icon, name) = match paused {
                    true => (Icon::Play, l.let_it_go_on()),
                    false => (Icon::Pause, l.pause()),
                };
                icon_button("pause", icon, name).on_click(move |_, _, cx| {
                    let paused = !paused;
                    desk.update(cx, |desk, cx| {
                        desk.send(BotCommand::Pause { bot: id, paused }, cx);
                    });
                })
            }
        };
        let actions = [new_session, new_item, pause].map(|it| it.text_color(tones.on_banner));
        let job = div()
            .truncate()
            .second()
            .text_color(soft)
            .child(joined(project.into_iter().chain([bot.job.clone()])));
        let words = div()
            .v_flex()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .h_flex()
                    .w_full()
                    .gap(pt(2.))
                    .child(div().flex_1().min_w_0().child(profile))
                    .children(actions),
            )
            .child(job);
        let banner = Banner::new(bot.portrait, pt(82.), Stands::Right).child(words);
        div().pb(pt(6.)).child(banner)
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
        let items = cx.entity();
        div().pt(pt(6.)).child(
            base::Button::new(ElementId::named_usize("group", group as usize))
                .accessibility_label(format!("{}, {count}", l.group(group)))
                .aria_expanded(unfolded)
                .keyboard_ring(cx)
                .on_click(move |_, _, cx| {
                    items.update(cx, |items, cx| {
                        if !items.unfolded.remove(&group) {
                            items.unfolded.insert(group);
                        }
                        items.follow(cx);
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

    fn collapsed_decision(&self, item_id: ItemId, cx: &App) -> Option<AnyElement> {
        let state = self.desk.read(cx);
        let workbench = state.workbench();
        let item = workbench.item(item_id)?;
        let mia_domain::ItemState::NeedsYou(decision) = item.state() else {
            return None;
        };
        let l = cx.language();
        let title = format!("#{} {}", item.number, item.title);
        let since = l.elapsed(state.now().duration_since(item.since()));
        let desk = self.desk.clone();
        Some(
            crate::Row::new(ElementId::Uuid(item.id.into()), title, move |_, _, cx| {
                desk.update(cx, |desk, cx| desk.open_item(item_id, cx));
            })
            .detail(decision.question.clone())
            .time(since)
            .sign(Some(crate::Sign::NeedsYou))
            .selected(true)
            .into_any_element(),
        )
    }

    fn collapsed_dialog(&self, session_id: SessionId, cx: &App) -> Option<AnyElement> {
        let state = self.desk.read(cx);
        let workbench = state.workbench();
        let session = workbench.session(session_id)?;
        let l = cx.language();
        let title = l.session(session, workbench);
        let detail = state
            .close_look(session_id)
            .and_then(|closeup| closeup.read(cx).live().inquiries.first().cloned())
            .map(|inquiry| match &inquiry.subject {
                mia_domain::Subject::Tool { call, .. } => {
                    call.title.lines().next().unwrap_or_default().to_owned()
                }
                mia_domain::Subject::Decisions(decisions) => decisions
                    .first()
                    .map(|it| it.question.clone())
                    .unwrap_or_default(),
                mia_domain::Subject::Elsewhere { words, .. } => words
                    .clone()
                    .unwrap_or_else(|| l.asks_elsewhere(&state.who(session, cx))),
            })
            .filter(|text| !text.trim().is_empty())
            .unwrap_or_else(|| l.progress(session, state.now()));
        let since = l.elapsed(state.now().duration_since(session.since));
        let desk = self.desk.clone();
        Some(
            crate::Row::new(
                ElementId::Uuid(session_id.into()),
                title,
                move |_, _, cx| {
                    desk.update(cx, |desk, cx| desk.open(session_id, cx));
                },
            )
            .detail(detail)
            .time(since)
            .sign(Some(crate::Sign::NeedsYou))
            .selected(true)
            .into_any_element(),
        )
    }

    fn nothing(&self, cx: &App) -> impl IntoElement {
        let l = cx.language();
        let (space, desk) = (self.space, self.desk.clone());
        let action = button("create-item", l.create_an_item())
            .on_click(move |_, window, cx| new_item::open(space, &desk, window, cx));
        empty_state(l.no_items_yet(), l.what_an_item_is(), cx)
            .w_full()
            .pt(pt(48.))
            .child(div().pt(pt(8.)).child(action))
    }
}

impl Render for BotItems {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let items = cx.weak_entity();
        let lines = list(self.list.clone(), move |nth, window, cx| {
            let line = items.update(cx, |items, cx| {
                let line = items.lines.get(nth)?.clone();
                items.line(&line, window, cx)
            });
            line.ok()
                .flatten()
                .unwrap_or_else(|| div().into_any_element())
        });
        div()
            .id("items")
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
            Group::InProgress => self.items_in_progress(),
            Group::Waiting => self.waits_for_others(),
            Group::Planned => self.items_planned(),
            Group::Quiet => self.other_sessions(),
            Group::Closed => self.items_closed(),
            Group::Automations => self.page(Page::Automations),
        }
    }
}
