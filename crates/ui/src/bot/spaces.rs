use gpui_kit::{component::button::Button, *};
use mia_domain::{BotCommand, Space};

use crate::{ActiveLanguage as _, Icon, icon_button, window::desk::Desk};

/// Pauses a bot in one of its spaces, or lets it go on there.
pub fn pause_in(space: Space, desk: &Entity<Desk>, cx: &App) -> Button {
    let l = cx.language();
    let workbench = desk.read(cx).workbench();
    let bot = workbench.bot(space.bot);
    let paused = bot.is_some_and(|bot| bot.paused_in.contains(&space.project));
    let project = workbench.project_name(space.project);
    let (icon, name) = match (paused, project) {
        (true, Some(project)) => (Icon::Play, l.go_on_in(&project)),
        (true, None) => (Icon::Play, l.let_it_go_on().into()),
        (false, Some(project)) => (Icon::Pause, l.pause_in(&project)),
        (false, None) => (Icon::Pause, l.pause().into()),
    };
    let (desk, paused) = (desk.clone(), !paused);
    icon_button("pause", icon, name).on_click(move |_, _, cx| {
        let command = BotCommand::PauseIn { space, paused };
        desk.update(cx, |desk, cx| desk.send(command, cx));
    })
}
