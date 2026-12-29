//! Whether mia's service starts when the user logs in to their desktop.

use std::{
    fs,
    io::{self, ErrorKind::NotFound},
    path::{Path, PathBuf},
};

/// How a desktop switches a program off without taking its file away.
#[cfg(unix)]
const OFF: [&str; 2] = ["Hidden=true", "X-GNOME-Autostart-enabled=false"];

/// The file by which the desktop knows what to start. Its own settings may change it, too.
pub struct Login(PathBuf);

impl Login {
    #[cfg(unix)]
    pub fn of_the_user() -> io::Result<Self> {
        let settings = dirs::config_dir().ok_or(NotFound)?;
        Ok(Self(settings.join("autostart/mia.desktop")))
    }

    #[cfg(windows)]
    pub fn of_the_user() -> io::Result<Self> {
        let appdata = dirs::config_dir()
            .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
            .ok_or(NotFound)?;
        Ok(Self(appdata.join(
            r"Microsoft\Windows\Start Menu\Programs\Startup\Mia.cmd",
        )))
    }

    #[cfg(unix)]
    pub fn starts_mia(&self) -> bool {
        let words = fs::read_to_string(&self.0);
        words.is_ok_and(|words| !words.lines().any(|line| OFF.contains(&line.trim())))
    }

    #[cfg(windows)]
    pub fn starts_mia(&self) -> bool {
        self.0.is_file()
    }

    /// `program` is mia itself.
    #[cfg(unix)]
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
             Name=Mia\n\
             Icon=mia\n\
             Exec=\"{program}\" service\n\
             NoDisplay=true\n"
        );
        fs::write(&self.0, words)
    }

    #[cfg(windows)]
    pub fn start(&self, program: &Path) -> io::Result<()> {
        let words = windows_startup_script(program)?;
        if let Some(folder) = self.0.parent() {
            fs::create_dir_all(folder)?;
        }
        fs::write(&self.0, words)
    }

    pub fn do_not_start(&self) -> io::Result<()> {
        match fs::remove_file(&self.0) {
            Err(error) if error.kind() != NotFound => Err(error),
            _ => Ok(()),
        }
    }
}

#[cfg(any(windows, test))]
fn windows_startup_script(program: &Path) -> io::Result<String> {
    let is_plain =
        |path: &&str| !path.contains(['"', '%', '\r', '\n']) && !path.chars().any(char::is_control);
    let program = program
        .to_str()
        .filter(is_plain)
        .ok_or(io::ErrorKind::InvalidFilename)?;
    Ok(format!("@start \"\" \"{program}\" service\r\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_startup_script_quotes_program_and_rejects_expansions() {
        let script = windows_startup_script(Path::new(r"C:\Program Files\Mia\mia.exe")).unwrap();
        assert_eq!(
            script,
            "@start \"\" \"C:\\Program Files\\Mia\\mia.exe\" service\r\n"
        );
        assert!(windows_startup_script(Path::new(r"C:\100% mine\mia.exe")).is_err());
        assert!(windows_startup_script(Path::new("C:\\bad\"quote\\mia.exe")).is_err());
    }

    #[cfg(unix)]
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
