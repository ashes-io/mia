//! What a bot's face tells.

use gpui_kit::{
    AppContext as _, Context, IntoElement, Render, Role, TestAppContext, Window,
    component::Root,
    test::{TestQueryExt as _, TestWindowExt as _},
};
use mia_domain::{Face, Presence};
use mia_ui::{BotFace, Language, choose_language, pt};

struct Portrait;

impl Render for Portrait {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        BotFace::new("face", Face::for_new_bot(&[]), Presence::NeedsYou, pt(28.))
    }
}

#[gpui_kit::test]
async fn a_face_says_in_words_how_its_bot_is_getting_on(cx: &mut TestAppContext) {
    cx.update(mia_ui::init);
    let window = cx.add_window(|window, cx| {
        let portrait = cx.new(|_| Portrait);
        Root::new(portrait, window, cx)
    });
    for (language, words) in [
        (Language::English, "Needs you"),
        (Language::Chinese, "等你决定"),
    ] {
        cx.update(|cx| choose_language(Some(language), cx));
        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(window.find_by_label(words).role(), Some(Role::Image));
        })
        .expect("the window is open");
    }
}
