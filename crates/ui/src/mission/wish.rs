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
    let formation = wish.map(|wish| wish.formation);
    let mark = formation.map(|it| formation_mark(it, 20., cx.palette().soft));
    let trigger = pictured_chip("wish", mark, l.work_mode(formation).0, cx)
        .accessibility_label(l.how_it_works_is(l.work_mode(formation).0))
        .child(Icon::Down.regular().size(pt(12.)).flex_none());
    let choice = trigger.dropdown_menu_with_anchor(
        Anchor::BottomLeft,
        crate::live_menu(move |menu, l, _, _| {
            let choose = |item: PopupMenuItem, wanted: Option<WishedMission>| {
                let on_change = on_change.clone();
                item.checked(wanted.map(|it| it.formation) == formation)
                    .on_click(move |_, window, cx| on_change(wanted, window, cx))
            };
            let all = [None].into_iter().chain(Formation::ALL.map(Some));
            all.fold(menu, |menu, option| {
                let (name, _) = l.work_mode(option);
                let item = PopupMenuItem::element(move |_, cx| {
                    let (name, what_for) = cx.language().work_mode(option);
                    let p = cx.palette();
                    let mark = option.map(|it| formation_mark(it, 30., p.soft));
                    div()
                        .h_flex()
                        .gap(pt(10.))
                        .py(pt(4.))
                        .child(div().flex().justify_center().w(pt(30.)).children(mark))
                        .child(
                            div()
                                .v_flex()
                                .child(name)
                                .child(div().label().text_color(p.faint).child(what_for)),
                        )
                });
                let wanted = option.map(|formation| WishedMission {
                    formation,
                    team: None,
                });
                menu.item(choose(item.accessibility_label(name), wanted))
            })
        }),
    );
    choice.into_any_element()
}
