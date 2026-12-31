//! The keys that mia answers to, and which of them the user would rather have otherwise.

use gpui_kit::{component::Selectable as _, prelude::*, *};

use super::page::{group, page};
use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, Icon, Language, TextSize as _, button,
    choice, form, icon_button, pt, spoken,
    window::{
        desk::Desk,
        keys::{Chord, Keys, NoChord, Shortcut},
    },
};

pub fn open(desk: &Entity<Desk>, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        cx.observe(desk, |_, _, cx| cx.notify()).detach();
        Page {
            desk: desk.clone(),
            waiting: None,
            problem: None,
        }
    })
    .into()
}

struct Page {
    desk: Entity<Desk>,
    /// The next keys are for this place, and nobody else hears them.
    waiting: Option<(Place, Subscription)>,
    problem: Option<(Place, NoChord)>,
}

/// Where keys can stand: with a shortcut, those that work everywhere or the short ones.
type Place = (Shortcut, Reach);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Reach {
    Short,
    Anywhere,
}

impl Reach {
    fn of(self, keys: &mut Keys) -> &mut Option<Chord> {
        match self {
            Self::Short => &mut keys.short,
            Self::Anywhere => &mut keys.anywhere,
        }
    }
}

impl Page {
    fn wait_for_keys(&mut self, place: Place, cx: &mut Context<Self>) {
        let page = cx.weak_entity();
        let hearing = cx.intercept_keystrokes(move |event, _, cx| {
            cx.stop_propagation();
            page.update(cx, |page, cx| page.hear(&event.keystroke, cx))
                .ok();
        });
        self.problem = None;
        self.waiting = Some((place, hearing));
        cx.notify();
    }

    fn stop_waiting(&mut self, cx: &mut Context<Self>) {
        self.waiting = None;
        cx.notify();
    }

    fn hear(&mut self, pressed: &Keystroke, cx: &mut Context<Self>) {
        let Some((place, _)) = self.waiting.take() else {
            return;
        };
        let has_modifiers = pressed.modifiers.modified();
        match &*pressed.key {
            "escape" if !has_modifiers => {}
            "backspace" | "delete" if !has_modifiers => self.change(place, None, cx),
            _ => {
                let chord = Chord::of(pressed);
                let chosen = self.desk.read(cx).chosen_keys();
                match place.0.may_have(&chord, chosen, cx) {
                    Ok(()) => self.change(place, Some(chord), cx),
                    Err(problem) => self.problem = Some((place, problem)),
                }
            }
        }
        cx.notify();
    }

    fn change(&mut self, (shortcut, reach): Place, chord: Option<Chord>, cx: &mut App) {
        self.desk.update(cx, |desk, cx| {
            let mut keys = desk.keys(shortcut);
            *reach.of(&mut keys) = chord;
            desk.choose_keys(shortcut, keys, cx);
        });
    }

    /// The keys that stand here, or that the page waits for them.
    fn field(&self, place: Place, chord: Option<&Chord>, cx: &mut Context<Self>) -> Div {
        let l = cx.language();
        let is_waiting = matches!(&self.waiting, Some((waiting, _)) if *waiting == place);
        let shown: SharedString = match chord {
            _ if is_waiting => l.press_keys().into(),
            Some(chord) => chord.to_string().into(),
            None => l.no_keys().into(),
        };
        let name = l.shortcut_keys(&shown, l.reach(place.1), l.shortcut(place.0));
        let field = button(ElementId::Name(format!("{place:?}").into()), shown)
            .accessibility_label(name)
            .selected(is_waiting)
            .when(chord.is_none() && !is_waiting, |field| {
                field.text_color(cx.palette().faint)
            })
            .on_click(cx.listener(move |page, _, _, cx| page.wait_for_keys(place, cx)));
        column().child(field).when(is_waiting, |column| {
            column.on_mouse_down_out(cx.listener(|page, _, _, cx| page.stop_waiting(cx)))
        })
    }

    fn line(&self, shortcut: Shortcut, cx: &mut Context<Self>) -> FormLine {
        let l = cx.language();
        let desk = self.desk.read(cx);
        let keys = desk.keys(shortcut);
        let back = desk.chosen_keys().contains_key(&shortcut).then(|| {
            let desk = self.desk.clone();
            let name = l.usual_keys(l.shortcut(shortcut));
            icon_button(ElementId::Name(name.clone().into()), Icon::Undo, name).on_click(
                move |_, _, cx| {
                    desk.update(cx, |desk, cx| {
                        desk.choose_keys(shortcut, shortcut.usual(), cx);
                    });
                },
            )
        });
        let fields = div()
            .flex()
            .flex_wrap()
            .justify_end()
            .gap(pt(8.))
            .children(back)
            .child(self.field((shortcut, Reach::Short), keys.short.as_ref(), cx))
            .child(self.field((shortcut, Reach::Anywhere), keys.anywhere.as_ref(), cx));
        let problem = self.problem.filter(|((of, _), _)| *of == shortcut);
        FormLine::new(l.shortcut(shortcut), fields).problem(problem.map(|(_, it)| l.no_chord(it)))
    }

