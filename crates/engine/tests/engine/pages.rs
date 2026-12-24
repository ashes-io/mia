//! What agents do with their pages in the browser, and what they need the user for there.

use std::fs;

use jiff::Timestamp;
use mia_agents::Author;
use mia_browser::{Input, Key, Size};
use mia_domain::*;
use serde_json::{Value, json};

use crate::{agent::Actor, bench::*, site::Site};

impl Actor {
    #[track_caller]
    fn opens(&self, address: &str) -> PageId {
        let answer = self.calls("browser_open", json!({"address": address}));
        let answer: Value = serde_json::from_str(&answer.unwrap()).unwrap();
        PageId(answer["page"]["id"].as_u64().unwrap() as u32)
    }

    /// The number of the element whose line in the outline has this in it.
    #[track_caller]
    fn finds(&self, page: PageId, words: &str) -> u32 {
        let outline = self.calls("browser_snapshot", json!({"page": page}));
        let outline: Value = serde_json::from_str(&outline.unwrap()).unwrap();
        let outline = outline["untrusted_content"].as_str().unwrap();
        let line = outline.lines().find(|line| line.contains(words));
        let line = line.unwrap_or_else(|| panic!("no {words} in {outline}"));
        let number = line.rsplit_once('[').unwrap().1.strip_suffix(']').unwrap();
        number.parse().unwrap()
    }
}

/// What the agents need the user for in the browser.
fn wishes(workbench: &Workbench) -> Vec<Wish> {
    let needs = workbench.overview(None, Timestamp::now()).needs_you;
    let wishes = needs.into_iter().filter_map(|need| match need {
        Need::Page { request, .. } => Some(request.wish.clone()),
        _ => None,
    });
    wishes.collect()
}

fn host(host: &str) -> Permit {
    Permit::Host { host: host.into() }
}

fn permit(session: SessionId, permit: Permit, allowed: bool) -> SessionCommand {
    SessionCommand::Permit {
        session,
        permit,
        allowed,
    }
}

/// The user presses a key on a page, and has control of it from then on.
fn take_over(bench: &Bench, page: PageId) {
    let size = Size {
        width: 800,
        height: 600,
        scale: 1.0,
    };
    let view = bench.engine.browser().view(page, size).unwrap();
    view.input(Input::KeyDown(Key::parse("Escape").unwrap()));
}

#[test]
fn an_agent_uses_pages_that_no_other_sees() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    let (_, other) = bench.busy_bot("Ada");
    let page = agent.opens(&Site::shared().page("form"));

    let element = agent.finds(page, "textbox \"Name");
    let fill = json!({"page": page, "element": element, "text": "林"});
    agent.calls("browser_fill", fill).unwrap();
    let element = agent.finds(page, "button \"Send");
    let click = json!({"page": page, "element": element});
    agent.calls("browser_click", click.clone()).unwrap();
    let saved = json!({"page": page, "present": "[data-saved]"});
    agent.calls("browser_wait", saved).unwrap();
    let picture = agent.is_answered("browser_screenshot", json!({"page": page}));
    assert_eq!(picture["content"][0]["type"], "image");

    let tabs = other.calls("browser_tabs", json!({})).unwrap();
    assert_eq!(tabs, r#"{"pages":[]}"#);
    let refused = other.calls("browser_click", click).unwrap_err();
    assert!(refused.contains("there is no page"), "{refused}");

    bench.does(SessionCommand::Delete(session));
    agent.leaves();
    eventually(|| bench.engine.browser().pages(session).is_empty());
}

#[test]
fn the_transcript_says_what_was_done_with_pages() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    let form = Site::shared().page("form");
    let page = agent.opens(&form);
    let element = agent.finds(page, "button \"Send");
    let click = json!({"page": page, "element": element});
    agent.calls("browser_click", click).unwrap();
    let nowhere = json!({"page": page, "element": 9999});
    agent.calls("browser_click", nowhere).unwrap_err();
    let script = json!({"page": page, "script": "1 + 1"});
    agent.calls("browser_evaluate", script).unwrap();
    let login = json!({"page": page, "reason": "Sign in, please."});
    agent.calls("browser_hand_over", login).unwrap();

    let done = [
        PageAct::Opened(form),
        PageAct::Read,
        PageAct::Used,
        PageAct::RanScript,
        PageAct::HandedOver,
    ];
    let done = done.map(|act| Entry::Act(Act::Page(act)));
    bench.reads(session, |entries| {
        let acts = entries
            .iter()
            .filter(|entry| matches!(entry, Entry::Act(_)));
        acts.eq(&done)
    });
}

