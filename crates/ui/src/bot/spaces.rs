use std::{cell::RefCell, rc::Rc};

use gpui_kit::{
    component::{
        button::Button,
        menu::{DropdownMenu as _, PopupMenuItem},
    },
    prelude::*,
    *,
};
use mia_domain::{BotCommand, BotId, Project, Space, Workbench};

use crate::{ActiveLanguage as _, Icon, icon_button, window::desk::Desk};

/// The spaces of a bot in the order in which they are shown: the one without a project is the last.
pub fn spaces(bot: BotId, workbench: &Workbench) -> Vec<Space> {
    let mut spaces: Vec<_> = workbench.spaces_of(bot).collect();
    spaces.sort_by_key(|space| space.project.is_none());
    spaces
}

/// Lets a button offer the projects in which the bot is not yet, and take it into the one that the
/// user picks. `None` if there are no others.
pub fn join(
    bot: BotId,
    button: Button,
    desk: &Entity<Desk>,
    cx: &App,
) -> Option<impl IntoElement + use<>> {
    let workbench = desk.read(cx).workbench();
    let is_new = |it: &&Project| !workbench.has_space(Space::in_project(bot, it.id));
    let others = workbench.projects.iter().filter(is_new);
    let others: Vec<_> = others.map(|it| (it.id, it.name.clone())).collect();
    if others.is_empty() {
        return None;
    }
    let desk = desk.clone();
    Some(button.dropdown_menu(move |menu, _, _| {
        others.iter().fold(menu, |menu, (project, name)| {
            let (desk, project) = (desk.clone(), *project);
            let item = PopupMenuItem::new(name.clone());
            menu.item(item.on_click(move |_, _, cx| {
                let open_when_ready = desk.read(cx).page().is_none();
                let command = BotCommand::Join { bot, project };
                desk.update(cx, |desk, cx| desk.send(command, cx));
                if open_when_ready {
                    let target = Space::in_project(bot, project);
                    if let Some(home) = desk.read(cx).workbench().home(target).map(|it| it.id) {
                        desk.update(cx, |desk, cx| desk.open(home, cx));
                        return;
                    }
                    let held: Rc<RefCell<Option<Subscription>>> = Rc::default();
                    let slot = held.clone();
                    let sub = cx.observe(&desk, move |desk, cx| {
                        let home = desk.read(cx).workbench().home(target).map(|it| it.id);
                        if let Some(home) = home {
                            slot.borrow_mut().take();
                            if desk.read(cx).page().is_none() {
                                desk.update(cx, |desk, cx| desk.open(home, cx));
                            }
                        }
                    });
                    *held.borrow_mut() = Some(sub);
                }
            }))
        })
    }))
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
