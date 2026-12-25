//! How mia looks, how large it is, and which language it speaks.

use std::iter;

use gpui_kit::{
    component::{StyledExt as _, ThemeMode},
    prelude::*,
    *,
};

use super::{
    page::{group, page},
    words::{Problem, whole},
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, Language, LiveText, TerminalTheme,
    TextSize as _, Zoom, choice, form, long_choice, pt, text_field,
    window::{desk::Desk, keys::Shortcut},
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
        Look {
            desk: desk.clone(),
            font,
        }
    })
    .into()
}

/// How mia looks and speaks.
struct Look {
    desk: Entity<Desk>,
    font: Entity<LiveText<Problem>>,
}

const THEMES: [Option<ThemeMode>; 3] = [None, Some(ThemeMode::Light), Some(ThemeMode::Dark)];

impl Look {
    fn theme(&self, l: Language, cx: &App) -> FormLine {
        let chosen = self.desk.read(cx).appearance();
        let chosen = THEMES.iter().position(|mode| *mode == chosen);
        let desk = self.desk.clone();
        let theme = choice(
            "theme",
            [l.like_the_system(), l.theme_light(), l.theme_dark()],
            chosen.unwrap_or_default(),
            move |nth, _, cx| desk.update(cx, |desk, cx| desk.set_appearance(THEMES[nth], cx)),
            cx,
        );
        FormLine::new(l.theme(), theme)
    }

    /// How large the whole of mia is.
    fn size(&self, l: Language, cx: &App) -> FormLine {
        let size = self.desk.read(cx).zoom();
        let name = |size: Zoom| SharedString::from(l.percent(size.percent()));
        let desk = self.desk.clone();
        let sizes = long_choice(
            "size",
            name(size),
            Zoom::STEPS.map(name).into(),
            Zoom::STEPS.iter().position(|step| *step == size),
            move |nth, _, cx| desk.update(cx, |desk, cx| desk.set_zoom(Zoom::STEPS[nth], cx)),
            cx,
        );
        let keys = |shortcut| {
            let keys = self.desk.read(cx).keys(shortcut);
            keys.first().map(ToString::to_string)
        };
        let line = FormLine::new(l.size_of_mia(), sizes).small();
        match (keys(Shortcut::Larger), keys(Shortcut::Smaller)) {
            (Some(larger), Some(smaller)) => line.hint(l.what_size_applies_to(&larger, &smaller)),
            _ => line,
        }
    }

    fn language(&self, l: Language, cx: &App) -> FormLine {
        let languages: Vec<_> = iter::once(None).chain(Language::all().map(Some)).collect();
        let names = languages.iter();
        let names = names.map(|it| it.map_or(l.like_the_system(), |it| it.language_name()));
        let chosen = self.desk.read(cx).language();
        let chosen = languages.iter().position(|it| *it == chosen);
        let desk = self.desk.clone();
        let language = choice(
            "language",
            names.collect::<Vec<_>>(),
            chosen.unwrap_or_default(),
            move |nth, _, cx| desk.update(cx, |desk, cx| desk.set_language(languages[nth], cx)),
            cx,
        );
        FormLine::new(l.language(), language)
    }

    fn terminal(&self, l: Language, cx: &App) -> FormLine {
        let name = l.terminal_letters();
        let font = self.font.read(cx);
        let size = div()
            .h_flex()
            .gap(pt(6.))
            .child(div().w(pt(60.)).child(text_field(font.input(), name, cx)))
            .child(div().list().text_color(cx.palette().soft).child(l.pixels()));
        FormLine::new(name, size)
            .small()
            .problem(font.problem().map(|problem| l.complaint(problem)))
    }
}

impl Render for Look {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let look = [self.theme(l, cx), self.size(l, cx), self.terminal(l, cx)];
        page(l.look_and_language(), l.look_counts_at_once())
            .left([group(l.how_mia_looks(), form(look, cx))])
            .right([group(l.how_mia_speaks(), form([self.language(l, cx)], cx))])
    }
}
