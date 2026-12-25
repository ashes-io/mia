//! The same characters in different languages.

use std::{collections::HashSet, sync::Arc};

use gpui_kit::{
    AppContext as _, Context, HeadlessAppContext, IntoElement, ParentElement as _, Render,
    Styled as _, Window, WindowOptions, div, open_window, platform, px,
};
use mia_ui::{Assets, Language, choose_language};

/// A character that is written differently in each language that has it.
struct Bone;

impl Render for Bone {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().text_size(px(80.)).child("骨")
    }
}

#[test]
fn a_character_has_the_shape_of_the_language() {
    let mut shapes = HashSet::new();
    for tag in ["ja", "zh-Hans", "zh-Hant"] {
        let mut cx = HeadlessAppContext::with_platform(
            platform::current_platform(true).text_system(),
            Arc::new(Assets),
            platform::current_headless_renderer,
        );
        cx.update(|cx| {
            mia_ui::init(cx);
            choose_language(Language::all().find(|it| it.tag() == tag), cx);
            open_window(WindowOptions::default(), cx, |_, cx| cx.new(|_| Bone)).detach();
        });
        cx.run_until_parked();
        let window = cx.update(|cx| cx.windows())[0];
        let picture = cx.capture_screenshot(window).expect("it is rendered");
        assert!(
            shapes.insert(picture.into_raw()),
            "{tag} looks like another"
        );
    }
}
