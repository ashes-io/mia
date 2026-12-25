use gpui_kit::{
    component::{Disableable as _, StyledExt as _, WindowExt as _, dialog::DialogButtonProps},
    prelude::*,
    *,
};
use jiff::Timestamp;
use mia_domain::{Bot, BotCommand, Space};

use crate::{
    ActiveLanguage as _, ActivePalette as _, Icon, Row, Sign, Surfaces as _,
    bot::{join, pause_in, spaces},
    button, height, icon_button, pt,
    views::section,
    window::desk::Desk,
};

/// The projects a bot works in, each with how it is getting on there, and at last what belongs to
/// none. Here the user takes it into another project, or out of one.
pub fn projects(bot: &Bot, desk: &Entity<Desk>, cx: &App) -> Div {
    let l = cx.language();
    let more = button("join", l.add_to_a_project())
        .child(Icon::Down.regular().text_color(cx.palette().faint));
    let join = join(bot.id, more, desk, cx);
    let spaces = spaces(bot.id, desk.read(cx).workbench());
    let rows = spaces.iter().map(|space| row(*space, bot, desk, cx));
    let list = (spaces.len() > 1).then(|| div().v_flex().p(pt(4.)).card(cx).children(rows));
    section(l.projects(), l.where_it_works(), join, cx).children(list)
}

/// How it stands in one of its spaces, with what the user can do about that.
fn row(space: Space, bot: &Bot, desk: &Entity<Desk>, cx: &App) -> impl IntoElement + use<> {
    let l = cx.language();
    let now = Timestamp::now();
    let workbench = desk.read(cx).workbench();
    let name = workbench.project_name(space.project);
    let name = name.unwrap_or_else(|| l.no_project().into());
    let icon = match space.project {
        Some(_) => Icon::Projects,
        None => Icon::Home,
    };
    let id = SharedString::from(format!("{:?}", space.project));
    let home = workbench.home(space);
    let open = {
        let (desk, home) = (desk.clone(), home.map(|home| home.id));
        move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            let open = |home| desk.update(cx, |desk, cx| desk.open(home, cx));
            home.into_iter().for_each(open);
        }
    };
    let presence = workbench.presence_in(space, now);
    let row = Row::new("open", name.clone(), open)
        .icon(icon.regular().text_color(cx.palette().soft))
        .detail(l.presence(presence))
        .sign(Sign::of(presence));
    let row = match home {
        Some(home) => row.time(l.elapsed(now.duration_since(home.since))),
        None => row,
    };
    // Then it is paused everywhere.
    let pause = pause_in(space, desk, cx).disabled(bot.paused);
    let leave = space.project.map(|_| {
        let desk = desk.clone();
        icon_button("leave", Icon::Close.regular(), l.take_out_of(&name))
            .on_click(move |_, window, cx| leave(space, &desk, window, cx))
    });
    // What all rows have stays in line.
    let leave = div().flex_none().size(height::SMALL).children(leave);
    div()
        .id(id)
        .h_flex()
        .gap(pt(2.))
        .child(div().flex_1().min_w_0().child(row))
        .child(pause)
        .child(leave)
}

/// Says what goes and what stays before the bot leaves a project.
fn leave(space: Space, desk: &Entity<Desk>, window: &mut Window, cx: &mut App) {
    let workbench = desk.read(cx).workbench();
    let project = space.project.and_then(|it| workbench.project(it));
    let Some((bot, project)) = workbench.bot(space.bot).zip(project) else {
        return;
    };
    let command = BotCommand::Leave {
        bot: bot.id,
        project: project.id,
    };
    let (bot, project) = (bot.clone(), project.name.clone());
    let contents = workbench.contents_of(&[space]);
    let desk = desk.clone();
    window.open_alert_dialog(cx, move |dialog, _, cx| {
        let l = cx.language();
        let name = l.bot(&bot);
        let goes = l.leaving_goes_with(&l.contents(contents));
        let (desk, command) = (desk.clone(), command.clone());
        dialog
            .confirm()
            .title(l.take_out_of_question(&name, &project))
            .description(goes)
            .button_props(
                DialogButtonProps::default()
                    .ok_text(l.take_it_out())
                    .cancel_text(l.keep_it()),
            )
            .on_ok(move |_, _, cx| {
                desk.update(cx, |desk, cx| desk.send(command.clone(), cx));
                true
            })
    });
}
