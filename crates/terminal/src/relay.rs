//! Shows a terminal in another process than its own.
//!
//! Both have an emulator that reads the same output. That of the program's own process answers
//! the program. That of the other one belongs to whoever looks at it: scrolling, selecting and
//! searching there disturb nobody and wait for nobody.

use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::{
    events::Event,
    input::{MouseAction, Position},
    keys::{KeyPress, Modifiers},
    palette::Palette,
    pump::Exit,
    reader::Reader,
    terminal::{Program, Shared, Size, Terminal, lock},
};

/// Something the user does in a terminal whose program runs in another process.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Act {
    Press(KeyPress),
    Type(String),
    Paste(String),
    Mouse(MouseAction, Position, Modifiers),
    Focus(bool),
    Resize(Size),
    SetPalette(Palette),
}

/// What happens in a terminal, for a [`Mirror`] in another process.
pub struct Relay {
    shared: Arc<Shared>,
    waiting: Arc<Mutex<Waiting>>,
    bell: async_channel::Receiver<()>,
}

/// The way in which a terminal hears what happens in the one it shows.
pub struct Mirror(Arc<Shared>);

/// What a relay has not collected yet.
enum Waiting {
    /// So much that it is less to begin anew.
    All,
    News(Vec<u8>),
}

/// How much may wait for a relay. A second of a program that writes as fast as it can is more.
const PATIENCE: usize = 1 << 20;

/// All relays of one terminal.
#[derive(Default)]
pub(crate) struct Relays(Vec<(Arc<Mutex<Waiting>>, async_channel::Sender<()>)>);

/// One thing that has happened.
#[derive(Clone, Copy)]
pub(crate) enum Said<'a> {
    Output(&'a [u8]),
    /// An update that is not complete is shown as far as it goes.
    Flushed,
    Resized(Size),
    Exited(Exit),
}

/// The same for whatever is not output.
#[derive(Serialize, Deserialize)]
enum Remark {
    /// A new terminal begins with the output that follows.
    Anew(Size, Option<String>),
    Flushed,
    Resized(Size),
    Exited(Exit),
}

/// Writes one thing down behind others: a byte for its kind, its length and itself.
fn write(said: Result<&[u8], &Remark>, into: &mut Vec<u8>) {
    let remark;
    let (kind, bytes) = match said {
        Ok(output) => (0, output),
        Err(it) => {
            remark = serde_json::to_vec(it).expect("a remark is plain data");
            (1, &*remark)
        }
    };
    let length = u32::try_from(bytes.len()).expect("output is read in small pieces");
    into.push(kind);
    into.extend(length.to_le_bytes());
    into.extend(bytes);
}

/// Reads what was written down like that. Whatever is broken off is left out.
fn read(mut news: &[u8]) -> impl Iterator<Item = Result<&[u8], Remark>> {
    std::iter::from_fn(move || {
        let (kind, rest) = news.split_first()?;
        let (length, rest) = rest.split_first_chunk()?;
        let (bytes, rest) = rest.split_at_checked(u32::from_le_bytes(*length) as usize)?;
        news = rest;
        match kind {
            0 => Some(Ok(bytes)),
            _ => serde_json::from_slice(bytes).ok().map(Err),
        }
    })
}

impl Relays {
    pub fn tell(&mut self, said: Said) {
        self.0.retain(|(waiting, bell)| {
            let waiting = &mut *lock(waiting);
            if let Waiting::News(news) = waiting {
                match said {
                    Said::Output(output) => write(Ok(output), news),
                    Said::Flushed => write(Err(&Remark::Flushed), news),
                    Said::Resized(size) => write(Err(&Remark::Resized(size)), news),
                    Said::Exited(exit) => write(Err(&Remark::Exited(exit)), news),
                }
                if news.len() > PATIENCE {
                    *waiting = Waiting::All;
                }
            }
            // A bell that still rings from the last time is as good.
            let _ = bell.try_send(());
            !bell.is_closed()
        });
    }
}

impl Relay {
    /// What is new since the last call, as soon as there is something. The first time, or if that
    /// was very much, it is how the terminal is.
    pub async fn next(&self) -> Vec<u8> {
        loop {
            if let Some(news) = self.so_far() {
                return news;
            }
            // The terminal is kept, and with it the bell.
            let _ = self.bell.recv().await;
        }
    }

