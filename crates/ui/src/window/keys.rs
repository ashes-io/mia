//! The keys that mia answers to wherever the user is in its window. What there is and how it is
//! usually called stands here once: for the window, for texts that name keys, and for the
//! settings, where the user can choose other ones.

use std::{collections::BTreeMap, fmt, rc::Rc, slice, str::FromStr};

use gpui_kit::{
    Action, App, InvalidKeystrokeError, KeyBinding, KeyBindingContextPredicate, Keystroke,
    NoAction, OperatingSystem,
};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};

use super::{
    ClosePane, DivideDown, DivideRight, FillArea, GiveAnswer, GoTo, Larger, NewSession, NextChange,
    NextForYou, NextPart, OpenSettings, PaneBefore, PaneLongAgo, PreviousChange, PreviousPart,
    PushPane, Quit, Search, Smaller, ToPane, ToggleColumn, ToggleSide, UsualSize, panes::Edge,
};
use crate::terminal::FindText;

/// Where mia's keys work.
pub const KEYS: &str = "MainWindow";
/// The same, if mia takes even those that a program in a terminal may want for itself.
pub const ALL_KEYS: &str = "MainWindow takes_keys";
/// Where those work that belong to the program in a terminal, or to a page.
const KEYS_OUTSIDE_TERMINALS: &str = "MainWindow && !Terminal && !Page";
/// Where those work that belong to the program unless the user wants otherwise.
const SHORT_KEYS: &str = "MainWindow && !Page && (!Terminal || takes_keys)";
/// Where those work that stand in for keys which belong to it.
const KEYS_INSIDE: &str = "MainWindow > (Terminal || Page)";
/// Where a text field would take them.
const KEYS_IN_FIELDS: &str = "MainWindow > Input";

/// Keys for the inbox and the first projects. They stay as they are, because their number says where
/// they lead.
const PLACES: [&str; 9] = [
    "ctrl-1", "ctrl-2", "ctrl-3", "ctrl-4", "ctrl-5", "ctrl-6", "ctrl-7", "ctrl-8", "ctrl-9",
];

/// The keys for one of the numbered places (`Ctrl 1` for what waits, `Ctrl 2..9` for the bots).
pub fn place_chord(nth: usize) -> Option<Chord> {
    PLACES.get(nth)?.parse().ok()
}

/// Keys for the answers that a question offers. They stay as they are, because the answers carry
/// their numbers.
const ANSWERS: [&str; 9] = [
    "alt-1", "alt-2", "alt-3", "alt-4", "alt-5", "alt-6", "alt-7", "alt-8", "alt-9",
];

/// Keys that go to the pane on this side, and keys that move the active pane there. Terminals and
/// pages want them for themselves, so there each has a longer form. They stay as they are, because
/// the arrow says where they lead.
const TO_PANES: [(Edge, [&str; 2], [&str; 2]); 4] = [
    (
        Edge::Left,
        ["alt-left", "ctrl-shift-left"],
        ["alt-shift-left", "ctrl-alt-shift-left"],
    ),
    (
        Edge::Right,
        ["alt-right", "ctrl-shift-right"],
        ["alt-shift-right", "ctrl-alt-shift-right"],
    ),
    (
        Edge::Top,
        ["alt-up", "ctrl-shift-up"],
        ["alt-shift-up", "ctrl-alt-shift-up"],
    ),
    (
        Edge::Bottom,
        ["alt-down", "ctrl-shift-down"],
        ["alt-shift-down", "ctrl-alt-shift-down"],
    ),
];

/// Something that has keys of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Shortcut {
    Search,
    Find,
    NewSession,
    NextForYou,
    PaneBefore,
    PaneLongAgo,
    ClosePane,
    DivideRight,
    DivideDown,
    FillArea,
    SideColumn,
    SidePanel,
    NextPart,
    PreviousPart,
    NextChange,
    PreviousChange,
    Larger,
    Smaller,
    UsualSize,
    Settings,
    Quit,
}

/// What the user can press for a [`Shortcut`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Keys {
    /// In a page, these belong to it, and in a terminal to its program, unless the user wants
    /// otherwise.
    pub short: Option<Chord>,
    /// These work in a terminal and in a page, too.
    pub anywhere: Option<Chord>,
}

impl Keys {
    /// Those to name where one is enough.
    pub fn first(&self) -> Option<&Chord> {
        self.short.as_ref().or(self.anywhere.as_ref())
    }
}

/// The shortcuts for which the user has chosen other keys.
pub type Chosen = BTreeMap<Shortcut, Keys>;

/// Keys that are pressed together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chord(Keystroke);

