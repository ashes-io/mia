use std::collections::HashMap;

use gpui_kit::{
    assets::IconName,
    component::{Icon, StyledExt as _, WindowExt as _, dialog::DialogButtonProps},
    prelude::*,
    *,
};
use jiff::{Timestamp, tz::TimeZone};
use mia_domain::{
    Automation, AutomationCommand, AutomationId, BotId, Eyes, Planner, Run, Wake, Workbench,
};

use self::editor::Editor;
use super::{has_room_for_both, side_by_side};
use crate::{
    ActiveLanguage as _, ActivePalette as _, BotFace, Language, Row, TextSize as _, button,
    empty_state, form_name, heading, icon_button,
    language::amid,
    main_button, problem_note, section_label, spoken,
    window::{
        desk::{Desk, Page, Place, Subject},
        entries,
        words::joined,
    },
};

mod editor;
mod when;
mod words;

/// How many runs the history shows.
const RUNS: u32 = 50;

/// The rules that wake bots, and what came of them.
pub fn open(desk: &Entity<Desk>, _: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        cx.observe(desk, |_, _, cx| cx.notify()).detach();
        Automations {
            desk: desk.clone(),
            details: HashMap::new(),
        }
    })
    .into()
}

struct Automations {
    desk: Entity<Desk>,
    /// The one on screen, and those in which the user has not saved yet what they have changed.
    details: HashMap<Subject, Entity<Detail>>,
}

impl Automations {
    fn detail(
        &mut self,
        subject: Subject,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<Detail> {
        self.details.retain(|other, detail| {
            *other == subject || detail.read(cx).editor.read(cx).is_changed(cx)
        });
        let detail = self.details.entry(subject);
        detail
            .or_insert_with(|| cx.new(|cx| Detail::new(subject, &self.desk, window, cx)))
            .clone()
    }

    fn list(&self, shown: Option<Subject>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = cx.language();
        let workbench = self.desk.read(cx).workbench().clone();
        let (now, zone) = (Timestamp::now(), TimeZone::system());
        let mut groups: [Vec<&Automation>; 3] = Default::default();
        for automation in &workbench.automations {
            let group = match automation {
                it if it.complaint().is_some() => 0,
                it if it.paused => 2,
                _ => 1,
            };
            groups[group].push(automation);
        }
        // Whatever waits for something to happen comes after what has a time.
        groups[1].sort_by_key(|it| {
            let next = it.next_run(&zone);
            (next.is_none(), next)
        });
        let names = [
            l.pick("Fail", "没能运行"),
            l.pick("Planned", "计划中"),
            l.pick("Paused", "已暂停"),
        ];
        let groups = groups.into_iter().zip(names);
        let groups = groups.filter(|(automations, _)| !automations.is_empty());
        let groups = groups.map(|(automations, name)| {
            let rows = automations.iter().map(|automation| {
                let is_shown = shown == Some(Subject::Automation(automation.id));
                row(automation, &workbench, now, &zone, &self.desk, cx).selected(is_shown)
            });
            div()
                .v_flex()
                .child(section_label(name, automations.len(), cx))
                .children(rows)
        });
        let desk = self.desk.clone();
        let new = icon_button(
            "new-automation",
            IconName::Plus,
            l.pick("New automation", "新自动化"),
        );
        let new = new.on_click(move |_, _, cx| {
            desk.update(cx, |desk, cx| desk.begin_automation(None, cx));
        });
        div()
            .v_flex()
            .size_full()
            .child(
                div()
                    .h_flex()
                    .pl(px(20.))
                    .pr(px(10.))
                    .pt(px(14.))
                    .child(heading(l.pick("Automations", "自动化")).flex_1())
                    .child(new),
            )
            .child(
                div()
                    .id("automations")
                    .role(Role::List)
                    .aria_label(l.pick("Automations", "自动化"))
                    .test_support()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(8.))
                    .pb(px(14.))
                    .children(groups),
            )
    }