#[test]
fn the_user_says_which_private_hosts_are_opened() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    bench.say(session, "Look at the router");
    agent.begins();
    let open = json!({"address": "http://10.1.2.3/admin"});
    let refused = agent.calls("browser_open", open.clone()).unwrap_err();
    assert!(refused.contains("mia has asked"), "{refused}");
    agent.calls("browser_open", open.clone()).unwrap_err();
    let (router, printer) = (host("10.1.2.3"), host("10.1.2.4"));
    let other = json!({"address": "http://10.1.2.4/"});
    agent.calls("browser_open", other).unwrap_err();
    let asked = [Wish::Permit(router.clone()), Wish::Permit(printer.clone())];
    assert_eq!(wishes(&bench.now()), asked);

    bench.does(permit(session, router.clone(), true));
    bench.does(permit(session, printer.clone(), false));
    assert_eq!(wishes(&bench.now()), []);
    let late = bench.tries(permit(session, printer.clone(), true));
    assert_eq!(late, Err(Refused::Gone));
    agent.ends(Outcome::Completed);
    let answer = agent.is_sent();
    assert_eq!(answer.author, Author::Other);
    let lines: Vec<_> = answer.text.lines().collect();
    assert!(lines[0].starts_with("The user allows you to open pages of 10.1.2.3"));
    assert!(lines[1].starts_with("The user does not allow you to open pages of 10.1.2.4"));
    agent.takes(&answer);
    let news = vec![PageNews::Allowed(router), PageNews::Refused(printer)];
    let told = Entry::Notice(Notice::Nudged(Nudge::Pages(news)));
    bench.reads(session, |entries| entries.contains(&told));

    // There is no network here, so an address that is allowed does not answer.
    let answer = agent.calls("browser_open", open.clone()).unwrap_err();
    assert!(answer.contains("could not be opened"), "{answer}");
    agent.ends(Outcome::Completed);

    // It holds for as long as the session.
    drop(agent);
    let bench = bench.restart();
    bench.say(session, "Once more");
    let agent = bench.stage.enter();
    agent.begins();
    let answer = agent.calls("browser_open", open).unwrap_err();
    assert!(answer.contains("could not be opened"), "{answer}");
}

#[test]
fn a_file_is_uploaded_once_the_user_agrees() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    let folder = fs::canonicalize(bench.folder.path().join("work")).unwrap();
    fs::write(folder.join("notes.txt"), "some notes").unwrap();
    let page = agent.opens(&Site::shared().page("files"));
    let element = agent.finds(page, "button \"Attachment");
    let upload = json!({"page": page, "element": element, "files": ["notes.txt"]});
    agent.calls("browser_upload", upload.clone()).unwrap_err();
    let notes = Permit::Upload {
        files: vec![folder.join("notes.txt")],
        to: "127.0.0.1".into(),
    };
    assert_eq!(wishes(&bench.now()), [Wish::Permit(notes.clone())]);
    bench.does(permit(session, notes, true));
    assert!(agent.begins().contains("allows you to upload"));
    agent.calls("browser_upload", upload).unwrap();
}

#[test]
fn an_agent_gives_a_page_to_the_user_and_hears_when_it_is_back() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    bench.say(session, "Order a coffee");
    agent.begins();
    let page = agent.opens(&Site::shared().page("form"));
    let reason = "Pay, please.";
    let hand_over = json!({"page": page, "reason": reason});
    agent.calls("browser_hand_over", hand_over).unwrap();
    let reason = Some(reason.into());
    assert_eq!(wishes(&bench.now()), [Wish::Page { page, reason }]);
    agent.ends(Outcome::Completed);
    a_while();
    assert!(agent.is_left_alone());

    bench.does(SessionCommand::HandBack { session, page });
    let told = agent.begins();
    assert!(
        told.contains(&format!("Page {} is yours again", page.0)),
        "{told}"
    );
    assert_eq!(wishes(&bench.now()), []);
    let page = PageId(page.0 + 1);
    let unknown = bench.tries(SessionCommand::HandBack { session, page });
    assert_eq!(unknown, Err(Refused::Gone));
}

