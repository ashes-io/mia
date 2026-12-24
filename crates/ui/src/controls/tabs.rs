use std::rc::Rc;

use gpui_kit::{base, component::StyledExt as _, prelude::*, *};

use crate::{
    ActiveLanguage as _, ActivePalette as _, Icon, KeyboardRing as _, Language, STRONG,
    Surfaces as _, TextSize as _, height, pt, radius,
};

/// Two or three choices side by side, one of which is always chosen, for use on a panel.
/// `on_choose` is told which one the user wants.
pub fn choice(
    id: impl Into<ElementId>,
    options: impl IntoIterator<Item = impl Into<SharedString>>,
    chosen: usize,
    on_choose: impl Fn(usize, &mut Window, &mut App) + 'static,
    cx: &App,
) -> base::Tabs {
    let p = cx.palette();
    let options = options.into_iter().map(|option| {
        let option: SharedString = option.into();
        let look = move |tab: base::Tab, chosen| {
            let tab = tab.h(pt(20.)).px(pt(8.)).rounded(pt(5.)).second();
            match chosen {
                true => tab.thumb(cx),
                false => tab,
            }
        };
        (option.clone(), look, div().child(option))
    });
    tabs(id, options, chosen, on_choose, cx)
        .flex_none()
        .h(height::SMALL)
        .p(pt(2.))
        .rounded(radius::CONTROL)
        .bg(p.selected)
}

/// Tabs that say what a panel shows. They are 36 points high, like the head of the panel, and
/// draw its lower edge. Their text starts 7 points in.
pub fn panel_tabs(
    id: impl Into<ElementId>,
    names: impl IntoIterator<Item = &'static str>,
    selected: usize,
    on_select: impl Fn(usize, &mut Window, &mut App) + 'static,
    cx: &App,
) -> base::Tabs {
    let p = cx.palette();
    let names = names.into_iter().map(|name| {
        let look = move |tab: base::Tab, selected| {
            let tab = tab.h(height::SMALL).px(pt(7.)).rounded(radius::CONTROL);
            match selected {
                true => tab.bg(p.selected),
                false => tab.hover(|tab| tab.bg(p.hover)),
            }
        };
        (name.into(), look, div().child(name))
    });
    tabs(id, names, selected, on_select, cx)
        .h(height::HEAD)
        .gap(pt(3.))
        .border_b_1()
        .border_color(p.line)
}

/// An open session in [`session_tabs`].
pub struct SessionTab {
    /// 15 points high.
    pub picture: AnyElement,
    pub title: SharedString,
}

/// The open sessions of the stage. They share the room there is, down to a width at which their
/// titles can still be told apart, and scroll with `scroll` beyond that. A middle click or Delete
/// closes one, like its button.
pub fn session_tabs(
    id: impl Into<ElementId>,
    sessions: impl IntoIterator<Item = SessionTab>,
    selected: usize,
    on_select: impl Fn(usize, &mut Window, &mut App) + 'static,
    on_close: impl Fn(usize, &mut Window, &mut App) + 'static,
    scroll: &ScrollHandle,
    cx: &App,
) -> base::Tabs {
    let p = cx.palette();
    let l = cx.language();
    let on_close = Rc::new(on_close);
    let sessions = sessions.into_iter().enumerate().map(|(nth, session)| {
        let close = {
            let on_close = on_close.clone();
            Rc::new(move |window: &mut Window, cx: &mut App| on_close(nth, window, cx))
        };
        // A title is cut down to this and no further. A short one stays whole.
        let width = |c: char| if c.is_ascii() { 7. } else { 12. };
        let title = session.title.chars().map(width).sum::<f32>().min(72.);
        let look = {
            let close = close.clone();
            move |tab: base::Tab, selected| {
                let beside_title = if selected { 54. } else { 36. };
                let (by_key, close) = (close.clone(), close.clone());
                let tab = (tab.group("tab").h(height::SMALL).max_w(pt(190.)))
                    .min_w(pt(title + beside_title))
                    .relative()
                    .pl(pt(5.))
                    .pr(pt(8.))
                    .rounded(radius::CONTROL)
                    .on_mouse_down(MouseButton::Middle, move |_, window, cx| close(window, cx))
                    .on_key_down(move |event, window, cx| {
                        if event.keystroke.key == "delete" {
                            by_key(window, cx);
                        }
                    });
                match selected {
                    true => tab.bg(p.selected),
                    false => tab.hover(|tab| tab.bg(p.hover)),
                }
            }
        };
        let cross = div()
            .id("close")
            .role(Role::Button)
            .aria_label(l.close(&session.title))
            .test_support()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(pt(15.))
            .rounded(pt(4.))
            .text_color(p.faint)
            .map(|cross| match nth == selected {
                true => cross.mr(pt(-3.)),
                // The title has the room while the mouse is elsewhere.
                false => (cross.absolute().right(pt(5.)).bg(p.hover).opacity(0.))
                    .group_hover("tab", |cross| cross.opacity(1.)),
            })
            .hover(|cross| cross.bg(p.pressed).text_color(p.ink))
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                close(window, cx);
            })
            .child(Icon::Close.regular().size(pt(11.)));
        let content = div()
            .h_flex()
            .min_w_0()
            .gap(pt(6.))
            .child(session.picture)
            .child(div().flex_1().truncate().child(session.title.clone()))
            .child(cross);
        (session.title, look, content)
    });
    tabs(id, sessions, selected, on_select, cx)
        .gap(pt(3.))
        .overflow_x_scroll()
        .track_scroll(scroll)
}

impl Language {
    fn close(self, name: &str) -> String {
        match self {
            Self::English => format!("Close {name}"),
            Self::Chinese => format!("关闭 {name}"),
        }
    }
}

/// What the three have in common: names, colours, keys and reports.
fn tabs<Look: Fn(base::Tab, bool) -> base::Tab>(
    id: impl Into<ElementId>,
    tabs: impl Iterator<Item = (SharedString, Look, Div)>,
    selected: usize,
    on_select: impl Fn(usize, &mut Window, &mut App) + 'static,
    cx: &App,
) -> base::Tabs {
    let p = cx.palette();
    let on_select = Rc::new(on_select);
    let tabs = tabs.enumerate().map(|(nth, (name, look, content))| {
        let on_select = on_select.clone();
        let tab = base::Tab::new(nth)
            .accessibility_label(name)
            .selected(nth == selected)
            .on_click(move |_, window, cx| on_select(nth, window, cx))
            .keyboard_ring(cx)
            .text_color(if nth == selected { p.ink } else { p.soft })
            .child(
                content
                    .detail()
                    .when(nth == selected, |it| it.font_weight(STRONG)),
            );
        look(tab, nth == selected)
    });
    base::Tabs::new(id).h_flex().children(tabs)
}
