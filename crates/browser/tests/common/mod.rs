//! A browser with a session in it, and a web site on loopback to visit.
#![allow(dead_code, reason = "each test program uses a part of this")]

mod site;

use std::{
    cell::RefCell,
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::{LazyLock, mpsc},
    thread,
    time::{Duration, Instant},
};

use mia_browser::{Action, Answer, Browser, Event, Page, PageId, Refusal, Rules};
use mia_domain::{Permit, SessionId};
use serde_json::Value;
use uuid::Uuid;

pub use site::Site;

/// Nothing here takes this long, unless it never happens.
pub const PLENTY: Duration = Duration::from_secs(60);

/// A session whose agent acts in a browser.
pub struct Agent<'a> {
    pub browser: &'a Browser,
    pub session: SessionId,
    rules: RefCell<Rules>,
    events: mpsc::Receiver<Event>,
}

/// Most tests share one browser, as sessions do.
pub fn browser() -> &'static Browser {
    static BROWSER: LazyLock<Browser> = LazyLock::new(|| Browser::new(folder()));
    &BROWSER
}

/// An empty folder that stays until the test container is gone.
pub fn folder() -> PathBuf {
    tempfile::tempdir().expect("there is room").keep()
}

impl<'a> Agent<'a> {
    pub fn new(browser: &'a Browser) -> Self {
        let events = browser.subscribe();
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            while let Some(event) = events.next_blocking() {
                if sender.send(event).is_err() {
                    return;
                }
            }
        });
        Self {
            browser,
            session: SessionId::from(Uuid::new_v4()),
            rules: RefCell::default(),
            events: receiver,
        }
    }

    pub fn with_rules(browser: &'a Browser, rules: Rules) -> Self {
        let agent = Self {
            rules: RefCell::new(rules.clone()),
            ..Self::new(browser)
        };
        browser.set_rules(agent.session, rules);
        agent
    }

    pub fn allow(&self, permit: Permit) {
        let mut rules = self.rules.borrow_mut();
        rules.permits.push(permit);
        self.browser.set_rules(self.session, rules.clone());
    }

    /// Starts an action. Its answer can be received later.
    pub fn start(&self, action: Action) -> mpsc::Receiver<Result<Answer, Refusal>> {
        let (sender, receiver) = mpsc::channel();
        self.browser.act(self.session, action, move |answer| {
            let _ = sender.send(answer);
        });
        receiver
    }

    pub fn act(&self, action: Action) -> Result<Value, Refusal> {
        let answer = self.start(action).recv_timeout(PLENTY);
        match answer.expect("every action is answered")? {
            Answer::Text(text) => Ok(serde_json::from_str(&text).expect("a JSON object")),
            Answer::Picture(_) => panic!("only screenshots are pictures"),
        }
    }

    pub fn open(&self, address: impl Into<String>) -> PageId {
        let answer = self.act(Action::Open {
            address: address.into(),
            page: None,
        });
        id(&answer.expect("the page opens")["page"])
    }

    /// Everything on a page, one thing to a line.
    pub fn outline(&self, page: PageId) -> String {
        let answer = self.act(Action::Snapshot {
            page,
            within: None,
            limit: Some(1_000_000),
        });
        let answer = answer.expect("the page can be described");
        answer["untrusted_content"].as_str().unwrap().to_owned()
    }

    /// The number of the only element whose line starts like this.
    pub fn find(&self, page: PageId, start: &str) -> u32 {
        let outline = self.outline(page);
        number(&outline, start)
    }

    pub fn click(&self, page: PageId, start: &str) -> Result<Value, Refusal> {
        let element = self.find(page, start);
        self.act(Action::Click { page, element })
    }

    pub fn evaluate(&self, page: PageId, script: &str) -> Value {
        let answer = self.act(Action::Evaluate {
            page,
            script: script.into(),
        });
        answer.expect("the script runs")["untrusted_value"].take()
    }

    /// Takes a picture of a page or of one element, and tells its size.
    pub fn shoot(&self, page: PageId, element: Option<u32>) -> (u32, u32) {
        let action = Action::Screenshot { page, element };
        let answer = self.start(action).recv_timeout(PLENTY);
        let Answer::Picture(picture) = answer.unwrap().expect("a picture is taken") else {
            panic!("a screenshot is a picture");
        };
        assert_eq!(&picture[..4], b"\x89PNG");
        let number = |at: usize| u32::from_be_bytes(picture[at..at + 4].try_into().unwrap());
        (number(16), number(20))
    }

    pub fn pages(&self) -> Vec<Page> {
        self.browser.pages(self.session)
    }

    /// Waits for an event, ignoring all others.
    #[track_caller]
    pub fn wait_for<T>(&self, wanted: impl Fn(&Event) -> Option<T>) -> T {
        let started = Instant::now();
        loop {
            let left = PLENTY.saturating_sub(started.elapsed());
            let event = self.events.recv_timeout(left).expect("this happens");
            if let Some(found) = wanted(&event) {
                return found;
            }
        }
    }
}

pub fn number(outline: &str, start: &str) -> u32 {
    let start = format!("- {start}");
    let mut lines = outline
        .lines()
        .filter(|line| line.trim_start().starts_with(&start));
    let line = lines
        .next()
        .unwrap_or_else(|| panic!("no {start} in\n{outline}"));
    assert_eq!(lines.next(), None, "there is only one {start}");
    let number = line
        .rsplit_once('[')
        .and_then(|(_, end)| end.strip_suffix(']'));
    let number = number.and_then(|number| number.parse().ok());
    number.unwrap_or_else(|| panic!("no number in {line}"))
}

pub fn id(page: &Value) -> PageId {
    PageId(page["id"].as_u64().expect("a page has a number") as u32)
}

/// The processes of a browser that keeps its things in this folder, the first one first.
pub fn processes(folder: &Path) -> Vec<Process> {
    let profile = format!("--user-data-dir={}/profile", folder.display());
    let entries = fs::read_dir("/proc").expect("Linux").flatten();
    let mut processes: Vec<_> = entries
        .filter_map(|entry| {
            let id = entry.file_name().to_str()?.parse().ok()?;
            let command = fs::read(entry.path().join("cmdline")).ok()?;
            let command = String::from_utf8_lossy(&command);
            command.contains(&profile).then(|| Process {
                id,
                is_page: command.contains("--type=renderer"),
            })
        })
        .collect();
    processes.sort_by_key(|process| process.id);
    processes
}

pub struct Process {
    pub id: u32,
    /// It draws pages.
    pub is_page: bool,
}

impl Process {
    pub fn kill(&self) {
        let id = self.id.to_string();
        let killed = Command::new("kill").args(["-KILL", &id]).status();
        assert!(killed.expect("there is such a program").success());
    }
}

/// Looks again and again, for what nobody announces.
#[track_caller]
pub fn eventually<T>(mut look: impl FnMut() -> Option<T>) -> T {
    let started = Instant::now();
    loop {
        if let Some(found) = look() {
            return found;
        }
        assert!(started.elapsed() < PLENTY, "this never happens");
        thread::sleep(Duration::from_millis(10));
    }
}
