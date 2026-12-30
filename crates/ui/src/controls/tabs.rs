use std::rc::Rc;

use gpui_kit::{base, component::StyledExt as _, prelude::*, *};

use crate::{
    ActivePalette as _, KeyboardRing as _, STRONG, Surfaces as _, TextSize as _, height, pt, radius,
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
            let tab = tab.h(pt(22.)).px(pt(9.)).rounded(pt(5.)).second();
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
        .bg(p.quiet)
}

/// Tabs that say what a panel shows, in its header. Their text starts 5 points in, so that all of
/// them have room in a narrow panel. In a narrower one their names are cut off.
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
            let tab = (tab.min_w_0().h(height::SMALL).px(pt(5.)))
                .rounded(radius::CONTROL)
                .occlude();
            match selected {
                true => tab.bg(p.quiet),
                false => tab.hover(|tab| tab.bg(p.hover)),
            }
        };
        (name.into(), look, div().truncate().child(name))
    });
    tabs(id, names, selected, on_select, cx)
        .h(height::HEADER)
        .gap(pt(2.))
}

/// What all of them have in common: names, colours, keys and reports.
pub(super) fn tabs<Look: Fn(base::Tab, bool) -> base::Tab>(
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