/// Why keys cannot be used for a shortcut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoChord {
    /// They would write something.
    NeedsModifier,
    /// They lead to the inbox or to a bot.
    Place,
    /// They do something in texts, lists, pages or terminals.
    InUse,
    Taken(Shortcut),
}

impl Shortcut {
    pub const ALL: [Self; 21] = [
        Self::Search,
        Self::Find,
        Self::NewSession,
        Self::NextForYou,
        Self::PaneBefore,
        Self::PaneLongAgo,
        Self::ClosePane,
        Self::DivideRight,
        Self::DivideDown,
        Self::FillArea,
        Self::SideColumn,
        Self::SidePanel,
        Self::NextPart,
        Self::PreviousPart,
        Self::NextChange,
        Self::PreviousChange,
        Self::Larger,
        Self::Smaller,
        Self::UsualSize,
        Self::Settings,
        Self::Quit,
    ];

    /// The keys it has until the user chooses others.
    pub fn usual(self) -> Keys {
        let (short, anywhere) = match self {
            Self::Search => (Some("ctrl-k"), Some("ctrl-shift-k")),
            Self::Find => (Some("ctrl-f"), Some("ctrl-shift-f")),
            Self::NewSession => (Some("ctrl-n"), Some("ctrl-shift-n")),
            Self::NextForYou => (Some("ctrl-j"), Some("ctrl-shift-j")),
            Self::PaneBefore => (None, Some("ctrl-tab")),
            Self::PaneLongAgo => (None, Some("ctrl-shift-tab")),
            Self::ClosePane => (None, Some("ctrl-shift-w")),
            // The second is the first with Shift, as it arrives.
            Self::DivideRight => (Some("ctrl-\\"), Some("ctrl-|")),
            Self::DivideDown => (Some("ctrl-|"), None),
            Self::FillArea => (None, Some("ctrl-shift-enter")),
            Self::SideColumn => (Some("ctrl-b"), Some("ctrl-shift-e")),
            Self::SidePanel => (None, Some("ctrl-shift-b")),
            Self::NextPart => (Some("f6"), Some("ctrl-f6")),
            Self::PreviousPart => (Some("shift-f6"), None),
            Self::NextChange => (Some("f7"), None),
            Self::PreviousChange => (Some("shift-f7"), None),
            // The same key on most keyboards, with Shift and without.
            Self::Larger => (Some("ctrl-+"), Some("ctrl-=")),
            Self::Smaller => (None, Some("ctrl--")),
            Self::UsualSize => (None, Some("ctrl-0")),
            Self::Settings => (Some("ctrl-,"), None),
            Self::Quit => (Some("ctrl-q"), Some("ctrl-shift-q")),
        };
        let chord = |keys: &str| keys.parse().expect("the usual keys can be read");
        Keys {
            short: short.map(chord),
            anywhere: anywhere.map(chord),
        }
    }

    /// The usual ones, unless the user has chosen others for it, or these for something else.
    pub fn keys(self, chosen: &Chosen) -> Keys {
        if let Some(keys) = chosen.get(&self) {
            return keys.clone();
        }
        let is_free = |chord: &Chord| {
            let mut taken = chosen
                .values()
                .flat_map(|it| it.short.iter().chain(&it.anywhere));
            !taken.any(|it| it == chord)
        };
        let Keys { short, anywhere } = self.usual();
        Keys {
            short: short.filter(is_free),
            anywhere: anywhere.filter(is_free),
        }
    }

    /// Whether these keys can be its keys.
    pub fn may_have(self, chord: &Chord, chosen: &Chosen, cx: &App) -> Result<(), NoChord> {
        if !chord.has_modifier() {
            return Err(NoChord::NeedsModifier);
        }
        if PLACES.iter().any(|keys| chord.is(keys)) {
            return Err(NoChord::Place);
        }
        for other in Self::ALL.into_iter().filter(|other| *other != self) {
            let Keys { short, anywhere } = other.keys(chosen);
            if short.iter().chain(&anywhere).any(|it| it == chord) {
                return Err(NoChord::Taken(other));
            }
        }
        // What else is bound belongs to the controls.
        let bound = cx.key_bindings();
        let is_of_a_control = |binding: &KeyBinding| {
            let action = binding.action();
            let is_ours =
                action.partial_eq(&NoAction) || Self::ALL.iter().any(|it| it.does(action));
            !is_ours && binding.match_keystrokes(slice::from_ref(&chord.0)) == Some(false)
        };
        match bound.borrow().bindings().any(is_of_a_control) {
            true => Err(NoChord::InUse),
            false => Ok(()),
        }
    }

