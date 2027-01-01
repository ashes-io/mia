//! The agents that mia runs, and how it runs them unless something else is chosen.

use gpui_kit::{prelude::*, *};
use mia_domain::{AgentId, AgentPreferences, AgentSettings, Installation, Mode, Obstacle, Profile};

use super::page::{Entry, group, page};
use crate::{
    ActiveLanguage as _, FormLine, Icon, Language, Sign, agent_tile,
    bot::look_again,
    choice, form, long_choice, main_button, pt, switch,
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

/// Has an agent used again that the user has blocked.
pub fn unblock(desk: &Entity<Desk>, agent: &AgentId, cx: &mut App) {
    change_one(desk, agent, |it| it.blocked = false, cx);
}

impl Agents {
    /// What holds for all of them.
    fn usual(&self, profiles: &[Profile], l: Language, cx: &App) -> Div {
        let settings = self.0.read(cx).agent_settings();
        let known: Vec<_> = std::iter::once(None)
            .chain(profiles.iter().map(|it| Some(it.id.clone())))
            .collect();
        let first = l.first_installed().into();
        let names = profiles.iter().map(|it| it.name.clone().into());
        let names: Vec<SharedString> = std::iter::once(first).chain(names).collect();
        let chosen = (known.iter()).position(|it| it.as_ref() == settings.usual_agent());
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
                FormLine::new(l.default_agent(), agent)
                    .small()
                    .hint(l.what_the_usual_agent_does()),
                FormLine::new(l.shown_as(), mode)
                    .small()
                    .hint(l.what_chat_and_terminal_are()),
            ],
            cx,
        )
    }
}

impl Render for Agents {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let agents = self.0.read(cx).agents().clone();
        let profiles = agents.read(cx).all().to_vec();
        let offered: Vec<_> = agents.read(cx).offered().cloned().collect();
        let entries = profiles.iter().map(|profile| {
            let found = agents.update(cx, |agents, cx| {
                agents.installation(&profile.id, cx).cloned()
            });
            let (desk, spot) = (self.0.clone(), Spot::Agent(profile.id.clone()));
            let open = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                desk.update(cx, |desk, cx| desk.open_settings(spot.clone(), cx));
            };
            let (desk, agent) = (self.0.clone(), profile.id.clone());
            let is_used = found != Some(Err(Obstacle::Blocked));
            let id = ElementId::Name(format!("use-{}", profile.id.0).into());
            let is_used = switch(id, l.use_named(&profile.name), is_used)
                .on_change(move |on, _, cx| change_one(&desk, &agent, |it| it.blocked = !on, cx));
            let (sign, state) = l.readiness(found.as_ref());
            let id = ElementId::Name(profile.id.0.clone().into());
            let about = l.whereabouts(profile, found.as_ref());
            Entry::new(id, profile.name.clone(), about, open)
                .picture(agent_tile(profile.tile, pt(30.)))
                .state(sign, state)
                .control(is_used)
        });
        let entries: Vec<_> = entries.collect();
        let desk = self.0.clone();
        let add = main_button("add-agent", l.add())
            .icon(Icon::Add.regular())
            .accessibility_label(l.add_an_agent())
            .on_click(move |_, _, cx| {
                desk.update(cx, |desk, cx| desk.open_settings(Spot::NewAgent, cx));
            });
        let known = group(l.agents_on_this_machine(), form(entries, cx))
            .action(look_again(l.look_again(), &agents))
            .action(add);
        let new = group(l.new_sessions(), self.usual(&offered, l, cx));
        page(l.agents(), l.about_agents())
            .left([known])
            .right([new])
    }
}

impl Language {
    /// Which version of an agent the user has, and where, or what is wrong with it.
    pub(super) fn whereabouts(
        self,
        profile: &Profile,
        found: Option<&Result<Installation, Obstacle>>,
    ) -> SharedString {
        match found {
            None | Some(Err(Obstacle::NotInstalled(_) | Obstacle::Blocked)) => {
                profile.program.clone().into()
            }
            Some(Ok(it)) => {
                let version = it.version.map(|version| version.to_string());
                joined(
                    version
                        .into_iter()
                        .chain([it.program.display().to_string()]),
                )
                .into()
            }
            Some(Err(obstacle)) => self.obstacle(obstacle).into(),
        }
    }

    /// Whether mia can use an agent.
    pub(super) fn readiness(
        self,
        found: Option<&Result<Installation, Obstacle>>,
    ) -> (Option<Sign>, &'static str) {
        match found {
            None => (None, self.looking_for_it()),
            Some(Ok(_)) => (Some(Sign::Done), self.agent_is_ready()),
            Some(Err(Obstacle::NotInstalled(_))) => (None, self.not_installed()),
            Some(Err(Obstacle::Blocked)) => (None, self.is_blocked()),
            Some(Err(_)) => (Some(Sign::Failed), self.agent_cannot_be_used()),
        }
    }
}
