//! mia's icons, by what they mean: thin as a rule, filled for what is selected or switched on
//! and on a filled button. They are drawn for 16 points and only scaled with the whole of mia.

use gpui_kit::{
    component::{Icon as Drawing, set_icon_resolver},
    *,
};

use crate::pt;

macro_rules! icons {
    ($($(#[$doc:meta])* $meaning:ident => $file:literal,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Icon {
            $($(#[$doc])* $meaning,)*
        }

        impl Icon {
            pub const ALL: &[Self] = &[$(Self::$meaning,)*];

            /// Its two drawings, thin and filled, each with its path.
            fn drawings(self) -> [(&'static str, &'static [u8]); 2] {
                match self {
                    $(Self::$meaning => [
                        icons!(@ $file, "_16_regular.svg"),
                        icons!(@ $file, "_16_filled.svg"),
                    ],)*
                }
            }
        }
    };
    (@ $file:literal, $kind:literal) => {
        (
            concat!("icons/", $file, $kind),
            include_bytes!(concat!("../assets/icons/", $file, $kind)),
        )
    };
}

icons! {
    // What can be done.
    Add => "add",
    Back => "chevron_left",
    Close => "dismiss",
    Copy => "copy",
    /// Something opens below, or is open.
    Down => "chevron_down",
    Edit => "edit",
    /// Picks one of several without saying which.
    Chance => "arrow_shuffle",
    /// Lets a pane fill the stage.
    Enlarge => "arrow_maximize",
    /// Something leads on, or is folded.
    Forward => "chevron_right",
    More => "more_horizontal",
    /// Shows something outside mia.
    Open => "open",
    Pause => "pause",
    Play => "play",
    /// Ends mia.
    Quit => "power",
    Quote => "text_quote",
    Reload => "arrow_clockwise",
    Remove => "delete",
    Search => "search",
    Send => "arrow_up",
    /// Lets a pane go back to its place.
    Shrink => "arrow_minimize",
    Stop => "stop",
    /// Takes back what was done.
    Undo => "arrow_undo",
    Up => "chevron_up",

    // Where one can go.
    Automations => "clock",
    Browser => "globe",
    Changes => "branch_compare",
    Home => "home",
    Inbox => "mail_inbox",
    Item => "number_symbol",
    Messages => "chat_multiple",
    NewSession => "chat_add",
    News => "alert",
    Overview => "grid",
    People => "people",
    Profile => "contact_card",
    Projects => "folder",
    Settings => "settings",

    // The window and its panes.
    FourPanes => "grid",
    Maximize => "maximize",
    Minimize => "subtract",
    OnePane => "square",
    Restore => "square_multiple",
    SideColumn => "panel_left",
    SidePane => "panel_right",
    SplitDown => "split_horizontal",
    SplitRight => "split_vertical",
    ThreePanes => "layout_column_two_split_right",
    TwoPanes => "layout_column_two",

    // What agents work with and on.
    Agent => "bot",
    Attach => "attach",
    Branch => "branch",
    Chat => "chat",
    Edited => "document_edit",
    Image => "image",
    Limits => "gauge",
    Mail => "mail",
    Model => "sparkle",
    Permission => "shield_checkmark",
    Plan => "task_list_square_ltr",
    Provider => "plug_connected",
    Question => "question_circle",
    Read => "document_text",
    Terminal => "window_console",
    Thought => "brain",
    Tool => "wrench",

    // Who does what in a mission.
    Team => "people_team",
    Lead => "flag",
    Explore => "compass_northwest",
    Build => "wrench",
    Review => "eye",
    Challenge => "bug",
    Audit => "clipboard_checkmark",

    // How something stands.
    Done => "checkmark",
    /// Leads to where something belongs.
    Arrow => "arrow_right",
    Info => "info",
    Problem => "error_circle",
    Waiting => "clock",
    Warning => "warning",

    // What can be set.
    Appearance => "dark_theme",
    Color => "color",
    Keyboard => "keyboard",
    Language => "local_language",
    Writing => "pen",
}

impl Icon {
    pub fn regular(self) -> Drawing {
        drawing(self.drawings()[0].0)
    }

    /// The same, filled: for what is switched on, on filled buttons and for kinds of work.
    pub fn filled(self) -> Drawing {
        drawing(self.drawings()[1].0)
    }

    /// Filled where the switch it stands for is `on`.
    pub fn when_on(self, on: bool) -> Drawing {
        if on { self.filled() } else { self.regular() }
    }
}

impl From<Icon> for Drawing {
    fn from(icon: Icon) -> Self {
        icon.regular()
    }
}

fn drawing(path: &'static str) -> Drawing {
    Drawing::default().path(path).size(pt(16.))
}

/// The bundled drawing at a path.
pub(crate) fn load(path: &str) -> Option<&'static [u8]> {
    let mut drawings = Icon::ALL.iter().flat_map(|icon| icon.drawings());
    drawings.find(|(name, _)| *name == path).map(|(_, svg)| svg)
}

/// Lets the component library draw these icons inside its own controls too.
pub(crate) fn init(cx: &mut App) {
    set_icon_resolver(cx, |path, _| {
        in_place_of(path).map(|icon| icon.drawings()[0].0.into())
    });
}

fn in_place_of(path: &str) -> Option<Icon> {
    Some(match path.strip_prefix("icons/")?.strip_suffix(".svg")? {
        "check" => Icon::Done,
        "chevron-down" | "chevrons-up-down" => Icon::Down,
        "chevron-left" => Icon::Back,
        "chevron-right" => Icon::Forward,
        "chevron-up" => Icon::Up,
        "circle-x" | "close" | "window-close" => Icon::Close,
        "copy" => Icon::Copy,
        "ellipsis" => Icon::More,
        "external-link" => Icon::Open,
        "info" => Icon::Info,
        "minus" | "window-minimize" => Icon::Minimize,
        "plus" => Icon::Add,
        "search" => Icon::Search,
        "triangle-alert" => Icon::Warning,
        "window-maximize" => Icon::Maximize,
        "window-restore" => Icon::Restore,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::Icon;

    #[test]
    fn every_icon_is_drawn_for_its_size() {
        for (path, svg) in Icon::ALL.iter().flat_map(|icon| icon.drawings()) {
            let svg = str::from_utf8(svg).unwrap();
            assert!(svg.contains(r#"viewBox="0 0 16 16""#), "{path}");
        }
    }
}
