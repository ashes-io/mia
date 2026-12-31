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
    Space, Wake, Workbench, title_of,
};
use uuid::Uuid;

use super::when::{Lack, Projects, When, projects};
use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, Language, Named, TextSize as _, button,
    choice, form, hint, main_button, pt, select, switch, text_field,
    window::{desk::Desk, words::joined},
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
    /// Whom a new one wakes. That cannot be changed later.
    whom: Option<Whom>,
    offered: Entity<SelectState<Vec<Named<Whom>>>>,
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

#[derive(Clone, Copy, Debug, PartialEq)]
enum Whom {
    /// Whoever leads there.
    Project(ProjectId),
    Bot(Space),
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
    Whom,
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
        let offers = l.whom_to_wake(desk.read(cx).workbench());
        let whom = match (bot, &offers[..]) {
            (Some(bot), _) => Some(Whom::Bot(Space::without_project(bot))),
            // With one project there is nothing to choose.
            (None, [Named(only @ Whom::Project(_), _), others @ ..])
                if !others.iter().any(|it| matches!(it.0, Whom::Project(_))) =>
            {
                Some(*only)
            }
            (None, [Named(only, _)]) => Some(*only),
            _ => None,
        };
        let at = offers.iter().position(|it| Some(it.0) == whom);
        let offered = cx.new(|cx| SelectState::new(offers, at.map(IndexPath::new), window, cx));
        cx.observe_global_in::<Language>(window, |this, window, cx| {
            let offers = cx.language().whom_to_wake(this.desk.read(cx).workbench());
            let at = offers.iter().position(|it| Some(it.0) == this.whom);
            this.offered.update(cx, |offered, cx| {
                offered.set_items(offers, window, cx);
                offered.set_selected_index(at.map(IndexPath::new), window, cx);
            });
        })
        .detach();
        cx.subscribe(&offered, |this, _, SelectEvent::Confirm(whom), cx| {
            this.whom = *whom;
            this.change(cx);
        })
        .detach();

        let mut field = |text: &str, example: fn(Language) -> &'static str| {
            let field = cx.new(|cx| InputState::new(window, cx).default_value(text.to_owned()));
            hint(&field, example, window, cx);
            cx.observe(&field, |this, _, cx| this.change(cx)).detach();
            field
        };
        let precheck = plan.as_ref().and_then(|plan| plan.precheck.clone());
        let name = field(plan.as_ref().map_or("", |plan| &plan.name), |l| {
            l.named_after_the_task()
        });
        let command = field(
            precheck.as_ref().map_or("", |precheck| &precheck.command),
            |_| "git fetch && ! git diff --quiet HEAD @{upstream}",
        );
        let when = cx.new(|cx| When::new(plan.as_ref().map(|it| &it.wake), desk, window, cx));
        cx.observe(&when, |this, _, cx| this.change(cx)).detach();
        let instructions = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(4, 20)
                .default_value(
                    plan.as_ref()
                        .map(|plan| plan.instructions.clone())
                        .unwrap_or_default(),
                )
        });
        hint(&instructions, |l| l.example_of_instructions(), window, cx);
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
            whom,
            offered,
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
        self.instructions
            .update(cx, |field, cx| field.focus(window, cx));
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
        let now = self.desk.read(cx).now();
        let Ok(plan) = fields.plan(now) else {
            self.told = true;
            return cx.notify();
        };
        let known = self.automation;
        let id = known.unwrap_or_else(|| Uuid::now_v7().into());
        let command = {
            let plan = plan.clone();
            match (known, self.whom) {
                (Some(automation), _) => AutomationCommand::Edit { automation, plan },
                (None, Some(Whom::Bot(space))) => AutomationCommand::Create { id, space, plan },
                (None, Some(Whom::Project(project))) => {
                    AutomationCommand::CreateIn { id, project, plan }
                }
                (None, None) => {
                    self.told = true;
                    return cx.notify();
                }
            }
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
        let row = row.child(button("discard", l.discard()).on_click(discard));
        match self.automation {
            None => Some(row.child(save(l.create_it()))),
            Some(_) if !self.is_changed(cx) => None,
            Some(_) => Some(row.child(save(l.save()))),
        }
    }

    fn run_in(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = cx.language();
        let this = cx.weak_entity();
        choice(
            "run-in",
            [l.in_its_home(), l.in_a_new_session()],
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
        let name = l.precheck();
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
        let command = l.command();
        let folder = l.in_this_project();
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
                        .placeholder(l.choose_a_project())
                        .w_full()
                        .into_any_element(),
                ))
        });
        div()
            .v_flex()
            .w_full()
            .items_end()
            .gap(pt(8.))
            .child(toggle)
            .children(fields)
    }
}