    fn so_far(&self) -> Option<Vec<u8>> {
        if let Waiting::News(news) = &mut *lock(&self.waiting) {
            return (!news.is_empty()).then(|| std::mem::take(news));
        }
        Some(self.all())
    }

    fn all(&self) -> Vec<u8> {
        let shared = &*self.shared;
        // Nothing happens as long as the reader is held.
        let mut reader = lock(&shared.reader);
        let whole = reader.whole(shared);
        *lock(&self.waiting) = Waiting::News(Vec::new());
        let (size, title) = (*lock(&shared.size), lock(&shared.title).clone());
        let mut news = Vec::new();
        write(Err(&Remark::Anew(size, title)), &mut news);
        write(Ok(&whole), &mut news);
        if let Some(exit) = shared.exit.get() {
            write(Err(&Remark::Exited(*exit)), &mut news);
        }
        news
    }
}

impl Mirror {
    /// Takes in what a [`Relay`] has told.
    pub fn show(&self, news: &[u8]) {
        let shared = &*self.0;
        let mut reader = lock(&shared.reader);
        for said in read(news) {
            match said {
                // The program has its answers from its own process.
                Ok(output) => drop(reader.read(shared, output)),
                Err(Remark::Anew(size, title)) => {
                    let (new, term) = Reader::new(size);
                    let relays = std::mem::replace(&mut *reader, new).relays;
                    reader.relays = relays;
                    *lock(&shared.size) = size;
                    *shared.term.lock() = term;
                    shared.set_title(title);
                }
                Err(Remark::Flushed) => drop(reader.flush(shared)),
                Err(Remark::Resized(size)) => shared.resize(&mut reader, size),
                Err(Remark::Exited(exit)) => {
                    let _ = shared.exit.set(exit);
                    let _ = shared.gone.set(exit);
                    shared.followers.tell(Event::Exited(exit));
                }
            }
            shared.followers.tell(Event::Screen);
        }
    }
}

/// For a window in another process.
impl Terminal {
    /// Tells a [`Mirror`] how the terminal is, and then all that happens in it.
    pub fn relay(&self) -> Relay {
        let (ring, bell) = async_channel::bounded(1);
        let waiting = Arc::new(Mutex::new(Waiting::All));
        let mut reader = lock(&self.shared.reader);
        reader.relays.0.push((waiting.clone(), ring));
        Relay {
            shared: self.shared.clone(),
            waiting,
            bell,
        }
    }

    /// Does what the user has done in a mirror.
    pub fn act(&self, act: Act) {
        match act {
            Act::Press(key) => drop(self.press(&key)),
            Act::Type(text) => self.type_text(&text),
            Act::Paste(text) => self.paste(&text),
            Act::Mouse(action, at, modifiers) => drop(self.mouse(action, at, modifiers)),
            Act::Focus(focused) => self.focus(focused),
            Act::Resize(size) => self.resize(size),
            Act::SetPalette(palette) => self.set_palette(palette),
        }
    }

    /// A terminal whose program runs in another process, empty until the [`Mirror`] hears of it.
    /// What the user does goes to `act`, which must not block. It is not stopped from here.
    pub fn mirror(act: impl Fn(Act) + Send + Sync + 'static) -> (Self, Mirror) {
        let program = Program::Elsewhere {
            act: Box::new(act),
            wanted: Mutex::default(),
        };
        let shared = Arc::new(Shared::new(program, Size::default(), Palette::dark()));
        let terminal = Self {
            shared: shared.clone(),
        };
        (terminal, Mirror(shared))
    }
}

#[cfg(test)]
mod tests {
    use std::{
        pin::pin,
        sync::mpsc,
        task::{Context, Poll, Waker},
    };

    use alacritty_terminal::{
        grid::{Dimensions as _, Grid},
        index::{Column, Line},
        term::cell::{Cell, Flags},
    };

    use super::*;
    use crate::{
        keys::Key,
        likeness::behind,
        screen::character,
        view::{Direction, Half, Scroll, SelectionKind},
    };

