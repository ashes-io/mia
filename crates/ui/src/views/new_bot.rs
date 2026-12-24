use gpui_kit::{
    component::{
        StyledExt as _,
        input::{InputEvent, InputState, TextareaState},
    },
    prelude::*,
    *,
};
use jiff::{Timestamp, tz::TimeZone};
use mia_domain::{AutomationCommand, Bot, BotCommand, BotId, Eyes, Face, Plan, Refused};
use uuid::Uuid;

use crate::{
    ActiveLanguage as _, ActivePalette as _, BotFace, FormLine, Language, TextSize as _, Tile,
    bot::{Paper, Setup, TEMPLATES, Who, setup_lines},
    button,
    face::sleeper,
    form, form_name, heading, main_button, spoken, switch, tiles,
    window::{
        desk::{Desk, Page, Place},
        words::joined,
    },
};

/// Below this width everything stands in one column.
const WIDE: Pixels = px(960.);
/// Below this width tiles stand one below the other.
const NARROW: Pixels = px(620.);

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
    /// `None` while the face goes with the template.
    face: Option<Face>,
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
        cx.observe(desk, |this, _, cx| {
            this.follow(cx);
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
        Self {
            desk: desk.clone(),
            id,
            name,
            problem: None,
            creating: None,
            face: None,
            setup: None,
            template: Some(0),
            drafts,
        }
    }

    /// Goes to the bot once it is there, unless the user is elsewhere by now.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let (desk, id) = (self.desk.clone(), self.id);
        let state = desk.read(cx);
        if state.workbench().bot(id).is_none() || self.creating.take().is_none() {
            return;
        }
        if state.place() != Place::Page(Page::NewBot) {
            return;
        }
        let home = state.workbench().home(id).map(|home| home.id);
        cx.defer(move |cx| {
            desk.update(cx, |desk, cx| {
                desk.go(Place::Bot(id), cx);
                if let Some(home) = home {
                    desk.open(home, cx);
                }
            });
        });
    }

    fn draft(&self) -> &Draft {
        &self.drafts[self.template.unwrap_or(TEMPLATES.len())]
    }

    /// The faces that nobody has yet, one for each template and at last one for none.
    fn free_faces(&self, cx: &App) -> Vec<Face> {
        let bots = &self.desk.read(cx).workbench().bots;
        let mut taken: Vec<_> = bots.iter().map(|bot| bot.face).collect();
        let first = taken.len();
        for _ in &self.drafts {
            taken.push(Face::for_new_bot(&taken));
        }
        taken.split_off(first)
    }

    fn face(&self, cx: &App) -> Face {
        let of_template = || self.free_faces(cx)[self.template.unwrap_or(TEMPLATES.len())];
        self.face.unwrap_or_else(of_template)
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
            .gap(px(10.))
            .child(toggle.flex_none())
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(div().name().child(joined([plan.name, when])))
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
        let command = BotCommand::Create {
            identity: draft.identity.read(cx).text(cx).trim().to_owned(),
            bot: Bot {
                id: self.id,
                name,
                job: draft.job.read(cx).value().trim().to_owned(),
                face: self.face(cx),
                agent: setup.agent,
                mode: setup.mode,
                permission: setup.permission,
                paused: false,
                browser: true,
            },
        };
        let habit = self.habit(cx).filter(|_| draft.has_habit);
        let habit = habit.map(|plan| AutomationCommand::Create {
            id: Uuid::now_v7().into(),
            bot: self.id,
            plan,
        });
        let host = self.desk.read(cx).host().clone();
        let created = host.send(command.into(), cx);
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
                if refused == Refused::NameTaken {
                    this.problem = Some(refused);
                    this.name.update(cx, |name, cx| name.focus(window, cx));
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
        let face = self.face(cx);
        let name = self.name.read(cx).value();
        // It wants a name, and rests once it has one.
        let eyes = match name.trim() {
            "" => Eyes::NeedsYou,
            _ => Eyes::Idle,
        };
        let create = main_button("create", l.create(name.trim()))
            .w_full()
            .h(px(34.))
            .mt(px(4.))
            .on_click(cx.listener(|this, _, window, cx| this.create(window, cx)));
        let words = l.pick(
            "It begins when you tell it something, and everything about it can be changed later.",
            "你跟它说话，它才开始工作。这里的一切以后都能改。",
        );
        let hint = spoken(words).label().text_center().text_color(p.faint);
        let this = cx.weak_entity();
        let who = Who {
            face,
            eyes,
            name: &self.name,
            problem: self.problem.as_ref(),
            job: &self.draft().job,
        };
        who.show(
            [create.into_any_element(), hint.into_any_element()],
            wide,
            move |face, _, cx| {
                this.update(cx, |this, cx| {
                    this.face = Some(face);
                    cx.notify();
                })
                .ok();
            },
            cx,
        )
    }

    fn templates(&self, narrow: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = cx.language();
        let faces = self.free_faces(cx);
        let known = TEMPLATES.iter().zip(faces).enumerate();
        let known = known.map(|(nth, (template, face))| {
            let id = ElementId::named_usize("template", nth);
            Tile {
                picture: Some(BotFace::new(id, face, Eyes::Idle, px(36.)).into_any_element()),
                title: template.name(l).into(),
                detail: template.job(l).into(),
            }
        });
        let nothing = Tile {
            picture: Some(sleeper(px(36.), cx).flex_none().into_any_element()),
            title: l.pick("Someone else", "另一位").into(),
            detail: l
                .pick("Begins with an empty page.", "从一张白纸开始。")
                .into(),
        };
        let this = cx.weak_entity();
        tiles(
            "templates",
            l.pick("Begin with", "从谁开始"),
            known.chain([nothing]).collect::<Vec<_>>(),
            Some(self.template.unwrap_or(TEMPLATES.len())),
            if narrow { 1 } else { 2 },
            move |nth, _, cx| {
                this.update(cx, |this, cx| {
                    this.template = (nth < TEMPLATES.len()).then_some(nth);
                    cx.notify();
                })
                .ok();
            },
            cx,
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
            .gap(px(10.))
            .child(
                div()
                    .flex()
                    .items_end()
                    .justify_between()
                    .gap(px(14.))
                    .child(form_name(l.pick("Identity", "身份"), Some(about), cx).min_w_0())
                    .child(toggle.flex_none()),
            )
            .child(match (is_edited, is_empty) {
                (true, _) => paper.into_any_element(),
                (false, true) => div()
                    .p(px(18.))
                    .rounded(px(10.))
                    .border_1()
                    .border_dashed()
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
                    .px(px(18.))
                    .py(px(14.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(p.line)
                    .bg(p.raised)
                    .child(paper)
                    .into_any_element(),
            })
    }
}

impl Render for NewBot {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let p = cx.palette();
        let room = window.viewport_size().width;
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
        let title = div()
            .v_flex()
            .gap(px(4.))
            .child(heading(l.pick("New bot", "新建 bot")))
            .child(
                spoken(l.pick(
                    "A teammate that stays, with a job, a memory and a way of working.",
                    "一个会一直在的队友：有分工，有记忆，有自己的做事方式。",
                ))
                .name()
                .text_color(p.soft),
            );
        let who = self.who(wide, cx);
        let (beside, above) = match wide {
            true => (Some(who), None),
            false => (None, Some(who)),
        };
        let page = div()
            .v_flex()
            .w_full()
            .max_w(px(740.))
            .mx_auto()
            .px(px(24.))
            .pt(px(28.))
            .pb(px(40.))
            .gap(px(14.))
            .child(title)
            .children(above)
            .child(form_name(l.pick("Begin with", "从谁开始"), None, cx))
            .child(self.templates(narrow, cx))
            .child(form_name(l.pick("How it works", "怎么运行"), None, cx))
            .children(setup)
            .child(self.identity(cx));
        div()
            .id("new-bot")
            .flex()
            .size_full()
            .children(beside)
            .child(
                div()
                    .id("details")
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_y_scroll()
                    .child(page),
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
