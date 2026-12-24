use gpui_kit::{
    component::{
        Disableable as _, IndexPath, StyledExt as _,
        input::{InputState, Textarea, TextareaState},
        select::{SelectEvent, SelectState},
    },
    prelude::*,
    *,
};
use jiff::{Timestamp, tz::TimeZone};
use mia_domain::{
    Automation, AutomationCommand, AutomationId, BotId, Plan, Precheck, ProjectId, Refused, RunIn,
    Space, Wake,
};
use uuid::Uuid;

use super::when::{Lack, Projects, When, projects};
use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, Language, Named, TextSize as _, button,
    choice, form, main_button, pt, select, switch, text_field, window::desk::Desk,
};

/// The plan of an automation, as the user is changing it. It counts once they have saved it,
/// because half a plan would wake the bot at the wrong time.
pub struct Editor {
    desk: Entity<Desk>,
    /// `None` if this will be a new one.
    automation: Option<AutomationId>,
    /// What the fields were filled in from, and what was in them then.
    before: Option<Plan>,
    filled_in: Option<Fields>,
    /// Whom it wakes. That cannot be changed later.
    bot: Option<BotId>,
    bots: Entity<SelectState<Vec<Named<BotId>>>>,
    name: Entity<InputState>,
    when: Entity<When>,
    instructions: Entity<TextareaState>,
    run_in: RunIn,
    has_precheck: bool,
    command: Entity<InputState>,
    folder: Projects,
    /// Whether the user wanted it saved as it was. From then on they are told what is missing.
    told: bool,
    /// What mia had against it.
    refused: Option<Refused>,
    saving: Option<Task<()>>,
}

/// What is in the fields, whether it makes sense or not.
#[derive(Clone, Debug, PartialEq)]
struct Fields {
    name: String,
    wake: Result<Wake, Lack>,
    instructions: String,
    run_in: RunIn,
    precheck: Option<(String, Option<ProjectId>)>,
}

/// What is missing before the plan can be carried out.
#[derive(Clone, Debug, PartialEq)]
enum Gap {
    Bot,
    Name,
    When(Lack),
    Instructions,
    Command,
    Folder,
}