    fn does(self, action: &dyn Action) -> bool {
        self.action().partial_eq(action)
    }

    fn action(self) -> Box<dyn Action> {
        match self {
            Self::Search => Box::new(Search),
            Self::Find => Box::new(FindText),
            Self::NewSession => Box::new(NewSession),
            Self::NextForYou => Box::new(NextForYou),
            Self::PaneBefore => Box::new(PaneBefore),
            Self::PaneLongAgo => Box::new(PaneLongAgo),
            Self::ClosePane => Box::new(ClosePane),
            Self::DivideRight => Box::new(DivideRight),
            Self::DivideDown => Box::new(DivideDown),
            Self::FillArea => Box::new(FillArea),
            Self::SideColumn => Box::new(ToggleColumn),
            Self::SidePanel => Box::new(ToggleSide),
            Self::NextPart => Box::new(NextPart),
            Self::PreviousPart => Box::new(PreviousPart),
            Self::NextChange => Box::new(NextChange),
            Self::PreviousChange => Box::new(PreviousChange),
            Self::Larger => Box::new(Larger),
            Self::Smaller => Box::new(Smaller),
            Self::UsualSize => Box::new(UsualSize),
            Self::Settings => Box::new(OpenSettings),
            Self::Quit => Box::new(Quit),
        }
    }

    /// Has these keys do something, each where it works.
    fn bind(self, keys: &Keys, action: &dyn Action, cx: &mut App) {
        let (short, anywhere): (&[_], &[_]) = match self {
            // A terminal looks for it in its own text.
            Self::Find => (
                &[KEYS_OUTSIDE_TERMINALS],
                &[KEYS_OUTSIDE_TERMINALS, "Terminal"],
            ),
            // What divides downwards elsewhere divides to the right in there.
            Self::DivideRight => (&[SHORT_KEYS], &[KEYS_INSIDE]),
            Self::DivideDown => (&[KEYS_OUTSIDE_TERMINALS], &[KEYS]),
            _ => (&[SHORT_KEYS], &[KEYS]),
        };
        for (chord, places) in [(&keys.short, short), (&keys.anywhere, anywhere)] {
            let Some(chord) = chord else { continue };
            let bindings = places.iter().map(|place| chord.binding(action, place, cx));
            let bindings: Vec<_> = bindings.collect();
            cx.bind_keys(bindings);
        }
    }
}

/// Binds the usual keys.
pub fn init(cx: &mut App) {
    for shortcut in Shortcut::ALL {
        shortcut.bind(&shortcut.usual(), &*shortcut.action(), cx);
    }
    let to_place = |(nth, keys)| KeyBinding::new(keys, GoTo(nth), Some(SHORT_KEYS));
    cx.bind_keys(PLACES.into_iter().enumerate().map(to_place));
    let to_answer =
        |(keys, nth)| KeyBinding::new(keys, GiveAnswer(nth), Some(KEYS_OUTSIDE_TERMINALS));
    cx.bind_keys(ANSWERS.into_iter().zip(1..).map(to_answer));
    for (edge, [go, go_inside], [push, push_inside]) in TO_PANES {
        cx.bind_keys([
            KeyBinding::new(go, ToPane(edge), Some(KEYS_OUTSIDE_TERMINALS)),
            KeyBinding::new(go_inside, ToPane(edge), Some(KEYS_INSIDE)),
            KeyBinding::new(push, PushPane(edge), Some(KEYS_OUTSIDE_TERMINALS)),
            KeyBinding::new(push, PushPane(edge), Some(KEYS_IN_FIELDS)),
            KeyBinding::new(push_inside, PushPane(edge), Some(KEYS_INSIDE)),
        ]);
    }
}

/// Lets the keys that the user has chosen now take the place of those that were in use before.
pub fn change(before: &Chosen, now: &Chosen, cx: &mut App) {
    let is_changed = |it: &Shortcut| it.keys(before) != it.keys(now);
    let changed: Vec<_> = Shortcut::ALL.into_iter().filter(is_changed).collect();
    // The last word counts, so nothing is taken from a shortcut that has just got it.
    for shortcut in &changed {
        shortcut.bind(&shortcut.keys(before), &NoAction, cx);
    }
    for shortcut in changed {
        shortcut.bind(&shortcut.keys(now), &*shortcut.action(), cx);
    }
}

impl Chord {
    pub fn of(pressed: &Keystroke) -> Self {
        Self(Keystroke {
            key_char: None,
            ..pressed.clone()
        })
    }

    fn is(&self, keys: &str) -> bool {
        keys.parse().is_ok_and(|keys: Self| keys == *self)
    }

