use std::collections::BTreeSet;

use gpui_kit::{
    base,
    component::{
        Disableable as _, StyledExt as _, WindowExt as _,
        checkbox::Checkbox,
        input::{InputEvent, TextareaState},
    },
    prelude::*,
    *,
};
use jiff::tz::TimeZone;
use mia_domain::{
    AutomationCommand, Bot, BotCommand, BotId, Plan, Portrait, ProjectId, Refused, Space,
};
use uuid::Uuid;

use super::{beside_each_other, head};
use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, Icon, KeyboardRing as _, Language,
    Measures as _, Surfaces as _, TextSize as _,
    bot::{
        Paper, Setup, TEMPLATES, Who, create_default_team, draft_random_bot, free_portraits,
        next_seed, one_line, setup_lines,
    },
    button, form, form_name, height, hint, main_button, pt, radius, small_button, spoken, switch,
    window::{
        desk::{Desk, Page},
        words::joined,
    },
};

/// Below this width everything stands in one column.
const WIDE: f32 = 960.;
/// Below this width tiles stand one below the other.
const NARROW: f32 = 620.;

/// Where the user creates a bot, which will have this id.
pub fn open(id: BotId, desk: &Entity<Desk>, window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| NewBot::new(id, desk, window, cx)).into()
}

struct NewBot {
    desk: Entity<Desk>,
    id: BotId,
    language: Language,
    name: Entity<TextareaState>,
    /// What is wrong with the name.
    problem: Option<Refused>,
    creating: Option<Task<()>>,
    created_ok: bool,
    joins_sent: bool,
    pending_joins: Vec<ProjectId>,
    awaited_space: Option<Space>,
    /// Trusted projects the new bot will join when created.
    selected_projects: BTreeSet<ProjectId>,
    projects_customized: bool,
    /// `None` while the portrait goes with the template.
    portrait: Option<Portrait>,
    /// `None` while the user has chosen nothing.
    setup: Option<Setup>,
    /// The template the bot begins with, or none.
    template: Option<usize>,
    /// What has been written for each template and at last for none, so that trying another one
    /// costs nothing.
    drafts: [Draft; TEMPLATES.len() + 1],
}

/// What a template says, and what the user has made of it.
struct Draft {
    /// Whether it gets the habit of the template.
    has_habit: bool,
    position: Entity<TextareaState>,
    job: Entity<TextareaState>,
    identity: Entity<Paper>,
}

