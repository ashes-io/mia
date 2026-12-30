use gpui_kit::{
    component::{
        StyledExt as _, WindowExt as _, button::ButtonVariants as _, dialog::DialogButtonProps,
    },
    prelude::*,
    *,
};
use jiff::Timestamp;
use mia_domain::{
    Decision, Item, ItemCommand, ItemId, ItemState, Role as SessionRole, Session, SessionCommand,
    SessionId, Workbench,
};

use super::{bot_items::BotItems, mission_panel::MissionPanel};
use crate::{
    ActiveLanguage as _, ActivePalette as _, HEADING, Icon, Language, STRONG, TextSize as _,
    button, main_button, pt, section_label, sign, spoken,
    window::{
        desk::{Desk, Shown},
        entries, landing,
        pane::Content,
        words::joined,
    },
};

/// The item that is worked on in the current session or that the user has opened, or else all that
/// the bot of the session has to do.
pub fn open(desk: &Entity<Desk>, _: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        cx.observe(desk, |_, _, cx| cx.notify()).detach();
        Items {
            desk: desk.clone(),
            all: None,
            mission: None,
        }
    })
    .into()
}

struct Items {
    desk: Entity<Desk>,
    /// Kept while an item is open, so that the list is found as it was left.
    all: Option<Entity<BotItems>>,
    mission: Option<Entity<MissionPanel>>,
}

/// How the user ends the work on an item.
#[derive(Clone, Copy)]
enum End {
    Finish,
    Cancel,
}

impl End {
    fn command(self, item: ItemId) -> ItemCommand {
        match self {
            Self::Finish => ItemCommand::Finish(item),
            Self::Cancel => ItemCommand::Cancel(item),
        }
    }
}

impl Items {
    /// Ends the work on an item. Workers that are still at it are stopped, if the user agrees.
    fn end(&self, item: ItemId, end: End, window: &mut Window, cx: &mut App) {
        let workbench = self.desk.read(cx).workbench().clone();
        let Some(known) = workbench.item(item) else {
            return;
        };
        let at_it = workbench.workers(item).filter(|it| it.has_open_job());
        let at_it: Vec<SessionId> = at_it.map(|worker| worker.id).collect();
        let desk = self.desk.clone();
        if at_it.is_empty() {
            return desk.update(cx, |desk, cx| desk.send(end.command(item), cx));
        }
        let (number, count) = (known.number, at_it.len());
        window.open_alert_dialog(cx, move |dialog, _, cx| {
            let l = cx.language();
            let (desk, at_it) = (desk.clone(), at_it.clone());
            dialog
                .confirm()
                .title(l.end_question(end, number))
                .description(l.still_at_it(count))
                .button_props(
                    DialogButtonProps::default()
                        .ok_text(l.stop_and_end(end))
                        .cancel_text(l.let_it_go_on()),
                )
                .on_ok(move |_, _, cx| {
                    desk.update(cx, |desk, cx| {
                        for worker in &at_it {
                            desk.send(SessionCommand::Stop(*worker), cx);
                        }
                        desk.send(end.command(item), cx);
                    });
                    true
                })
        });
    }

