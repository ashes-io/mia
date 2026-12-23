use gpui_kit::{
    component::{
        input::{Input, InputState},
        searchable_list::{SearchableListDelegate, SearchableListItem},
        select::{Select, SelectState},
    },
    *,
};

use crate::{ActivePalette as _, TextSize as _};

/// A field for one line of text. Its name is read out; the label beside it is up to the caller.
pub fn text_field(state: &Entity<InputState>, name: impl Into<SharedString>, cx: &App) -> Input {
    measured(Input::new(state).aria_label(name), cx)
}

/// A field that shows one of a list and opens it. For a few short names, use `choice`.
pub fn select<D: SearchableListDelegate + 'static>(
    state: &Entity<SelectState<D>>,
    name: impl Into<SharedString>,
    cx: &App,
) -> Select<D>
where
    <D::Item as SearchableListItem>::Value: PartialEq + Clone,
{
    measured(Select::new(state).accessibility_label(name), cx)
}

fn measured<T: Styled>(field: T, cx: &App) -> T {
    Styled::h(field, px(28.))
        .py_0()
        .bg(cx.palette().raised)
        .name()
}
