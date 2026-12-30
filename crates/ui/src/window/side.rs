//! The side panel: what belongs to the session in the active pane.

use std::collections::HashMap;

use gpui_kit::{component::StyledExt as _, prelude::*, *};

use super::{
    desk::{Desk, Panel},
    frame::{moves_window, shortcut_icon_button, window_buttons},
    keys::Shortcut,
};
use crate::{ActiveLanguage as _, Icon, height, panel_tabs, pt, views};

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

    /// What can be shown, and at the end the buttons of the window. Where the panel lies over the
    /// panes, it is put away there instead.
    fn header(&self, offered: &'static [Panel], shown: Panel, cx: &App) -> impl IntoElement {
        let l = cx.language();
        let state = self.desk.read(cx);
        let desk = self.desk.clone();
        let tabs = panel_tabs(
            "panels",
            offered.iter().map(|panel| l.panel(*panel)),
            (offered.iter().position(|it| *it == shown)).unwrap_or_default(),
            move |nth, _, cx| desk.update(cx, |desk, cx| desk.open_side(offered[nth], cx)),
            cx,
        );
        let end = match state.is_side_covering() && !state.is_side_wide() {
            true => {
                let desk = self.desk.clone();
                let close = shortcut_icon_button(
                    "close-side",
                    Icon::Close,
                    l.close_side_panel(),
                    Shortcut::SidePanel,
                    state,
                    cx,
                );
                let close = close
                    .occlude()
                    .on_click(move |_, _, cx| desk.update(cx, Desk::toggle_side));
                div().pr(pt(8.)).child(close).into_any_element()
            }
            false => window_buttons(&self.desk).into_any_element(),
        };
        let content = div()
            .h_flex()
            .size_full()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(tabs.pl(pt(6.))),
            )
            .child(end);
        moves_window(content, height::HEADER)
    }
}

impl Render for Side {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.desk.read(cx);
        let Some(panel) = state.side() else {
            return div().into_any_element();
        };
        let offered = state.offered_panels();
        if offered.is_empty() {
            return div().into_any_element();
        }
        let desk = &self.desk;
        let open = || views::panel(panel, desk, window, cx);
        let view = self.views.entry(panel).or_insert_with(open).clone();
        div()
            .id("side")
            .role(Role::Region)
            .aria_label(cx.language().about_the_session())
            .test_support()
            .v_flex()
            .size_full()
            .child(self.header(offered, panel, cx))
            .child(div().flex_1().min_h_0().child(view))
            .into_any_element()
    }
}
