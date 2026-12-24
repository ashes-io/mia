//! Pages that come and go, and where they may go.

use std::path::Path;

use mia_browser::{Action, Approval, Control, Event, Refusal, Rules};
use mia_domain::PermissionMode;

use crate::common::{Agent, Site, browser, id};

#[test]
fn opening_a_page_waits_until_it_has_loaded() {
    let agent = Agent::new(browser());
    let answer = agent.act(Action::Open {
        address: Site::shared().page("slow"),
        page: None,
    });
    let answer = answer.unwrap();
    assert_eq!(answer["page"]["untrusted_title"], "Slow");
    assert_eq!(answer["page"]["http_status"], 200);
    assert_eq!(answer["page"].get("loading"), None);
    let page = id(&answer["page"]);
    agent.wait_for(|event| (*event == Event::Opened(agent.session, page)).then_some(()));

    // The same page can go on to another address.
    let answer = agent.act(Action::Open {
        address: Site::shared().page("broken#part"),
        page: Some(page),
    });
    let answer = answer.unwrap();
    assert_eq!(
        answer["page"]["address"],
        Site::shared().page("broken#part")
    );
    assert_eq!(
        (id(&answer["page"]), &answer["page"]["http_status"]),
        (page, &500.into())
    );
    let pages = agent.pages();
    assert_eq!(pages.len(), 1);
    assert_eq!(
        (pages[0].title.as_str(), pages[0].can_go_back),
        ("Broken", true)
    );

    agent.act(Action::Close { page }).unwrap();
    assert_eq!(agent.pages(), []);
}

#[test]
fn a_page_behind_a_password_of_the_protocol_shows_what_it_shows_to_strangers() {
    let agent = Agent::new(browser());
    let answer = agent.act(Action::Open {
        address: Site::shared().page("locked"),
        page: None,
    });
    let page = &answer.unwrap()["page"];
    assert_eq!(
        (&page["untrusted_title"], &page["http_status"]),
        (&"Locked".into(), &401.into())
    );
}

#[test]
fn a_page_that_another_opens_belongs_to_the_same_session() {
    let agent = Agent::new(browser());
    let opener = agent.open(Site::shared().page("tabs"));
    for link in [
        "link \"Open the form beside this",
        "link \"Open the form with an opener",
        "button \"Open a window",
    ] {
        let answer = agent.click(opener, link).unwrap();
        let opened = &answer["opened"][0];
        assert_eq!(opened["opened_by"], opener.0, "{link}");
        let page = id(opened);
        agent.wait_for(|event| (*event == Event::Opened(agent.session, page)).then_some(()));
        // Both can be used, although one lies behind the other.
        assert!(agent.outline(page).contains("- textbox"));
        agent.click(opener, "button \"Count").unwrap();
        assert_eq!(agent.evaluate(page, "document.visibilityState"), "visible");
    }
    assert_eq!(agent.evaluate(opener, "count.textContent"), "3");
    assert_eq!(agent.pages().len(), 4);
}

#[test]
fn sessions_share_no_cookies() {
    let site = Site::shared();
    let (one, other) = (Agent::new(browser()), Agent::new(browser()));
    let page = one.open(site.page("cookie?who=one"));
    let answer = one.act(Action::Open {
        address: site.page("cookie"),
        page: Some(page),
    });
    answer.unwrap();
    assert!(one.outline(page).contains("who=one"));
    let page = other.open(site.page("cookie"));
    assert!(!other.outline(page).contains("who"));
}

#[test]
fn an_address_that_does_not_answer_leaves_no_page() {
    let agent = Agent::new(browser());
    let address = "http://127.0.0.1:1/".to_owned();
    let answer = agent.act(Action::Open {
        address: address.clone(),
        page: None,
    });
    let reason = "net::ERR_UNSAFE_PORT".to_owned();
    assert_eq!(answer, Err(Refusal::NotOpened { address, reason }));
    assert_eq!(agent.pages(), []);
}

#[test]
fn only_the_web_can_be_opened() {
    let agent = Agent::new(browser());
    for address in [
        "file:///etc/passwd",
        "chrome://settings",
        "javascript:alert(1)",
        "mailto:a@b.c",
    ] {
        let answer = agent.act(Action::Open {
            address: address.into(),
            page: None,
        });
        assert_eq!(answer, Err(Refusal::OtherProgram(address.into())));
    }
    // A page has no more power than its agent.
    let page = agent.open(Site::shared().page("links"));
    for (link, address) in [
        ("Write", "mailto:a@b.c"),
        ("Call", "tel:123"),
        ("Read", "file:///etc/passwd"),
    ] {
        let answer = agent.click(page, &format!("link \"{link}"));
        assert_eq!(answer, Err(Refusal::OtherProgram(address.into())), "{link}");
        let event = Event::LedOut(page, address.into());
        agent.wait_for(|told| (*told == event).then_some(()));
        assert!(
            agent.outline(page).contains("Links"),
            "the page is still there"
        );
    }
}

