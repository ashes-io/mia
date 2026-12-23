//! What the user sees before there is a bot: what mia is for, and where to begin.

use gpui_kit::{
    assets::IconName,
    component::{Icon, StyledExt as _},
    prelude::*,
    *,
};
use mia_domain::{Eyes, Face, Hue, Shape};

use super::desk::{Desk, Page, Place};
use crate::{
    ActiveLanguage as _, ActivePalette as _, BotFace, TextSize as _, button, heading, main_button,
    spoken,
};

const FACES: [(Shape, Hue, Eyes); 3] = [
    (Shape::Round, Hue::Amber, Eyes::Idle),
    (Shape::Pointed, Hue::Celadon, Eyes::Working),
    (Shape::Tall, Hue::Periwinkle, Eyes::Idle),
];

pub fn welcome(desk: &Entity<Desk>, cx: &App) -> impl IntoElement {
    let l = cx.language();
    let p = cx.palette();
    let has_project = !desk.read(cx).workbench().projects.is_empty();
    let go = |page: Page| {
        let desk = desk.clone();
        move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            desk.update(cx, |desk, cx| desk.go(Place::Page(page), cx))
        }
    };
    let step = |nth: usize, done: bool, title: &'static str, why: &'static str| {
        let sign = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(24.))
            .rounded_full()
            .label()
            .font_weight(FontWeight::MEDIUM);
        let sign = match done {
            true => (sign.bg(p.jade_tint).text_color(p.jade))
                .child(Icon::new(IconName::Check).size(px(14.))),
            false => sign.bg(p.canvas).text_color(p.soft).child(nth.to_string()),
        };
        div()
            .flex()
            .gap(px(14.))
            .p(px(14.))
            .items_center()
            .child(sign)
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().name().font_weight(FontWeight::MEDIUM).child(title))
                    .child(spoken(why).list().text_color(p.soft)),
            )
    };
    let project = {
        let add = l.pick("Add a project", "添加项目");
        let add = match has_project {
            true => button("add-project", add),
            false => main_button("add-project", add),
        };
        let why = l.pick(
            "A folder your bots may work in.",
            "一个文件夹，bot 会在里面干活。",
        );
        step(1, has_project, l.pick("Add a project", "添加项目"), why)
            .child(add.on_click(go(Page::Projects)))
    };
    let bot = {
        let create = l.pick("Create a bot", "新建 bot");
        let button = match has_project {
            true => main_button("new-bot", create),
            false => button("new-bot", create),
        };
        let why = l.pick(
            "A teammate with a name, a job and a memory of its own.",
            "有名字、有分工、有自己记忆的队友。",
        );
        step(2, false, create, why).child(button.on_click(go(Page::NewBot)))
    };

    div()
        .id("welcome")
        .v_flex()
        .size_full()
        .overflow_y_scroll()
        .items_center()
        .p(px(24.))
        .child(div().flex_1())
        .child(
            div()
                .v_flex()
                .w_full()
                .max_w(px(520.))
                .items_center()
                .child(div().flex().items_end().gap(px(10.)).children(FACES.map(
                    |(shape, hue, eyes)| {
                        let size = if eyes == Eyes::Working { 64. } else { 48. };
                        let id = ElementId::named_usize("greeter", hue as usize);
                        BotFace::new(id, Face { shape, hue }, eyes, px(size))
                    },
                )))
                .child(
                    heading(l.pick("Put your coding agents to work", "让编程 agent 替你干活"))
                        .mt(px(20.)),
                )
                .child(
                    spoken(l.pick(
                        "Bots take on work, hand it to agents, and come to you only when \
                         something needs your decision.",
                        "bot 接下任务，交给 agent 去做，只有需要你决定的时候才来找你。",
                    ))
                    .name()
                    .mt(px(6.))
                    .text_center()
                    .text_color(p.soft),
                )
                .child(
                    div()
                        .v_flex()
                        .w_full()
                        .mt(px(24.))
                        .rounded(px(10.))
                        .border_1()
                        .border_color(p.line)
                        .bg(p.raised)
                        .child(project)
                        .child(div().h(px(1.)).bg(p.line))
                        .child(bot),
                ),
        )
        .child(div().flex_1())
}
