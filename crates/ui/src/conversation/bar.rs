//! What can be done with something that was said. It is seen while the pointer is over that or the
//! keyboard is in it.

use std::{
    collections::hash_map::DefaultHasher,
    hash::{Hash as _, Hasher as _},
    rc::Rc,
};

use gpui_kit::{component::StyledExt as _, prelude::*, *};

use super::copy_button;
use crate::{ActiveLanguage as _, Icon, Surfaces as _, icon_button, pt};

/// The group whose pointer brings up the bar in it.
pub const SAID: &str = "said";

type OnQuote = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Bar {
    key: ElementId,
    text: SharedString,
    on_quote: Option<OnQuote>,
}

impl Bar {
    pub fn new(text: impl Into<SharedString>) -> Self {
        let text: SharedString = text.into();
        let mut hasher = DefaultHasher::new();
        text.hash(&mut hasher);
        Self {
            key: ElementId::NamedInteger("bar".into(), hasher.finish()),
            text,
            on_quote: None,
        }
    }

    /// Sets a unique per-row state key so focus tracking stays independent across rows.
    pub fn key(mut self, key: impl Into<ElementId>) -> Self {
        self.key = key.into();
        self
    }

    /// Lets the user begin an answer with it.
    pub fn on_quote(mut self, on_quote: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_quote = Some(Rc::new(on_quote));
        self
    }
}

impl RenderOnce for Bar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = window.use_keyed_state(self.key, cx, |_, cx| cx.focus_handle());
        let focus = focus.read(cx).clone();
        let has_keyboard = focus.contains_focused(window, cx) && window.last_input_was_keyboard();
        let quote = self.on_quote.map(|on_quote| {
            icon_button("quote", Icon::Quote.regular(), cx.language().quote())
                .size(pt(22.))
                .on_click(move |_, window, cx| on_quote(window, cx))
        });
        div()
            .id("bar")
            .test_support()
            .track_focus(&focus)
            .h_flex()
            .flex_none()
            .p(pt(1.))
            .floating(cx)
            .opacity(0.)
            .group_hover(SAID, |bar| bar.opacity(1.))
            .when(has_keyboard, |bar| bar.opacity(1.))
            .child(copy_button("copy", self.text, cx))
            .children(quote)
    }
}
