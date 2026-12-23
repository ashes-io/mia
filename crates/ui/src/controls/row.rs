use gpui_kit::{base, component::StyledExt as _, prelude::*, *};

use super::spoken;
use crate::{ActivePalette as _, KeyboardRing as _, TextSize as _};

type OnClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// One entry of a list that can be opened: 34 pixels high, or 52 with a second line.
#[derive(IntoElement)]
pub struct Row {
    id: ElementId,
    icon: Option<AnyElement>,
    title: SharedString,
    detail: Option<SharedString>,
    time: Option<SharedString>,
    selected: bool,
    on_click: OnClick,
}

impl Row {
    pub fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            icon: None,
            title: title.into(),
            detail: None,
            time: None,
            selected: false,
            on_click: Box::new(on_click),
        }
    }

    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = title.into();
        self
    }

    /// A face or an icon before the text.
    pub fn icon(mut self, icon: impl IntoElement) -> Self {
        self.icon = Some(icon.into_any_element());
        self
    }

    /// A second line that says what is going on.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// A time or count at the end.
    pub fn time(mut self, time: impl Into<SharedString>) -> Self {
        self.time = Some(time.into());
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
}

impl RenderOnce for Row {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.palette();
        let spoken = [Some(&self.title), self.detail.as_ref(), self.time.as_ref()]
            .into_iter()
            .flatten()
            .map(|text| text.as_ref())
            .collect::<Vec<_>>()
            .join(", ");
        let two_lines = self.detail.is_some();
        let title = div().truncate().child(self.title);

        base::Button::new(self.id)
            .accessibility_label(spoken)
            .aria_selected(self.selected)
            .on_click(self.on_click)
            .keyboard_ring(cx)
            .w_full()
            .justify_start()
            .h(px(if two_lines { 52. } else { 34. }))
            .px(px(10.))
            .gap(px(10.))
            .rounded(px(8.))
            .text_color(p.ink)
            .map(|row| match self.selected {
                true => row.bg(p.canvas),
                false => row.hover(|row| row.bg(p.canvas.alpha(0.5))),
            })
            .children(self.icon)
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(if two_lines {
                        title.name()
                    } else {
                        title.list()
                    })
                    .children(
                        self.detail
                            .map(|text| div().truncate().label().text_color(p.faint).child(text)),
                    ),
            )
            .children(
                self.time
                    .map(|text| div().flex_none().label().text_color(p.faint).child(text)),
            )
    }
}

/// The name of a group of rows, with how many there are.
pub fn section_label(text: impl Into<SharedString>, count: usize, cx: &App) -> Div {
    div()
        .h_flex()
        .w_full()
        .justify_between()
        .px(px(10.))
        .pt(px(16.))
        .pb(px(6.))
        .label()
        .font_weight(FontWeight::MEDIUM)
        .text_color(cx.palette().faint)
        .child(spoken(text))
        .child(spoken(count.to_string()))
}
