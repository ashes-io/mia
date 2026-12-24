use std::collections::HashMap;

use gpui_kit::{
    component::{StyledExt as _, WindowExt as _, dialog::DialogButtonProps},
    prelude::*,
    *,
};
use jiff::{Timestamp, tz::TimeZone};
use mia_domain::{
    Automation, AutomationCommand, AutomationId, BotId, Outcome, Planner, Presence, Run, RunIn,
    RunResult, Wake, Workbench,
};

use self::editor::Editor;
use super::{has_room_for_both, head, side_by_side};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Banner, Icon, Language, Row, Sign, Stands,
    Surfaces as _, TextSize as _, Tones, button, empty_state, form_name, height, icon_button,
    language::amid,
    main_button, problem_note, pt, section_label, sign, small_heading, spoken,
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
        div().v_flex().size_full().child(
            div()
                .id("automations")
                .role(Role::List)
                .aria_label(l.pick("Automations", "自动化"))
                .test_support()
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(pt(6.))
                .pb(pt(12.))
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
            .gap(pt(12.))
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
        let has_room = has_room_for_both(window, cx);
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
        let begins = workbench.automations.iter().filter(|it| !it.paused).count();
        let desk = self.desk.clone();
        let new = main_button("new-automation", cx.language().new_automation())
            .icon(Icon::Add.regular())
            .on_click(move |_, _, cx| {
                desk.update(cx, |desk, cx| desk.begin_automation(None, cx));
            });
        let l = cx.language();
        div()
            .v_flex()
            .size_full()
            .child(head(l.page(Page::Automations), l.begin_by_themselves(begins), cx).child(new))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(side_by_side(list, detail, cx)),
            )
            .into_any_element()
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
        None => l.wake(&automation.plan.wake, now, zone),
    };
    let presence = match (complaint, automation.is_running()) {
        (Some(_), _) => Presence::Failed,
        (None, true) => Presence::Working,
        (None, false) => Presence::Idle,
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
    let row = row
        .icon(entries::owner(workbench.bot(automation.space.bot)))
        .sign(Sign::of(presence));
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
        let bot = workbench.bot(automation.space.bot);
        let name = bot.map(|bot| l.bot(bot)).unwrap_or_default();
        let whose = match automation.plan.run_in {
            RunIn::Home => l.woken_for_this(&name),
            RunIn::NewSession => l.woken_in_a_new_session(&name),
        };
        let planned = match automation.planned_by {
            Planner::User => None,
            Planner::Bot => Some(l.planned_itself(&name)),
        };
        let (id, paused, is_running) = (automation.id, automation.paused, automation.is_running());
        let runs: Vec<_> = automation.next_runs(&zone).take(3).collect();
        let stands = match automation.plan.wake {
            _ if is_running => Some(l.pick("At work now", "正在进行")),
            _ if paused => Some(l.pick(
                "Paused. It only runs when you start it.",
                "已暂停，只有你启动时才运行。",
            )),
            Wake::On(_) => Some(l.pick("Waits for the next event", "等下一件事发生")),
            Wake::At { .. } if runs.is_empty() => {
                Some(l.pick("Its time is over", "时间已经过去了"))
            }
            Wake::At { .. } => None,
        };
        let trouble = automation.complaint().map(|setback| {
            div()
                .v_flex()
                .gap(pt(2.))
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
            .icon(Icon::Play.regular())
            .on_click(send(AutomationCommand::RunNow(id)));
        let (icon, words) = match paused {
            true => (Icon::Play, l.pick("Let it go on", "让它继续")),
            false => (Icon::Pause, l.pick("Pause", "暂停")),
        };
        let pause =
            button("pause", words)
                .icon(icon.regular())
                .on_click(send(AutomationCommand::Pause {
                    automation: id,
                    paused: !paused,
                }));
        let title = SharedString::from(automation.plan.name.clone());
        let delete = button("delete", l.pick("Delete…", "删除…"))
            .icon(Icon::Remove.regular())
            .on_click(cx.listener({
                let title = title.clone();
                move |this, _, window, cx| this.delete(id, &title, window, cx)
            }));
        let about = joined(
            [Some(whose), planned, stands.map(Into::into)]
                .into_iter()
                .flatten(),
        );
        let banner = bot.map(|bot| {
            let character = bot.portrait.tones();
            let soft = Tones::of(character, p).soft_on_banner();
            let words = div()
                .v_flex()
                .min_w_0()
                .gap(pt(2.))
                .child(spoken(l.wake(&automation.plan.wake, now, &zone)).heading())
                .child(spoken(about).list().text_color(soft));
            Banner::new(character, pt(92.), Stands::Right).child(words)
        });
        let times = runs.into_iter().zip([l.next(), l.after_that(), l.then()]);
        let times: Vec<_> = times
            .enumerate()
            .map(|(nth, (at, name))| {
                let time = div()
                    .id(("time", nth))
                    .role(gpui_kit::Role::Label)
                    .aria_label(format!("{name}: {}", l.moment(at, now, &zone)))
                    .test_support()
                    .flex_1()
                    .min_w(pt(120.))
                    .px(pt(13.))
                    .py(pt(10.))
                    .child(div().second().text_color(p.faint).child(name))
                    .child(div().title().child(l.moment(at, now, &zone)));
                match nth {
                    0 => time.card(cx),
                    _ => time.well(cx),
                }
            })
            .collect();
        let times =
            (!times.is_empty()).then(|| div().flex().flex_wrap().gap(pt(8.)).children(times));
        div()
            .v_flex()
            .gap(pt(12.))
            .child(
                div()
                    .h_flex()
                    .flex_wrap()
                    .gap(pt(6.))
                    .child(small_heading(title).flex_1().min_w(pt(160.)))
                    .children((!is_running).then_some(run))
                    .child(pause)
                    .child(delete),
            )
            .children(trouble)
            .children(banner)
            .children(times)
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
            .gap(pt(8.))
            .child(
                div()
                    .h_flex()
                    .items_end()
                    .min_h(pt(30.))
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
            let result = l.result(&run.result);
            let (stands, said) = (Sign::from(&run.result), run.said.clone());
            // That it went well is said by the sign.
            let (words, said) = match (stands, said) {
                (Sign::Done, Some(said)) => (said, None),
                (_, said) => (result.clone(), said),
            };
            let said = said.map(|said| spoken(said).list().text_color(p.soft).truncate());
            let took = run.took.and_then(|took| l.lasted(took));
            let took = took.map(|took| {
                let took = spoken(took).label().text_color(p.faint);
                took.flex_none().pt(pt(6.))
            });
            let about = by_hand.into_iter().chain(events);
            let about = about.map(|it| spoken(it).label().text_color(p.faint).truncate());
            let open = session.map(|session| {
                let desk = self.desk.clone();
                icon_button(
                    ("open", nth),
                    Icon::Arrow,
                    l.pick("Open the session", "打开会话"),
                )
                .on_click(move |_, _, cx| desk.update(cx, |desk, cx| desk.open(session, cx)))
            });
            div()
                .id(("run", nth))
                .role(Role::Group)
                .aria_label(format!("{}, {result}", l.moment(run.at, now, &zone)))
                .test_support()
                .flex()
                .flex_wrap()
                .gap_x(pt(10.))
                .px(pt(14.))
                .py(pt(8.))
                .when(nth > 0, |it| it.border_t_1().border_color(p.line))
                .child(
                    div()
                        .flex_none()
                        .pt(pt(6.))
                        .child(sign(stands, pt(14.), cx)),
                )
                .child(
                    div()
                        .flex_none()
                        .w(pt(124.))
                        .pt(pt(4.))
                        .list()
                        .text_color(p.soft)
                        .child(l.moment(run.at, now, &zone)),
                )
                .child(
                    div()
                        .flex()
                        .flex_basis(pt(148.))
                        .flex_grow(1.)
                        .min_w_0()
                        .min_h(height::SMALL)
                        .gap(pt(6.))
                        .child(
                            div()
                                .v_flex()
                                .flex_1()
                                .min_w_0()
                                .pt(pt(4.))
                                .gap(pt(2.))
                                .child(spoken(words).list().truncate())
                                .children(said)
                                .children(about),
                        )
                        .children(took)
                        .children(open),
                )
        });
        Some(
            div()
                .v_flex()
                .gap(pt(8.))
                .child(form_name(l.pick("History", "经过"), None, cx))
                .child(
                    div()
                        .id("history")
                        .role(Role::Group)
                        .aria_label(l.pick("History", "经过"))
                        .test_support()
                        .v_flex()
                        .card(cx)
                        .children(runs),
                ),
        )
    }
}

