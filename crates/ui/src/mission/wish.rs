use std::rc::Rc;

use gpui_kit::{
    component::{
        StyledExt as _,
        menu::{DropdownMenu as _, PopupMenuItem},
    },
    prelude::*,
    *,
};
use mia_domain::{Bot, Formation, TeamSettings, WishedMission};

use super::formation_mark;
use crate::{ActiveLanguage as _, ActivePalette as _, Icon, TextSize as _, pictured_chip, pt};

/// Says how `bot` is to go about what the user says next, and lets them change it. Without a wish
/// it decides that itself.
pub fn wish_choice(
    bot: &Bot,
    wish: Option<WishedMission>,
    teams: &TeamSettings,
    on_change: impl Fn(Option<WishedMission>, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let l = cx.language();
    let on_change = Rc::new(on_change);
    let name = |l: crate::Language, formation: Option<Formation>| match formation {
        Some(formation) => l.formation(formation),
        None => l.the_bot_decides(),
    };
    let formation = wish.map(|wish| wish.formation);
    let mark = formation.map(|it| formation_mark(it, 20., cx.palette().soft));
    let trigger = pictured_chip("wish", mark, name(l, formation), cx)
        .accessibility_label(l.how_it_works_is(name(l, formation)))
        .child(Icon::Down.regular().size(pt(12.)).flex_none());
    let bot = bot.clone();
    let own = teams.team(bot.id).map(|team| team.id);
    let teams = teams.teams.clone();
    let choice = trigger.dropdown_menu_with_anchor(
        Anchor::BottomLeft,
        crate::live_menu(move |menu, l, _, _| {
            let who = l.bot(&bot);
            let choose = |item: PopupMenuItem, wanted: Option<WishedMission>| {
                let on_change = on_change.clone();
                item.checked(wanted == wish)
                    .on_click(move |_, window, cx| on_change(wanted, window, cx))
            };
            let all = [None].into_iter().chain(Formation::ALL.map(Some));
            let menu = all.fold(menu, |menu, formation| {
                let what_for = match formation {
                    Some(formation) => l.about_formation(formation, &who).1,
                    None => l.what_the_bot_decides(),
                };
                let item = PopupMenuItem::element(move |_, cx| {
                    let l = cx.language();
                    let p = cx.palette();
                    let mark = formation.map(|it| formation_mark(it, 30., p.soft));
                    div()
                        .h_flex()
                        .gap(pt(10.))
                        .py(pt(4.))
                        .child(div().flex().justify_center().w(pt(30.)).children(mark))
                        .child(
                            div()
                                .v_flex()
                                .child(name(l, formation))
                                .child(div().label().text_color(p.faint).child(what_for)),
                        )
                });
                let team = wish.and_then(|wish| wish.team);
                let wanted = formation.map(|formation| WishedMission { formation, team });
                menu.item(choose(item.accessibility_label(name(l, formation)), wanted))
            });
            // A bot that decides itself takes its own team, and one team is no choice.
            let Some(wish) = wish.filter(|_| teams.len() > 1) else {
                return menu;
            };
            teams
                .iter()
                .fold(menu.separator().label(l.team()), |menu, team| {
                    let team_of_its_own = own == Some(team.id);
                    let wanted = WishedMission {
                        team: (!team_of_its_own).then_some(team.id),
                        ..wish
                    };
                    menu.item(choose(PopupMenuItem::new(team.name.clone()), Some(wanted)))
                })
        }),
    );
    choice.into_any_element()
}
