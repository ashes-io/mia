use std::{
    collections::HashMap,
    fs::File,
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock, mpsc},
    time::Duration,
};

use alacritty_terminal::{
    Term,
    event::{EventListener, WindowSize},
    grid::Dimensions,
    sync::FairMutex,
    term::{Config, SEMANTIC_ESCAPE_CHARS, search::RegexSearch},
    tty,
};

use crate::{
    events::{Events, Followers},
    input::Input,
    palette::Palette,
    pump::{Exit, Pump, Request, Requests},
    status::Status,
};

/// A program to run, and what it starts with.
#[derive(Clone, Debug)]
pub struct Command {
    program: String,
    args: Vec<String>,
    directory: Option<PathBuf>,
    env: HashMap<String, String>,
}

impl Command {
    /// `program` is a path, or a name looked up in `PATH`.
    /// It starts in mia's own folder and environment, plus what describes the terminal.
    pub fn new(program: impl Into<String>) -> Self {
        let terminal = [
            ("TERM", "xterm-256color"),
            ("COLORTERM", "truecolor"),
            ("TERM_PROGRAM", "mia"),
            ("TERM_PROGRAM_VERSION", env!("CARGO_PKG_VERSION")),
        ];
        Self {
            program: program.into(),
            args: Vec::new(),
            directory: None,
            env: terminal
                .map(|(name, value)| (name.into(), value.into()))
                .into(),
        }
    }

    pub fn args(mut self, args: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.args.extend(args.into_iter().map(Into::into));
        self
    }

    pub fn directory(mut self, directory: impl AsRef<Path>) -> Self {
        self.directory = Some(directory.as_ref().to_owned());
        self
    }

    pub fn env(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.insert(name.into(), value.into());
        self
    }

    pub fn envs(
        self,
        variables: impl IntoIterator<Item = (impl Into<String>, impl Into<String>)>,
    ) -> Self {
        let variables = variables.into_iter();
        variables.fold(self, |command, (name, value)| command.env(name, value))
    }
}

/// The size of a terminal in cells, and of a cell in pixels for programs that ask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub columns: u16,
    pub lines: u16,
    pub cell_width: u16,
    pub cell_height: u16,
}

impl Default for Size {
    fn default() -> Self {
        Self {
            columns: 80,
            lines: 24,
            cell_width: 8,
            cell_height: 18,
        }
    }
}

impl Size {
    /// The emulator needs room for one wide character.
    pub(crate) fn at_least_one_character(self) -> Self {
        Self {
            columns: self.columns.max(2),
            lines: self.lines.max(1),
            ..self
        }
    }

    pub(crate) fn window_size(self) -> WindowSize {
        WindowSize {
            num_cols: self.columns,
            num_lines: self.lines,
            cell_width: self.cell_width,
            cell_height: self.cell_height,
        }
    }
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.lines.into()
    }

    fn screen_lines(&self) -> usize {
        self.lines.into()
    }

    fn columns(&self) -> usize {
        self.columns.into()
    }
}

/// Ends a word, like its counterparts in English text.
const CHINESE_PUNCTUATION: &str = "，。、；：？！…（）「」『』《》〈〉【】“”‘’　";

/// A program running on a terminal.
pub struct Terminal {
    pub(crate) shared: Arc<Shared>,
}

/// What the caller's side and the thread that serves the program both use.
pub(crate) struct Shared {
    pub term: FairMutex<Term<Listener>>,
    pub palette: Mutex<Palette>,
    pub size: Mutex<Size>,
    /// The PTY, whose size programs see.
    pub window: File,
    /// What the user is looking for.
    pub search: Mutex<Option<RegexSearch>>,
    pub title: Mutex<Option<String>>,
    pub status: Mutex<Option<Status>>,
    pub followers: Followers,
    pub input: Mutex<Input>,
    pub requests: Requests,
    /// Set when the program has ended.
    pub exit: OnceLock<Exit>,
    /// Set when the program and everything it left behind has ended.
    pub gone: OnceLock<Exit>,
}

/// Passes on what the emulator reports while it reads the program's output.
pub(crate) struct Listener(mpsc::Sender<alacritty_terminal::event::Event>);

impl EventListener for Listener {
    fn send_event(&self, event: alacritty_terminal::event::Event) {
        // The receiver is gone once the program has ended.
        let _ = self.0.send(event);
    }
}

impl Terminal {
    /// Starts `command`. Fails if the program or its folder does not exist or cannot be used.
    pub fn spawn(command: &Command, size: Size, palette: Palette) -> io::Result<Self> {
        if let Some(directory) = &command.directory
            && !directory.metadata()?.is_dir()
        {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        let size = size.at_least_one_character();
        let options = tty::Options {
            shell: Some(tty::Shell::new(
                command.program.clone(),
                command.args.clone(),
            )),
            working_directory: command.directory.clone(),
            env: command.env.clone(),
            ..Default::default()
        };
        let pty = tty::new(&options, size.window_size(), 0)?;

        let config = Config {
            kitty_keyboard: true,
            semantic_escape_chars: format!("{SEMANTIC_ESCAPE_CHARS}{CHINESE_PUNCTUATION}"),
            ..Default::default()
        };
        let (reports, reported) = mpsc::channel();
        let (requests, requested) = Requests::new()?;
        let shared = Arc::new(Shared {
            term: FairMutex::new(Term::new(config, &size, Listener(reports))),
            palette: Mutex::new(palette),
            size: Mutex::new(size),
            window: pty.file().try_clone()?,
            search: Mutex::default(),
            title: Mutex::default(),
            status: Mutex::default(),
            followers: Followers::default(),
            input: Mutex::default(),
            requests,
            exit: OnceLock::new(),
            gone: OnceLock::new(),
        });
        Pump::start(pty, shared.clone(), reported, requested)?;
        Ok(Self { shared })
    }

    /// Everything that happens from now on. What happened before is in `title`, `status` and `exit`.
    pub fn subscribe(&self) -> Events {
        self.shared.followers.add()
    }

    /// The title the program chose. Untrusted display text.
    pub fn title(&self) -> Option<String> {
        lock(&self.shared.title).clone()
    }

    /// What the program last declared to be doing, as long as that holds.
    pub fn status(&self) -> Option<Status> {
        lock(&self.shared.status).clone()
    }

    /// How the program ended, if it has.
    pub fn exit(&self) -> Option<Exit> {
        self.shared.exit.get().copied()
    }

    /// Asks the program and everything it started to end, and kills what is left after `grace`.
    /// Returns at once: `Event::Exited` tells when the program has ended, and `wait` waits.
    /// Asking again can only shorten the time.
    pub fn stop(&self, grace: Duration) {
        self.shared.requests.send(Request::Stop(grace));
    }

    /// Blocks until the program and everything it left behind has ended.
    ///
    /// Before mia itself ends, it has to `stop` every terminal and `wait` for it: a process that
    /// ignores the end of its terminal would stay behind otherwise.
    pub fn wait(&self) -> Exit {
        *self.shared.gone.wait()
    }
}

/// How long the program of a dropped terminal may take to end.
const DROPPED_GRACE: Duration = Duration::from_secs(5);

/// Ends the program, without waiting for it.
impl Drop for Terminal {
    fn drop(&mut self) {
        self.stop(DROPPED_GRACE);
    }
}

/// Locks a value that stays valid even if another holder panicked.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
