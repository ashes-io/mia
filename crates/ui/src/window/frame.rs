//! What a window needs besides what it shows: something to move it by, its own buttons where the
//! desktop leaves them to mia, and the way back to a side column that is not there.

use gpui_kit::{
    component::{
        Sizable as _, StyledExt as _, TitleBar,
        button::{Button, ButtonVariants as _},
        menu::{DropdownMenu as _, PopupMenuItem},
        tooltip::Tooltip,
    },
    prelude::*,
    *,
};
use mia_domain::EnvironmentTarget;

use super::{
    Away,
    desk::{Desk, Page, Spot},
    keys::Shortcut,
    leaving,
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Host, Icon, KeyboardRing as _, Measures as _, PLAIN,
    STRONG, Sign, TextSize as _, heading, height, icon_button, mark, pt, radius, sign, spoken,
    views,
};

/// The window is moved by this part of it, and a double click makes it as large as the screen.
pub fn moves_window(content: impl IntoElement, height: Rems) -> impl IntoElement {
    // Lying above the bar, it cannot make that wider than the window.
    let content = div()
        .absolute()
        .inset_0()
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            // Stop MouseDown propagation once a descendant control handled it so the caption drag
            // loop does not swallow the release on Windows.
            if window.default_prevented() {
                cx.stop_propagation();
            }
        })
        .child(content);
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
    // Occlude any surrounding drag area so Windows hit-tests Min/Max/Close instead of Drag.
    div()
        .flex_none()
        .occlude()
        .child(bare().on_close_window(close).h(height::HEADER))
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
            .occlude()
            .h(pt(20.))
            .px(pt(7.))
            .rounded(radius::CONTROL)
            .bg(p.quiet)
            .label()
            .tooltip(move |window, cx| Tooltip::new(l.debugging_lets_others_in()).build(window, cx))
            .child(spoken(l.debugging()))
    })
}

/// Shows which environment this window is connected to and lets the user switch between this
/// computer and paired remotes or connect to a new one.
pub fn environment_switcher(desk: &Entity<Desk>, cx: &App) -> impl IntoElement + use<> {
    environment_switcher_layout(desk, false, cx)
}

/// Full-width environment switcher row for the side column, keeping long names and status clear.
pub fn environment_switcher_row(desk: &Entity<Desk>, cx: &App) -> impl IntoElement + use<> {
    environment_switcher_layout(desk, true, cx)
}

