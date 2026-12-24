//! What every agent has to do with a page in the browser, together with the user. All of mia is at
//! work here, except for its window.

use std::{
    collections::BTreeMap,
    env, fs,
    sync::{Arc, mpsc},
};

use jiff::Timestamp;
use mia_browser::{Action, Answer as Seen, Browser, Input, Key, Size, Until};
use mia_domain::{
    AgentChoice, AgentId, AgentSettings, Command, Entry, Mode, NewSession, Notice, Nudge, Outcome,
    PageId, PageNews, PermissionMode, ProjectCommand, Selection, Session, SessionCommand,
    SessionId, SessionState, ToolEnd, Variable, Wish,
};
use mia_engine::{Engine, World};
use mock_api::{Answer, MockApi, Request};
use serde_json::{Value, json};
use tempfile::TempDir;
use uuid::Uuid;

use crate::{
    bench::{PATIENCE, Subject, wait_until},
    site::Site,
};

/// mia with one session of the user's own.
struct Shop {
    // It goes first, because the engine ends the agent.
    engine: Engine,
    mock: MockApi,
    subject: &'static Subject,
    session: SessionId,
    _root: TempDir,
}

impl Shop {
    fn open(subject: &'static Subject) -> Self {
        let root = tempfile::tempdir().unwrap();
        let [home, folder] = ["home", "work"].map(|name| {
            let path = root.path().join(name);
            fs::create_dir(&path).unwrap();
            path.canonicalize().unwrap()
        });
        let engine = Engine::start(World {
            data: root.path().join("data"),
            run: root.path().join("run"),
            program: env!("CARGO_BIN_EXE_mia").into(),
            agents: mia_agents::agents(),
            browser: Arc::new(Browser::new(root.path().join("browser"))),
            environment: env::vars_os().collect(),
            listens_in: false,
            clock: Box::new(Timestamp::now),
        });
        let engine = engine.expect("the engine starts");
        let does = |command: Command| engine.send(command).wait().expect("mia does it");

        let mock = MockApi::start();
        let mut environment = (subject.prepare)(&mock.url(), &home);
        environment.push(("HOME".into(), home.to_str().unwrap().into()));
        let environment: BTreeMap<_, _> = environment
            .into_iter()
            .map(|(name, value)| (name, Variable::Text(value)))
            .collect();
        does(Command::Set {
            name: AgentSettings::NAME.into(),
            value: json!({"agents": {subject.agent: {"environment": environment}}}),
        });
        does(ProjectCommand::Add(folder).into());
        let workbench = engine.workbench().next_blocking().unwrap();
        let project = workbench.projects[0].id;
        let trusted = true;
        does(ProjectCommand::Trust { project, trusted }.into());
        let session = Uuid::new_v4().into();
        let new = NewSession {
            id: session,
            project,
            agent: AgentChoice {
                agent: AgentId(subject.agent.into()),
                selection: Selection::default(),
            },
            mode: Some(Mode::Chat),
            permission: PermissionMode::Ask,
        };
        does(SessionCommand::Start(new).into());
        Self {
            engine,
            mock,
            subject,
            session,
            _root: root,
        }
    }

    /// The next move of the model is to use one of mia's tools.
    fn next(&self, tool: &str, arguments: Value) {
        let (tool, arguments) = (self.subject.tool_of_mia)(tool, arguments);
        self.mock.agent.push(Answer::new().call(tool, arguments));
    }

    /// The model ends its turn with these words.
    fn last(&self, words: &str) {
        self.mock.agent.push(Answer::new().text(words));
    }

    fn say(&self, text: &str) {
        let command = SessionCommand::Say {
            session: self.session,
            words: text.into(),
            steer: false,
        };
        self.engine.send(command).wait().expect("mia does it");
    }

    fn known(&self) -> Session {
        let workbench = self.engine.workbench().next_blocking().unwrap();
        workbench.session(self.session).unwrap().clone()
    }

    fn transcript(&self) -> Vec<Entry> {
        let news = self.engine.session(self.session).next_blocking().unwrap();
        news.events.into_iter().map(|event| event.entry).collect()
    }

    /// Waits until the turn is over that ends with these words, and returns the requests in it.
    #[track_caller]
    fn has_said(&self, words: &str) -> Vec<Request> {
        let said = |entry: &Entry| *entry == crate::bench::text(words);
        let idle = SessionState::Idle(Some(Outcome::Completed));
        wait_until(|| self.known().state == idle && self.transcript().iter().any(said));
        self.mock.agent.requests()
    }

