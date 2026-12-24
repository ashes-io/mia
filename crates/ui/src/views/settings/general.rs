use gpui_kit::{
    component::{StyledExt as _, ThemeMode},
    prelude::*,
    *,
};

use super::{
    head,
    words::{Problem, whole},
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, Language, LiveText, TerminalTheme,
    TextSize as _, button, choice, form, form_name, pt, spoken, text_field, window::desk::Desk,
};

pub fn open(desk: &Entity<Desk>, window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        cx.observe(desk, |_, _, cx| cx.notify()).detach();
        let font = {
            let size = desk.read(cx).terminal_font().to_string();
            let desk = desk.clone();
            let use_size = move |text: &str, cx: &mut App| {
                let size = match text {
                    "" => TerminalTheme::FONT_SIZE,
                    text => whole(text, 8, 32)?,
                };
                desk.update(cx, |desk, cx| {
                    if desk.terminal_font() != size {
                        desk.set_terminal_font(size, cx);
                    }
                });
                Ok(())
            };
            LiveText::new(
                size,
                TerminalTheme::FONT_SIZE.to_string(),
                use_size,
                window,
                cx,
            )
        };
        cx.observe(&font, |_, _, cx| cx.notify()).detach();
        General {
            desk: desk.clone(),
            font,
        }
    })
    .into()
}

/// How mia looks and speaks, and what is its own on this machine.
struct General {
    desk: Entity<Desk>,
    font: Entity<LiveText<Problem>>,
}

const THEMES: [Option<ThemeMode>; 3] = [None, Some(ThemeMode::Light), Some(ThemeMode::Dark)];
const LANGUAGES: [Option<Language>; 3] = [None, Some(Language::English), Some(Language::Chinese)];

impl General {
    fn look(&self, l: Language, cx: &App) -> Div {
        let state = self.desk.read(cx);
        let theme = THEMES.iter().position(|mode| *mode == state.appearance());
        let language = (LANGUAGES.iter()).position(|language| *language == state.language());
        let system = l.pick("Like the system", "跟随系统");
        let desk = self.desk.clone();
        let theme = choice(
            "theme",
            [system, l.pick("Light", "浅色"), l.pick("Dark", "深色")],
            theme.unwrap_or_default(),
            move |nth, _, cx| desk.update(cx, |desk, cx| desk.set_appearance(THEMES[nth], cx)),
            cx,
        );
        let desk = self.desk.clone();
        let language = choice(
            "language",
            [system, "English", "简体中文"],
            language.unwrap_or_default(),
            move |nth, _, cx| desk.update(cx, |desk, cx| desk.set_language(LANGUAGES[nth], cx)),
            cx,
        );
        form(
            [
                FormLine::new(l.pick("Theme", "主题"), theme),
                FormLine::new(l.pick("Language", "语言"), language),
                self.terminal(l, cx),
            ],
            cx,
        )
    }

    fn terminal(&self, l: Language, cx: &App) -> FormLine {
        let name = l.terminal_letters();
        let font = self.font.read(cx);
        let size = div()
            .h_flex()
            .gap(pt(6.))
            .child(div().w(pt(60.)).child(text_field(font.input(), name, cx)))
            .child(
                div()
                    .list()
                    .text_color(cx.palette().soft)
                    .child(l.pick("pixels", "像素")),
            );
        FormLine::new(name, size).problem(font.problem().map(|problem| l.complaint(problem)))
    }

    fn data(&self, l: Language, cx: &App) -> Div {
        let folder = self.desk.read(cx).folder().to_owned();
        let path = spoken(folder.display().to_string()).code();
        let open = button("open-folder", l.pick("Open the folder", "打开文件夹"))
            .on_click(move |_, _, cx| cx.open_with_system(&folder));
        let control = div()
            .v_flex()
            .items_start()
            .gap(pt(6.))
            .child(path)
            .child(open);
        form(
            [
                FormLine::new(l.pick("Folder", "文件夹"), control).hint(l.pick(
                    "Sessions, bots and settings. Keys and other secrets are in the system keyring.",
                    "会话、bot 和设置。密钥等机密在系统密钥环里。",
                )),
            ],
            cx,
        )
    }
}

impl Render for General {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        div()
            .v_flex()
            .gap(pt(12.))
            .child(head(
                l.pick("General", "通用"),
                l.pick(
                    "How mia looks, speaks and works on this machine.",
                    "mia 的外观、语言，以及在这台机器上的行为。",
                ),
                cx,
            ))
            .child(self.look(l, cx))
            .child(form_name(l.pick("Your data", "你的数据"), None, cx))
            .child(self.data(l, cx))
    }
}
