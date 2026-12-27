use std::rc::Rc;

use gpui_kit::{
    component::{
        StyledExt as _,
        menu::{DropdownMenu as _, PopupMenuItem},
    },
    prelude::*,
    *,
};
use mia_domain::{Formation, WishedMission};

use super::formation_mark;
use crate::{ActiveLanguage as _, ActivePalette as _, Icon, TextSize as _, pictured_chip, pt};

/// Chooses the collaboration work mode of a task (`Auto`, `Orchestrator`, `Swarm`, `Teamwork`, or
/// `Workflow`) in `Start` or a `Project Room`.
pub fn task_mode_choice(
    wish: Option<WishedMission>,
    on_change: impl Fn(Option<WishedMission>, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let l = cx.language();
    let on_change = Rc::new(on_change);
    let name = |l: crate::Language, formation: Option<Formation>| match formation {
        Some(formation) => l.formation(formation),
        None => l.work_mode_auto(),
    };
    let formation = wish.map(|wish| wish.formation);
    let mark = formation.map(|it| formation_mark(it, 20., cx.palette().soft));
    let trigger = pictured_chip("wish", mark, name(l, formation), cx)
        .accessibility_label(l.how_it_works_is(name(l, formation)))
        .child(Icon::Down.regular().size(pt(12.)).flex_none());
    let choice =
        trigger.dropdown_menu_with_anchor(
            Anchor::BottomLeft,
            crate::live_menu(move |menu, l, _, _| {
                let choose = |item: PopupMenuItem, wanted: Option<WishedMission>| {
                    let on_change = on_change.clone();
                    item.checked(wanted.map(|it| it.formation) == formation)
                        .on_click(move |_, window, cx| on_change(wanted, window, cx))
                };
                let all = [None].into_iter().chain(Formation::ALL.map(Some));
                all.fold(menu, |menu, option| {
                    let what_for: SharedString = match option {
                        None => l.what_work_mode_auto_does().into(),
                        Some(Formation::Orchestrator) => l.how_an_orchestrator_runs().into(),
                        Some(other) => l.about_formation(other, "").1.into(),
                    };
                    let item =
                        PopupMenuItem::element(move |_, cx| {
                            let l = cx.language();
                            let p = cx.palette();
                            let mark = option.map(|it| formation_mark(it, 30., p.soft));
                            div()
                                .h_flex()
                                .gap(pt(10.))
                                .py(pt(4.))
                                .child(div().flex().justify_center().w(pt(30.)).children(mark))
                                .child(div().v_flex().child(name(l, option)).child(
                                    div().label().text_color(p.faint).child(what_for.clone()),
                                ))
                        });
                    let wanted = option.map(|formation| WishedMission {
                        formation,
                        team: None,
                    });
                    menu.item(choose(item.accessibility_label(name(l, option)), wanted))
                })
            }),
        );
    choice.into_any_element()
}
