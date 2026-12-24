//! An agent that the user adds to those that mia knows, by naming its command.

use gpui_kit::{component::input::Textarea, prelude::*, *};
use mia_domain::{AgentId, CustomAgent, Mode};
use uuid::Uuid;

use super::{
    agents, live_line,
    page::{group, page},
    words::Problem,
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, Language, LiveLines, LiveText,
    TextSize as _, choice, form, main_button, pt, spoken,
    window::desk::{Desk, Spot},
};

/// Where the user adds an agent.
pub fn open_new(desk: &Entity<Desk>, window: &mut Window, cx: &mut App) -> AnyView {
    let agent = CustomAgent {
        id: AgentId(Uuid::now_v7().to_string()),
        name: String::new(),
        program: String::new(),
        arguments: Vec::new(),
        mode: Mode::Chat,
    };
    let form = CommandForm::new(agent, desk, |_, _| {}, window, cx);
    let desk = desk.clone();
    cx.new(|_| NewAgent { desk, form }).into()
}

struct NewAgent {
    desk: Entity<Desk>,
    form: Entity<CommandForm>,
}

impl NewAgent {
    /// Adds the agent if nothing is missing or wrong, and goes on to its own page.
    fn add(&self, cx: &mut App) {
        if !CommandForm::insist(&self.form, cx) {
            return;
        }
        let agent = self.form.read(cx).agent.clone();
        let spot = Spot::Agent(agent.id.clone());
        agents::change(&self.desk, |settings| settings.custom.push(agent), cx);
        self.desk
            .update(cx, |desk, cx| desk.open_settings(spot, cx));
    }
}

impl Render for NewAgent {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let add = main_button("add", l.add()).on_click(cx.listener(|page, _, _, cx| page.add(cx)));
        page(l.add_an_agent(), l.about_own_agents())
            .back(Spot::Agents, l.agents(), &self.desk, cx)
            .left([group(l.its_command(), self.form.clone())
                .below([div().flex().justify_end().child(add)])])
    }
}

/// Everything about an added agent that mia has to be told.
pub struct CommandForm {
    /// It is as sound as the user has made it up to now.
    agent: CustomAgent,
    name: Entity<LiveText<Problem>>,
    program: Entity<LiveText<Problem>>,
    arguments: Entity<LiveLines<Problem>>,
    keep: Keep,
}

type Keep = Box<dyn Fn(&CustomAgent, &mut App)>;

impl CommandForm {
    /// `keep` gets the agent with every change that makes sense.
    pub fn new(
        agent: CustomAgent,
        desk: &Entity<Desk>,
        keep: impl Fn(&CustomAgent, &mut App) + 'static,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx| {
            let this = cx.entity().downgrade();
            let change = move |change: &dyn Fn(&mut CustomAgent), cx: &mut App| {
                let changed = |form: &mut Self, cx: &mut Context<Self>| form.change(change, cx);
                this.update(cx, changed).ok();
            };
            let (desk, id, rename) = (desk.clone(), agent.id.clone(), change.clone());
            let use_name = move |name: &str, cx: &mut App| {
                if name.is_empty() {
                    return Err(Problem::Missing);
                }
                let agents = desk.read(cx).agents().read(cx).profiles();
                if agents.iter().any(|it| it.name == name && it.id != id) {
                    return Err(Problem::Taken);
                }
                rename(&|agent| agent.name = name.into(), cx);
                Ok(())
            };
            let set_program = change.clone();
            let use_program = move |program: &str, cx: &mut App| {
                if program.is_empty() {
                    return Err(Problem::Missing);
                }
                if program.contains('/') && !program.starts_with('/') {
                    return Err(Problem::NoFullPath);
                }
                set_program(&|agent| agent.program = program.into(), cx);
                Ok(())
            };
            let use_arguments = move |lines: &str, cx: &mut App| {
                let lines = lines.lines().map(str::trim).filter(|line| !line.is_empty());
                let arguments: Vec<String> = lines.map(Into::into).collect();
                change(&|agent| agent.arguments.clone_from(&arguments), cx);
                Ok(())
            };
            let name = LiveText::new(agent.name.clone(), "", use_name, window, cx);
            let program = LiveText::new(agent.program.clone(), "my-agent", use_program, window, cx);
            let arguments = LiveLines::with_lines(
                agent.arguments.join("\n"),
                "--acp",
                use_arguments,
                window,
                cx,
            );
            for field in [&name, &program] {
                cx.observe(field, |_, _, cx| cx.notify()).detach();
            }
            Self {
                agent,
                name,
                program,
                arguments,
                keep: Box::new(keep),
            }
        })
    }

    fn change(&mut self, change: impl FnOnce(&mut CustomAgent), cx: &mut Context<Self>) {
        let old = self.agent.clone();
        change(&mut self.agent);
        if self.agent != old {
            (self.keep)(&self.agent, cx);
            cx.notify();
        }
    }

    /// Says at each field what is missing or wrong. False if there is anything.
    fn insist(this: &Entity<Self>, cx: &mut App) -> bool {
        let form = this.read(cx);
        let fields = [form.name.clone(), form.program.clone()];
        let sound = fields.map(|field| field.update(cx, LiveText::insist));
        sound == [true; 2]
    }
}

impl Render for CommandForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        const MODES: [Mode; 2] = [Mode::Chat, Mode::Terminal];
        let chosen = MODES.iter().position(|mode| *mode == self.agent.mode);
        let set_mode = cx.listener(|form, mode: &Mode, _, cx| {
            form.change(|agent| agent.mode = *mode, cx);
        });
        let mode = choice(
            "kind",
            MODES.map(|mode| l.mode(mode)),
            chosen.unwrap_or_default(),
            move |nth, window, cx| set_mode(&MODES[nth], window, cx),
            cx,
        );
        let arguments = l.arguments();
        let lines = Textarea::new(self.arguments.read(cx).input())
            .aria_label(arguments)
            .code()
            .h(pt(64.));
        form(
            [
                live_line(l.name(), &self.name, l, cx),
                FormLine::new(l.shown_as(), mode).note(Some(
                    spoken(l.what_mia_knows(self.agent.mode))
                        .label()
                        .text_color(cx.palette().faint),
                )),
                live_line(l.program(), &self.program, l, cx).hint(l.name_in_path_or_whole_path()),
                FormLine::new(arguments, lines).hint(l.one_on_each_line()),
            ],
            cx,
        )
    }
}

impl Language {
    /// What the user can expect of an agent that mia has never heard of.
    fn what_mia_knows(self, mode: Mode) -> &'static str {
        match mode {
            Mode::Chat => self.about_acp_agents(),
            Mode::Terminal => self.about_terminal_agents(),
        }
    }
}
