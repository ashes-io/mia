//! The panel beside the stage, about the current session.

use std::collections::HashMap;

use gpui_kit::{component::StyledExt as _, prelude::*, *};

use super::desk::{Desk, Panel};
use crate::{ActiveLanguage as _, ActivePalette as _, Icon, icon_button, panel_tabs, pt, views};

pub struct Side {
    desk: Entity<Desk>,
    views: HashMap<Panel, AnyView>,
}

impl Side {
    pub fn new(desk: &Entity<Desk>, cx: &mut Context<Self>) -> Self {
        cx.observe(desk, |_, _, cx| cx.notify()).detach();
        Self {
            desk: desk.clone(),
            views: HashMap::new(),
        }
    }
}

impl Render for Side {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let p = cx.palette();
        let panel = self.desk.read(cx).side().unwrap_or_default();
        let desk = &self.desk;
        let open = || views::panel(panel, desk, window, cx);
        let view = self.views.entry(panel).or_insert_with(open).clone();
        let tabs = {
            let (desk, all) = (self.desk.clone(), Panel::ALL);
            let shown = all.iter().position(|other| *other == panel);
            panel_tabs(
                "panels",
                all.map(|panel| l.panel(panel)),
                shown.unwrap_or_default(),
                move |nth, _, cx| desk.update(cx, |desk, cx| desk.open_side(all[nth], cx)),
                cx,
            )
        };
        let act = |act: fn(&mut Desk, &mut Context<Desk>)| {
            let desk = self.desk.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| desk.update(cx, act)
        };
        let (icon, width) = match self.desk.read(cx).is_side_wide() {
            true => (Icon::Shrink, l.pick("Back to the side", "缩回侧边")),
            false => (Icon::Enlarge, l.pick("Enlarge", "放大")),
        };
        let widen = icon_button("widen-side", icon, width).on_click(act(Desk::toggle_side_width));
        let close = l.pick("Close the side panel", "关闭侧栏");
        let close = icon_button("close-side", Icon::Close, close).on_click(act(Desk::toggle_side));
        div()
            .id("side")
            .role(Role::Region)
            .aria_label(l.pick("About the session", "关于这个会话"))
            .test_support()
            .v_flex()
            .size_full()
            .child(
                div()
                    .h_flex()
                    .flex_none()
                    .pr(pt(6.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .child(tabs.pl(pt(6.))),
                    )
                    .child(widen)
                    .child(close),
            )
            .child(div().flex_1().min_h_0().bg(p.pane).child(view))
    }
}
