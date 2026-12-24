use gpui_kit::{
    base,
    component::{
        StyledExt as _, WindowExt as _,
        input::{InputEvent, InputState, TextareaState},
    },
    prelude::*,
    *,
};
use jiff::{Timestamp, tz::TimeZone};
use mia_domain::{AutomationCommand, Bot, BotCommand, BotId, Plan, Portrait, Refused, Space};
use uuid::Uuid;

use super::{beside_each_other, head};
use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, KeyboardRing as _, Language, Measures as _,
    Surfaces as _, TextSize as _,
    bot::{Paper, Setup, TEMPLATES, Who, free_portraits, setup_lines},
    button, form, form_name, height, main_button, pt, radius, spoken, switch,
    window::{
        desk::{Desk, Page, Place},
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
    name: Entity<InputState>,
    /// What is wrong with the name.
    problem: Option<Refused>,
    creating: Option<Task<()>>,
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
        let agents = desk.read(cx).agents().clone();
        cx.observe(&agents, |_, _, cx| cx.notify()).detach();

        let name = cx.new(|cx| {
            InputState::new(window, cx).placeholder(l.pick("What is it called?", "叫什么名字？"))
        });
        cx.subscribe_in(&name, window, |this, _, event, window, cx| match event {
            InputEvent::Change => {
                this.problem = None;
                cx.notify();
            }
            InputEvent::PressEnter { .. } => this.create(window, cx),
            _ => {}
        })
        .detach();
        name.update(cx, |name, cx| name.focus(window, cx));

        let drafts = std::array::from_fn(|nth| {
            let template = TEMPLATES.get(nth);
            let job = template.map_or("", |template| template.job(l));
            let identity = template.map_or("", |template| template.identity(l));
            Draft {
                has_habit: false,
                job: cx.new(|cx| {
                    TextareaState::new(window, cx)
                        .auto_grow(1, 4)
                        .placeholder(
                            l.pick("What it is for, in one sentence", "用一句话说它负责什么"),
                        )
                        .default_value(job)
                }),
                identity: cx.new(|cx| Paper::new(l.pick("Identity", "身份"), identity, cx)),
            }
        });
        let mut new_bot = Self {
            desk: desk.clone(),
            id,
            name,
            problem: None,
            creating: None,
            portrait: None,
            setup: None,
            template: Some(0),
            drafts,
        };
        new_bot.follow(window, cx);
        new_bot
    }

    /// Takes the template that the user has picked elsewhere. Goes to the bot once it is there,
    /// unless they are elsewhere by now.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(template) = self.desk.update(cx, |desk, _| desk.take_template()) {
            self.template = Some(template);
            self.name.update(cx, |name, cx| name.focus(window, cx));
        }
        let (desk, id) = (self.desk.clone(), self.id);
        let state = desk.read(cx);
        if state.workbench().bot(id).is_none() || self.creating.take().is_none() {
            return;
        }
        if state.place() != Place::Page(Page::NewBot) {
            return;
        }
        cx.defer(move |cx| desk.update(cx, |desk, cx| desk.pick(id, cx)));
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
        let when = l.wake(&plan.wake, Timestamp::now(), &TimeZone::system());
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
        let hint = l.pick(
            "It is woken for this. You can change it under Automations.",
            "到时候会唤醒它，之后可以在“自动化”里改。",
        );
        Some(FormLine::new(l.pick("By itself", "自己做"), control).hint(hint))
    }

    fn setup(&self, cx: &mut App) -> Option<Setup> {
        self.setup.clone().or_else(|| Setup::usual(&self.desk, cx))
    }

    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.creating.is_some() {
            return;
        }
        let name = self.name.read(cx).value().trim().to_owned();
        if name.is_empty() {
            self.problem = Some(Refused::Empty);
            self.name.update(cx, |name, cx| name.focus(window, cx));
            return cx.notify();
        }
        let Some(setup) = self.setup(cx) else {
            return;
        };
        let draft = self.draft();
        let bot = Bot {
            id: self.id,
            name,
            position: String::new(),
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
            space: Space::without_project(self.id),
            plan,
        });
        let host = self.desk.read(cx).host().clone();
        let created = host.send(command.into(), cx);
        self.desk.update(cx, |desk, _| desk.await_bot(Some(bot)));
        self.creating = Some(cx.spawn_in(window, async move |this, cx| {
            let created = created.await;
            this.update_in(cx, |this, window, cx| {
                let Err(refused) = created else {
                    // Once the bot is there, the user is taken to it.
                    let desk = &this.desk;
                    return desk.update(cx, |desk, cx| {
                        habit.into_iter().for_each(|habit| desk.send(habit, cx));
                    });
                };
                this.creating = None;
                this.desk.update(cx, |desk, _| desk.await_bot(None));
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

    /// Who it is going to be, and the button that brings it to life.
    fn who(&self, wide: bool, cx: &mut Context<Self>) -> AnyElement {
        let l = cx.language();
        let p = cx.palette();
        let name = self.name.read(cx).value();
        let create = main_button("create", l.create(name.trim()))
            .w_full()
            .h(height::ROW)
            .on_click(cx.listener(|this, _, window, cx| this.create(window, cx)));
        let words = l.pick(
            "It begins when you tell it something, and everything about it can be changed later.",
            "你跟它说话，它才开始工作。这里的一切以后都能改。",
        );
        let hint = spoken(words).label().text_center().text_color(p.faint);
        let this = cx.weak_entity();
        let bots = &self.desk.read(cx).workbench().bots;
        let who = Who {
            others: bots.iter().map(|bot| bot.portrait).collect(),
            portrait: self.portrait(cx),
            name: &self.name,
            problem: self.problem.as_ref(),
            job: &self.draft().job,
        };
        who.show(
            [create.into_any_element(), hint.into_any_element()],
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
        let portraits = free_portraits(&self.desk.read(cx).workbench().bots);
        let cards = TEMPLATES.iter().zip(portraits).enumerate();
        let cards = cards.map(|(nth, (template, portrait))| {
            let card = radio(nth, template.spoken(l));
            template.on_card(card, portrait.tones(), cx)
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
        let name = l.pick("Begin with", "从谁开始");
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
        let is_empty = paper.read(cx).text(cx).trim().is_empty();
        let toggle = {
            let paper = paper.clone();
            let name = match (is_edited, is_empty) {
                (true, _) => l.pick("Done", "写好了"),
                (false, true) => l.pick("Write it", "动手写"),
                (false, false) => l.pick("Change", "修改"),
            };
            button("edit-identity", name).on_click(move |_, window, cx| {
                paper.update(cx, |paper, cx| match is_edited {
                    true => paper.read(cx),
                    false => paper.edit(window, cx),
                });
            })
        };
        let about = l.pick(
            "Who it is, how it works and what it must never do. It reads this before everything \
             else.",
            "它是谁、怎么做事、绝不能做什么。它会先读这个，再读别的。",
        );
        div()
            .v_flex()
            .gap(pt(8.))
            .child(
                div()
                    .flex()
                    .items_end()
                    .justify_between()
                    .gap(pt(12.))
                    .child(form_name(l.pick("Identity", "身份"), Some(about), cx).min_w_0())
                    .child(toggle.flex_none()),
            )
            .child(match (is_edited, is_empty) {
                (true, _) => paper.into_any_element(),
                (false, true) => div()
                    .p(pt(14.))
                    .rounded(radius::CONTROL)
                    .border_1()
                    .border_color(p.line)
                    .text_center()
                    .child(
                        spoken(l.pick(
                            "Nothing yet. It gets along with its job alone, but works better \
                             when it knows what matters to you.",
                            "还是空的。只有职责它也能工作，但知道你看重什么，会做得更好。",
                        ))
                        .list()
                        .text_color(p.faint),
                    )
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
            .child(form_name(l.pick("How it works", "怎么运行"), None, cx))
            .children(setup)
            .child(self.identity(cx));
        div()
            .id("new-bot")
            .v_flex()
            .size_full()
            .child(head(l.page(Page::NewBot), l.what_a_bot_is(), cx))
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

impl Language {
    fn create(self, name: &str) -> SharedString {
        match (self, name) {
            (_, "") => self.pick("Create the bot", "创建").into(),
            (Self::English, name) => format!("Create {name}").into(),
            (Self::Chinese, name) => format!("创建{name}").into(),
        }
    }
}