impl Fields {
    fn plan(&self, now: Timestamp) -> Result<Plan, Gap> {
        let filled = |text: &String, gap: Gap| match text.is_empty() {
            true => Err(gap),
            false => Ok(text.clone()),
        };
        let instructions = filled(&self.instructions, Gap::Instructions)?;
        let name = Some(self.name.clone()).filter(|name| !name.is_empty());
        let name = name.or_else(|| title_of(&instructions)).unwrap_or_default();
        let wake = self.wake.clone().map_err(Gap::When)?;
        if let Wake::At { schedule, .. } = &wake {
            let next = schedule.next_after(now, &TimeZone::system());
            next.ok_or(Gap::When(Lack::Past))?;
        }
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
        let plan = self.fields(cx).plan(self.desk.read(cx).now());
        let gap = match plan {
            _ if !self.told => None,
            Err(gap) => Some(gap),
            Ok(_) if self.automation.is_none() && self.whom.is_none() => Some(Gap::Whom),
            Ok(_) => None,
        };
        let lack = match &gap {
            Some(Gap::When(lack)) => Some(lack.clone()),
            _ => None,
        };
        let gap = |wanted: &[Gap]| {
            let gap = gap.as_ref().filter(|gap| wanted.contains(gap));
            gap.map(|gap| l.gap(gap))
        };
        let name = l.name();
        let whom = l.whom_it_wakes();
        let task = l.what_it_is_to_do();
        let whom = self.automation.is_none().then(|| {
            let offered = select(&self.offered, whom, cx)
                .placeholder(l.choose_a_project_or_a_bot())
                .w_full();
            FormLine::new(whom, offered).problem(gap(&[Gap::Whom]))
        });
        let refused = self.refused.as_ref();
        let named = FormLine::new(name, text_field(&self.name, name, cx).w_full()).problem(
            refused.map(|refused| match refused {
                Refused::NameTaken => l.bot_has_another_automation_of_this_name().into(),
                refused => l.refused(refused),
            }),
        );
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
        let run_in =
            FormLine::new(l.where_it_runs(), self.run_in(cx)).hint(l.a_home_or_a_new_session());
        let precheck = FormLine::new(l.only_if_it_is_worth_it(), self.precheck(cx))
            .hint(l.what_a_precheck_does())
            .problem(gap(&[Gap::Command, Gap::Folder]));
        let precheck = match self.has_precheck {
            true => precheck,
            false => precheck.small(),
        };
        let lines = std::iter::once(instructions)
            .chain(whom)
            .chain(when)
            .chain([named, run_in, precheck]);
        form(lines, cx)
    }
}

impl Language {
    /// The projects, for whoever leads there, and then all bots.
    fn whom_to_wake(self, workbench: &Workbench) -> Vec<Named<Whom>> {
        let projects = workbench.projects.iter().filter(|project| project.trusted);
        let projects = projects.map(|project| {
            let name = joined([&*project.name, self.mia_picks_the_bot()]);
            Named(Whom::Project(project.id), name.into())
        });
        let bots = workbench.bots.iter();
        let spaces = bots.flat_map(|bot| workbench.spaces_of(bot.id));
        let bots = spaces.map(|space| Named(Whom::Bot(space), self.space(space, workbench).into()));
        projects.chain(bots).collect()
    }

    fn gap(self, gap: &Gap) -> SharedString {
        match gap {
            Gap::Whom => self.choose_a_project_or_a_bot(),
            Gap::Instructions => self.say_what_the_bot_is_to_do(),
            Gap::Command => self.the_command_is_missing(),
            Gap::Folder => self.choose_where_the_command_runs(),
            Gap::When(lack) => return self.lack(lack),
        }
        .into()
    }
}