impl NewBot {
    fn new(id: BotId, desk: &Entity<Desk>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let l = cx.language();
        cx.observe_in(desk, window, |this, _, window, cx| {
            this.follow(window, cx);
            cx.notify();
        })
        .detach();
        cx.observe_global_in::<Language>(window, |this, window, cx| {
            this.refresh_language(window, cx);
            cx.notify();
        })
        .detach();
        let agents = desk.read(cx).agents().clone();
        cx.observe(&agents, |_, _, cx| cx.notify()).detach();

        let name = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 3)
                .submit_on_enter(true)
        });
        hint(&name, |l| l.what_is_it_called(), window, cx);
        cx.subscribe_in(&name, window, |this, _, event, window, cx| match event {
            InputEvent::Change => {
                this.problem = None;
                if this.creating.is_none() {
                    this.desk.update(cx, |desk, _| desk.await_bot(None));
                }
                cx.notify();
            }
            InputEvent::PressEnter { shift: false, .. } => this.create(window, cx),
            _ => {}
        })
        .detach();
        name.update(cx, |name, cx| name.focus(window, cx));

        let drafts = std::array::from_fn(|nth| {
            let template = TEMPLATES.get(nth);
            let position = template.map_or("", |template| template.name(l));
            let position = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .auto_grow(1, 3)
                    .submit_on_enter(true)
                    .default_value(position)
            });
            hint(&position, |l| l.example_of_a_position(), window, cx);
            cx.subscribe_in(&position, window, |this, _, event, window, cx| {
                if matches!(event, InputEvent::PressEnter { shift: false, .. }) {
                    this.create(window, cx);
                }
            })
            .detach();
            let job = template.map_or("", |template| template.job(l));
            let identity = template.map_or("", |template| template.identity());
            let job = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .auto_grow(1, 4)
                    .default_value(job)
            });
            hint(&job, |l| l.what_for_in_a_sentence(), window, cx);
            Draft {
                has_habit: false,
                position,
                job,
                identity: cx.new(|cx| Paper::new(l.identity(), identity, cx)),
            }
        });
        let selected_projects = desk
            .read(cx)
            .workbench()
            .projects
            .iter()
            .filter(|project| project.trusted)
            .map(|project| project.id)
            .collect();
        let mut new_bot = Self {
            desk: desk.clone(),
            id,
            language: l,
            name,
            problem: None,
            creating: None,
            created_ok: false,
            joins_sent: false,
            pending_joins: Vec::new(),
            awaited_space: None,
            selected_projects,
            projects_customized: false,
            portrait: None,
            setup: None,
            template: Some(0),
            drafts,
        };
        new_bot.follow(window, cx);
        new_bot
    }

    fn refresh_language(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let old = self.language;
        let new = cx.language();
        if old == new {
            return;
        }
        self.language = new;
        for (nth, draft) in self.drafts.iter().enumerate() {
            let Some(template) = TEMPLATES.get(nth) else {
                continue;
            };
            if draft.position.read(cx).value().as_ref() == template.name(old) {
                draft.position.update(cx, |state, cx| {
                    state.set_value(template.name(new), window, cx)
                });
            }
            if draft.job.read(cx).value().as_ref() == template.job(old) {
                draft.job.update(cx, |state, cx| {
                    state.set_value(template.job(new), window, cx)
                });
            }
        }
    }

    /// Takes the template that the user has picked elsewhere. Goes to the bot once it is there,
    /// unless they are elsewhere by now.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(template) = self.desk.update(cx, |desk, _| desk.take_template()) {
            self.template = Some(template);
            self.name.update(cx, |name, cx| name.focus(window, cx));
        }
        if !self.projects_customized && self.creating.is_none() {
            self.selected_projects = self
                .desk
                .read(cx)
                .workbench()
                .projects
                .iter()
                .filter(|project| project.trusted)
                .map(|project| project.id)
                .collect();
        }
        let (desk, id) = (self.desk.clone(), self.id);
        if !self.created_ok || desk.read(cx).workbench().bot(id).is_none() {
            return;
        }
        if !self.joins_sent {
            self.joins_sent = true;
            let valid: Vec<ProjectId> = {
                let workbench = desk.read(cx).workbench();
                self.pending_joins
                    .iter()
                    .copied()
                    .filter(|&project_id| {
                        workbench
                            .projects
                            .iter()
                            .any(|project| project.id == project_id && project.trusted)
                    })
                    .collect()
            };
            self.awaited_space = valid.first().map(|&project| Space::in_project(id, project));
            let host = desk.read(cx).host().clone();
            let first = valid.first().copied();
            for project in valid {
                let sent = host.send(BotCommand::Join { bot: id, project }.into(), cx);
                if Some(project) == first {
                    cx.spawn_in(window, async move |this, cx| {
                        if sent.await.is_err() {
                            this.update_in(cx, |this, window, cx| {
                                this.awaited_space = None;
                                this.follow(window, cx);
                            })
                            .ok();
                        }
                    })
                    .detach();
                } else {
                    sent.detach();
                }
            }
        }
        let target_home = match self.awaited_space {
            Some(space) => {
                let Some(home) = desk.read(cx).workbench().home(space).map(|it| it.id) else {
                    return;
                };
                Some(home)
            }
            None => None,
        };
        self.creating = None;
        self.created_ok = false;
        if desk.read(cx).page() != Some(Page::NewBot) {
            return;
        }
        cx.defer(move |cx| {
            desk.update(cx, |desk, cx| match target_home {
                Some(home) => desk.open(home, cx),
                None => desk.pick(id, false, cx),
            });
        });
    }

    fn draft(&self) -> &Draft {
        &self.drafts[self.template.unwrap_or(TEMPLATES.len())]
    }

    fn portrait(&self, cx: &App) -> Portrait {
        let bots = &self.desk.read(cx).workbench().bots;
        let of_template = || free_portraits(bots)[self.template.unwrap_or(TEMPLATES.len())];
        self.portrait.unwrap_or_else(of_template)
    }

    /// What the bot could do without being told, if there is an idea.
    fn habit(&self, cx: &App) -> Option<Plan> {
        let habit = TEMPLATES[self.template?].habit()?;
        habit.plan(cx.language())
    }

    fn habit_line(&self, cx: &mut Context<Self>) -> Option<FormLine> {
        let l = cx.language();
        let plan = self.habit(cx)?;
        let when = l.wake(&plan.wake, self.desk.read(cx).now(), &TimeZone::system());
        let is_on = self.draft().has_habit;
        let toggle =
            switch("habit", plan.name.clone(), is_on).on_change(cx.listener(|this, on, _, cx| {
                this.drafts[this.template.unwrap_or(TEMPLATES.len())].has_habit = *on;
                cx.notify();
            }));
        let control = div()
            .flex()
            .w_full()
            .gap(pt(8.))
            .child(toggle.flex_none())
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(pt(2.))
                    .child(div().list().child(joined([plan.name, when])))
                    .child(
                        spoken(plan.instructions)
                            .label()
                            .text_color(cx.palette().soft),
                    ),
            );
        let hint = l.a_habit_can_be_changed();
        Some(FormLine::new(l.by_itself(), control).hint(hint))
    }

    fn projects_line(&self, cx: &mut Context<Self>) -> Option<FormLine> {
        let l = cx.language();
        let trusted: Vec<(ProjectId, String)> = self
            .desk
            .read(cx)
            .workbench()
            .projects
            .iter()
            .filter(|project| project.trusted)
            .map(|project| (project.id, project.name.clone()))
            .collect();
        if trusted.is_empty() {
            return None;
        }
        let controls = trusted
            .into_iter()
            .enumerate()
            .map(|(nth, (project_id, name))| {
                let checked = self.selected_projects.contains(&project_id);
                Checkbox::new(("project", nth))
                    .label(name)
                    .checked(checked)
                    .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                        this.projects_customized = true;
                        if *checked {
                            this.selected_projects.insert(project_id);
                        } else {
                            this.selected_projects.remove(&project_id);
                        }
                        cx.notify();
                    }))
            });
        let row = div()
            .h_flex()
            .flex_wrap()
            .gap_x(pt(14.))
            .gap_y(pt(8.))
            .children(controls);
        Some(FormLine::new(l.projects(), row).hint(l.what_projects_are()))
    }

    fn setup(&self, cx: &mut App) -> Option<Setup> {
        self.setup.clone().or_else(|| Setup::usual(&self.desk, cx))
    }

    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.creating.is_some() {
            return;
        }
        let name = one_line(&self.name.read(cx).value());
        if name.is_empty() {
            self.problem = Some(Refused::Empty);
            self.name.update(cx, |name, cx| name.focus(window, cx));
            return cx.notify();
        }
        let Some(setup) = self.setup(cx) else {
            return;
        };
        let selected_projects: Vec<ProjectId> = self
            .desk
            .read(cx)
            .workbench()
            .projects
            .iter()
            .filter(|project| project.trusted && self.selected_projects.contains(&project.id))
            .map(|project| project.id)
            .collect();
        let habit_space = selected_projects.first().map_or_else(
            || Space::without_project(self.id),
            |&project| Space::in_project(self.id, project),
        );
        let draft = self.draft();
        let bot = Bot {
            id: self.id,
            name,
            position: one_line(&draft.position.read(cx).value()),
            job: draft.job.read(cx).value().trim().to_owned(),
            portrait: self.portrait(cx),
            agent: setup.agent,
            mode: setup.mode,
            permission: setup.permission,
            paused: false,
            paused_in: Default::default(),
            browser: true,
        };
        let command = BotCommand::Create {
            identity: draft.identity.read(cx).text(cx).trim().to_owned(),
            bot: bot.clone(),
        };
        let habit = self.habit(cx).filter(|_| draft.has_habit);
        let habit = habit.map(|plan| AutomationCommand::Create {
            id: Uuid::now_v7().into(),
            space: habit_space,
            plan,
        });
        self.created_ok = false;
        self.joins_sent = false;
        self.awaited_space = None;
        self.pending_joins = selected_projects;
        let host = self.desk.read(cx).host().clone();
        let created = host.send(command.into(), cx);
        self.desk.update(cx, |desk, _| desk.await_bot(Some(bot)));
        self.creating = Some(cx.spawn_in(window, async move |this, cx| {
            let created = created.await;
            this.update_in(cx, |this, window, cx| {
                let Err(refused) = created else {
                    // Once the bot is there, the user is taken to it.
                    let (desk, id) = (&this.desk, this.id);
                    desk.update(cx, |desk, cx| {
                        habit.into_iter().for_each(|habit| desk.send(habit, cx));
                        desk.tell_waiting(id, cx);
                    });
                    this.created_ok = true;
                    this.follow(window, cx);
                    return;
                };
                this.creating = None;
                this.pending_joins.clear();
                this.desk.update(cx, |desk, _| desk.fail_bot());
                if refused == Refused::NameTaken {
                    this.problem = Some(refused);
                    // By now the user may be typing somewhere else.
                    if !window.has_active_dialog(cx) {
                        this.name.update(cx, |name, cx| name.focus(window, cx));
                    }
                    cx.notify();
                } else {
                    this.desk.update(cx, |desk, cx| desk.refuse(refused, cx));
                }
            })
            .ok();
        }));
    }

    /// Fills a random gender-matched `(name, Person portrait, template)` in one click.
    fn randomize(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let l = cx.language();
        let current_name = one_line(&self.name.read(cx).value());
        let current_portrait = Some(self.portrait(cx));
        let bots = self.desk.read(cx).workbench().bots.clone();
        let drafted = draft_random_bot(
            l,
            &bots,
            (!current_name.is_empty()).then_some(current_name.as_str()),
            current_portrait,
            next_seed(),
        );
        let template = &TEMPLATES[drafted.template];
        self.template = Some(drafted.template);
        self.portrait = Some(drafted.portrait);
        self.problem = None;
        self.name
            .update(cx, |state, cx| state.set_value(drafted.name, window, cx));
        let draft = &self.drafts[drafted.template];
        draft.position.update(cx, |state, cx| {
            state.set_value(template.name(l), window, cx)
        });
        draft
            .job
            .update(cx, |state, cx| state.set_value(template.job(l), window, cx));
        draft
            .identity
            .update(cx, |paper, cx| paper.replace(template.identity(), cx));
        cx.notify();
    }

    /// Who it is going to be, and the button that brings it to life.
    fn who(&self, wide: bool, cx: &mut Context<Self>) -> AnyElement {
        let l = cx.language();
        let p = cx.palette();
        let name = one_line(&self.name.read(cx).value());
        let randomize = button("randomize-bot", l.randomize_bot())
            .icon(Icon::Chance.regular())
            .w_full()
            .h(height::ROW)
            .on_click(cx.listener(|this, _, window, cx| this.randomize(window, cx)));
        let create = match name.as_str() {
            "" => l.create_the_bot().into(),
            name => l.create_named(name),
        };
        let create = main_button("create", create)
            .w_full()
            .h(height::ROW)
            .on_click(cx.listener(|this, _, window, cx| this.create(window, cx)));
        let words = l.it_begins_when_told();
        let hint = spoken(words).label().text_center().text_color(p.faint);
        let this = cx.weak_entity();
        let bots = &self.desk.read(cx).workbench().bots;
        let who = Who {
            desk: &self.desk,
            others: bots.iter().map(|bot| bot.portrait).collect(),
            portrait: self.portrait(cx),
            name: &self.name,
            problem: self.problem.as_ref(),
            position: &self.draft().position,
            job: &self.draft().job,
        };
        who.show(
            [
                randomize.into_any_element(),
                create.into_any_element(),
                hint.into_any_element(),
            ],
            wide,
            move |portrait, _, cx| {
                this.update(cx, |this, cx| {
                    this.portrait = Some(portrait);
                    cx.notify();
                })
                .ok();
            },
            cx,
        )
    }

    /// Bots to begin with, each as whom it would be, and at last nobody in particular.
    fn templates(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = cx.language();
        let p = cx.palette();
        let chosen = self.template.unwrap_or(TEMPLATES.len());
        let ring = || {
            let ring = div().absolute().inset(pt(-4.));
            let ring = ring.rounded(radius::CARD + pt(4.));
            ring.border_2().border_color(p.blue.sign)
        };
        let radio = |nth: usize, name: String| {
            let this = cx.weak_entity();
            base::Radio::new(nth)
                .accessibility_label(name)
                .checked(nth == chosen)
                .on_change(move |_, _, _, cx| {
                    this.update(cx, |this, cx| {
                        this.template = (nth < TEMPLATES.len()).then_some(nth);
                        cx.notify();
                    })
                    .ok();
                })
                .keyboard_ring(cx)
                .cursor_pointer()
                .relative()
                .children((nth == chosen).then(ring))
        };
        let state = self.desk.read(cx);
        let now = state.now();
        let portraits = free_portraits(&state.workbench().bots);
        let cards = TEMPLATES.iter().zip(portraits).enumerate();
        let cards = cards.map(|(nth, (template, portrait))| {
            let card = radio(nth, template.spoken(l, now));
            template.on_card(card, portrait, now, cx)
        });
        let (name, about) = (l.someone_else(), l.from_an_empty_page());
        let nobody = radio(TEMPLATES.len(), format!("{name}, {about}"))
            .v_flex()
            .justify_center()
            .gap(pt(2.))
            .p(pt(14.))
            .card(cx)
            .child(div().title().child(name))
            .child(div().detail().text_color(p.soft).child(about));
        let cards: Vec<_> = cards.chain([nobody]).collect();
        let name = l.begin_with();
        div().child(form_name(name, None, cx)).child(
            base::RadioGroup::new("templates")
                .aria_label(name)
                .child(beside_each_other(cards, pt(240.), 6)),
        )
    }

    fn identity(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = cx.language();
        let p = cx.palette();
        let paper = self.draft().identity.clone();
        let is_edited = paper.read(cx).is_edited();
        let current_text = paper.read(cx).text(cx);
        let is_empty = current_text.trim().is_empty();
        let reset = self.template.and_then(|nth| {
            let template_text = TEMPLATES[nth].identity();
            (current_text.trim() != template_text.trim()).then(|| {
                let paper = paper.clone();
                small_button("reset-identity", l.edited_reset_to_template()).on_click(
                    move |_, _, cx| {
                        paper.update(cx, |paper, cx| paper.replace(template_text, cx));
                    },
                )
            })
        });
        let toggle = {
            let paper = paper.clone();
            let name = match (is_edited, is_empty) {
                (true, _) => l.done_with_the_file(),
                (false, true) => l.write_the_file(),
                (false, false) => l.change_this(),
            };
            button("edit-identity", name).on_click(move |_, window, cx| {
                paper.update(cx, |paper, cx| match is_edited {
                    true => paper.read(cx),
                    false => paper.edit(window, cx),
                });
            })
        };
        let about = l.what_an_identity_is();
        div()
            .v_flex()
            .gap(pt(8.))
            .child(
                div()
                    .flex()
                    .items_end()
                    .justify_between()
                    .gap(pt(12.))
                    .child(form_name(l.identity(), Some(about), cx).min_w_0())
                    .child(
                        div()
                            .h_flex()
                            .flex_none()
                            .gap(pt(6.))
                            .children(reset)
                            .child(toggle),
                    ),
            )
            .child(match (is_edited, is_empty) {
                (true, _) => paper.into_any_element(),
                (false, true) => div()
                    .p(pt(14.))
                    .rounded(radius::CONTROL)
                    .border_1()
                    .border_color(p.line)
                    .text_center()
                    .child(spoken(l.no_identity_yet()).list().text_color(p.faint))
                    .into_any_element(),
                (false, false) => div()
                    .px(pt(14.))
                    .py(pt(12.))
                    .card(cx)
                    .child(paper)
                    .into_any_element(),
            })
    }
}

