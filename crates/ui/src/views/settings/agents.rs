//! The agents that mia runs, and how it runs them unless something else is chosen.

use gpui_kit::{component::StyledExt as _, prelude::*, *};
use mia_domain::{AgentId, AgentPreferences, AgentSettings, Installation, Mode, Obstacle, Profile};

use super::head;
use crate::{
    ActiveLanguage as _, FormLine, Language, Row,
    bot::look_again,
    button, choice, form, long_choice, pt,
    window::{
        desk::{Desk, Spot},
        words::joined,
    },
};

pub fn open(desk: &Entity<Desk>, cx: &mut App) -> AnyView {
    let agents = desk.read(cx).agents().clone();
    cx.new(|cx| {
        cx.observe(desk, |_, _, cx| cx.notify()).detach();
        cx.observe(&agents, |_, _, cx| cx.notify()).detach();
        Agents(desk.clone())
    })
    .into()
}

struct Agents(Entity<Desk>);

/// Changes how the user runs their agents.
pub fn change(desk: &Entity<Desk>, change: impl FnOnce(&mut AgentSettings), cx: &mut App) {
    let old = desk.read(cx).agent_settings();
    let mut settings = old.clone();
    change(&mut settings);
    if settings != old {
        let value = serde_json::to_value(settings).expect("it consists of plain values");
        desk.update(cx, |desk, cx| desk.set(AgentSettings::NAME, value, cx));
    }
}

/// How the user runs one agent.
pub fn preferences(desk: &Entity<Desk>, agent: &AgentId, cx: &App) -> AgentPreferences {
    let mut settings = desk.read(cx).agent_settings();
    settings.agents.remove(agent).unwrap_or_default()
}

pub fn change_one(
    desk: &Entity<Desk>,
    agent: &AgentId,
    change_it: impl FnOnce(&mut AgentPreferences),
    cx: &mut App,
) {
    let change_it = |settings: &mut AgentSettings| {
        let mut preferences = settings.agents.remove(agent).unwrap_or_default();
        change_it(&mut preferences);
        // To want nothing special is the same as never to have been here.
        if preferences != AgentPreferences::default() {
            settings.agents.insert(agent.clone(), preferences);
        }
    };
    change(desk, change_it, cx);
}

impl Agents {
    /// What holds for all of them.
    fn usual(&self, profiles: &[Profile], l: Language, cx: &App) -> Div {
        let settings = self.0.read(cx).agent_settings();
        let known: Vec<_> = std::iter::once(None)
            .chain(profiles.iter().map(|it| Some(it.id.clone())))
            .collect();
        let first = l.pick("First installed", "第一个已安装的").into();
        let names = profiles.iter().map(|it| it.name.clone().into());
        let names: Vec<SharedString> = std::iter::once(first).chain(names).collect();
        let chosen = known.iter().position(|it| *it == settings.default);
        let desk = self.0.clone();
        let agent = long_choice(
            "default-agent",
            names[chosen.unwrap_or_default()].clone(),
            names,
            chosen,
            move |nth, _, cx| {
                change(
                    &desk,
                    |settings| settings.default.clone_from(&known[nth]),
                    cx,
                );
            },
            cx,
        );

        const MODES: [Mode; 2] = [Mode::Chat, Mode::Terminal];
        let chosen = MODES.iter().position(|mode| *mode == settings.mode);
        let desk = self.0.clone();
        let mode = choice(
            "mode",
            MODES.map(|mode| l.mode(mode)),
            chosen.unwrap_or_default(),
            move |nth, _, cx| change(&desk, |settings| settings.mode = MODES[nth], cx),
            cx,
        );
        form(
            [
                FormLine::new(l.pick("Default agent", "默认 agent"), agent).hint(l.pick(
                    "New bots and sessions begin with it, and it writes the small texts.",
                    "新的 bot 和会话从它开始，小段文字也由它来写。",
                )),
                FormLine::new(l.pick("Shown as", "显示方式"), mode).hint(l.pick(
                    "Chat is mia's own view, Terminal the agent's own interface.",
                    "聊天是 mia 自己的界面，终端是 agent 自带的界面。",
                )),
            ],
            cx,
        )
    }
}

impl Render for Agents {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let agents = self.0.read(cx).agents().clone();
        let profiles = agents.read(cx).profiles().to_vec();
        let rows = profiles.iter().enumerate().map(|(nth, profile)| {
            let found = agents.update(cx, |agents, cx| {
                agents.installation(&profile.id, cx).cloned()
            });
            let (desk, spot) = (self.0.clone(), Spot::Agent(profile.id.clone()));
            let open = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                desk.update(cx, |desk, cx| desk.open_settings(spot.clone(), cx));
            };
            Row::new(nth, profile.name.clone(), open).detail(l.whereabouts(found.as_ref()))
        });
        let rows: Vec<_> = rows.collect();
        let again = look_again(l.pick("Look again", "再找一次"), &agents);
        let desk = self.0.clone();
        let add = button("add-agent", l.add_an_agent()).on_click(move |_, _, cx| {
            desk.update(cx, |desk, cx| desk.open_settings(Spot::NewAgent, cx));
        });
        div()
            .v_flex()
            .gap(pt(12.))
            .child(head(
                l.pick("Agents", "Agent"),
                l.pick(
                    "The agents mia can run. You install them and sign in to them yourself; mia \
                     never sees that sign-in.",
                    "mia 能运行的 agent。由你自己安装并登录，mia 接触不到你的登录信息。",
                ),
                cx,
            ))
            .child(div().v_flex().mx(pt(-8.)).children(rows))
            .child(
                div()
                    .h_flex()
                    .flex_wrap()
                    .gap(pt(6.))
                    .child(add)
                    .child(again),
            )
            .child(self.usual(&profiles, l, cx))
    }
}

impl Language {
    /// Which version of an agent the user has, and where, or what is wrong with it.
    pub(super) fn whereabouts(
        self,
        found: Option<&Result<Installation, Obstacle>>,
    ) -> SharedString {
        match found {
            None => self.pick("Looking for it…", "正在找…").into(),
            Some(Ok(it)) => {
                let version = it.version.map(|version| version.to_string());
                joined(
                    version
                        .into_iter()
                        .chain([it.program.display().to_string()]),
                )
                .into()
            }
            Some(Err(Obstacle::NotInstalled(_))) => self.pick("Not installed", "没有安装").into(),
            Some(Err(obstacle)) => self.obstacle(obstacle).into(),
        }
    }
}
