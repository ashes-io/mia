use gpui_kit::{base, *};
use mia_domain::Formation;

use crate::{ActiveLanguage as _, ActivePalette as _, Language, Tile, pt, tiles};

/// A small drawing of who talks to whom. Whoever leads is filled.
pub fn formation_mark(formation: Formation, width: f32, color: Rgba) -> Svg {
    let path = match formation {
        Formation::Orchestrator => "formations/orchestrator.svg",
        Formation::Swarm => "formations/swarm.svg",
        Formation::Teamwork => "formations/teamwork.svg",
        Formation::Workflow => "formations/workflow.svg",
    };
    svg()
        .path(path)
        .flex_none()
        .w(pt(width))
        .h(pt(width * 32. / 44.))
        .text_color(color)
}

/// All formations side by side in so many columns, with what each is and what it is good for.
/// `bot` is the name of whoever begins the mission.
pub fn formation_choice(
    bot: &str,
    chosen: Formation,
    columns: u16,
    on_choose: impl Fn(Formation, &mut Window, &mut App) + 'static,
    cx: &App,
) -> base::RadioGroup {
    let (l, p) = (cx.language(), cx.palette());
    let all = Formation::ALL.map(|formation| {
        let color = if formation == chosen { p.ink } else { p.faint };
        let (how, what_for) = l.about_formation(formation, bot);
        Tile {
            picture: Some(formation_mark(formation, 40., color).into_any_element()),
            title: l.formation(formation).into(),
            detail: format!("{how}\n{what_for}").into(),
        }
    });
    let nth = Formation::ALL.iter().position(|it| *it == chosen);
    let on_choose = move |nth: usize, window: &mut Window, cx: &mut App| {
        on_choose(Formation::ALL[nth], window, cx);
    };
    tiles(
        "formation",
        l.how_it_is_arranged(),
        all,
        nth,
        columns,
        on_choose,
        cx,
    )
}

impl Language {
    pub fn formation(self, formation: Formation) -> &'static str {
        match formation {
            Formation::Orchestrator => self.formation_orchestrator(),
            Formation::Swarm => self.formation_swarm(),
            Formation::Teamwork => self.formation_teamwork(),
            Formation::Workflow => self.formation_workflow(),
        }
    }

    /// How it goes about a goal if `bot` begins the mission.
    pub fn how_they_work(self, formation: Formation, bot: &str) -> String {
        match formation {
            Formation::Orchestrator => self.how_an_orchestrator_works(bot),
            Formation::Swarm => self.how_a_swarm_works().into(),
            Formation::Teamwork => self.how_teamwork_goes().into(),
            Formation::Workflow => self.how_a_workflow_goes().into(),
        }
    }

    /// How it goes about a goal if `bot` begins the mission, and what it is good for.
    pub(super) fn about_formation(self, formation: Formation, bot: &str) -> (String, &'static str) {
        let what_for = match formation {
            Formation::Orchestrator => self.what_an_orchestrator_is_for(),
            Formation::Swarm => self.what_a_swarm_is_for(),
            Formation::Teamwork => self.what_teamwork_is_for(),
            Formation::Workflow => self.what_a_workflow_is_for(),
        };
        (self.how_they_work(formation, bot), what_for)
    }
}
