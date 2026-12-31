use std::collections::{HashMap, HashSet};

use gpui_kit::{
    component::{StyledExt as _, WindowExt as _, dialog::DialogButtonProps},
    prelude::*,
    *,
};
use jiff::{Timestamp, tz::TimeZone};
use mia_domain::{
    Automation, AutomationCommand, AutomationId, Outcome, Planner, Presence, Run, RunIn, RunResult,
    SessionState, Wake, Workbench,
};

use self::editor::Editor;
use super::{has_room_for_both, head, side_by_side};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Banner, Icon, KeyboardRing as _, Row, Sign, Stands,
    Surfaces as _, TextSize as _, Tones, button,
    conversation::{Prose, ProseBook},
    empty_state, form_name, height, icon_button, main_button, problem_note, pt, section_label,
    sign, small_button, small_heading, spoken,
    window::{
        PageHeader,
        desk::{Desk, Page, Subject},
        entries,
        words::joined,
    },
};

mod editor;
mod when;
mod words;

/// How many runs the history shows.
const RUNS: u32 = 50;

/// In characters. So much of what came of a run is shown before the user asks for the rest.
const LINE: usize = 120;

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
        let (workbench, now) = {
            let state = self.desk.read(cx);
            (state.workbench().clone(), state.now())
        };
        let zone = TimeZone::system();
        let mut all: Vec<_> = workbench.automations.iter().collect();
        all.sort_by_cached_key(|it| place(it, &workbench, now, &zone));
        let groups = all.chunk_by(|a, b| {
            let [a, b] = [a, b].map(|it| Group::of(it, &workbench, now));
            a == b
        });
        let groups = groups.map(|automations| {
            let name = match Group::of(automations[0], &workbench, now) {
                Group::NeedsYou => l.waits_for_you(),
                Group::Fails => l.automations_that_fail(),
                Group::Planned => l.planned(),
                Group::Paused => l.paused(),
            };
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
                .walked_by_arrows()
                .role(Role::List)
                .aria_label(l.automations())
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
        let workbench = self.desk.read(cx).workbench();
        let has_projects = workbench.projects.iter().any(|project| project.trusted);
        let can_begin = has_projects || !workbench.bots.is_empty();
        let title = l.no_automations_yet();
        let (hint, begin) = match can_begin {
            true => (
                l.what_an_automation_is(),
                main_button("new-automation", l.new_automation()),
            ),
            false => (
                l.an_automation_needs_a_project(),
                main_button("add-project", l.add_a_project()),
            ),
        };
        let desk = self.desk.clone();
        let begin = begin.on_click(move |_, _, cx| {
            desk.update(cx, |desk, cx| match can_begin {
                true => desk.begin_automation(None, cx),
                false => desk.go(Page::Projects, cx),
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
            let l = cx.language();
            return div()
                .v_flex()
                .size_full()
                .child(PageHeader::new(&self.desk, l.page(Page::Automations)))
                .child(div().flex_1().min_h_0().child(self.nothing(cx)))
                .into_any_element();
        }
        let has_room = has_room_for_both(window, cx);
        let zone = TimeZone::system();
        let first = || {
            // Whichever comes at the top of the list.
            let known = workbench.automations.iter();
            let first = known.min_by_key(|it| place(it, &workbench, state.now(), &zone));
            first.map(|it| Subject::Automation(it.id))
        };
        let shown = subject.or_else(|| has_room.then(first).flatten());
        let detail = shown.map(|subject| self.detail(subject, window, cx));
        let list = (has_room || detail.is_none()).then(|| self.list(shown, cx));
        let begins = workbench.automations.iter().filter(|it| !it.paused).count();
        // While one is being written, what saves it is the button to press.
        let is_writing = matches!(shown, Some(Subject::NewAutomation(_)));
        let new = (!is_writing).then(|| {
            let desk = self.desk.clone();
            main_button("new-automation", cx.language().new_automation())
                .icon(Icon::Add.regular())
                .on_click(move |_, _, cx| {
                    desk.update(cx, |desk, cx| desk.begin_automation(None, cx));
                })
        });
        let l = cx.language();
        div()
            .v_flex()
            .size_full()
            .child(
                head(
                    l.page(Page::Automations),
                    l.begin_by_themselves(begins),
                    &self.desk,
                )
                .children(new),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(side_by_side(list, detail, cx)),
            )
            .into_any_element()
    }
}

/// What an automation stands among in the list, whatever matters most to the user first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Group {
    NeedsYou,
    Fails,
    Planned,
    Paused,
}

impl Group {
    fn of(automation: &Automation, workbench: &Workbench, now: Timestamp) -> Self {
        let run = automation.run.as_ref();
        match automation {
            _ if run.is_some_and(|run| asks(run, workbench, now).is_some()) => Self::NeedsYou,
            it if it.complaint().is_some() => Self::Fails,
            it if it.paused => Self::Paused,
            _ => Self::Planned,
        }
    }
}

/// Where an automation comes in the list. Whatever waits for something to happen comes after what
/// has a time.
fn place(
    automation: &Automation,
    workbench: &Workbench,
    now: Timestamp,
    zone: &TimeZone,
) -> (Group, bool, Option<Timestamp>) {
    let next = automation.next_run(zone);
    (Group::of(automation, workbench, now), next.is_none(), next)
}

/// How the session stands in which this run goes on, if it cannot go on without the user.
fn asks<'a>(run: &Run, workbench: &'a Workbench, now: Timestamp) -> Option<&'a SessionState> {
    let session = run.session().filter(|_| !run.is_over())?;
    let state = &workbench.session(session)?.state;
    (Presence::of(state, now) == Presence::NeedsYou).then_some(state)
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
    let run = automation.run.as_ref();
    let asks = run.and_then(|run| asks(run, workbench, now));
    let (presence, detail) = match (asks, automation.complaint()) {
        (Some(state), _) => (Presence::NeedsYou, l.doing(state, now)),
        (None, Some(setback)) => (Presence::Failed, l.failure(&setback.failure)),
        (None, None) => {
            let presence = match automation.is_running() {
                true => Presence::Working,
                false => Presence::Idle,
            };
            (presence, l.wake(&automation.plan.wake, now, zone))
        }
    };
    let next = match automation.is_running() {
        true => asks.is_none().then(|| l.runs_now().into()),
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
    let project = workbench.project_name(automation.space.project);
    let row = row.detail(joined(project.into_iter().chain([detail])));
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
    unfolded: HashSet<Timestamp>,
    /// What the bot has said last in each run.
    texts: ProseBook<Timestamp>,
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
            unfolded: HashSet::new(),
            texts: ProseBook::default(),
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
        let (desk, name) = (self.desk.clone(), name.to_owned());
        window.open_alert_dialog(cx, move |dialog, _, cx| {
            let l = cx.language();
            let desk = desk.clone();
            dialog
                .confirm()
                .title(l.delete_automation(&name))
                .description(l.what_goes_with_an_automation())
                .button_props(
                    DialogButtonProps::default()
                        .ok_text(l.delete_it())
                        .cancel_text(l.keep_it()),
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
        let state = self.desk.read(cx);
        let workbench = state.workbench();
        let (now, zone) = (state.now(), TimeZone::system());
        let bot = workbench.bot(automation.space.bot);
        let name = bot.map(|bot| l.bot(bot)).unwrap_or_default();
        let whose = match automation.plan.run_in {
            RunIn::Home => l.woken_for_this(&name),
            RunIn::NewSession => l.woken_in_a_new_session(&name),
        };
        let planned = match automation.planned_by {
            Planner::User => None,
            Planner::Bot => Some(l.set_by(&name)),
        };
        let (id, paused, is_running) = (automation.id, automation.paused, automation.is_running());
        let runs: Vec<_> = automation.next_runs(&zone).take(3).collect();
        let run = automation.run.as_ref();
        let asks = run.and_then(|run| asks(run, workbench, now));
        let stands = match (asks, &automation.plan.wake) {
            (Some(state), _) => Some(l.doing(state, now)),
            _ if is_running => Some(l.at_work_now().into()),
            _ if paused => Some(l.runs_only_by_hand().into()),
            (_, Wake::On(_)) => Some(l.waits_for_the_next_event().into()),
            (_, Wake::At { .. }) if runs.is_empty() => Some(l.its_time_is_over().into()),
            (_, Wake::At { .. }) => None,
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
        // As long as it runs, what can be done is to look on, or to answer.
        let run = match run.filter(|_| is_running) {
            Some(run) => run.session().map(|session| {
                let desk = self.desk.clone();
                let open = match asks {
                    Some(_) => main_button("open-session", l.open_the_session()),
                    None => button("open-session", l.open_the_session()),
                };
                open.on_click(move |_, _, cx| desk.update(cx, |desk, cx| desk.open(session, cx)))
            }),
            None => Some(
                button("run-now", l.run_it_now())
                    .icon(Icon::Play.regular())
                    .tooltip(l.run_now_skips_precheck())
                    .accessibility_label(l.run_it_now())
                    .on_click(send(AutomationCommand::RunNow(id))),
            ),
        };
        let (icon, words) = match paused {
            true => (Icon::Play, l.let_it_go_on()),
            false => (Icon::Pause, l.pause()),
        };
        let pause =
            button("pause", words)
                .icon(icon.regular())
                .on_click(send(AutomationCommand::Pause {
                    automation: id,
                    paused: !paused,
                }));
        let title = SharedString::from(automation.plan.name.clone());
        let delete = button("delete", l.delete_something())
            .icon(Icon::Remove.regular())
            .on_click(cx.listener({
                let title = title.clone();
                move |this, _, window, cx| this.delete(id, &title, window, cx)
            }));
        let project = workbench.project_name(automation.space.project);
        let about = [Some(whose), project, planned, stands];
        let about = joined(about.into_iter().flatten());
        let banner = bot.map(|bot| {
            let soft = Tones::of(bot.portrait.tones(), p).soft_on_banner();
            let words = div()
                .v_flex()
                .min_w_0()
                .gap(pt(2.))
                .child(spoken(l.wake(&automation.plan.wake, now, &zone)).heading())
                .child(spoken(about).list().text_color(soft));
            Banner::new(bot.portrait, pt(92.), Stands::Right).child(words)
        });
        let times = runs.into_iter().zip([l.next(), l.after_that(), l.then()]);
        let times: Vec<_> = times
            .enumerate()
            .map(|(nth, (at, name))| {
                let time = div()
                    .id(("time", nth))
                    .role(gpui_kit::Role::Label)
                    .aria_label(l.name_and_time(name, &l.moment(at, now, &zone)))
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
                    .children(run)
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
            Subject::Automation(_) => l.plan(),
            Subject::NewAutomation(_) => l.new_automation(),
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

    fn history(&mut self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let l = cx.language();
        let p = cx.palette();
        if self.runs.is_empty() {
            return None;
        }
        let (workbench, now) = {
            let state = self.desk.read(cx);
            (state.workbench().clone(), state.now())
        };
        let zone = TimeZone::system();
        self.texts.begin_frame();
        let runs = self.runs.iter().enumerate().map(|(nth, run)| {
            let session = run.session().filter(|id| workbench.session(*id).is_some());
            let by_hand = run.by_hand.then(|| l.started_by_you().to_owned());
            let events = run.events.iter().map(|event| {
                let what = l.event(event.kind);
                joined([&format!("#{} {}", event.number, event.title), what])
            });
            let (stands, result) = match asks(run, &workbench, now) {
                Some(state) => (Sign::NeedsYou, l.doing(state, now)),
                None => (Sign::from(&run.result), l.result(&run.result)),
            };
            let is_unfolded = self.unfolded.contains(&run.at);
            let is_long = [Some(&result), run.said.as_ref()]
                .into_iter()
                .flatten()
                .any(|text| first_line(text).len() < text.len());
            // That it went well is said by the sign.
            let words = (stands != Sign::Done || run.said.is_none()).then(|| {
                let words = spoken(result.clone()).list();
                match is_unfolded {
                    true => words,
                    false => words.truncate(),
                }
            });
            let said = run.said.as_ref().map(|said| {
                let shown = match is_unfolded {
                    true => said,
                    false => first_line(said),
                };
                let said = Prose::still(shown, Vec::new());
                let parsed = |_: &mut Self, _, cx: &mut Context<Self>| cx.notify();
                let said = self.texts.draw(run.at, said, parsed, |_, _, _, _| {}, cx);
                let said = div().list().child(said);
                match words {
                    Some(_) => said.text_color(p.soft),
                    None => said,
                }
            });
            let unfold = is_long.then(|| {
                let at = run.at;
                let label = match is_unfolded {
                    true => l.show_less(),
                    false => l.show_full_run(),
                };
                small_button(("more", nth), label).on_click(cx.listener(move |this, _, _, cx| {
                    if !this.unfolded.remove(&at) {
                        this.unfolded.insert(at);
                    }
                    cx.notify();
                }))
            });
            let took = run.took.and_then(|took| l.lasted(took));
            let took = took.map(|took| {
                let took = spoken(took).label().text_color(p.faint);
                took.flex_none().pt(pt(6.))
            });
            let about = by_hand.into_iter().chain(events);
            let about = about.map(|it| spoken(it).label().text_color(p.faint).truncate());
            let open = session.map(|session| {
                let desk = self.desk.clone();
                icon_button(("open", nth), Icon::Arrow, l.open_the_session())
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
                                .children(words)
                                .children(said)
                                .children(unfold.map(|btn| div().flex().pt(pt(2.)).child(btn)))
                                .children(about),
                        )
                        .children(took)
                        .children(open),
                )
        });
        let runs: Vec<_> = runs.collect();
        Some(
            div()
                .v_flex()
                .gap(pt(8.))
                .child(form_name(l.history(), None, cx))
                .child(
                    div()
                        .id("history")
                        .role(Role::Group)
                        .aria_label(l.history())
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
            button("all", l.all_automations())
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

/// As much of a text as the history shows at first.
fn first_line(text: &str) -> &str {
    let line = text.lines().next().unwrap_or_default();
    let end = line.char_indices().nth(LINE).map(|(at, _)| at);
    &line[..end.unwrap_or(line.len())]
}

fn editor(
    subject: Subject,
    desk: &Entity<Desk>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<Editor> {
    let workbench = desk.read(cx).workbench().clone();
    let (automation, bot) = match subject {
        Subject::Automation(id) => (workbench.automation(id), None),
        Subject::NewAutomation(bot) => (None, bot),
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