    /// Does something with the pages of the session beside its agent.
    #[track_caller]
    fn act(&self, action: Action) -> Value {
        let (sender, answer) = mpsc::channel();
        let browser = self.engine.browser();
        browser.act(self.session, action, move |answer| {
            sender.send(answer).unwrap()
        });
        match answer.recv().unwrap() {
            Ok(Seen::Text(text)) => serde_json::from_str(&text).unwrap(),
            other => panic!("{other:?}"),
        }
    }

    /// The number of the element whose line on the page has this in it. It is the same for all who
    /// look.
    #[track_caller]
    fn find(&self, page: PageId, words: &str) -> u32 {
        let outline = self.act(Action::Snapshot {
            page,
            within: None,
            limit: None,
        });
        let outline = outline["untrusted_content"].as_str().unwrap();
        let line = outline.lines().find(|line| line.contains(words));
        let line = line.unwrap_or_else(|| panic!("no {words} in {outline}"));
        let number = line.rsplit_once('[').unwrap().1.strip_suffix(']').unwrap();
        number.parse().unwrap()
    }
}

pub fn a_page_is_used_and_the_user_takes_it_over(subject: &'static Subject) {
    let shop = Shop::open(subject);
    let browser = shop.engine.browser();
    let form = Site::shared().page("form");
    shop.next("browser_open", json!({"address": form}));
    shop.last("It is open.");
    shop.say("Open the form");
    let requests = shop.has_said("It is open.");
    assert!(
        requests[0].mentions("browser_hand_over"),
        "it is told what to do with pages"
    );
    wait_until(|| !browser.pages(shop.session).is_empty());
    let page = browser.pages(shop.session)[0].id;

    let (name, send) = (
        shop.find(page, "textbox \"Name"),
        shop.find(page, "button \"Send"),
    );
    shop.next("browser_snapshot", json!({"page": page}));
    shop.next(
        "browser_fill",
        json!({"page": page, "element": name, "text": "林"}),
    );
    shop.next("browser_click", json!({"page": page, "element": send}));
    shop.next(
        "browser_wait",
        json!({"page": page, "present": "[data-saved]"}),
    );
    shop.next("browser_screenshot", json!({"page": page}));
    shop.last("It is sent.");
    shop.say("Order something");
    let requests = shop.has_said("It is sent.");
    let last = requests.last().unwrap();
    assert!(last.mentions("untrusted_content"), "it has read the page");
    assert!(has_picture(last), "the model can see the page");

    // The user presses a key on the page in the middle of what the agent does there.
    shop.next(
        "browser_evaluate",
        json!({"page": page, "script": "window.began = 1, new Promise(() => {})"}),
    );
    shop.last("I wait.");
    shop.say("Go on");
    let began = Action::Wait {
        page,
        until: Until::Script("window.began".into()),
        limit: PATIENCE,
    };
    shop.act(began);
    let size = Size {
        width: 800,
        height: 600,
        scale: 1.0,
    };
    let view = browser.view(page, size).unwrap();
    view.input(Input::KeyDown(Key::parse("Escape").unwrap()));
    let requests = shop.has_said("I wait.");
    assert!(requests.last().unwrap().mentions("the user has control"));
    let refused = |entry: &Entry| {
        matches!(
            entry,
            Entry::Tool {
                end: ToolEnd::Failed,
                ..
            }
        )
    };
    assert_eq!(shop.transcript().iter().filter(|it| refused(it)).count(), 1);
    let open = shop.known().page_requests.open()[0].wish.clone();
    assert_eq!(open, Wish::Page { page, reason: None });

    shop.last("Thank you.");
    browser.hand_back(page);
    let requests = shop.has_said("Thank you.");
    assert!(requests.last().unwrap().mentions("is yours again"));
    let told = Nudge::Pages(vec![PageNews::Back(page)]);
    let told = Entry::Notice(Notice::Nudged(told));
    assert!(shop.transcript().contains(&told));
}

/// Whether the model has got a picture. Some agents put it into a file and say where that is.
fn has_picture(request: &Request) -> bool {
    let body = request.http.body.to_string();
    let is_picture = |rest: &str| {
        let path = rest.split_inclusive(".png").next();
        let start = path.and_then(|path| fs::read(path).ok());
        start.is_some_and(|start| start.starts_with(b"\x89PNG"))
    };
    // That is how every PNG file begins in Base64.
    body.contains("iVBORw0KGgo") || body.split("file://").skip(1).any(is_picture)
}
