use std::rc::Rc;

use gpui_kit::{base, component::StyledExt as _, prelude::*, *};
use mia_domain::{Eyes, Face};

use crate::{ActivePalette as _, BotFace, KeyboardRing as _, TextSize as _};

/// Two or three choices side by side, one of which is always chosen, for use on a panel.
/// `on_choose` is told which one the user wants.
pub fn choice(
    id: impl Into<ElementId>,
    options: impl IntoIterator<Item = &'static str>,
    chosen: usize,
    on_choose: impl Fn(usize, &mut Window, &mut App) + 'static,
    cx: &App,
) -> base::Tabs {
    let p = cx.palette();
    let options = options.into_iter().map(|option| {
        let look = move |tab: base::Tab, chosen| {
            let tab = tab.h(px(24.)).px(px(10.)).rounded(px(4.));
            match chosen {
                true => tab.bg(p.raised).shadow_xs(),
                false => tab,
            }
        };
        (option.into(), look, div().child(option))
    });
    tabs(id, options, chosen, on_choose, cx)
        .flex_none()
        .h(px(28.))
        .p(px(2.))
        .rounded(px(6.))
        .bg(p.canvas)
}

/// Tabs that say what a panel shows. They are 44 pixels high, like the head of the panel, and
/// draw its lower edge. Their text starts 8 pixels in.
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
            let tab = tab.relative().h(px(28.)).px(px(8.)).rounded(px(6.));
            let underline = div()
                .absolute()
                .left(px(8.))
                .right(px(8.))
                .bottom(px(-9.))
                .h(px(2.))
                .bg(p.ink);
            tab.when(selected, |tab| tab.child(underline))
        };
        (name.into(), look, div().child(name))
    });
    tabs(id, names, selected, on_select, cx)
        .h(px(44.))
        .pt(px(7.))
        .items_start()
        .border_b_1()
        .border_color(p.line)
}

/// An open session in [`session_tabs`].
pub struct SessionTab {
    pub face: Face,
    pub eyes: Eyes,
    pub title: SharedString,
}

/// The open sessions of the stage.
pub fn session_tabs(
    id: impl Into<ElementId>,
    sessions: impl IntoIterator<Item = SessionTab>,
    selected: usize,
    on_select: impl Fn(usize, &mut Window, &mut App) + 'static,
    cx: &App,
) -> base::Tabs {
    let p = cx.palette();
    let sessions = sessions.into_iter().map(|session| {
        let look = move |tab: base::Tab, selected| {
            let tab = tab.h(px(28.)).max_w(px(220.)).px(px(10.)).rounded(px(6.));
            match selected {
                true => tab.bg(p.canvas),
                false => tab.hover(|tab| tab.bg(p.canvas.alpha(0.5))),
            }
        };
        let content = div()
            .h_flex()
            .min_w_0()
            .gap(px(8.))
            .child(BotFace::new("face", session.face, session.eyes, px(18.)))
            .child(div().truncate().child(session.title.clone()));
        (session.title, look, content)
    });
    tabs(id, sessions, selected, on_select, cx).gap(px(4.))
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
            .child(content.name().font_weight(FontWeight::MEDIUM));
        look(tab, nth == selected)
    });
    base::Tabs::new(id).h_flex().children(tabs)
}