    /// What stands there as long as nothing wakes any bot.
    fn nothing(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = cx.language();
        let has_bots = !self.desk.read(cx).workbench().bots.is_empty();
        let title = l.pick("No automations yet", "还没有自动化");
        let hint = match has_bots {
            true => l.pick(
                "An automation wakes a bot by itself: every morning, once in an hour, or when \
                 something happens on GitHub. A bot can also set one for itself.",
                "自动化会自己唤醒 bot：每天早上、每隔一小时，或者 GitHub 上有事发生时。bot 也能给自己定。",
            ),
            false => l.pick(
                "An automation wakes a bot by itself, and there is no bot yet.",
                "自动化会自己唤醒 bot，但现在还没有 bot。",
            ),
        };
        let desk = self.desk.clone();
        let begin = match has_bots {
            true => main_button("new-automation", l.pick("New automation", "新自动化")),
            false => main_button("new-bot", l.pick("Create a bot", "新建 bot")),
        };
        let begin = begin.on_click(move |_, _, cx| {
            desk.update(cx, |desk, cx| match has_bots {
                true => desk.begin_automation(None, cx),
                false => desk.go(Place::Page(Page::NewBot), cx),
            });
        });
        div()
            .v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap(px(16.))
            .child(empty_state(title, hint, cx))
            .child(begin)
    }
}

impl Render for Automations {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.desk.read(cx);
        let workbench = state.workbench().clone();
        let subject = state.subject();
        if workbench.automations.is_empty() && subject.is_none() {
            return self.nothing(cx).into_any_element();
        }
        let has_room = has_room_for_both(window);
        let zone = TimeZone::system();
        let first = || {
            // Whichever comes at the top of the list.
            let known = workbench.automations.iter();
            let first = known.min_by_key(|it| {
                let next = it.next_run(&zone);
                (it.complaint().is_none(), it.paused, next.is_none(), next)
            });
            first.map(|it| Subject::Automation(it.id))
        };
        let shown = subject.or_else(|| has_room.then(first).flatten());
        let detail = shown.map(|subject| self.detail(subject, window, cx));
        let list = (has_room || detail.is_none()).then(|| self.list(shown, cx));
        side_by_side(list, detail, cx).into_any_element()
    }
}

/// An automation in a list: whom it wakes for what, and when the next time.
pub fn row(
    automation: &Automation,
    workbench: &Workbench,
    now: Timestamp,
    zone: &TimeZone,
    desk: &Entity<Desk>,
    cx: &App,
) -> Row {
    let l = cx.language();
    let complaint = automation.complaint();
    let detail = match complaint {
        Some(setback) => l.failure(&setback.failure),
        None => l.wake(&automation.plan.wake, now, zone).into(),
    };
    let eyes = match (complaint, automation.is_running()) {
        (Some(_), _) => Eyes::Failed,
        (None, true) => Eyes::Working,
        (None, false) => Eyes::Idle,
    };
    let next = match automation.is_running() {
        true => Some(l.pick("at work", "进行中").into()),
        false => automation.next_run(zone).map(|at| l.soon(at, now, zone)),
    };
    let (id, desk) = (automation.id, desk.clone());
    let row = Row::new(
        ElementId::Uuid(id.into()),
        automation.plan.name.clone(),
        move |_, _, cx| desk.update(cx, |desk, cx| desk.open_automation(id, cx)),
    );
    let row = row.icon(entries::owner(automation.bot, eyes, workbench));
    let row = row.detail(detail);
    match next {
        Some(next) => row.time(next),
        None => row,
    }
}

/// One automation, or the one that the user is about to create.
struct Detail {
    desk: Entity<Desk>,
    subject: Subject,
    editor: Entity<Editor>,
    runs: Vec<Run>,
    /// The latest run when `runs` were asked for.
    latest: Option<Run>,
    looking: Option<Task<()>>,
}

