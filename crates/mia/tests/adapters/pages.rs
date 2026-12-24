//! What every agent has to do with a page in the browser, together with the user.

use std::{fs, sync::mpsc};

use mia_browser::{Action, Answer as Seen, Input, Key, Size, Until};
use mia_domain::{
    Entry, Mode, NewSession, Notice, Nudge, Outcome, PageId, PageNews, PermissionMode, Session,
    SessionCommand, SessionId, SessionState, ToolEnd, Wish,
};
use mock_api::{Answer, Request};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    bench::{PATIENCE, Subject, wait_until},
    site::Site,
    whole::Whole,
};

/// mia with one session of the user's own.
struct Shop {
    mia: Whole,
    session: SessionId,
}

impl Shop {
    fn open(subject: &'static Subject) -> Self {
        let mia = Whole::open(subject);
        let session = Uuid::new_v4().into();
        mia.does(SessionCommand::Start(NewSession {
            id: session,
            project: mia.project,
            agent: mia.agent(),
            mode: Some(Mode::Chat),
            permission: PermissionMode::Ask,
        }));
        Self { mia, session }
    }

    /// The next move of the model is to use one of mia's tools.
    fn next(&self, tool: &str, arguments: Value) {
        self.mia.mock.agent.push(self.mia.call(tool, arguments));
    }

    /// The model ends its turn with these words.
    fn last(&self, words: &str) {
        self.mia.mock.agent.push(Answer::new().text(words));
    }

    fn say(&self, text: &str) {
        self.mia.does(SessionCommand::Say {
            session: self.session,
            words: text.into(),
            steer: false,
        });
    }

    fn known(&self) -> Session {
        self.mia.now().session(self.session).unwrap().clone()
    }

    fn transcript(&self) -> Vec<Entry> {
        let news = self
            .mia
            .engine
            .session(self.session)
            .next_blocking()
            .unwrap();
        news.events.into_iter().map(|event| event.entry).collect()
    }

    /// Waits until the turn is over that ends with these words, and returns the requests in it.
    #[track_caller]
    fn has_said(&self, words: &str) -> Vec<Request> {
        let said = |entry: &Entry| *entry == crate::bench::text(words);
        let idle = SessionState::Idle(Some(Outcome::Completed));
        wait_until(|| self.known().state == idle && self.transcript().iter().any(said));
        self.mia.mock.agent.requests()
    }

    /// Does something with the pages of the session beside its agent.
    #[track_caller]
    fn act(&self, action: Action) -> Value {
        let (sender, answer) = mpsc::channel();
        let browser = self.mia.engine.browser();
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
    let browser = shop.mia.engine.browser();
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
