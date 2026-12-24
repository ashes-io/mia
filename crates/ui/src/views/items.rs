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
    SessionId, Space, Workbench,
};

use super::new_item;
use crate::{
    ActiveLanguage as _, ActivePalette as _, HEADING, Icon, Language, STRONG, TextSize as _,
    button, empty_state, main_button, pt, section_label, sign, spoken,
    window::{
        desk::{Desk, Shown},
        entries, landing,
        words::joined,
    },
};

/// The item that is worked on in the current session or that the user has opened. In the Home of
/// a bot, all the items of that bot.
pub fn open(desk: &Entity<Desk>, _: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        cx.observe(desk, |_, _, cx| cx.notify()).detach();
        Items(desk.clone())
    })
    .into()
}

/// Whether the item of the session waits for the user, who may decide it here.
pub fn matters(workbench: &Workbench, session: &Session) -> bool {
    let item = session.item().and_then(|item| workbench.item(item));
    item.is_some_and(|item| matches!(item.state(), ItemState::NeedsYou(_)))
}

struct Items(Entity<Desk>);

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
        let l = cx.language();
        let workbench = self.0.read(cx).workbench().clone();
        let Some(known) = workbench.item(item) else {
            return;
        };
        let at_it = workbench.workers(item).filter(|it| it.has_open_job());
        let at_it: Vec<SessionId> = at_it.map(|worker| worker.id).collect();
        let desk = self.0.clone();
        if at_it.is_empty() {
            return desk.update(cx, |desk, cx| desk.send(end.command(item), cx));
        }
        let (number, count) = (known.number, at_it.len());
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let (desk, at_it) = (desk.clone(), at_it.clone());
            dialog
                .confirm()
                .title(l.end_question(end, number))
                .description(l.still_at_it(count))
                .button_props(
                    DialogButtonProps::default()
                        .ok_text(l.stop_and_end(end))
                        .cancel_text(l.pick("Let it go on", "让它继续")),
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
        let is_at_home = (self.0.read(cx).current())
            .is_some_and(|session| matches!(session.role, SessionRole::Home(_)));
        let back = is_at_home.then(|| {
            let desk = self.0.clone();
            let name = l.pick("All items", "全部事项");
            div().flex().ml(pt(-6.)).child(
                button("all", name)
                    .icon(Icon::Back.regular())
                    .ghost()
                    .px(pt(6.))
                    .on_click(move |_, _, cx| desk.update(cx, Desk::leave_item)),
            )
        });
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
                    .child(spoken(l.standing(item)).second().text_color(p.faint)),
            );
        let done_means = item.done_means.trim();
        let done_means = (!done_means.is_empty()).then(|| {
            div()
                .v_flex()
                .gap(pt(2.))
                .child(
                    spoken(l.pick("Done when", "怎样算完成"))
                        .label()
                        .text_color(p.faint),
                )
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
                .child(section_label(
                    l.pick("Sessions", "会话"),
                    sessions.len(),
                    cx,
                ))
                .children(
                    sessions
                        .into_iter()
                        .filter_map(|session| entries::session(&self.0, session, cx)),
                )
        });
        let question = entries::decision(&self.0, item, Shown::InPlace, window, cx);
        // A question of the bot stands for the changes as well.
        let undecided = workbench.workers(item.id).filter(|it| it.is_undecided());
        let changes: Vec<_> = undecided
            .filter(|_| question.is_none())
            .filter_map(|worker| landing::changes(&self.0, worker.id, cx))
            .collect();
        div()
            .v_flex()
            .gap(pt(12.))
            .children(back)
            .child(title)
            .children(done_means)
            .children(question)
            .children(changes)
            .child(self.deeds(item, cx))
            .children(sessions)
            .children(history(item, cx))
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
            let begin = begin(&self.0);
            return row.child(
                button("reopen", l.pick("Take it up again", "重新开始"))
                    .on_click(move |_, _, cx| begin(Some(ItemCommand::Reopen(id)), cx)),
            );
        }
        let begin = matches!(item.state(), ItemState::Planned).then(|| {
            let begin = begin(&self.0);
            main_button("begin", l.pick("Begin now", "现在开始"))
                .on_click(move |_, _, cx| begin(None, cx))
        });
        let end = |id_of_button: &'static str, name: &'static str, end: End| {
            button(id_of_button, name).on_click(cx.listener(move |items, _, window, cx| {
                items.end(id, end, window, cx);
            }))
        };
        row.children(begin)
            .child(end("finish", l.pick("It is done", "已经完成"), End::Finish))
            .child(end("cancel", l.pick("Drop it", "不做了"), End::Cancel))
    }

    /// All the items of a bot, the open ones first.
    fn all(
        &self,
        space: Space,
        workbench: &Workbench,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let l = cx.language();
        let items = workbench.items.iter().filter(|item| item.owner == space);
        let (closed, open): (Vec<&Item>, Vec<&Item>) = items.rev().partition(|it| it.is_closed());
        let group = |name: &'static str, items: Vec<&Item>| {
            (!items.is_empty()).then(|| {
                let rows = items.iter().filter_map(|item| {
                    let worker = workbench.workers(item.id).next_back();
                    entries::item(&self.0, item.id, worker.map(|it| it.id), cx)
                });
                div()
                    .v_flex()
                    .mx(pt(-8.))
                    .child(section_label(name, items.len(), cx))
                    .children(rows)
            })
        };
        let none = (open.is_empty() && closed.is_empty()).then(|| {
            let title = l.pick("No items yet", "还没有事项");
            let hint = l.pick(
                "An item is work that is followed until it is done. Your bot creates them, and \
                 so can you.",
                "事项是一直跟到完成的事。bot 会自己建，你也可以建。",
            );
            empty_state(title, hint, cx).w_full().py(pt(32.))
        });
        let desk = self.0.clone();
        let new = button("new-item", l.pick("New item", "新事项"))
            .icon(Icon::Add.regular())
            .on_click(move |_, window, cx| new_item::open(space, &desk, window, cx));
        div()
            .v_flex()
            .gap(pt(8.))
            .child(div().flex().child(new))
            .children(none)
            .children(group(l.pick("Open", "没结束的"), open))
            .children(group(l.pick("Closed", "已结束"), closed))
    }
}