fn environment_switcher_layout(
    desk: &Entity<Desk>,
    full_width: bool,
    cx: &App,
) -> impl IntoElement + use<> {
    let l = cx.language();
    let p = cx.palette();
    let state = desk.read(cx);
    let envs = state.host().environments();
    let waiting = state.host().waiting_to_send();
    let active_remote = state
        .host()
        .remote_line()
        .or_else(|| envs.active_remote().cloned());
    let (lead, text, tip, pill): (AnyElement, String, String, bool) = match active_remote {
        Some(line) => {
            let (status_sign, tip) = match state.away() {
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
                Some(Away::Lost(reason)) => {
                    (Sign::Failed, l.remote_lost(&line.service_name, reason))
                }
                Some(Away::RemoteLost(error)) => (
                    Sign::Failed,
                    l.remote_lost(&line.service_name, &l.connect_error(error)),
                ),
            };
            let text = if waiting > 0 {
                l.remote_badge_waiting(waiting, &line.service_name)
            } else {
                line.service_name
            };
            (sign(status_sign, pt(11.), cx), text, tip, true)
        }
        None => (
            Icon::Home
                .regular()
                .size(if full_width { pt(14.) } else { pt(12.) })
                .flex_none()
                .text_color(if envs.remotes.is_empty() {
                    p.faint
                } else {
                    p.soft
                })
                .into_any_element(),
            l.this_computer().into(),
            l.switch_environment().into(),
            !full_width && !envs.remotes.is_empty(),
        ),
    };
    let label: SharedString = text.into();
    let desk_menu = desk.clone();
    let name_color = if pill {
        p.ink
    } else if envs.remotes.is_empty() {
        p.faint
    } else {
        p.soft
    };
    let trigger = Styled::rounded(Button::new("remote-machine"), radius::CONTROL)
        .accessibility_label(label.clone())
        .tooltip(tip)
        .small()
        .ghost()
        .border_1()
        .border_color(transparent_black())
        .font_weight(PLAIN)
        .text_color(name_color)
        .when(pill, |btn| btn.bg(p.quiet));
    let trigger = if full_width {
        trigger.w_full().h(pt(28.)).px(pt(8.)).child(
            div()
                .h_flex()
                .w_full()
                .min_w_0()
                .gap(pt(8.))
                .child(lead)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_left()
                        .second()
                        .child(label),
                )
                .child(
                    Icon::Down
                        .regular()
                        .size(pt(12.))
                        .flex_none()
                        .text_color(p.faint),
                ),
        )
    } else {
        trigger.h(pt(22.)).px(pt(7.)).child(
            div()
                .h_flex()
                .min_w_0()
                .gap(pt(5.))
                .child(lead)
                .child(
                    div()
                        .max_w(pt(160.))
                        .min_w_0()
                        .truncate()
                        .label()
                        .child(label),
                )
                .child(
                    Icon::Down
                        .regular()
                        .size(pt(11.))
                        .flex_none()
                        .text_color(p.faint),
                ),
        )
    };
    trigger.dropdown_menu_with_anchor(
        Anchor::TopLeft,
        crate::live_menu(move |mut menu, l, _, cx| {
            if full_width {
                menu = menu.min_w(cx.pixels(pt(216.)));
            }
            let host = desk_menu.read(cx).host().clone();
            let envs = host.environments();
            let is_here = host.is_here();
            let host_local = host.clone();
            menu = menu.item(
                PopupMenuItem::new(l.this_computer())
                    .checked(is_here)
                    .on_click(move |_, _, cx| {
                        if !is_here {
                            host_local
                                .switch_environment(EnvironmentTarget::Local, cx)
                                .detach();
                        }
                    }),
            );
            for remote in envs.remotes {
                let device_id = remote.device_id;
                let is_active = !is_here
                    && host
                        .remote_line()
                        .is_some_and(|line| line.device_id == device_id);
                let name = remote.service_name.clone();
                let address = remote.address.clone();
                let host_switch = host.clone();
                let item = PopupMenuItem::element(move |_, cx| {
                    let p = cx.palette();
                    div()
                        .v_flex()
                        .py(pt(2.))
                        .child(div().list().child(name.clone()))
                        .child(div().label().text_color(p.faint).child(address.clone()))
                })
                .accessibility_label(remote.service_name)
                .checked(is_active)
                .on_click(move |_, _, cx| {
                    if !is_active {
                        host_switch
                            .switch_environment(EnvironmentTarget::Remote(device_id), cx)
                            .detach();
                    }
                });
                menu = menu.item(item);
            }
            let desk_connect = desk_menu.clone();
            let desk_manage = desk_menu.clone();
            menu.separator()
                .item(
                    PopupMenuItem::new(l.connect_to_another_computer()).on_click(
                        move |_, window, cx| views::connect::open(&desk_connect, window, cx),
                    ),
                )
                .item(
                    PopupMenuItem::new(l.manage_computers()).on_click(move |_, _, cx| {
                        desk_manage.update(cx, |desk, cx| desk.open_settings(Spot::Devices, cx));
                    }),
                )
        }),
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
    let show_env = !state.host().is_here() || !state.host().environments().remotes.is_empty();
    let environment = show_env.then(|| environment_switcher(desk, cx));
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
            .occlude()
            .child(show)
            .children(environment)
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
                && state
                    .page()
                    .is_some_and(|page| page != Page::Start || !state.is_new())
        };
        let back = show_back.then(|| {
            let desk = self.desk.clone();
            let p = cx.palette();
            base::Button::new("back-to-sessions")
                .accessibility_label(cx.language().back_to_sessions())
                .on_click(move |_, _, cx| desk.update(cx, Desk::show_panes))
                .keyboard_ring(cx)
                .occlude()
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
            .children(
                self.buttons
                    .into_iter()
                    .map(|button| div().flex_none().occlude().child(button)),
            )
            .child(window_buttons(&self.desk));
        moves_window(content, height::PAGE)
    }
}