    /// Everything about one item.
    fn item(
        &self,
        item: &Item,
        workbench: &Workbench,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let l = cx.language();
        let p = cx.palette();
        let back = {
            let desk = self.desk.clone();
            button("all", l.all_items())
                .icon(Icon::Back.regular())
                .ghost()
                .px(pt(6.))
                .on_click(move |_, _, cx| desk.update(cx, Desk::leave_item))
        };
        let back = div().flex().ml(pt(-6.)).child(back);
        let title = div()
            .flex()
            .gap(pt(8.))
            .child(
                div()
                    .flex_none()
                    .pt(pt(3.5))
                    .child(sign(item.state(), pt(14.), cx)),
            )
            .child(
                div()
                    .v_flex()
                    .min_w_0()
                    .gap(pt(1.))
                    .child(spoken(item.title.clone()).title().font_weight(HEADING))
                    .child(
                        spoken(l.standing(item, self.desk.read(cx).now()))
                            .second()
                            .text_color(p.faint),
                    ),
            );
        let done_means = item.done_means.trim();
        let done_means = (!done_means.is_empty()).then(|| {
            div()
                .v_flex()
                .gap(pt(2.))
                .child(spoken(l.done_when()).label().text_color(p.faint))
                .child(
                    spoken(done_means.to_owned())
                        .list()
                        .line_height(relative(1.5))
                        .text_color(p.soft),
                )
        });
        let sessions: Vec<_> = workbench.workers(item.id).map(|it| it.id).collect();
        let sessions = (!sessions.is_empty()).then(|| {
            div()
                .v_flex()
                .mx(pt(-8.))
                .child(section_label(l.its_sessions(), sessions.len(), cx))
                .children(
                    sessions
                        .into_iter()
                        .filter_map(|session| entries::session(&self.desk, session, cx)),
                )
        });
        let question = entries::decision(&self.desk, item, Shown::InPlace, window, cx);
        // A question of the bot stands for the changes as well.
        let undecided = workbench.workers(item.id).filter(|it| it.is_undecided());
        let changes: Vec<_> = undecided
            .filter(|_| question.is_none())
            .filter_map(|worker| landing::changes(&self.desk, worker.id, cx))
            .collect();
        div()
            .v_flex()
            .gap(pt(12.))
            .child(back)
            .child(title)
            .children(done_means)
            .children(question)
            .children(changes)
            .child(self.deeds(item, cx))
            .children(sessions)
            .children(history(item, self.desk.read(cx).now(), cx))
    }

    /// What the user can do about an item beside answering it.
    fn deeds(&self, item: &Item, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = cx.language();
        let id = item.id;
        let row = div().flex().flex_wrap().gap(pt(6.));
        let begin = |desk: &Entity<Desk>| {
            let desk = desk.clone();
            move |first: Option<ItemCommand>, cx: &mut App| {
                desk.update(cx, |desk, cx| {
                    for command in first.into_iter().chain([ItemCommand::Begin(id)]) {
                        desk.send(command, cx);
                    }
                });
            }
        };
        if item.is_closed() {
            let begin = begin(&self.desk);
            return row.child(
                button("reopen", l.take_it_up_again())
                    .on_click(move |_, _, cx| begin(Some(ItemCommand::Reopen(id)), cx)),
            );
        }
        let begin = matches!(item.state(), ItemState::Planned).then(|| {
            let begin = begin(&self.desk);
            main_button("begin", l.begin_now()).on_click(move |_, _, cx| begin(None, cx))
        });
        let end = |id_of_button: &'static str, name: &'static str, end: End| {
            button(id_of_button, name).on_click(cx.listener(move |items, _, window, cx| {
                items.end(id, end, window, cx);
            }))
        };
        row.children(begin)
            .child(end("finish", l.it_is_done(), End::Finish))
            .child(end("cancel", l.drop_it(), End::Cancel))
    }
}

/// What has happened to an item, the newest first, unless there is nothing to tell.
fn history(item: &Item, now: Timestamp, cx: &App) -> Option<impl IntoElement + use<>> {
    let l = cx.language();
    let p = cx.palette();
    if item.past().is_empty() {
        return None;
    }
    let mut has_begun = false;
    let past = item.past().iter();
    let past = past.map(|past| (&past.state, past.since, past.answer.as_deref()));
    let mut steps: Vec<_> = past
        .chain([(item.state(), item.since(), None)])
        .map(|(state, at, answer)| {
            let words = l.what_happened(state, has_begun);
            has_begun |= *state == ItemState::InProgress;
            (words, at, answer.map(|answer| l.you_decided(answer)))
        })
        .collect();
    steps.reverse();
    let last = steps.len() - 1;
    let steps = steps
        .into_iter()
        .enumerate()
        .map(|(nth, (words, at, answer))| {
            // A thread that ends at how things stand now, with a knot for every step before.
            let knot = match nth {
                0 => sign(item.state(), pt(14.), cx),
                _ => div()
                    .absolute()
                    .top(pt(6.))
                    .left(pt(4.))
                    .size(pt(6.))
                    .rounded_full()
                    .bg(p.track)
                    .into_any_element(),
            };
            let thread = div()
                .relative()
                .flex_none()
                .w(pt(14.))
                .pt(pt(2.))
                .child(
                    div()
                        .absolute()
                        .left(pt(6.5))
                        .w(pt(1.))
                        .top(if nth == 0 { pt(18.) } else { pt(0.) })
                        .when(nth < last, |it| it.bottom_0())
                        .when(nth == last, |it| it.h(pt(6.)))
                        .bg(p.line),
                )
                .child(knot);
            let time = l.elapsed(now.duration_since(at));
            div()
                .flex()
                .gap(pt(8.))
                .child(thread)
                .child(
                    div()
                        .v_flex()
                        .flex_1()
                        .min_w_0()
                        .pb(pt(8.))
                        .gap(pt(2.))
                        .child(spoken(words).list())
                        .children(answer.map(|it| spoken(it).list().text_color(p.soft))),
                )
                .child(div().flex_none().label().text_color(p.faint).child(time))
        });
    Some(
        div()
            .id("history")
            .role(Role::Group)
            .aria_label(l.history())
            .test_support()
            .v_flex()
            .gap(pt(6.))
            .child(
                div()
                    .label()
                    .font_weight(STRONG)
                    .text_color(p.faint)
                    .child(l.history()),
            )
            .child(div().v_flex().children(steps)),
    )
}