/// What has happened to an item, the newest first, unless there is nothing to tell.
fn history(item: &Item, cx: &App) -> Option<impl IntoElement + use<>> {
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
            (words, at, answer.map(|answer| l.your_answer(answer)))
        })
        .collect();
    steps.reverse();
    let last = steps.len() - 1;
    let now = Timestamp::now();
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
            .aria_label(l.pick("History", "经过"))
            .test_support()
            .v_flex()
            .gap(pt(6.))
            .child(
                div()
                    .label()
                    .font_weight(STRONG)
                    .text_color(p.faint)
                    .child(l.pick("History", "经过")),
            )
            .child(div().v_flex().children(steps)),
    )
}

impl Render for Items {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let desk = self.0.read(cx);
        let workbench = desk.workbench().clone();
        let role = desk.current().map(|session| session.role);
        let item = desk.item().map(|item| item.id);
        let content = match (item.and_then(|item| workbench.item(item)), role) {
            (Some(item), _) => self.item(item, &workbench, window, cx).into_any_element(),
            (None, Some(SessionRole::Home(space))) => {
                self.all(space, &workbench, cx).into_any_element()
            }
            _ => {
                let title = l.pick("No item", "没有事项");
                let hint = l.pick(
                    "This session is not part of tracked work.",
                    "这个会话不属于任何事项。",
                );
                return empty_state(title, hint, cx).size_full().into_any_element();
            }
        };
        div()
            .id("item")
            .test_support()
            .size_full()
            .overflow_y_scroll()
            .p(pt(12.))
            .child(content)
            .into_any_element()
    }
}

impl Language {
    /// Which item it is and how it stands, on one line.
    fn standing(self, item: &Item) -> SharedString {
        let state = match item.state() {
            ItemState::Planned => self.pick("Planned", "计划中"),
            ItemState::InProgress => self.pick("In progress", "进行中"),
            ItemState::Waiting { .. } => self.pick("Waiting", "等待外部"),
            ItemState::NeedsYou(_) => self.pick("Needs you", "等你决定"),
            ItemState::Done => self.pick("Done", "已完成"),
            ItemState::Canceled => self.pick("Canceled", "已取消"),
        };
        let time = self.elapsed(Timestamp::now().duration_since(item.since()));
        joined([&format!("#{}", item.number), state, &time]).into()
    }

    fn what_happened(self, state: &ItemState, has_begun: bool) -> SharedString {
        match state {
            ItemState::Planned => self.pick("Noted down", "记下来了").into(),
            ItemState::InProgress if has_begun => self.pick("Went on", "继续进行").into(),
            ItemState::InProgress => self.pick("Began", "开始进行").into(),
            ItemState::Waiting { on } => self.waiting_for(on).into(),
            ItemState::NeedsYou(Decision { question, .. }) => match self {
                Self::English => format!("Asked you: {question}"),
                Self::Chinese => format!("问你：{question}"),
            }
            .into(),
            ItemState::Done => self.pick("Done", "完成").into(),
            ItemState::Canceled => self.pick("Canceled", "取消").into(),
        }
    }

    pub fn your_answer(self, answer: &str) -> String {
        match self {
            Self::English => format!("You: {answer}"),
            Self::Chinese => format!("你：{answer}"),
        }
    }

    fn end_question(self, end: End, number: u32) -> String {
        match (self, end) {
            (Self::English, End::Finish) => format!("Is #{number} done?"),
            (Self::English, End::Cancel) => format!("Drop #{number}?"),
            (Self::Chinese, End::Finish) => format!("#{number} 已经完成了？"),
            (Self::Chinese, End::Cancel) => format!("#{number} 不做了？"),
        }
    }

    fn still_at_it(self, workers: usize) -> String {
        match (self, workers) {
            (Self::English, 1) => {
                "A worker is still at it and will be stopped. What it has changed so far stays in \
                 its worktree."
                    .into()
            }
            (Self::English, _) => format!(
                "{workers} workers are still at it and will be stopped. What they have changed so \
                 far stays in their worktrees."
            ),
            (Self::Chinese, _) => format!(
                "还有 {workers} 个 worker 在做，会被停下。它们已经改的东西留在各自的 worktree 里。"
            ),
        }
    }

    fn stop_and_end(self, end: End) -> &'static str {
        match end {
            End::Finish => self.pick("Stop it, and it is done", "停下并标为完成"),
            End::Cancel => self.pick("Stop it and drop the item", "停下，不做了"),
        }
    }
}