    /// Whether they never write anything.
    fn has_modifier(&self) -> bool {
        let Keystroke { modifiers, key, .. } = &self.0;
        let number = key.strip_prefix('f').map(str::parse::<u8>);
        modifiers.control || modifiers.alt || modifiers.platform || matches!(number, Some(Ok(_)))
    }

    fn binding(&self, action: &dyn Action, place: &str, cx: &App) -> KeyBinding {
        let place = KeyBindingContextPredicate::parse(place).expect("mia's own places make sense");
        let action = action.boxed_clone();
        KeyBinding::load(&self.text(), action, Some(Rc::new(place)), false, None, cx)
            .expect("a chord can be read")
    }

    /// The way they are kept, whatever the system calls its keys.
    fn text(&self) -> String {
        self.0.unparse(OperatingSystem::Linux)
    }
}

impl FromStr for Chord {
    type Err = InvalidKeystrokeError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Keystroke::parse_with_os(text, OperatingSystem::Linux).map(|keys| Self::of(&keys))
    }
}

/// As they stand on the keyboard.
impl fmt::Display for Chord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Keystroke { modifiers, key, .. } = &self.0;
        for (is_held, name) in [
            (modifiers.control, "Ctrl"),
            (modifiers.alt, "Alt"),
            (modifiers.shift, "Shift"),
            (modifiers.platform, "Super"),
        ] {
            if is_held {
                write!(f, "{name} ")?;
            }
        }
        match &**key {
            "left" => f.write_str("←"),
            "right" => f.write_str("→"),
            "up" => f.write_str("↑"),
            "down" => f.write_str("↓"),
            "pageup" => f.write_str("Page Up"),
            "pagedown" => f.write_str("Page Down"),
            key => {
                let mut letters = key.chars();
                let first = letters.next().into_iter().flat_map(char::to_uppercase);
                write!(f, "{}{}", first.collect::<String>(), letters.as_str())
            }
        }
    }
}

impl Serialize for Chord {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.text())
    }
}

impl<'de> Deserialize<'de> for Chord {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse().map_err(D::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui_kit::{
        AppContext as _, Context, FocusHandle, InteractiveElement as _, IntoElement,
        ParentElement as _, Render, TestAppContext, Window, div, test::TestWindowExt as _,
    };

    use super::*;

    /// A window with nothing but a place for a program in it.
    struct Shell {
        keys: &'static str,
        terminal: FocusHandle,
        heard: Rc<RefCell<Vec<String>>>,
    }

    impl Render for Shell {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let (window, program) = (self.heard.clone(), self.heard.clone());
            let (next, pane, column) = (self.heard.clone(), self.heard.clone(), self.heard.clone());
            div()
                .key_context(self.keys)
                .on_action(move |_: &Search, _, _| window.borrow_mut().push("search".into()))
                .on_action(move |_: &NextPart, _, _| next.borrow_mut().push("next part".into()))
                .on_action(move |_: &ToPane, _, _| pane.borrow_mut().push("to pane".into()))
                .on_action(move |_: &ToggleColumn, _, _| column.borrow_mut().push("column".into()))
                .child(
                    div()
                        .key_context("Terminal")
                        .track_focus(&self.terminal)
                        .on_key_down(move |event, _, _| {
                            program.borrow_mut().push(event.keystroke.key.clone())
                        }),
                )
        }
    }

    /// Presses keys while a program in a terminal has the keyboard, and tells who heard them.
    fn press(place: &'static str, chosen: &[Chosen], cx: &mut TestAppContext) -> Vec<String> {
        cx.update(crate::init);
        let mut before = Chosen::default();
        for chosen in chosen {
            cx.update(|cx| change(&before, chosen, cx));
            before = chosen.clone();
        }
        let heard = Rc::<RefCell<Vec<String>>>::default();
        let window = cx.add_window(|window, cx| {
            let terminal = cx.focus_handle();
            window.focus(&terminal, cx);
            Shell {
                keys: place,
                terminal,
                heard: heard.clone(),
            }
        });
        for key in [
            "ctrl-k",
            "ctrl-f",
            "f6",
            "escape",
            "ctrl-shift-k",
            "ctrl-f6",
            "alt-left",
            "ctrl-shift-left",
            "ctrl-b",
            "ctrl-shift-e",
        ] {
            cx.update_window(window.into(), |_, window, cx| {
                window.render_frame(cx);
                window.press(key, cx);
            })
            .unwrap();
        }
        heard.take()
    }

