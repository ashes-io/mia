//! Whether mia's service starts when the user logs in to their desktop.

use std::{
    fs,
    io::{self, ErrorKind::NotFound},
    path::{Path, PathBuf},
};

/// How a desktop switches a program off without taking its file away.
const OFF: [&str; 2] = ["Hidden=true", "X-GNOME-Autostart-enabled=false"];

/// The file by which the desktop knows what to start. Its own settings may change it, too.
pub struct Login(PathBuf);

impl Login {
    pub fn of_the_user() -> io::Result<Self> {
        let settings = dirs::config_dir().ok_or(NotFound)?;
        Ok(Self(settings.join("autostart/mia.desktop")))
    }

    pub fn starts_mia(&self) -> bool {
        let words = fs::read_to_string(&self.0);
        words.is_ok_and(|words| !words.lines().any(|line| OFF.contains(&line.trim())))
    }

    /// `program` is mia itself.
    pub fn start(&self, program: &Path) -> io::Result<()> {
        // The others mean something else there.
        let is_plain = |path: &&str| !path.contains(['"', '`', '$', '\\', '%', '\n']);
        let program = program.to_str().filter(is_plain);
        let program = program.ok_or(io::ErrorKind::InvalidFilename)?;
        if let Some(folder) = self.0.parent() {
            fs::create_dir_all(folder)?;
        }
        let words = format!(
            "[Desktop Entry]\n\
             Type=Application\n\
             Name=mia\n\
             Icon=mia\n\
             Exec=\"{program}\" service\n\
             NoDisplay=true\n"
        );
        fs::write(&self.0, words)
    }

    pub fn do_not_start(&self) -> io::Result<()> {
        match fs::remove_file(&self.0) {
            Err(error) if error.kind() != NotFound => Err(error),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_user_decides_here_or_in_the_settings_of_the_desktop() {
        let home = tempfile::tempdir().unwrap();
        let login = Login(home.path().join("autostart/mia.desktop"));
        assert!(!login.starts_mia());
        login.do_not_start().unwrap();
        login.start(Path::new("/home/you/my programs/mia")).unwrap();
        assert!(login.starts_mia());
        let words = fs::read_to_string(&login.0).unwrap();
        assert!(words.contains("\nExec=\"/home/you/my programs/mia\" service\n"));

        fs::write(&login.0, words + "Hidden=true\n").unwrap();
        assert!(!login.starts_mia());
        login.start(Path::new("/usr/bin/mia")).unwrap();
        assert!(login.starts_mia());
        login.do_not_start().unwrap();
        assert!(!login.starts_mia());
        assert!(login.start(Path::new("/100% mine/mia")).is_err());
    }
}