    /// Whose the short keys are while a program in a terminal has the keyboard.
    fn terminal(&self, cx: &App) -> FormLine {
        let l = cx.language();
        let desk = self.desk.clone();
        let whose = choice(
            "whose",
            [l.short_keys_to_program(), l.short_keys_to_mia()],
            self.desk.read(cx).takes_keys().into(),
            move |nth, _, cx| desk.update(cx, |desk, cx| desk.set_takes_keys(nth == 1, cx)),
            cx,
        );
        FormLine::new(l.short_keys_in_terminal(), whose)
            .small()
            .hint(l.short_keys_which())
    }
}

/// One of the two columns of keys.
fn column() -> Div {
    div().w(pt(150.)).flex_none()
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let names = [Reach::Short, Reach::Anywhere].map(|reach| {
            let name = spoken(l.reach(reach)).label();
            column().child(name.text_color(cx.palette().faint))
        });
        let names = FormLine::new(
            "",
            div()
                .flex()
                .flex_wrap()
                .justify_end()
                .gap(pt(8.))
                .children(names),
        );
        let lines = Shortcut::ALL.map(|shortcut| self.line(shortcut, cx));
        let fixed = [
            ("Ctrl 1", l.fixed_keys_inbox()),
            (l.fixed_keys_of_bots(), l.fixed_keys_bots()),
            (l.fixed_keys_of_answers(), l.fixed_keys_answers()),
            ("Alt ← → ↑ ↓", l.fixed_keys_to_pane()),
            ("Alt Shift ← → ↑ ↓", l.fixed_keys_push_pane()),
            ("Enter", l.fixed_keys_send()),
            ("Ctrl Enter", l.fixed_keys_say_now()),
            ("Escape", l.fixed_keys_stop()),
        ];
        let fixed = fixed.map(|(keys, what)| {
            FormLine::new(what, spoken(keys).list().text_color(cx.palette().soft)).small()
        });
        let lines = form([names].into_iter().chain(lines), cx);
        page(l.shortcuts(), l.shortcuts_how())
            .left([group(l.keys_of_mia(), lines)])
            .right([
                group(l.in_terminals(), form([self.terminal(cx)], cx)),
                group(l.fixed_keys(), form(fixed, cx)),
            ])
    }
}

impl Language {
    pub(super) fn shortcut(self, shortcut: Shortcut) -> &'static str {
        match shortcut {
            Shortcut::Search => self.shortcut_search(),
            Shortcut::Find => self.shortcut_find(),
            Shortcut::NewSession => self.new_session(),
            Shortcut::NextForYou => self.shortcut_next_for_you(),
            Shortcut::PaneBefore => self.shortcut_pane_before(),
            Shortcut::PaneLongAgo => self.shortcut_pane_long_ago(),
            Shortcut::ClosePane => self.close_pane(),
            Shortcut::DivideRight => self.shortcut_divide_right(),
            Shortcut::DivideDown => self.shortcut_divide_down(),
            Shortcut::FillArea => self.let_pane_fill_the_area(),
            Shortcut::SideColumn => self.side_column(),
            Shortcut::SidePanel => self.shortcut_side_panel(),
            Shortcut::NextPart => self.shortcut_next_part(),
            Shortcut::PreviousPart => self.shortcut_previous_part(),
            Shortcut::NextChange => self.shortcut_next_change(),
            Shortcut::PreviousChange => self.shortcut_previous_change(),
            Shortcut::Larger => self.shortcut_larger(),
            Shortcut::Smaller => self.shortcut_smaller(),
            Shortcut::UsualSize => self.shortcut_usual_size(),
            Shortcut::Settings => self.settings(),
            Shortcut::Quit => self.quit_mia(),
        }
    }

    fn reach(self, reach: Reach) -> &'static str {
        match reach {
            Reach::Short => self.short_keys(),
            Reach::Anywhere => self.keys_in_terminal(),
        }
    }

    fn no_chord(self, problem: NoChord) -> SharedString {
        match problem {
            NoChord::NeedsModifier => self.keys_write().into(),
            NoChord::Place => self.keys_lead_to_bot().into(),
            NoChord::InUse => self.keys_in_use().into(),
            NoChord::Taken(other) => self.keys_taken(self.shortcut(other)).into(),
        }
    }
}