impl Render for Detail {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let back = (!has_room_for_both(window, cx)).then(|| {
            let desk = self.desk.clone();
            button("all", l.pick("All automations", "全部自动化"))
                .icon(Icon::Back.regular())
                .on_click(move |_, _, cx| desk.update(cx, Desk::leave_automation))
        });
        let automation = self.automation(cx).cloned();
        let head = automation.map(|automation| self.head(&automation, cx));
        let page = div()
            .v_flex()
            .w_full()
            .px(pt(16.))
            .pt(pt(4.))
            .pb(pt(32.))
            .gap(pt(12.))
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

impl From<&RunResult> for Sign {
    fn from(result: &RunResult) -> Self {
        match result {
            RunResult::Checking | RunResult::Started(_) => Self::AtWork,
            RunResult::Waiting(_) => Self::Waiting,
            RunResult::Ended { outcome, .. } => match outcome {
                Outcome::Completed => Self::Done,
                Outcome::Interrupted => Self::Stopped,
                Outcome::Failed { .. } => Self::Failed,
            },
            RunResult::Missed | RunResult::Skipped => Self::Stopped,
            RunResult::Failed(_) => Self::Failed,
        }
    }
}

impl Language {
    fn planned_itself(self, bot: &str) -> String {
        match self {
            Self::English => format!("Set by {bot}"),
            Self::Chinese => format!("{}自己定的", amid(bot).trim_start()),
        }
    }

    fn delete_automation(self, name: &str) -> String {
        match self {
            Self::English => format!("Delete “{name}”?"),
            Self::Chinese => format!("删除“{name}”？"),
        }
    }
}
