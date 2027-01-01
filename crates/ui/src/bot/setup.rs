use std::rc::Rc;

use gpui_kit::{
    component::{StyledExt as _, WindowExt as _},
    prelude::*,
    *,
};
use mia_domain::{Bot, Installation, Mode, ModelSpec, Obstacle, Profile, Setup};

use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, Language, Row, TextSize as _, Tile,
    agent_tile,
    agents::Agents,
    button, choice, model_control, pictured_chip, problem_note, pt, spoken, tiles,
    views::settings::unblock,
    window::desk::{Desk, Spot},
};

/// How somebody new is run: with the user's default agent, or else that of the newest bot or the
/// first one there is, as far as the user has it. `None` if the user has blocked them all.
pub fn usual_setup(desk: &Entity<Desk>, cx: &mut App) -> Option<Setup> {
    let agents = desk.read(cx).agents().clone();
    let settings = desk.read(cx).agent_settings();
    let newest = desk.read(cx).workbench().bots.last();
    let newest = newest.map(|bot| bot.agent.agent.clone());
    let newest = newest.filter(|it| !settings.is_blocked(it));
    let agent = settings.usual_agent().cloned().or_else(|| {
        agents.update(cx, |agents, cx| {
            let known = agents.offered().map(|it| it.id.clone());
            let all: Vec<_> = newest.into_iter().chain(known).collect();
            let there = all.iter().find(|it| !agents.is_missing(it, cx));
            there.or(all.first()).cloned()
        })
    })?;
    Some(Setup::of(agent, &settings))
}

/// A bot as it begins something new, which it does with the usual agent while the user has blocked
/// its own.
pub fn as_it_runs(desk: &Entity<Desk>, bot: &Bot, cx: &mut App) -> Bot {
    let mut bot = bot.clone();
    if desk.read(cx).agent_settings().is_blocked(&bot.agent.agent)
        && let Some(usual) = usual_setup(desk, cx)
    {
        (bot.agent, bot.mode) = (usual.agent, usual.mode);
    }
    bot
}

/// Is told how the user wants a setup to be.
pub type OnChange = Rc<dyn Fn(Setup, &mut Window, &mut App)>;