#[test]
fn an_agent_whose_page_was_taken_hears_when_it_is_back_if_it_wanted_it() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    let page = agent.opens(&Site::shared().page("form"));
    let element = agent.finds(page, "textbox \"Name");
    let click = json!({"page": page, "element": element});

    // The user plays with it while nobody else needs it.
    take_over(&bench, page);
    bench.engine.browser().hand_back(page);
    a_while();
    assert!(agent.is_left_alone());

    bench.say(session, "Order a coffee");
    agent.begins();
    take_over(&bench, page);
    let refused = agent.calls("browser_click", click.clone()).unwrap_err();
    assert!(refused.contains("the user has control"), "{refused}");
    agent
        .calls("browser_snapshot", json!({"page": page}))
        .unwrap();
    agent.ends(Outcome::Completed);
    let reason = None;
    assert_eq!(wishes(&bench.now()), [Wish::Page { page, reason }]);
    bench.engine.browser().hand_back(page);
    agent.begins();
    agent.calls("browser_click", click.clone()).unwrap();

    take_over(&bench, page);
    agent.calls("browser_click", click).unwrap_err();
    agent.ends(Outcome::Completed);
    bench.engine.browser().close(page);
    let told = agent.begins();
    assert!(told.contains("is closed"), "{told}");
}

#[test]
fn a_page_does_not_outlive_mia_and_whoever_waits_for_it_hears_that() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    let page = agent.opens(&Site::shared().page("form"));
    let hand_over = json!({"page": page, "reason": "Sign in, please."});
    agent.calls("browser_hand_over", hand_over).unwrap();
    let bench = bench.after_power_cut();
    let agent = bench.stage.enter();
    let told = agent.begins();
    assert!(told.contains("is closed"), "{told}");
    assert_eq!(wishes(&bench.now()), []);
    let tabs = agent.calls("browser_tabs", json!({})).unwrap();
    assert_eq!(tabs, r#"{"pages":[]}"#);
    assert!(bench.now().session(session).is_some());
}

#[test]
fn a_worker_may_wait_for_the_user_and_leaves_no_page_behind() {
    let bench = Bench::new();
    bench.repository("shop");
    let (_, home) = bench.busy_bot("Ada");
    let job = json!({"project": "shop", "task": "Try the checkout"});
    home.calls("start_worker", job).unwrap();
    let agent = bench.stage.enter();
    let worker = bench.worker("Try the checkout");
    agent.begins();
    let page = agent.opens(&Site::shared().page("form"));
    let hand_over = json!({"page": page, "reason": "Pay, please."});
    agent.calls("browser_hand_over", hand_over).unwrap();
    agent.ends(Outcome::Completed);
    a_while();
    assert!(agent.is_left_alone(), "nobody misses its report yet");
    bench.engine.browser().hand_back(page);
    agent.begins();
    let private = json!({"address": "http://10.1.2.3/"});
    agent.calls("browser_open", private).unwrap_err();
    let report = json!({"succeeded": true, "text": "It works."});
    agent.calls("report", report).unwrap();
    assert_eq!(wishes(&bench.now()), [], "its job is over");
    agent.ends(Outcome::Completed);
    agent.leaves();
    eventually(|| bench.engine.browser().pages(worker).is_empty());
}

#[test]
fn a_bot_can_be_without_the_browser() {
    let bench = Bench::new();
    let (bot, home) = bench.busy_bot("Ada");
    let session = bench.home(bot);
    assert!(home.setup.instructions.contains("browser_hand_over"));
    home.opens(&Site::shared().page("form"));
    let known = bench.now().bot(bot).unwrap().clone();
    bench.does(BotCommand::Edit(Bot {
        browser: false,
        ..known
    }));
    let refused = home.calls("browser_tabs", json!({})).unwrap_err();
    assert!(refused.contains("overview"), "{refused}");
    eventually(|| bench.engine.browser().pages(session).is_empty());

    home.ends(Outcome::Completed);
    home.leaves();
    let home = bench.stage.enter();
    assert!(!home.setup.instructions.contains("browser_"));
    home.calls("browser_tabs", json!({})).unwrap_err();
}

#[test]
fn logins_last_in_the_projects_whose_user_wants_that() {
    let bench = Bench::new();
    let visit = |project, query: &str| {
        let new = bench.new_session(project);
        let session = new.id;
        bench.does(SessionCommand::Start(new));
        let agent = bench.stage.enter();
        let page = agent.opens(&Site::shared().page(&format!("cookie{query}")));
        let shown = agent
            .calls("browser_snapshot", json!({"page": page}))
            .unwrap();
        bench.does(SessionCommand::Delete(session));
        agent.leaves();
        shown.contains("known=yes")
    };
    let login = "?known=yes;%20Max-Age=900";
    let (shop, bank) = (bench.project("shop", true), bench.project("bank", true));
    let project = shop;
    bench.does(ProjectCommand::KeepLogins {
        project,
        keep: true,
    });
    for (project, lasts) in [(shop, true), (bank, false)] {
        visit(project, login);
        assert_eq!(visit(project, ""), lasts);
    }
}
