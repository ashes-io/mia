use std::ops::RangeInclusive;

use gpui_kit::*;

use crate::ActivePalette as _;

/// The widths a part of the window may have.
pub type Widths = RangeInclusive<f32>;

/// The line between a part of the window and what is beside it. The user drags it, moves it with
/// the arrow keys, or double-clicks it to get the usual width back.
pub struct Divider {
    pub id: &'static str,
    /// Says what gets wider.
    pub name: &'static str,
    pub width: f32,
    pub widths: Widths,
    pub usual: f32,
    /// Whether the part lies to the right of the line, and so grows to the left.
    pub before_part: bool,
}

/// What is being dragged: the divider with this id.
struct Dragged(&'static str);

impl Divider {
    pub fn on_resize(
        self,
        on_resize: impl Fn(f32, &mut App) + 'static,
        cx: &App,
    ) -> impl IntoElement {
        const GRIP: Pixels = px(9.);
        const STEP: f32 = 16.;
        let p = cx.palette();
        let Self {
            id,
            name,
            width,
            widths,
            usual,
            before_part,
        } = self;
        let direction = if before_part { -1. } else { 1. };
        let resize = {
            let widths = widths.clone();
            std::rc::Rc::new(move |width: f32, cx: &mut App| {
                on_resize(width.clamp(*widths.start(), *widths.end()), cx)
            })
        };
        let (by_key, by_click) = (resize.clone(), resize.clone());
        div()
            .relative()
            .flex_none()
            .w(px(1.))
            .h_full()
            .bg(p.line)
            .child(
                div()
                    .id(id)
                    .role(Role::Splitter)
                    .aria_label(name)
                    .aria_orientation(Orientation::Vertical)
                    .aria_numeric_value(width.into())
                    .aria_min_numeric_value((*widths.start()).into())
                    .aria_max_numeric_value((*widths.end()).into())
                    .test_support()
                    .focusable()
                    .tab_index(0)
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left((GRIP - px(1.)) * -0.5)
                    .w(GRIP)
                    .cursor_col_resize()
                    .flex()
                    .justify_center()
                    .group(id)
                    .child(
                        div()
                            .id("line")
                            .w(px(3.))
                            .h_full()
                            .group_hover(id, |line| line.bg(p.pressed(p.line)))
                            .group_active(id, |line| line.bg(p.jade)),
                    )
                    .focus_visible(|line| line.bg(p.jade))
                    .on_click(move |event, _, cx| {
                        if event.click_count() == 2 {
                            by_click(usual, cx);
                        }
                    })
                    .on_key_down(move |event, _, cx| {
                        let steps = match event.keystroke.key.as_str() {
                            "left" => -direction,
                            "right" => direction,
                            _ => return,
                        };
                        cx.stop_propagation();
                        by_key(width + steps * STEP, cx);
                    })
                    .on_drag(Dragged(id), |_, _, _, cx| cx.new(|_| EmptyView))
                    .on_drag_move::<Dragged>(move |event, _, cx| {
                        if event.drag(cx).0 == id {
                            let moved = event.event.position.x - event.bounds.center().x;
                            resize(width + direction * f32::from(moved), cx);
                        }
                    }),
            )
    }
}