    const SMALL: Size = Size {
        columns: 12,
        lines: 5,
        cell_width: 8,
        cell_height: 18,
    };

    /// A terminal that reads what the test writes.
    fn terminal(size: Size) -> (Terminal, Mirror) {
        let (terminal, mirror) = Terminal::mirror(|_| {});
        remark(&mirror, &Remark::Anew(size, None));
        (terminal, mirror)
    }

    fn output(mirror: &Mirror, output: &[u8]) {
        let mut news = Vec::new();
        write(Ok(output), &mut news);
        mirror.show(&news);
    }

    fn remark(mirror: &Mirror, remark: &Remark) {
        let mut news = Vec::new();
        write(Err(remark), &mut news);
        mirror.show(&news);
    }

    /// What there is to tell now.
    fn news(relay: &Relay) -> Option<Vec<u8>> {
        let next = pin!(relay.next());
        match next.poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(news) => Some(news),
            Poll::Pending => None,
        }
    }

    /// Everything one can see of a terminal, with all that has scrolled away.
    fn seen(terminal: &Terminal) -> String {
        let mode = terminal.shared.mode();
        let mut seen = format!("{mode:?} {:?}", terminal.title());
        terminal.scroll(Scroll::Bottom);
        loop {
            let screen = terminal.screen();
            seen.push_str(&format!("\n{screen:?}").replace("Cell {", "\nCell {"));
            if screen.scrolled == screen.history {
                return seen;
            }
            terminal.scroll(Scroll::Pages(1));
        }
    }

    /// Random numbers that are the same each time.
    struct Dice(u64);

    impl Dice {
        fn new(seed: u64) -> Self {
            Self(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15))
        }

        fn below(&mut self, end: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % end as u64) as usize
        }
    }

    const PIECES: [&str; 70] = [
        "word ",
        "a longer piece of text ",
        "中文",
        "字",
        "é",
        "e\u{301}",
        "👍",
        "x",
        "    ",
        "\r\n",
        "\r\n",
        "\r\n\r\n\r\n",
        "\r",
        "\n",
        "\t",
        "\x08",
        "\x1b[31m",
        "\x1b[1;44m",
        "\x1b[m",
        "\x1b[38;2;1;2;3m",
        "\x1b[48;5;100m",
        "\x1b[95;103m",
        "\x1b[2;3;7m",
        "\x1b[4:3;58:5:9m",
        "\x1b[8;9;21m",
        "\x1b[38;5;3m",
        "\x1b[24;59m",
        "\x1b[H",
        "\x1b[3;4H",
        "\x1b[5;12H",
        "\x1b[2A",
        "\x1b[B",
        "\x1b[3C",
        "\x1b[2D",
        "\x1b[J",
        "\x1b[1J",
        "\x1b[2J",
        "\x1b[K",
        "\x1b[1K",
        "\x1b[2X",
        "\x1b[2P",
        "\x1b[2@",
        "\x1b[L",
        "\x1b[2M",
        "\x1b[S",
        "\x1b[T",
        "\x1bM",
        "\x1bD",
        "\x1bE",
        "\x1b[2;4r",
        "\x1b[r",
        "\x1b7",
        "\x1b8",
        "\x1b[?1049h",
        "\x1b[?1049l",
        "\x1b(0qqx",
        "\x1b(B",
        "\x1b)0\x0e",
        "\x0f",
        "\x1b[?25l",
        "\x1b[?25h",
        "\x1b[?7l",
        "\x1b[?7h",
        "\x1b[4h",
        "\x1b[4l",
        "\x1b]8;;http://a.b/c;d\x1b\\",
        "\x1b]8;;\x1b\\",
        "\x1b]0;title\x07",
        "\x1b]4;3;#102030\x1b\\",
        "\x1b[?2026hdrawn at once\x1b[?2026l",
    ];

    /// Whether a wide character has lost its other half, or the last line the one it went on with.
    /// What the emulator makes of these later cannot be passed on.
    fn has_halves(terminal: &Terminal) -> bool {
        let has_halves = |grid: &Grid<Cell>| {
            let last = grid.bottommost_line();
            let mut lines = grid.topmost_line().0..=last.0;
            lines.any(|line| {
                let row = &grid[Line(line)];
                (0..grid.columns()).any(|column| {
                    let flags = row[Column(column)].flags;
                    let is_part = flags.intersects(Flags::WIDE_CHAR | Flags::WIDE_CHAR_SPACER);
                    is_part && character(row, column).is_some_and(|(_, width)| width == 1)
                        || flags.contains(Flags::WRAPLINE) && line == last
                })
            })
        };
        let mut term = terminal.shared.term.lock();
        has_halves(term.grid()) || behind(&mut term, has_halves) == Some(true)
    }

    #[track_caller]
    fn assert_same(late: &Terminal, source: &Terminal, when: &str) {
        let (late, source) = (seen(late), seen(source));
        for (late, source) in late.lines().zip(source.lines()) {
            assert_eq!(late, source, "{when}");
        }
        assert_eq!(late.len(), source.len(), "{when}");
    }

    /// Begins to look on after some output, and compares both terminals then and after some more.
    #[track_caller]
    fn looks_on(before: &[u8], size: Size, after: &[u8]) {
        let (source, mirror) = terminal(SMALL);
        output(&mirror, before);
        let relay = source.relay();
        let (late, shows) = Terminal::mirror(|_| {});
        shows.show(&news(&relay).unwrap());
        if has_halves(&source) {
            return;
        }
        let text = String::from_utf8_lossy;
        assert_same(
            &late,
            &source,
            &format!("at first, after {:?}", text(before)),
        );

        if size != SMALL {
            remark(&mirror, &Remark::Resized(size));
        }
        output(&mirror, after);
        if let Some(news) = news(&relay) {
            shows.show(&news);
        }
        let when = format!("{size:?}, after {:?} and {:?}", text(before), text(after));
        assert_same(&late, &source, &when);
    }

    /// Writes any of these pieces, and breaks off anywhere.
    fn some(pieces: &[&str], dice: &mut Dice) -> Vec<u8> {
        let count = 10 + dice.below(50);
        let written = (0..count).flat_map(|_| pieces[dice.below(pieces.len())].bytes());
        let mut written: Vec<_> = written.collect();
        written.truncate(written.len() - dice.below(6));
        written
    }

    #[test]
    fn whoever_begins_to_look_at_any_moment_sees_the_same_from_then_on() {
        // Whoever leaves the other screen leaves a cursor there that cannot be passed on.
        let stays = |it: &&str| *it != "\x1b[?1049l";
        let pieces: Vec<_> = PIECES.into_iter().filter(stays).collect();
        for seed in 1..=1000 {
            let mut dice = Dice::new(seed);
            let (before, after) = (some(&pieces, &mut dice), some(&PIECES, &mut dice));
            looks_on(&before, SMALL, &after);
        }
    }

    #[test]
    fn a_change_of_the_size_leaves_both_the_same() {
        // After these it depends on what the emulator remembers of lines torn apart, and of
        // colored ones that it has cleared.
        let tears = [
            "44m", "103m", "100m", "J", "K", "X", "P", "@", "L", "M", "S", "T", "D", "E", "r",
            "4h", "8",
        ];
        let is_kept = |it: &&str| !tears.iter().any(|end| it.ends_with(end));
        let pieces: Vec<_> = PIECES.into_iter().filter(is_kept).collect();
        for seed in 1..=1000 {
            let mut dice = Dice::new(seed);
            let (before, after) = (some(&pieces, &mut dice), some(&pieces, &mut dice));
            let size = Size {
                columns: 5 + dice.below(20) as u16,
                lines: 2 + dice.below(8) as u16,
                ..SMALL
            };
            looks_on(&before, size, &after);
        }
    }

    #[test]
    fn a_program_that_keeps_to_some_lines_goes_on_with_that() {
        let before = "\x1b[2;4r\x1b[?6h\x1b[2;3Hhere";
        looks_on(before.as_bytes(), SMALL, b"\x1b[Htop\r\n\n\n\nend");
    }

    #[test]
    fn half_a_wide_character_is_blank_and_takes_its_place() {
        let (source, mirror) = terminal(SMALL);
        output(
            &mirror,
            "中文x\x1b[2G\x1b[X\r\n中文x\x1b[G\x1b[X\r\n".as_bytes(),
        );
        assert_eq!(source.screen().text().trim_end(), "  文x\n  文x");
        let (late, shows) = Terminal::mirror(|_| {});
        shows.show(&news(&source.relay()).unwrap());
        assert_same(&late, &source, "with halves");

        // The cursor is on what is left of one at the beginning of a line.
        output(&mirror, "字\x1b[G\x1b[P".as_bytes());
        let cursor = source.screen().cursor.unwrap();
        assert_eq!((cursor.column, cursor.width), (0, 1));
    }

    #[test]
    fn a_relay_that_is_slow_begins_anew_instead_of_keeping_everything() {
        let (source, mirror) = terminal(SMALL);
        let relay = source.relay();
        news(&relay).unwrap();
        assert!(news(&relay).is_none());
        for n in 0..200_000 {
            output(&mirror, format!("line {n}\r\n").as_bytes());
        }
        let news = news(&relay).unwrap();
        assert!(news.len() < PATIENCE, "{}", news.len());
        let (late, shows) = Terminal::mirror(|_| {});
        shows.show(&news);
        assert_eq!(late.screen().text(), source.screen().text());
        assert_eq!(late.screen().history, 10_000);
    }

    #[test]
    fn looking_around_is_left_to_the_mirror_and_all_else_goes_to_the_program() {
        let (acts, done) = mpsc::channel();
        let (terminal, mirror) = Terminal::mirror(move |act| acts.send(act).unwrap());
        remark(&mirror, &Remark::Anew(SMALL, Some("vim".into())));
        assert_eq!(terminal.title().unwrap(), "vim");
        output(&mirror, b"one\r\ntwo\r\n\r\n\r\n\r\n\r\nthree");
        terminal.scroll(Scroll::Top);
        assert!(terminal.screen().text().starts_with("one"));
        let start = Position { line: 1, column: 0 };
        terminal.select(SelectionKind::Words, start, Half::Left);
        assert_eq!(terminal.selected_text().unwrap(), "two");
        terminal.search("three");
        assert!(terminal.find(Direction::Down));
        assert!(!terminal.mouse(MouseAction::Move, start, Modifiers::default()));
        assert!(done.try_recv().is_err());

        // What is typed is seen at the end, and only once the program shows it.
        terminal.scroll(Scroll::Top);
        assert!(terminal.press(&Key::Enter.into()));
        assert!(!terminal.press(&Key::Char('a').into()));
        terminal.type_text("ab");
        terminal.paste("c\nd");
        assert!(terminal.screen().text().ends_with("three"));
        output(&mirror, b"\x1b[?1003h");
        assert!(terminal.mouse(MouseAction::Move, start, Modifiers::default()));
        let expected = [
            Act::Press(Key::Enter.into()),
            Act::Type("ab".into()),
            Act::Paste("c\nd".into()),
            Act::Mouse(MouseAction::Move, start, Modifiers::default()),
        ];
        assert_eq!(done.try_iter().collect::<Vec<_>>(), expected);
    }

    #[test]
    fn the_size_is_that_of_the_window_in_which_the_user_works() {
        let (acts, done) = mpsc::channel();
        let (terminal, mirror) = Terminal::mirror(move |act| acts.send(act).unwrap());
        terminal.resize(SMALL);
        terminal.resize(SMALL);
        assert_eq!(done.try_iter().collect::<Vec<_>>(), [Act::Resize(SMALL)]);
        assert_eq!(terminal.size(), Size::default());
        remark(&mirror, &Remark::Resized(SMALL));
        assert_eq!(terminal.size(), SMALL);

        // Another window has another size, which is left alone until the user is here again.
        remark(&mirror, &Remark::Resized(Size::default()));
        terminal.resize(SMALL);
        terminal.focus(false);
        assert_eq!(done.try_iter().collect::<Vec<_>>(), [Act::Focus(false)]);
        terminal.focus(true);
        let expected = [Act::Resize(SMALL), Act::Focus(true)];
        assert_eq!(done.try_iter().collect::<Vec<_>>(), expected);
    }
}
