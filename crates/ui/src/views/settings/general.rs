use gpui_kit::{
    component::{StyledExt as _, ThemeMode},
    prelude::*,
    *,
};

use super::head;
use crate::{ActiveLanguage as _, FormLine, Language, choice, form, window::desk::Desk};

pub fn open(desk: &Entity<Desk>, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        cx.observe(desk, |_, _, cx| cx.notify()).detach();
        General(desk.clone())
    })
    .into()
}

/// How mia looks and speaks.
struct General(Entity<Desk>);

const THEMES: [Option<ThemeMode>; 3] = [None, Some(ThemeMode::Light), Some(ThemeMode::Dark)];
const LANGUAGES: [Option<Language>; 3] = [None, Some(Language::English), Some(Language::Chinese)];

impl Render for General {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let state = self.0.read(cx);
        let theme = THEMES.iter().position(|mode| *mode == state.appearance());
        let language = (LANGUAGES.iter()).position(|language| *language == state.language());
        let system = l.pick("Like the system", "跟随系统");

        let desk = self.0.clone();
        let theme = choice(
            "theme",
            [system, l.pick("Light", "浅色"), l.pick("Dark", "深色")],
            theme.unwrap_or_default(),
            move |nth, _, cx| desk.update(cx, |desk, cx| desk.set_appearance(THEMES[nth], cx)),
            cx,
        );
        let desk = self.0.clone();
        let language = choice(
            "language",
            [system, "English", "简体中文"],
            language.unwrap_or_default(),
            move |nth, _, cx| desk.update(cx, |desk, cx| desk.set_language(LANGUAGES[nth], cx)),
            cx,
        );
        div()
            .v_flex()
            .gap(px(14.))
            .child(head(
                l.pick("General", "通用"),
                l.pick("How mia looks and speaks.", "mia 的外观和语言。"),
                cx,
            ))
            .child(form(
                [
                    FormLine::new(l.pick("Theme", "主题"), theme),
                    FormLine::new(l.pick("Language", "语言"), language),
                ],
                cx,
            ))
    }
}
