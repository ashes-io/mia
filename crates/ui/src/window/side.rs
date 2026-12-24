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
        let (select, close) = (self.desk.clone(), self.desk.clone());
        div()
            .id("side")
            .role(Role::Region)
            .aria_label(l.pick("About the session", "关于这个会话"))
            .test_support()
            .v_flex()
            .size_full()
            .child(
                div()
                    .relative()
                    .flex_none()
                    .child(
                        panel_tabs(
                            "panels",
                            Panel::ALL.map(|panel| l.panel(panel)),
                            Panel::ALL
                                .iter()
                                .position(|other| *other == panel)
                                .unwrap_or_default(),
                            move |nth, _, cx| {
                                select.update(cx, |desk, cx| desk.open_side(Panel::ALL[nth], cx))
                            },
                            cx,
                        )
                        .pl(pt(6.))
                        .pr(pt(36.)),
                    )
                    .child(
                        div().absolute().top(pt(6.)).right(pt(8.)).child(
                            icon_button(
                                "close-side",
                                Icon::Close.regular(),
                                l.pick("Close the side panel", "关闭侧栏"),
                            )
                            .on_click(move |_, _, cx| close.update(cx, Desk::toggle_side)),
                        ),
                    ),
            )
            .child(div().flex_1().min_h_0().bg(p.pane).child(view))
    }
}