/// The lines of a [`form`](crate::form) that change a setup. `on_change` gets it as the user wants
/// it. Tiles stand side by side, or one below the other where the form is `narrow`.
pub fn setup_lines(
    desk: &Entity<Desk>,
    setup: &Setup,
    narrow: bool,
    on_change: impl Fn(Setup, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Vec<FormLine> {
    let on_change: OnChange = Rc::new(on_change);
    let settings = desk.read(cx).agent_settings();
    let agents = desk.read(cx).agents().clone();
    let profiles: Vec<_> = agents.read(cx).offered().cloned().collect();
    let agent = agent_control(
        desk,
        setup,
        &profiles,
        columns(profiles.len(), narrow),
        on_change.clone(),
        cx,
    );
    let agent_label = cx.language().agent();
    let chosen = agents.read(cx).profile(&setup.agent.agent);
    let Some(profile) = chosen.cloned() else {
        return vec![FormLine::new(agent_label, agent)];
    };
    let below = model_part(
        "model",
        desk,
        setup,
        &profile,
        on_change.clone(),
        window,
        cx,
    );
    let mut lines = vec![FormLine::new(agent_label, agent).note(Some(below))];
    let usual = settings.mode(&profile.id);
    lines.extend(way_lines(setup, &profile, usual, narrow, on_change, cx));
    lines
}

/// The agents in a few lines, and the model of the one that is chosen, for a menu.
pub fn agent_menu(
    desk: &Entity<Desk>,
    setup: &Setup,
    on_change: OnChange,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let l = cx.language();
    let settings = Rc::new(desk.read(cx).agent_settings());
    let agents = desk.read(cx).agents().clone();
    let profiles: Vec<_> = agents.read(cx).offered().cloned().collect();
    let chosen = agents.read(cx).profile(&setup.agent.agent).cloned();
    let model = chosen.as_ref().map(|profile| {
        let change = on_change.clone();
        model_part("model", desk, setup, profile, change, window, cx)
    });
    let rows: Vec<_> = agents.update(cx, |agents, cx| {
        let row = |profile: &Profile| {
            let found = found(agents.installation(&profile.id, cx), l);
            let is_chosen = profile.id == setup.agent.agent;
            let (setup, settings) = (setup.clone(), settings.clone());
            let (profile, on_change) = (profile.clone(), on_change.clone());
            let id = ElementId::Name(format!("agent-{}", profile.id.0).into());
            let tile = agent_tile(profile.tile, pt(16.));
            Row::new(id, profile.name.clone(), move |_, window, cx| {
                on_change(setup.with_agent(&profile, &settings), window, cx);
            })
            .icon(tile)
            .time(found)
            .selected(is_chosen)
        };
        profiles.iter().map(row).collect()
    });
    div()
        .v_flex()
        .w(pt(264.))
        .gap(pt(6.))
        .child(div().v_flex().gap(pt(1.)).children(rows))
        .children(model.map(|model| {
            let line = cx.palette().line;
            div()
                .px(pt(8.))
                .pt(pt(4.))
                .border_t_1()
                .border_color(line)
                .child(model)
        }))
}

/// Whether the user has an agent, in a word or by its version.
fn found(installation: Option<&Result<Installation, Obstacle>>, l: Language) -> SharedString {
    match installation {
        None => l.looking_for_it().into(),
        Some(Ok(installation)) => match installation.version {
            Some(version) => version.to_string().into(),
            None => l.agent_is_installed().into(),
        },
        Some(Err(obstacle)) => l.short_obstacle(obstacle).into(),
    }
}

/// As many tiles side by side as there is room for.
fn columns(count: usize, narrow: bool) -> u16 {
    match count {
        _ if narrow => 1,
        4 => 2,
        count => count.clamp(1, 3) as u16,
    }
}

/// The lines about the way the agent works: how it is shown, and what it may do. Whoever is shown
/// in the `usual` mode goes along when that changes.
pub fn way_lines(
    setup: &Setup,
    profile: &Profile,
    usual: Mode,
    narrow: bool,
    on_change: OnChange,
    cx: &App,
) -> Vec<FormLine> {
    let l = cx.language();
    let mut lines = Vec::new();
    let modes = [Mode::Chat, Mode::Terminal];
    let offered: Vec<_> = modes
        .into_iter()
        .filter(|mode| profile.capabilities(*mode).is_some())
        .collect();
    if offered.len() > 1 {
        let names: Vec<_> = offered.iter().map(|mode| l.mode(*mode)).collect();
        let shown = profile.mode(setup.mode, usual);
        let chosen = offered.iter().position(|mode| Some(*mode) == shown);
        let control = {
            let (setup, profile, on_change) = (setup.clone(), profile.clone(), on_change.clone());
            choice(
                "mode",
                names,
                chosen.unwrap_or_default(),
                move |nth, window, cx| {
                    let mode = Some(offered[nth]).filter(|mode| *mode != usual);
                    on_change(setup.with_mode(mode, &profile, usual), window, cx);
                },
                cx,
            )
            .aria_label(l.shown_as())
        };
        let hint = l.chat_is_mias_own_view();
        lines.push(FormLine::new(l.shown_as(), control).hint(hint));
    }

    let name = l.what_it_may_do();
    let permissions = setup.permissions(profile, usual).to_vec();
    if permissions.is_empty() {
        let words = l.only_the_agent_decides();
        lines.push(FormLine::new(
            name,
            spoken(words).text_color(cx.palette().soft),
        ));
        return lines;
    }
    let chosen = permissions.iter().position(|it| *it == setup.permission);
    let explained: Vec<_> = permissions
        .iter()
        .map(|permission| Tile {
            picture: None,
            title: l.permission(*permission).into(),
            detail: l.what_it_allows(*permission).into(),
        })
        .collect();
    let control = {
        let (columns, setup) = (columns(explained.len(), narrow), setup.clone());
        tiles(
            "permission",
            name,
            explained,
            chosen,
            columns,
            move |nth, window, cx| {
                let setup = Setup {
                    permission: permissions[nth],
                    ..setup.clone()
                };
                on_change(setup, window, cx);
            },
            cx,
        )
    };
    lines.push(FormLine::new(name, control));
    lines
}

fn agent_control(
    desk: &Entity<Desk>,
    setup: &Setup,
    profiles: &[Profile],
    columns: u16,
    on_change: OnChange,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let l = cx.language();
    let settings = desk.read(cx).agent_settings();
    let agents = desk.read(cx).agents().clone();
    let shown: Vec<_> = agents.update(cx, |agents, cx| {
        let tile = |profile: &Profile| Tile {
            picture: None,
            title: profile.name.clone().into(),
            detail: found(agents.installation(&profile.id, cx), l),
        };
        profiles.iter().map(tile).collect()
    });
    let chosen = profiles
        .iter()
        .position(|profile| profile.id == setup.agent.agent);
    let (setup, profiles) = (setup.clone(), profiles.to_vec());
    tiles(
        "agent",
        l.agent(),
        shown,
        chosen,
        columns,
        move |nth, window, cx| {
            on_change(setup.with_agent(&profiles[nth], &settings), window, cx);
        },
        cx,
    )
}

/// Has mia find out about all agents anew.
pub fn look_again(name: &'static str, agents: &Entity<Agents>) -> impl IntoElement + use<> {
    let agents = agents.clone();
    button("look-again", name)
        .on_click(move |_, _, cx| agents.update(cx, |agents, cx| agents.look_again(cx)))
}

/// Why an agent cannot be used, and what the user can do about it.
pub fn obstacle_note(profile: &Profile, obstacle: &Obstacle, desk: &Entity<Desk>, cx: &App) -> Div {
    let l = cx.language();
    if *obstacle == Obstacle::Blocked {
        let words = spoken(l.what_blocked_means(&profile.name));
        let (desk, agent) = (desk.clone(), profile.id.clone());
        let again =
            button("unblock", l.unblock()).on_click(move |_, _, cx| unblock(&desk, &agent, cx));
        return div()
            .v_flex()
            .items_start()
            .gap(pt(6.))
            .child(words.list().text_color(cx.palette().soft))
            .child(again);
    }
    let agents = desk.read(cx).agents();
    let words = match obstacle {
        Obstacle::NotInstalled(_) if profile.guide.is_some() => l.install_it(&profile.name),
        Obstacle::NotInstalled(program) => l.no_such_program(program),
        obstacle => l.obstacle(obstacle),
    };
    let guide = profile.guide.clone().map(|guide| {
        button("guide", l.how_to_install_it()).on_click(move |_, _, cx| cx.open_url(&guide))
    });
    div()
        .v_flex()
        .items_start()
        .gap(pt(6.))
        .child(spoken(words).list().text_color(cx.palette().soft))
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .gap(pt(6.))
                .children(guide)
                .child(look_again(l.look_again(), agents)),
        )
}

/// What keeps an agent from being used that is to run like this, and what the user can do about it.
/// Whoever has none of them is shown how to get one. Without a `setup` all agents are blocked.
pub fn agent_hurdle(desk: &Entity<Desk>, setup: Option<&Setup>, cx: &mut App) -> Option<Div> {
    let Some(setup) = setup else {
        return Some(all_blocked(desk, cx));
    };
    let agents = desk.read(cx).agents().clone();
    let (profile, obstacle) = agents.update(cx, |agents, cx| {
        let profile = agents.profile(&setup.agent.agent)?.clone();
        let obstacle = agents.installation(&profile.id, cx)?.clone().err()?;
        Some((profile, obstacle))
    })?;
    let has_none = agents.update(cx, |agents, cx| {
        let all: Vec<_> = agents.offered().map(|it| it.id.clone()).collect();
        // All of them are looked for at once.
        let missing = all.iter().filter(|it| agents.is_missing(it, cx)).count();
        missing == all.len()
    });
    if !has_none {
        return Some(obstacle_note(&profile, &obstacle, desk, cx));
    }
    let l = cx.language();
    let profiles: Vec<_> = agents.read(cx).offered().cloned().collect();
    let guides = profiles.into_iter().filter_map(|profile| {
        let guide = profile.guide?;
        let id = ElementId::Name(format!("guide-{}", profile.id.0).into());
        let tile = agent_tile(profile.tile, pt(14.));
        Some(
            pictured_chip(id, Some(tile), profile.name.clone(), cx)
                .accessibility_label(l.how_to_install(&profile.name))
                .on_click(move |_, _, cx| cx.open_url(&guide)),
        )
    });
    Some(
        div()
            .v_flex()
            .items_start()
            .gap(pt(6.))
            .child(
                spoken(l.no_agent_yet())
                    .list()
                    .text_color(cx.palette().soft),
            )
            .child(
                div()
                    .h_flex()
                    .flex_wrap()
                    .gap(pt(6.))
                    .children(guides)
                    .child(look_again(l.look_again(), &agents)),
            ),
    )
}

/// What is said where nothing can begin because the user has blocked every agent.
fn all_blocked(desk: &Entity<Desk>, cx: &App) -> Div {
    let (l, desk) = (cx.language(), desk.clone());
    let words = spoken(l.all_agents_are_blocked()).list();
    let choose = button("agents", l.choose_agents()).on_click(move |_, window, cx| {
        window.close_dialog(cx);
        desk.update(cx, |desk, cx| desk.open_settings(Spot::Agents, cx));
    });
    div()
        .v_flex()
        .items_start()
        .gap(pt(6.))
        .child(words.text_color(cx.palette().soft))
        .child(choose)
}

/// The model of the chosen agent with its options, or what keeps the user from choosing one.
pub fn model_part(
    id: impl Into<ElementId>,
    desk: &Entity<Desk>,
    setup: &Setup,
    profile: &Profile,
    on_change: OnChange,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let models = match models_or_note(desk, profile, cx) {
        Ok(models) => models,
        Err(note) => return note,
    };
    let selection = setup.agent.selection.clone();
    let setup = setup.clone();
    let on_change = move |selection, window: &mut Window, cx: &mut App| {
        let mut setup = setup.clone();
        setup.agent.selection = selection;
        on_change(setup, window, cx);
    };
    let control = model_control(id.into(), &models, &selection, on_change, window, cx);
    div().w_full().pt(pt(4.)).child(control).into_any_element()
}

/// The models to choose from. Where there are none, or none yet, it is what stands in their place.
pub fn models_or_note(
    desk: &Entity<Desk>,
    profile: &Profile,
    cx: &mut App,
) -> Result<Vec<ModelSpec>, AnyElement> {
    let l = cx.language();
    let agents = desk.read(cx).agents().clone();
    let (found, models) = agents.update(cx, |agents, cx| {
        let found = agents.installation(&profile.id, cx).cloned();
        let is_missing = matches!(found, Some(Err(_)));
        let models = (!is_missing).then(|| agents.models(&profile.id, cx).cloned());
        (found, models.flatten())
    });
    if let Some(Err(obstacle)) = found {
        return Err(obstacle_note(profile, &obstacle, desk, cx).into_any_element());
    }
    match models {
        Some(Ok(models)) if models.is_empty() => Err(div().into_any_element()),
        Some(Ok(models)) => Ok(models),
        Some(Err(refused)) => Err(div()
            .v_flex()
            .items_start()
            .gap(pt(6.))
            .child(problem_note(l.no_models(&refused), cx))
            .child(look_again(l.try_again(), &agents))
            .into_any_element()),
        None => Err(spoken(l.asking_for_models(&profile.name))
            .list()
            .text_color(cx.palette().faint)
            .into_any_element()),
    }
}

impl Language {
    pub fn short_obstacle(self, obstacle: &Obstacle) -> &'static str {
        match obstacle {
            Obstacle::Blocked => self.is_blocked(),
            Obstacle::NotInstalled(_) => self.not_installed(),
            Obstacle::TooOld { .. } => self.agent_is_too_old(),
            _ => self.agent_does_not_run(),
        }
    }
}
