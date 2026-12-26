//! What a window needs besides what it shows: something to move it by, its own buttons where the
//! desktop leaves them to mia, and the way back to a side column that is not there.

use gpui_kit::{
    component::{StyledExt as _, TitleBar, tooltip::Tooltip},
    prelude::*,
    *,
};

use super::{Away, desk::Desk, keys::Shortcut, leaving};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Host, Icon, KeyboardRing as _, STRONG, Sign,
    TextSize as _, heading, height, icon_button, mark, pt, radius, sign, spoken,
};

/// The window is moved by this part of it, and a double click makes it as large as the screen.
pub fn moves_window(content: impl IntoElement, height: Rems) -> impl IntoElement {
    // Lying above the bar, it cannot make that wider than the window.
    let content = div().absolute().inset_0().child(content);
    bare()
        .window_controls(false)
        .w_full()
        .h(height)
        .child(content)
}

/// The buttons of the window. They stand at its upper right corner, in whatever is there.
pub fn window_buttons(desk: &Entity<Desk>) -> impl IntoElement {
    let desk = desk.clone();
    let close = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
        if leaving::may_close(&desk, window, cx) {
            window.remove_window();
        }
    };
    bare().on_close_window(close).h(height::HEADER)
}

/// A bar that looks like nothing.
fn bare() -> TitleBar {
    TitleBar::new().p_0().border_b_0().bg(transparent_black())
}

/// Says that other programs see and use this window too.
pub fn debugged(host: &dyn Host, cx: &App) -> Option<impl IntoElement + use<>> {
    let l = cx.language();
    let p = cx.palette();
    host.is_debugged().then(|| {
        div()
            .id("debugged")
            .h_flex()
            .flex_none()
            .h(pt(20.))
            .px(pt(7.))
            .rounded(radius::CONTROL)
            .bg(p.quiet)
            .label()
            .tooltip(move |window, cx| Tooltip::new(l.debugging_lets_others_in()).build(window, cx))
            .child(spoken(l.debugging()))
    })
}

/// Says which other computer this window shows, whether the line is there, and what waits.
pub fn remote_badge(desk: &Entity<Desk>, cx: &App) -> Option<impl IntoElement + use<>> {
    let l = cx.language();
    let p = cx.palette();
    let state = desk.read(cx);
    let line = state.host().remote_line()?;
    let waiting = state.host().waiting_to_send();
    let (status_sign, tip): (Sign, String) = match state.away() {
        None => (
            Sign::Done,
            l.remote_connected(&line.address, &line.service_name),
        ),
        Some(Away::Returning) if waiting > 0 => (
            Sign::AtWork,
            l.remote_reconnecting_waiting(waiting, &line.service_name),
        ),
        Some(Away::Returning) => (Sign::AtWork, l.remote_reconnecting(&line.service_name)),
        Some(Away::Again) => (
            Sign::Failed,
            l.remote_lost(&line.service_name, l.service_stops_again()),
        ),
        Some(Away::Lost(reason)) => (Sign::Failed, l.remote_lost(&line.service_name, reason)),
    };
    let text = if waiting > 0 {
        l.remote_badge_waiting(waiting, &line.service_name)
    } else {
        line.service_name
    };
    Some(
        div()
            .id("remote-machine")
            .test_support()
            .h_flex()
            .flex_none()
            .max_w(pt(130.))
            .h(pt(20.))
            .px(pt(7.))
            .gap(pt(5.))
            .rounded(radius::CONTROL)
            .bg(p.quiet)
            .label()
            .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
            .child(sign(status_sign, pt(11.), cx))
            .child(div().min_w_0().truncate().child(spoken(text))),
    )
}

/// An icon button whose tooltip names its active shortcut while keeping its spoken name plain.
pub fn shortcut_icon_button(
    id: impl Into<ElementId>,
    icon: impl Into<gpui_kit::component::Icon>,
    name: impl Into<SharedString>,
    shortcut: Shortcut,
    desk: &Desk,
    cx: &App,
) -> gpui_kit::component::button::Button {
    let name: SharedString = name.into();
    let tip = desk.tip_with_keys(&name, shortcut, cx.language());
    icon_button(id, icon, tip).accessibility_label(name)
}

/// Brings back the side column where it is not on screen, and says in its place what is said there.
pub fn column_button(desk: &Entity<Desk>, cx: &App) -> Option<impl IntoElement + use<>> {
    let state = desk.read(cx);
    if state.has_column() {
        return None;
    }
    let debugged = debugged(&**state.host(), cx);
    let remote = remote_badge(desk, cx);
    let name = cx.language().side_column();
    let show = shortcut_icon_button(
        "side-column",
        Icon::SideColumn,
        name,
        Shortcut::SideColumn,
        state,
        cx,
    );
    let desk = desk.clone();
    let show = show.on_click(move |_, _, cx| desk.update(cx, Desk::toggle_column));
    Some(
        div()
            .h_flex()
            .flex_none()
            .gap(pt(6.))
            .child(show)
            .children(remote)
            .children(debugged),
    )
}

/// The top of a page: its name, how things stand, and what can be done there. The window is
/// moved by it and has its buttons in it.
#[derive(IntoElement)]
pub struct PageHeader {
    desk: Entity<Desk>,
    title: Option<SharedString>,
    about: Option<SharedString>,
    buttons: Vec<AnyElement>,
}

impl PageHeader {
    pub fn new(desk: &Entity<Desk>, title: impl Into<SharedString>) -> Self {
        Self {
            title: Some(title.into()),
            ..Self::nameless(desk)
        }
    }

    pub fn nameless(desk: &Entity<Desk>) -> Self {
        Self {
            desk: desk.clone(),
            title: None,
            about: None,
            buttons: Vec::new(),
        }
    }

    /// Says how things stand, faint beside the name.
    pub fn about(mut self, about: impl Into<SharedString>) -> Self {
        self.about = Some(about.into());
        self
    }
}

impl ParentElement for PageHeader {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.buttons.extend(elements);
    }
}

impl RenderOnce for PageHeader {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let about = self.about.map(|about| {
            spoken(about)
                .min_w_0()
                .truncate()
                .list()
                .text_color(cx.palette().faint)
        });
        let column = column_button(&self.desk, cx);
        let show_back = {
            let state = self.desk.read(cx);
            column.is_some()
                && !state.is_column_drawn()
                && state.page().is_some()
                && !state.is_new()
        };
        let back = show_back.then(|| {
            let desk = self.desk.clone();
            let p = cx.palette();
            base::Button::new("back-to-sessions")
                .accessibility_label(cx.language().back_to_sessions())
                .on_click(move |_, _, cx| desk.update(cx, Desk::show_panes))
                .keyboard_ring(cx)
                .h(pt(26.))
                .px(pt(6.))
                .gap(pt(6.))
                .rounded(radius::CONTROL)
                .hover(move |it| it.bg(p.quiet))
                .child(Icon::Back.regular().text_color(p.soft))
                .child(mark(pt(18.)))
                .child(spoken("Mia").list().font_weight(STRONG))
        });
        let content = div()
            .h_flex()
            .size_full()
            .gap(pt(8.))
            .pl(if column.is_some() { pt(10.) } else { pt(16.) })
            .children(column)
            .children(back)
            .children(
                self.title
                    .map(|title| div().flex_none().child(heading(title))),
            )
            .child(div().h_flex().flex_1().min_w_0().pt(pt(3.)).children(about))
            .children(self.buttons)
            .child(window_buttons(&self.desk));
        moves_window(content, height::PAGE)
    }
}