impl Render for Items {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if matches!(self.desk.read(cx).shown(), Some(Content::Mission { .. })) {
            let panel = self
                .mission
                .get_or_insert_with(|| cx.new(|cx| MissionPanel::new(&self.desk, cx)))
                .clone();
            return div().size_full().child(panel).into_any_element();
        }
        let desk = self.desk.read(cx);
        let workbench = desk.workbench().clone();
        let space = desk.space();
        if let Some(item) = desk.item().and_then(|item| workbench.item(item.id)) {
            let item = self.item(item, &workbench, window, cx);
            return div()
                .id("item")
                .test_support()
                .size_full()
                .overflow_y_scroll()
                .p(pt(12.))
                .child(item)
                .into_any_element();
        }
        let current = desk.current().map(|session| line_root(session, &workbench));
        let key = space.zip(current);
        self.all.take_if(|all| Some(all.read(cx).key()) != key);
        if let (None, Some((space, session))) = (&self.all, key) {
            self.all = Some(cx.new(|cx| BotItems::new(space, session, &self.desk, cx)));
        }
        div()
            .size_full()
            .children(self.all.clone())
            .into_any_element()
    }
}

/// The top-level session that anchors `session`'s line of work: a Home session anchors itself,
/// while a Worker inherits its mission owner or spawning parent (or the space's primary Home for
/// legacy workers without a recorded parent).
fn line_root(session: &Session, workbench: &Workbench) -> SessionId {
    match session.role {
        SessionRole::Worker { space, parent, .. } => workbench
            .mission_of(session.id)
            .and_then(|mission| workbench.mission_owner_session(mission))
            .map(|owner| owner.id)
            .or(parent)
            .or_else(|| workbench.home(space).map(|home| home.id))
            .unwrap_or(session.id),
        _ => session.id,
    }
}

impl Language {
    /// Which item it is and how it stands, on one line.
    fn standing(self, item: &Item, now: Timestamp) -> SharedString {
        let state = match item.state() {
            ItemState::Planned => self.planned(),
            ItemState::InProgress => self.in_progress(),
            ItemState::Waiting { .. } => self.waits_for_others(),
            ItemState::NeedsYou(_) => self.needs_you_now(),
            ItemState::Done => self.items_done(),
            ItemState::Canceled => self.canceled(),
        };
        let time = self.elapsed(now.duration_since(item.since()));
        joined([&format!("#{}", item.number), state, &time]).into()
    }

    fn what_happened(self, state: &ItemState, has_begun: bool) -> SharedString {
        match state {
            ItemState::Planned => self.noted_down().into(),
            ItemState::InProgress if has_begun => self.went_on().into(),
            ItemState::InProgress => self.began().into(),
            ItemState::Waiting { on } => self.waiting_for(on).into(),
            ItemState::NeedsYou(Decision { question, .. }) => self.asked_you(question).into(),
            ItemState::Done => self.items_done().into(),
            ItemState::Canceled => self.canceled().into(),
        }
    }

    fn end_question(self, end: End, number: u32) -> String {
        let number = number.to_string();
        match end {
            End::Finish => self.is_it_done(&number),
            End::Cancel => self.drop_this(&number),
        }
    }

    fn stop_and_end(self, end: End) -> &'static str {
        match end {
            End::Finish => self.stop_it_as_done(),
            End::Cancel => self.stop_and_drop_it(),
        }
    }
}