impl Render for NewBot {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let room = cx.points(window.viewport_size().width);
        let (wide, narrow) = (room >= WIDE, room < NARROW);
        let setup = self.setup(cx).map(|setup| {
            let this = cx.weak_entity();
            let mut lines = setup_lines(
                &self.desk,
                &setup,
                narrow,
                move |setup, _, cx| {
                    this.update(cx, |this, cx| {
                        this.setup = Some(setup);
                        cx.notify();
                    })
                    .ok();
                },
                window,
                cx,
            );
            lines.extend(self.projects_line(cx));
            lines.extend(self.habit_line(cx));
            form(lines, cx)
        });
        let who = self.who(wide, cx);
        let (beside, above) = match wide {
            true => (Some(who), None),
            false => (None, Some(who)),
        };
        let page = div()
            .v_flex()
            .w_full()
            .px(pt(16.))
            .pb(pt(32.))
            .gap(pt(12.))
            .children(above)
            .child(self.templates(cx))
            .child(form_name(l.how_it_works(), None, cx))
            .children(setup)
            .child(self.identity(cx));
        let create_default = small_button("create-default-team", l.create_default_team())
            .icon(Icon::Team.regular())
            .disabled(self.desk.read(cx).is_creating_default_team())
            .on_click(cx.listener(|this, _, _, cx| {
                create_default_team(&this.desk, None, cx);
            }));
        div()
            .id("new-bot")
            .v_flex()
            .size_full()
            .child(head(l.page(Page::NewBot), l.what_a_bot_is(), &self.desk).child(create_default))
            .child(
                div().flex().flex_1().min_h_0().children(beside).child(
                    div()
                        .id("details")
                        .test_support()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .overflow_y_scroll()
                        .child(page),
                ),
            )
    }
}