#[test]
fn the_user_is_asked_before_a_page_of_a_private_network_opens() {
    let agent = Agent::new(browser());
    let needed = Approval::PrivateHost {
        host: "10.1.2.3".into(),
    };
    let asked = Err(Refusal::NeedsApproval(needed.clone()));
    let open = |address: String| {
        agent.act(Action::Open {
            address,
            page: None,
        })
    };
    assert_eq!(open("http://10.1.2.3/admin".into()), asked);
    // It is no way around this to be led there.
    let detour = Site::shared().page("go?http://10.1.2.3/admin");
    assert_eq!(open(detour), asked);
    let page = agent.open(Site::shared().page("links"));
    assert_eq!(agent.click(page, "link \"Router"), asked);
    assert!(
        agent.outline(page).contains("Links"),
        "the page is still there"
    );

    // There is no network here, so an address that is allowed does not answer.
    agent.browser.allow(agent.session, needed);
    assert!(matches!(
        open("http://10.1.2.3/".into()),
        Err(Refusal::NotOpened { .. })
    ));
    let other = Agent::new(browser());
    let answer = other.act(Action::Open {
        address: "http://10.1.2.3/".into(),
        page: None,
    });
    assert_eq!(answer, asked, "it holds for one session");
    let rules = Rules {
        permissions: PermissionMode::FullAccess,
        ..Rules::default()
    };
    let trusted = Agent::with_rules(browser(), rules);
    let answer = trusted.act(Action::Open {
        address: "http://10.1.2.3/".into(),
        page: None,
    });
    assert!(matches!(answer, Err(Refusal::NotOpened { .. })));
}

#[test]
fn a_dialog_holds_the_page_until_it_is_answered() {
    let agent = Agent::new(browser());
    let page = agent.open(Site::shared().page("dialog"));
    let answer = agent.click(page, "button \"Prompt").unwrap();
    let dialog = &answer["page"]["dialog"];
    assert_eq!(
        (&dialog["kind"], &dialog["untrusted_message"]),
        (&"prompt".into(), &"New name".into())
    );
    let known = agent.pages()[0].dialog.clone().unwrap();
    assert_eq!(known.suggested, "draft");
    let refused = agent.act(Action::Snapshot {
        page,
        within: None,
        limit: None,
    });
    assert_eq!(refused, Err(Refusal::DialogOpen(known)));

    let answer = |accept, text: Option<&str>| {
        agent.act(Action::Dialog {
            page,
            accept,
            text: text.map(str::to_owned),
        })
    };
    answer(true, Some("最终版")).unwrap();
    assert_eq!(agent.evaluate(page, "out.textContent"), "prompt 最终版");
    assert_eq!(answer(true, None), Err(Refusal::NoDialog));
    agent.click(page, "button \"Confirm").unwrap();
    answer(false, None).unwrap();
    assert_eq!(agent.evaluate(page, "out.textContent"), "confirm false");
}

#[test]
fn a_session_takes_its_pages_and_files_with_it() {
    let agent = Agent::new(browser());
    let page = agent.open(Site::shared().page("files"));
    agent.click(page, "link \"Download report").unwrap();
    let file = agent.wait_for(|event| match event {
        Event::Downloaded(session, file) if *session == agent.session => Some(file.clone()),
        _ => None,
    });
    assert!(file.exists());
    agent.browser.end_session(agent.session);
    crate::common::eventually(|| {
        (agent.pages().is_empty() && !Path::new(&file).exists()).then_some(())
    });
}

#[test]
fn an_agent_can_give_a_page_to_the_user_and_gets_it_back() {
    let agent = Agent::new(browser());
    let page = agent.open(Site::shared().page("form"));
    let reason = "Please log in".to_owned();
    let answer = agent.act(Action::HandOver {
        page,
        reason: reason.clone(),
    });
    assert_eq!(answer.unwrap()["page"]["control"], "user");
    let event = Event::HandedOver(agent.session, page, reason.clone());
    agent.wait_for(|told| (*told == event).then_some(()));
    let control = Control::User {
        asked: Some(reason),
    };
    assert_eq!(agent.pages()[0].control, control);

    let element = agent.find(page, "button \"Send");
    let click = || agent.act(Action::Click { page, element });
    assert_eq!(
        click(),
        Err(Refusal::UserHasControl),
        "looking works, acting does not"
    );
    agent.browser.hand_back(page);
    agent.wait_for(|event| (*event == Event::HandedBack(agent.session, page)).then_some(()));
    click().unwrap();
}