impl Detail {
    fn new(
        subject: Subject,
        desk: &Entity<Desk>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe_in(desk, window, |this, _, window, cx| this.follow(window, cx))
            .detach();
        let editor = editor(subject, desk, window, cx);
        if let Subject::NewAutomation(_) = subject {
            editor.update(cx, |editor, cx| editor.focus(window, cx));
        }
        cx.observe(&editor, |_, _, cx| cx.notify()).detach();
        let mut detail = Self {
            desk: desk.clone(),
            subject,
            editor,
            runs: Vec::new(),
            latest: None,
            looking: None,
        };
        detail.look(cx);
        detail
    }

    fn automation<'a>(&self, cx: &'a App) -> Option<&'a Automation> {
        let Subject::Automation(id) = self.subject else {
            return None;
        };
        self.desk.read(cx).workbench().automation(id)
    }

    /// Takes in what mia knows now, without touching what the user is changing.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(automation) = self.automation(cx) {
            let is_news = self.editor.read(cx).before() != Some(&automation.plan);
            if is_news && !self.editor.read(cx).is_changed(cx) {
                self.fill_in(window, cx);
            }
            self.look(cx);
        }
        cx.notify();
    }

    /// Puts all fields back to what mia knows.
    fn fill_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor = editor(self.subject, &self.desk, window, cx);
        cx.observe(&self.editor, |_, _, cx| cx.notify()).detach();
        cx.notify();
    }

    /// Asks for the history when something has been added to it.
    fn look(&mut self, cx: &mut Context<Self>) {
        let Some(automation) = self.automation(cx) else {
            return;
        };
        if automation.run == self.latest {
            return;
        }
        self.latest = automation.run.clone();
        let host = self.desk.read(cx).host().clone();
        let runs = host.runs(automation.id, RUNS, cx);
        self.looking = Some(cx.spawn(async move |this, cx| {
            // Without an answer the ones that are known stay.
            let Ok(runs) = runs.await else { return };
            this.update(cx, |this, cx| {
                this.runs = runs;
                cx.notify();
            })
            .ok();
        }));
    }

    fn delete(&self, id: AutomationId, name: &str, window: &mut Window, cx: &mut App) {
        let l = cx.language();
        let desk = self.desk.clone();
        let title = l.delete_automation(name);
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let desk = desk.clone();
            dialog
                .confirm()
                .title(title.clone())
                .description(l.pick(
                    "Its plan and its history go. The sessions it has opened stay.",
                    "它的计划和历史会删掉，它开过的会话都留着。",
                ))
                .button_props(
                    DialogButtonProps::default()
                        .ok_text(l.pick("Delete it", "删除"))
                        .cancel_text(l.pick("Keep it", "保留")),
                )
                .on_ok(move |_, _, cx| {
                    desk.update(cx, |desk, cx| desk.send(AutomationCommand::Delete(id), cx));
                    true
                })
        });
    }

    /// Whose it is and how it stands, with what the user can do now.
    fn head(&self, automation: &Automation, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = cx.language();
        let p = cx.palette();
        let workbench = self.desk.read(cx).workbench();
        let (now, zone) = (Timestamp::now(), TimeZone::system());
        let bot = workbench.bot(automation.bot);
        let face = bot.map(|bot| {
            let eyes = workbench.eyes(bot, now);
            BotFace::new("face", bot.face, eyes, px(38.))
        });
        let name = bot.map(|bot| l.bot(bot)).unwrap_or_default();
        let whose = match automation.planned_by {
            Planner::User => name.clone(),
            Planner::Bot => l.planned_itself(&name),
        };
        let (id, paused, is_running) = (automation.id, automation.paused, automation.is_running());
        let next = match (&automation.plan.wake, automation.next_run(&zone)) {
            _ if is_running => l.pick("At work now", "正在进行").into(),
            _ if paused => l
                .pick(
                    "Paused. It only runs when you start it.",
                    "已暂停，只有你启动时才运行。",
                )
                .into(),
            (Wake::On(_), _) => l.pick("Waits for the next event", "等下一件事发生").into(),
            (Wake::At { .. }, Some(at)) => l.next_time(at, now, &zone),
            (Wake::At { .. }, None) => l.pick("Its time is over", "时间已经过去了").into(),
        };
        let trouble = automation.complaint().map(|setback| {
            div()
                .v_flex()
                .gap(px(2.))
                .child(problem_note(l.failure(&setback.failure), cx))
                .child(
                    spoken(l.tried(setback, now, &zone))
                        .label()
                        .text_color(p.faint),
                )
        });
        let send = |command: AutomationCommand| {
            let desk = self.desk.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                desk.update(cx, |desk, cx| desk.send(command.clone(), cx));
            }
        };
        let run = button("run-now", l.pick("Run it now", "现在运行"))
            .icon(Icon::new(IconName::Play))
            .on_click(send(AutomationCommand::RunNow(id)));
        let (icon, words) = match paused {
            true => (IconName::RotateCcw, l.pick("Let it go on", "让它继续")),
            false => (IconName::Pause, l.pick("Pause", "暂停")),
        };
        let pause =
            button("pause", words)
                .icon(Icon::new(icon))
                .on_click(send(AutomationCommand::Pause {
                    automation: id,
                    paused: !paused,
                }));
        let title = SharedString::from(automation.plan.name.clone());
        let delete = button("delete", l.pick("Delete…", "删除…"))
            .icon(Icon::new(IconName::Trash))
            .on_click(cx.listener({
                let title = title.clone();
                move |this, _, window, cx| this.delete(id, &title, window, cx)
            }));
        div()
            .v_flex()
            .gap(px(14.))
            .child(
                div().h_flex().gap(px(12.)).children(face).child(
                    div()
                        .v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(heading(title))
                        .child(spoken(joined([whose, next])).list().text_color(p.soft)),
                ),
            )
            .children(trouble)
            .child(
                div()
                    .h_flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .children((!is_running).then_some(run))
                    .child(pause)
                    .child(delete),
            )
    }

    /// The plan, with what saves it at the end of its name.
    fn plan(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = cx.language();
        let discard = cx.listener(|this, _: &ClickEvent, window, cx| {
            this.fill_in(window, cx);
            if let Subject::NewAutomation(_) = this.subject {
                this.desk.update(cx, Desk::leave_automation);
            }
        });
        let buttons = (self.editor).update(cx, |editor, cx| editor.buttons(discard, cx));
        let name = match self.subject {
            Subject::Automation(_) => l.pick("Plan", "计划"),
            Subject::NewAutomation(_) => l.pick("New automation", "新自动化"),
        };
        div()
            .v_flex()
            .gap(px(10.))
            .child(
                div()
                    .h_flex()
                    .items_end()
                    .min_h(px(38.))
                    .child(form_name(name, None, cx).flex_1())
                    .children(buttons),
            )
            .child(self.editor.clone())
    }

    fn history(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let l = cx.language();
        let p = cx.palette();
        if self.runs.is_empty() {
            return None;
        }
        let workbench = self.desk.read(cx).workbench().clone();
        let (now, zone) = (Timestamp::now(), TimeZone::system());
        let runs = self.runs.iter().enumerate().map(|(nth, run)| {
            let session = run.session().filter(|id| workbench.session(*id).is_some());
            let by_hand = run
                .by_hand
                .then(|| l.pick("Started by you", "由你启动").to_owned());
            let events = run.events.iter().map(|event| {
                let what = l.event(event.kind);
                joined([&format!("#{} {}", event.number, event.title), what])
            });
            let about = by_hand.map(SharedString::from).into_iter().chain(events);
            let about = about.map(|it| spoken(it).label().text_color(p.faint).truncate());
            let open = session.map(|session| {
                let desk = self.desk.clone();
                icon_button(
                    ("open", nth),
                    IconName::ArrowRight,
                    l.pick("Open the session", "打开会话"),
                )
                .on_click(move |_, _, cx| desk.update(cx, |desk, cx| desk.open(session, cx)))
            });
            div()
                .id(("run", nth))
                .role(Role::Group)
                .aria_label(l.moment(run.at, now, &zone))
                .test_support()
                .flex()
                .flex_wrap()
                .gap_x(px(14.))
                .px(px(14.))
                .py(px(8.))
                .when(nth > 0, |it| it.border_t_1().border_color(p.line))
                .child(
                    div()
                        .flex_none()
                        .w(px(150.))
                        .pt(px(4.))
                        .list()
                        .text_color(p.soft)
                        .child(l.moment(run.at, now, &zone)),
                )
                .child(
                    div()
                        .flex()
                        .flex_basis(px(180.))
                        .flex_grow(1.)
                        .min_w_0()
                        .min_h(px(28.))
                        .gap(px(8.))
                        .child(
                            div()
                                .v_flex()
                                .flex_1()
                                .min_w_0()
                                .pt(px(4.))
                                .gap(px(2.))
                                .child(spoken(l.result(&run.result)).list())
                                .children(about),
                        )
                        .children(open),
                )
        });
        Some(
            div()
                .v_flex()
                .gap(px(10.))
                .child(form_name(l.pick("History", "经过"), None, cx))
                .child(
                    div()
                        .id("history")
                        .role(Role::Group)
                        .aria_label(l.pick("History", "经过"))
                        .test_support()
                        .v_flex()
                        .rounded(px(10.))
                        .border_1()
                        .border_color(p.line)
                        .bg(p.raised)
                        .children(runs),
                ),
        )
    }
}

