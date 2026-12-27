use gpui_kit::{component::button::Button, *};
use mia_domain::{BotCommand, BotId, Space, Workbench};

use crate::{ActiveLanguage as _, Icon, icon_button, window::desk::Desk};

/// The spaces of a bot in the order in which they are shown: the one without a project is the last.
pub fn spaces(bot: BotId, workbench: &Workbench) -> Vec<Space> {
    let mut spaces: Vec<_> = workbench.spaces_of(bot).collect();
    spaces.sort_by_key(|space| space.project.is_none());
    spaces
}

/// Pauses a bot in one of its spaces, or lets it go on there.
pub fn pause_in(space: Space, desk: &Entity<Desk>, cx: &App) -> Button {
    let l = cx.language();
    let workbench = desk.read(cx).workbench();
    let bot = workbench.bot(space.bot);
    let paused = bot.is_some_and(|bot| bot.paused_in.contains(&space.project));
    let project = workbench.project_name(space.project);
    let (icon, name) = match (paused, project) {
        (true, Some(project)) => (Icon::Play, l.go_on_in(&project)),
        (true, None) => (Icon::Play, l.go_on_outside_projects().into()),
        (false, Some(project)) => (Icon::Pause, l.pause_in(&project)),
        (false, None) => (Icon::Pause, l.pause_outside_projects().into()),
    };
    let (desk, paused) = (desk.clone(), !paused);
    icon_button("pause", icon, name).on_click(move |_, _, cx| {
        let command = BotCommand::PauseIn { space, paused };
        desk.update(cx, |desk, cx| desk.send(command, cx));
    })
}
