//! What mia says when it cannot do what the user wants, and what they can do about it.

use std::{
    fmt::Display,
    io::{self, IsTerminal as _},
};

use mia_language::Language;
use notify_rust::{Hint, Notification};

/// Why there is no window. What is quoted is in the words of the system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Complaint {
    /// mia was started where no desktop is.
    NoDesktop,
    /// The desktop does not let mia in.
    ClosedDesktop(String),
    /// There is a desktop, but no way to draw on it.
    NoGraphics(String),
    /// It is said already how it is, or mia cannot say more than the system does.
    Other(String),
}

impl Complaint {
    pub fn other(error: impl Display) -> Self {
        Self::Other(error.to_string())
    }

    /// Tells whoever has started mia. Without a terminal they see it as a message of the desktop,
    /// if that can show one.
    pub fn tell(&self) {
        let l = Language::of_system();
        let words = l.no_window(self);
        eprintln!("mia: {words}");
        if io::stderr().is_terminal() {
            return;
        }
        let _ = Notification::new()
            .appname("mia")
            .summary(l.pick("mia cannot open its window", "mia 打不开窗口"))
            .body(&words)
            .icon("mia")
            .hint(Hint::DesktopEntry("mia".into()))
            .show();
    }
}

impl From<io::Error> for Complaint {
    fn from(error: io::Error) -> Self {
        Self::other(error)
    }
}

impl From<serde_json::Error> for Complaint {
    fn from(error: serde_json::Error) -> Self {
        Self::other(error)
    }
}

pub trait Words {
    fn no_window(self, complaint: &Complaint) -> String;
}

impl Words for Language {
    fn no_window(self, complaint: &Complaint) -> String {
        match (self, complaint) {
            (Self::English, Complaint::NoDesktop) => {
                "There is no desktop here. mia needs one with Wayland or X11.".into()
            }
            (Self::Chinese, Complaint::NoDesktop) => {
                "这里没有桌面。mia 需要 Wayland 或 X11 桌面。".into()
            }
            (Self::English, Complaint::ClosedDesktop(reason)) => {
                format!("The desktop cannot be reached: {reason}")
            }
            (Self::Chinese, Complaint::ClosedDesktop(reason)) => format!("连不上桌面：{reason}"),
            (Self::English, Complaint::NoGraphics(reason)) => format!(
                "mia found no driver to draw with. Install the Vulkan driver of your graphics \
                 card and start mia again. On Debian, Ubuntu and Fedora it is in the package \
                 mesa-vulkan-drivers; NVIDIA's own driver brings it along. ({reason})"
            ),
            (Self::Chinese, Complaint::NoGraphics(reason)) => format!(
                "没有可用的图形驱动。请安装显卡的 Vulkan 驱动，再启动 mia。Debian、Ubuntu 和 \
                 Fedora 上的包名是 mesa-vulkan-drivers，NVIDIA 的官方驱动自带。（{reason}）"
            ),
            (_, Complaint::Other(reason)) => reason.clone(),
        }
    }
}
