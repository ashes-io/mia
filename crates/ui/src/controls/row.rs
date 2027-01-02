use gpui_kit::{base, component::StyledExt as _, prelude::*, *};

use super::spoken;
use crate::{
    ActivePalette as _, Called, Drawn as _, KeyboardRing as _, PLAIN, STRONG, Sign, TextSize as _,
    height, pt, radius, sign,
};

type OnClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type MakeDraggable = Box<dyn FnOnce(base::Button) -> base::Button>;

/// One entry of a list that can be opened: 27 points high, or 42 with a second line.
#[derive(IntoElement)]
pub struct Row {
    id: ElementId,
    icon: Option<AnyElement>,
    title: Called,
    detail: Option<SharedString>,
    way: Option<(SharedString, Div)>,
    time: Option<SharedString>,
    sign: Option<Sign>,
    selected: bool,
    on_click: OnClick,
    make_draggable: Option<MakeDraggable>,
}

impl Row {
    pub fn new(
        id: impl Into<ElementId>,
        title: impl Into<Called>,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            icon: None,
            title: title.into(),
            detail: None,
            way: None,
            time: None,
            sign: None,
            selected: false,
            on_click: Box::new(on_click),
            make_draggable: None,
        }
    }

    /// Lets the user drag what the row stands for. `ghost` is what floats under the pointer. It
    /// is told where in the row the user has taken hold.
    pub fn on_drag<T: 'static, W: Render>(
        mut self,
        value: T,
        ghost: impl Fn(Point<Pixels>, &mut Window, &mut App) -> Entity<W> + 'static,
    ) -> Self {
        self.make_draggable = Some(Box::new(|row| {
            row.on_drag(value, move |_: &T, grip, window, cx| {
                ghost(grip, window, cx)
            })
        }));
        self
    }

    pub fn title(mut self, title: impl Into<Called>) -> Self {
        self.title = title.into();
        self
    }

    /// A portrait or an icon before the text.
    pub fn icon(mut self, icon: impl IntoElement) -> Self {
        self.icon = Some(icon.into_any_element());
        self
    }

    /// A second line that says what is going on.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// How far it is, in words and drawn as wide as there is room for.
    pub fn way(mut self, words: impl Into<SharedString>, drawn: Div) -> Self {
        self.way = Some((words.into(), drawn));
        self
    }

    /// A time or count at the end.
    pub fn time(mut self, time: impl Into<SharedString>) -> Self {
        self.time = Some(time.into());
        self
    }

    /// How it stands, at the very end.
    pub fn sign(mut self, sign: Option<Sign>) -> Self {
        self.sign = sign;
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
        let (far, way) = self.way.unzip();
        let title = SharedString::from(self.title.spoken());
        let spoken = [
            Some(&title),
            self.detail.as_ref(),
            far.as_ref(),
            self.time.as_ref(),
        ]
        .into_iter()
        .flatten()
        .map(|text| text.as_ref())
        .collect::<Vec<_>>()
        .join(", ");
        let two_lines = self.detail.is_some();
        let title = self.title.drawn(p.soft);

        base::Button::new(self.id)
            .accessibility_label(spoken)
            .aria_selected(self.selected)
            .on_click(self.on_click)
            .when_some(self.make_draggable, |row, make| make(row))
            .keyboard_ring(cx)
            .w_full()
            .justify_start()
            .h(if two_lines {
                height::DOUBLE
            } else {
                height::ROW
            })
            .px(pt(8.))
            .gap(pt(8.))
            .rounded(radius::CONTROL)
            .text_color(p.ink)
            .map(|row| match self.selected {
                true => row.bg(p.quiet).font_weight(STRONG),
                false => row.hover(|row| row.bg(p.hover)),
            })
            .children(self.icon)
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(match two_lines {
                        true => title.list().font_weight(STRONG),
                        false => title.list(),
                    })
                    .children(
                        self.detail
                            .map(|text| div().truncate().second().text_color(p.soft).child(text)),
                    ),
            )
            .children(way.map(|way| {
                let room = div().w(relative(0.18)).min_w(pt(48.)).mr(pt(8.));
                room.child(way)
            }))
            .children(self.time.map(|text| {
                div()
                    .flex_none()
                    .label()
                    .tabular()
                    .text_color(p.faint)
                    .child(text)
            }))
            .children(self.sign.map(|it| sign(it, pt(14.), cx)))
    }
}

/// The name of a group of rows, with how many there are.
pub fn section_label(text: impl Into<SharedString>, count: usize, cx: &App) -> Div {
    div()
        .h_flex()
        .w_full()
        .gap(pt(6.))
        .px(pt(8.))
        .pt(pt(12.))
        .pb(pt(4.))
        .second()
        .font_weight(STRONG)
        .text_color(cx.palette().ink)
        .child(spoken(text))
        .child(
            spoken(count.to_string())
                .tabular()
                .font_weight(PLAIN)
                .text_color(cx.palette().faint),
        )
}
