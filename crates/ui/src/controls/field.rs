use gpui_kit::{
    base::input::{InputBaseState, InputModeKind},
    component::{
        input::{Input, InputState},
        searchable_list::{SearchableListDelegate, SearchableListItem},
        select::{Select, SelectItem, SelectState},
    },
    *,
};

use crate::{ActiveLanguage as _, ActivePalette as _, Language, TextSize as _, height, radius};

/// A field for one line of text. Its name is read out; the label beside it is up to the caller.
pub fn text_field(state: &Entity<InputState>, name: impl Into<SharedString>, cx: &App) -> Input {
    measured(Input::new(state).aria_label(name), cx)
}

/// Something to choose in a [`select`], and what it is called there.
#[derive(Clone)]
pub struct Named<T>(pub T, pub SharedString);

impl<T: Clone + PartialEq> SelectItem for Named<T> {
    type Value = T;

    fn title(&self) -> SharedString {
        self.1.clone()
    }

    fn value(&self) -> &T {
        &self.0
    }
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
    Styled::h(field, height::CONTROL)
        .py_0()
        .rounded(radius::CONTROL)
        .bg(cx.palette().quiet)
        .list()
}

/// Says in an empty field what belongs there, in the language of the window.
pub fn hint<M: InputModeKind>(
    field: &Entity<InputBaseState<M>>,
    words: fn(Language) -> &'static str,
    window: &mut Window,
    cx: &mut App,
) {
    field.update(cx, |field, cx| {
        field.set_placeholder(words(cx.language()), window, cx);
        cx.observe_global_in::<Language>(window, move |field, window, cx| {
            field.set_placeholder(words(cx.language()), window, cx);
        })
        .detach();
    });
}