    fn chosen(keys: impl IntoIterator<Item = (Shortcut, &'static str, &'static str)>) -> Chosen {
        let chord = |keys: &str| (!keys.is_empty()).then(|| keys.parse().unwrap());
        let keys = keys.into_iter().map(|(shortcut, short, anywhere)| {
            let keys = Keys {
                short: chord(short),
                anywhere: chord(anywhere),
            };
            (shortcut, keys)
        });
        keys.collect()
    }

    #[gpui_kit::test]
    async fn a_program_in_a_terminal_gets_all_keys_but_those_with_a_way_around(
        cx: &mut TestAppContext,
    ) {
        let heard = press(KEYS, &[], cx);
        let program = ["k", "f", "f6", "escape"];
        let mia = ["search", "next part", "left", "to pane", "b", "column"];
        assert_eq!(heard, [program.as_slice(), mia.as_slice()].concat());
    }

    #[gpui_kit::test]
    async fn the_user_can_have_the_short_keys_work_in_a_terminal(cx: &mut TestAppContext) {
        let heard = press(ALL_KEYS, &[], cx);
        let short = ["search", "f", "next part", "escape"];
        let others = ["search", "next part", "left", "to pane", "column", "column"];
        let expected = [short.as_slice(), others.as_slice()].concat();
        assert_eq!(heard, expected);
    }

    #[gpui_kit::test]
    async fn chosen_keys_take_the_place_of_the_usual_ones(cx: &mut TestAppContext) {
        // The two exchange their keys.
        let exchanged = chosen([
            (Shortcut::Search, "f6", "ctrl-f6"),
            (Shortcut::NextPart, "ctrl-k", ""),
        ]);
        let heard = press(ALL_KEYS, slice::from_ref(&exchanged), cx);
        let expected = ["next part", "f", "search", "escape", "k", "search"];
        assert_eq!(heard[..6], expected);
    }

    #[gpui_kit::test]
    async fn the_usual_keys_come_back(cx: &mut TestAppContext) {
        let other = chosen([(Shortcut::Search, "ctrl-j", "")]);
        let heard = press(ALL_KEYS, &[other, Chosen::default()], cx);
        assert_eq!(heard[0], "search");
        assert_eq!(heard[4], "search");
    }

    #[test]
    fn usual_keys_give_way_to_what_the_user_has_chosen_for_something_else() {
        let mine = chosen([(Shortcut::Search, "ctrl-j", "")]);
        let next = Shortcut::NextForYou.keys(&mine);
        assert_eq!(next.short, None);
        assert_eq!(next.anywhere, Shortcut::NextForYou.usual().anywhere);
    }

    #[gpui_kit::test]
    async fn keys_that_have_a_meaning_are_not_given_another(cx: &mut TestAppContext) {
        cx.update(crate::init);
        let mine = chosen([(Shortcut::Search, "ctrl-j", "ctrl-shift-k")]);
        let may_quit_with = |keys: &str, cx: &App| {
            let keys = keys.parse().unwrap();
            Shortcut::Quit.may_have(&keys, &mine, cx)
        };
        cx.update(|cx| {
            for (keys, expected) in [
                ("j", Err(NoChord::NeedsModifier)),
                ("shift-j", Err(NoChord::NeedsModifier)),
                ("ctrl-3", Err(NoChord::Place)),
                ("ctrl-j", Err(NoChord::Taken(Shortcut::Search))),
                ("ctrl-shift-b", Err(NoChord::Taken(Shortcut::SidePanel))),
                ("ctrl-c", Err(NoChord::InUse)),
                ("shift-pageup", Err(NoChord::NeedsModifier)),
                // Nobody has it any more.
                ("ctrl-k", Ok(())),
                ("ctrl-q", Ok(())),
                ("alt-f4", Ok(())),
                ("f9", Ok(())),
            ] {
                assert_eq!(may_quit_with(keys, cx), expected, "{keys}");
            }
        });
    }

    #[test]
    fn keys_are_shown_as_they_stand_on_the_keyboard() {
        for (keys, shown) in [
            ("ctrl-shift-k", "Ctrl Shift K"),
            ("ctrl-,", "Ctrl ,"),
            ("ctrl--", "Ctrl -"),
            ("ctrl-+", "Ctrl +"),
            ("f6", "F6"),
            ("alt-left", "Alt ←"),
            ("super-pageup", "Super Page Up"),
        ] {
            let chord: Chord = keys.parse().unwrap();
            assert_eq!(chord.to_string(), shown);
            let kept = serde_json::to_value(&chord).unwrap();
            assert_eq!(serde_json::from_value::<Chord>(kept).unwrap(), chord);
        }
    }
}