impl Render for Detail {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let back = (!has_room_for_both(window)).then(|| {
            let desk = self.desk.clone();
            button("all", l.pick("All automations", "全部自动化"))
                .icon(Icon::new(IconName::ChevronLeft))
                .on_click(move |_, _, cx| desk.update(cx, Desk::leave_automation))
        });
        let automation = self.automation(cx).cloned();
        let head = automation.map(|automation| self.head(&automation, cx));
        let page = div()
            .v_flex()
            .w_full()
            .max_w(px(740.))
            .mx_auto()
            .px(px(24.))
            .pt(px(20.))
            .pb(px(40.))
            .gap(px(14.))
            .children(back.map(|back| div().flex().child(back)))
            .children(head)
            .child(self.plan(cx))
            .children(self.history(cx));
        div()
            .id("details")
            .test_support()
            .size_full()
            .overflow_y_scroll()
            .child(page)
    }
}

fn editor(
    subject: Subject,
    desk: &Entity<Desk>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<Editor> {
    let workbench = desk.read(cx).workbench().clone();
    let (automation, bot): (_, Option<BotId>) = match subject {
        Subject::Automation(id) => (workbench.automation(id), None),
        // With one bot there is nobody to choose.
        Subject::NewAutomation(bot) => match &workbench.bots[..] {
            [only] => (None, Some(only.id)),
            _ => (None, bot),
        },
    };
    cx.new(|cx| Editor::new(automation, bot, desk, window, cx))
}

impl Language {
    fn planned_itself(self, bot: &str) -> SharedString {
        match self {
            Self::English => format!("Set by {bot}"),
            Self::Chinese => format!("{}自己定的", amid(bot).trim_start()),
        }
        .into()
    }

    fn next_time(self, at: Timestamp, now: Timestamp, zone: &TimeZone) -> SharedString {
        let moment = self.moment(at, now, zone);
        match self {
            Self::English => format!("Next: {moment}"),
            Self::Chinese => format!("下一次：{moment}"),
        }
        .into()
    }

    fn delete_automation(self, name: &str) -> String {
        match self {
            Self::English => format!("Delete “{name}”?"),
            Self::Chinese => format!("删除“{name}”？"),
        }
    }
}
