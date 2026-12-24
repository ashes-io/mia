use gpui_kit::*;
use mia_domain::BotId;

use super::{change_teams, teams};
use crate::{ActiveLanguage as _, FormLine, long_choice, window::desk::Desk};

/// Which team the missions of a bot begin with. `None` as long as the user has not set up any.
pub fn team_line(desk: &Entity<Desk>, bot: BotId, cx: &App) -> Option<FormLine> {
    let l = cx.language();
    let teams = teams(desk, cx);
    let usual = teams
        .teams
        .iter()
        .find(|team| teams.usual == Some(team.id))?;
    let others = teams.teams.iter().filter(|team| team.id != usual.id);
    let (ids, names): (Vec<_>, Vec<SharedString>) = [(None, l.default_is(&usual.name).into())]
        .into_iter()
        .chain(others.map(|team| (Some(team.id), team.name.clone().into())))
        .unzip();
    let own = teams.bots.get(&bot).copied();
    let chosen = ids.iter().position(|id| *id == own).unwrap_or(0);
    let desk = desk.clone();
    let control = long_choice(
        "team",
        names[chosen].clone(),
        names,
        Some(chosen),
        move |nth, _, cx| change_teams(&desk, |teams| teams.choose(bot, ids[nth]), cx),
        cx,
    );
    let line = FormLine::new(l.team(), control).small();
    Some(line.hint(l.what_the_team_of_a_bot_is_for()))
}
