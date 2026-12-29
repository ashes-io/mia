//! Where the user is.

use std::{collections::BTreeMap, env, process::Command};

use serde::{Deserialize, Serialize};

/// The variables that say where a window opens and let it come to the front there. The service
/// takes them from whoever calls it, because it may outlive the desktop on which it was started.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Desktop(BTreeMap<String, Option<String>>);

const DISPLAYS: [&str; 2] = ["WAYLAND_DISPLAY", "DISPLAY"];

/// They are meant for one window and no program that this one starts.
const ACTIVATION_TOKEN: &str = "XDG_ACTIVATION_TOKEN";
const STARTUP_ID: &str = "DESKTOP_STARTUP_ID";

const OTHERS: [&str; 4] = [
    "XAUTHORITY",
    "XDG_SESSION_TYPE",
    "XDG_CURRENT_DESKTOP",
    "DBUS_SESSION_BUS_ADDRESS",
];

impl Desktop {
    /// The one that this program was started on.
    pub fn here() -> Self {
        let names = DISPLAYS.iter().chain(&OTHERS);
        let names = names.chain([&ACTIVATION_TOKEN, &STARTUP_ID]);
        Self(
            names
                .map(|name| ((*name).into(), env::var(name).ok()))
                .collect(),
        )
    }

    /// Whether a window can open there.
    #[cfg(unix)]
    pub fn has_display(&self) -> bool {
        DISPLAYS.iter().any(|name| self.text(name).is_some())
    }

    #[cfg(windows)]
    pub fn has_display(&self) -> bool {
        true
    }

    /// Lets a window come to the front on Wayland.
    pub fn activation_token(&self) -> Option<&str> {
        self.text(ACTIVATION_TOKEN)
    }

    /// Lets a window come to the front on X11.
    pub fn startup_id(&self) -> Option<&str> {
        self.text(STARTUP_ID)
    }

    /// The same place, with the token that the user's next press there has given.
    pub fn with_token(mut self, token: Option<String>) -> Self {
        self.0.insert(STARTUP_ID.into(), None);
        self.0.insert(ACTIVATION_TOKEN.into(), token);
        self
    }

    /// Has a program start there.
    pub fn place(&self, program: &mut Command) {
        for (name, value) in &self.0 {
            match value {
                Some(value) => program.env(name, value),
                None => program.env_remove(name),
            };
        }
    }

    fn text(&self, name: &str) -> Option<&str> {
        let value = self.0.get(name)?.as_deref()?;
        (!value.is_empty()).then_some(value)
    }
}

/// Keeps what is meant for one window from `program` and all that it starts.
pub fn forget_tokens(program: &mut Command) {
    program.env_remove(ACTIVATION_TOKEN).env_remove(STARTUP_ID);
}