impl Editor {
    pub fn new(
        automation: Option<&Automation>,
        bot: Option<BotId>,
        desk: &Entity<Desk>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let l = cx.language();
        let plan = automation.map(|it| it.plan.clone());
        let bot = automation.map(|it| it.space.bot).or(bot);

        let known = &desk.read(cx).workbench().bots;
        let at = known.iter().position(|it| Some(it.id) == bot);
        let names: Vec<_> = known
            .iter()
            .map(|it| Named(it.id, l.bot(it).into()))
            .collect();
        let bots = cx.new(|cx| SelectState::new(names, at.map(IndexPath::new), window, cx));
        cx.subscribe(&bots, |this, _, SelectEvent::Confirm(bot), cx| {
            this.bot = *bot;
            this.change(cx);
        })
        .detach();

        let mut field = |text: &str, hint: &'static str| {
            let field = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(hint)
                    .default_value(text.to_owned())
            });
            cx.observe(&field, |this, _, cx| this.change(cx)).detach();
            field
        };
        let precheck = plan.as_ref().and_then(|plan| plan.precheck.clone());
        let name = field(
            plan.as_ref().map_or("", |plan| &plan.name),
            l.pick("What is it called?", "叫什么名字？"),
        );
        let command = field(
            precheck.as_ref().map_or("", |precheck| &precheck.command),
            "git fetch && ! git diff --quiet HEAD @{upstream}",
        );
        let when = cx.new(|cx| When::new(plan.as_ref().map(|it| &it.wake), desk, window, cx));
        cx.observe(&when, |this, _, cx| this.change(cx)).detach();
        let instructions = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(4, 20)
                .placeholder(l.pick(
                    "Tell me which pull requests wait for me.",
                    "告诉我哪些 pull request 在等我。",
                ))
                .default_value(
                    plan.as_ref()
                        .map(|plan| plan.instructions.clone())
                        .unwrap_or_default(),
                )
        });
        cx.observe(&instructions, |this, _, cx| this.change(cx))
            .detach();
        let known = &desk.read(cx).workbench().projects;
        let only = (known.len() == 1).then(|| known[0].id);
        let folder = precheck.as_ref().map(|precheck| precheck.project).or(only);
        let folder = projects(folder, desk, window, cx);
        cx.observe(&folder, |this, _, cx| this.change(cx)).detach();
        let mut editor = Self {
            desk: desk.clone(),
            automation: automation.map(|it| it.id),
            bot,
            bots,
            name,
            when,
            instructions,
            run_in: plan.as_ref().map(|plan| plan.run_in).unwrap_or_default(),
            has_precheck: precheck.is_some(),
            command,
            folder,
            before: plan,
            filled_in: None,
            told: false,
            refused: None,
            saving: None,
        };
        editor.filled_in = Some(editor.fields(cx));
        editor
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.name.update(cx, |name, cx| name.focus(window, cx));
    }

    /// What the fields were filled in from.
    pub fn before(&self) -> Option<&Plan> {
        self.before.as_ref()
    }

    /// Whether there is something here that would be lost.
    pub fn is_changed(&self, cx: &App) -> bool {
        self.filled_in.as_ref() != Some(&self.fields(cx))
    }

    fn change(&mut self, cx: &mut Context<Self>) {
        self.refused = None;
        cx.notify();
    }

    fn fields(&self, cx: &App) -> Fields {
        let text = |field: &Entity<InputState>| field.read(cx).value().trim().to_owned();
        let folder = self.folder.read(cx).selected_value().copied();
        Fields {
            name: text(&self.name),
            wake: self.when.read(cx).wake(cx),
            instructions: self.instructions.read(cx).value().trim().to_owned(),
            run_in: self.run_in,
            precheck: self.has_precheck.then(|| (text(&self.command), folder)),
        }
    }

    pub fn save(&mut self, cx: &mut Context<Self>) {
        if self.saving.is_some() {
            return;
        }
        let fields = self.fields(cx);
        let (Ok(plan), Some(bot)) = (fields.plan(), self.bot) else {
            self.told = true;
            return cx.notify();
        };
        let known = self.automation;
        let id = known.unwrap_or_else(|| Uuid::now_v7().into());
        let command = match known {
            Some(automation) => AutomationCommand::Edit {
                automation,
                plan: plan.clone(),
            },
            None => AutomationCommand::Create {
                id,
                space: Space::without_project(bot),
                plan: plan.clone(),
            },
        };
        let host = self.desk.read(cx).host().clone();
        let saved = host.send(command.into(), cx);
        self.saving = Some(cx.spawn(async move |this, cx| {
            let saved = saved.await;
            this.update(cx, |this, cx| {
                this.saving = None;
                match saved {
                    Ok(()) => {
                        this.before = Some(plan);
                        this.filled_in = Some(fields);
                        if known.is_none() {
                            let desk = this.desk.clone();
                            desk.update(cx, |desk, cx| desk.open_automation(id, cx));
                        }
                    }
                    Err(refused) => this.refused = Some(refused),
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// What saves the plan, once there is something to save. `discard` puts the fields back.
    pub fn buttons<Discard: Fn(&ClickEvent, &mut Window, &mut App) + 'static>(
        &self,
        discard: Discard,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<Discard>> {
        let l = cx.language();
        let save = |name: &'static str| {
            main_button("save", name)
                .disabled(self.saving.is_some())
                .on_click(cx.listener(|this, _, _, cx| this.save(cx)))
        };
        let row = div().h_flex().flex_none().gap(pt(6.));
        let row = row.child(button("discard", l.pick("Discard", "放弃修改")).on_click(discard));
        match self.automation {
            None => Some(row.child(save(l.pick("Create it", "创建")))),
            Some(_) if !self.is_changed(cx) => None,
            Some(_) => Some(row.child(save(l.pick("Save", "保存")))),
        }
    }

    fn run_in(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = cx.language();
        let this = cx.weak_entity();
        choice(
            "run-in",
            [
                l.pick("In its Home", "在它的主会话里"),
                l.pick("In a new session", "在新会话里"),
            ],
            usize::from(self.run_in == RunIn::NewSession),
            move |nth, _, cx| {
                this.update(cx, |this, cx| {
                    this.run_in = [RunIn::Home, RunIn::NewSession][nth];
                    this.change(cx);
                })
                .ok();
            },
            cx,
        )
    }

    fn precheck(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = cx.language();
        let p = cx.palette();
        let name = l.pick("Precheck", "前置检查");
        let toggle = switch("precheck", name, self.has_precheck).on_change(cx.listener(
            |this, on, _, cx| {
                this.has_precheck = *on;
                this.change(cx);
            },
        ));
        let line = |name: &'static str, field: AnyElement| {
            div()
                .v_flex()
                .w_full()
                .gap(pt(4.))
                .child(div().label().text_color(p.soft).child(name))
                .child(field)
        };
        let command = l.pick("Command", "命令");
        let folder = l.pick("In this project", "在这个项目里");
        let fields = self.has_precheck.then(|| {
            div()
                .v_flex()
                .w_full()
                .gap(pt(8.))
                .child(line(
                    command,
                    text_field(&self.command, command, cx)
                        .code()
                        .into_any_element(),
                ))
                .child(line(
                    folder,
                    select(&self.folder, folder, cx)
                        .placeholder(l.pick("Choose a project", "选一个项目"))
                        .w_full()
                        .into_any_element(),
                ))
        });
        div()
            .v_flex()
            .w_full()
            .gap(pt(8.))
            .child(toggle)
            .children(fields)
    }
}

impl Fields {
    fn plan(&self) -> Result<Plan, Gap> {
        let filled = |text: &String, gap: Gap| match text.is_empty() {
            true => Err(gap),
            false => Ok(text.clone()),
        };
        let name = filled(&self.name, Gap::Name)?;
        let wake = self.wake.clone().map_err(Gap::When)?;
        if let Wake::At { schedule, .. } = &wake {
            let next = schedule.next_after(Timestamp::now(), &TimeZone::system());
            next.ok_or(Gap::When(Lack::Past))?;
        }
        let instructions = filled(&self.instructions, Gap::Instructions)?;
        let precheck = match &self.precheck {
            None => None,
            Some((command, project)) => Some(Precheck {
                command: filled(command, Gap::Command)?,
                project: project.ok_or(Gap::Folder)?,
            }),
        };
        Ok(Plan {
            name,
            wake,
            instructions,
            run_in: self.run_in,
            precheck,
        })
    }
}

impl Render for Editor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let p = cx.palette();
        let gap = match self.bot {
            _ if !self.told => None,
            None => Some(Gap::Bot),
            Some(_) => self.fields(cx).plan().err(),
        };
        let lack = match &gap {
            Some(Gap::When(lack)) => Some(lack.clone()),
            _ => None,
        };
        let gap = |wanted: &[Gap]| {
            let gap = gap.as_ref().filter(|gap| wanted.contains(gap));
            gap.map(|gap| l.gap(gap))
        };
        let name = l.pick("Name", "名字");
        let whom = l.pick("Bot", "Bot");
        let task = l.pick("What it is to do", "要做什么");
        let bot = self.automation.is_none().then(|| {
            let bots = select(&self.bots, whom, cx)
                .placeholder(l.pick("Choose a bot", "选一个 bot"))
                .w_full();
            FormLine::new(whom, bots).problem(gap(&[Gap::Bot]))
        });
        let refused = self.refused.as_ref();
        let named = FormLine::new(name, text_field(&self.name, name, cx).w_full())
            .problem(gap(&[Gap::Name]))
            .or_problem(refused.map(|refused| {
                match refused {
                    Refused::NameTaken => l
                        .pick(
                            "This bot has another automation of this name",
                            "这个 bot 已经有同名的自动化了",
                        )
                        .into(),
                    refused => l.refused(refused),
                }
            }));
        let planned = self
            .filled_in
            .as_ref()
            .filter(|_| self.automation.is_some());
        let is_planned = planned.is_some_and(|it| it.wake == self.when.read(cx).wake(cx));
        let when = self
            .when
            .update(cx, |when, cx| when.lines(lack.as_ref(), is_planned, cx));
        let instructions = Textarea::new(&self.instructions)
            .aria_label(task)
            .list()
            .bg(p.card);
        let instructions = FormLine::new(task, instructions).problem(gap(&[Gap::Instructions]));
        let run_in = FormLine::new(l.pick("Where", "在哪里做"), self.run_in(cx)).hint(l.pick(
            "Its Home knows what you talked about. A new session begins with nothing.",
            "主会话知道你们聊过什么，新会话从头开始。",
        ));
        let precheck = FormLine::new(
            l.pick("Only if it is worth it", "值得才做"),
            self.precheck(cx),
        )
        .hint(l.pick(
            "The bot is only woken if this command succeeds. mia runs it without asking.",
            "这条命令成功了才唤醒 bot。mia 会直接运行它，不再询问。",
        ))
        .problem(gap(&[Gap::Command, Gap::Folder]));
        let lines =
            bot.into_iter()
                .chain([named])
                .chain(when)
                .chain([instructions, run_in, precheck]);
        form(lines, cx)
    }
}

impl Language {
    fn gap(self, gap: &Gap) -> SharedString {
        match gap {
            Gap::Bot => self.pick("Choose whom it wakes", "选一下唤醒谁"),
            Gap::Name => self.pick("It needs a name", "得有个名字"),
            Gap::Instructions => self.pick("Say what the bot is to do", "说一下要 bot 做什么"),
            Gap::Command => self.pick("The command is missing", "还没有写命令"),
            Gap::Folder => self.pick("Choose where the command runs", "选一下命令在哪里运行"),
            Gap::When(lack) => return self.lack(lack),
        }
        .into()
    }
}
