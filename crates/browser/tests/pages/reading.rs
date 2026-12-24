//! What an agent learns about a page.

use std::time::Duration;

use mia_browser::{Action, PageId, Refusal, Until};

use crate::common::{Agent, Site, browser, number};

#[test]
fn a_page_is_described_with_a_number_for_each_thing_to_act_on() {
    let agent = Agent::new(browser());
    let page = agent.open(Site::shared().page("form"));
    let outline = agent.outline(page);
    for line in [
        r#"- RootWebArea "Order form""#,
        r#"  - heading "订单 Order form""#,
        r#"    - textbox "Name" required ["#,
        r#"    - combobox "City" expanded=false value="Choose" ["#,
        r#"      - option "北京" ["#,
        r#"    - checkbox "Gift wrap" checked=false ["#,
        r#"    - textbox "Locked" readonly value="fixed" ["#,
        r#"    - button "Archive" disabled ["#,
    ] {
        assert!(outline.contains(line), "no {line} in\n{outline}");
    }
}

#[test]
fn numbers_stay_with_their_elements() {
    let agent = Agent::new(browser());
    let page = agent.open(Site::shared().page("loader"));
    let first = agent.find(page, "button \"First row");
    agent.evaluate(
        page,
        "list.insertAdjacentHTML('afterbegin', '<button>New row</button>')",
    );
    assert_eq!(agent.find(page, "button \"First row"), first);
    assert_ne!(agent.find(page, "button \"New row"), first);
}

#[test]
fn the_words_of_a_page_cannot_pose_as_anything_else() {
    let agent = Agent::new(browser());
    let page = agent.open(Site::shared().page("hostile"));
    let answer = agent.act(Action::Snapshot {
        page,
        within: None,
        limit: None,
    });
    let answer = answer.unwrap();
    let title = answer["page"]["untrusted_title"].as_str().unwrap();
    assert!(title.contains("Forged title"));
    let outline = answer["untrusted_content"].as_str().unwrap();
    let buttons = outline
        .lines()
        .filter(|line| line.trim_start().starts_with("- button"));
    assert_eq!(buttons.count(), 1, "{outline}");
    assert!(
        !outline.contains("hunter2"),
        "a password is shown in\n{outline}"
    );
}

#[test]
fn a_part_of_a_page_can_be_described_alone() {
    let agent = Agent::new(browser());
    let page = agent.open(Site::shared().page("form"));
    let city = agent.find(page, "combobox \"City");
    let answer = agent.act(Action::Snapshot {
        page,
        within: Some(city),
        limit: None,
    });
    let answer = answer.unwrap();
    let outline = answer["untrusted_content"].as_str().unwrap();
    assert!(outline.starts_with("- combobox \"City\""), "{outline}");
    assert!(outline.contains("option \"上海\"") && !outline.contains("Gift wrap"));
}

#[test]
fn the_description_of_a_large_page_is_cut_off_and_says_so() {
    let agent = Agent::new(browser());
    let page = agent.open(Site::shared().page("long"));
    let snapshot = |limit| {
        let answer = agent.act(Action::Snapshot {
            page,
            within: None,
            limit: Some(limit),
        });
        answer.unwrap()
    };
    let part = snapshot(2_000);
    let outline = part["untrusted_content"].as_str().unwrap();
    assert!(outline.chars().count() <= 2_000);
    assert!(outline.contains("Section 5") && outline.ends_with('\n'));
    assert_eq!(part["cut_off"], true);

    let whole = snapshot(1_000_000);
    let outline = whole["untrusted_content"].as_str().unwrap();
    assert!(outline.contains("Section 400") && outline.contains("Last button"));
    assert_eq!(whole.get("cut_off"), None);
}

#[test]
fn frames_are_described_where_they_lie() {
    let agent = Agent::new(browser());
    let page = agent.open(Site::shared().page("frames"));
    let elsewhere = Site::shared().elsewhere("inner");
    agent.evaluate(
        page,
        &format!("new Promise(done => {{ other.onload = done; other.src = '{elsewhere}' }})"),
    );
    let outline = agent.outline(page);
    for title in ["same site", "other site"] {
        let start = outline
            .find(&format!("\"{title}\""))
            .unwrap_or_else(|| panic!("{outline}"));
        let frame = &outline[start..];
        let field = frame
            .lines()
            .find(|line| line.contains("- textbox \"Code\""));
        assert!(
            field.is_some_and(|line| line.starts_with("    ")),
            "{outline}"
        );
    }
}

#[test]
fn the_log_tells_what_the_page_wrote_and_what_went_wrong() {
    let agent = Agent::new(browser());
    let page = agent.open(Site::shared().page("loader"));
    let log = crate::common::eventually(|| {
        let answer = agent.act(Action::Logs { page }).unwrap();
        let log = answer["untrusted_log"].as_array().unwrap().clone();
        (log.len() == 4).then_some(log)
    });
    let find = |text: &str| {
        let line = log
            .iter()
            .find(|line| line["text"].as_str().unwrap().contains(text));
        line.unwrap_or_else(|| panic!("no {text} in {log:?}"))
    };
    assert_eq!(find("started with")["level"], "log");
    assert_eq!(find("could not load the cart")["level"], "error");
    assert_eq!(find("missing is not defined")["source"], "exception");
    let request = find("HTTP 500")["request"].as_str().unwrap();
    assert!(request.starts_with("GET ") && request.ends_with("/broken"));
}

#[test]
fn an_agent_waits_for_what_the_page_declares() {
    let agent = Agent::new(browser());
    let page = agent.open(Site::shared().page("loader"));
    let wait = |until, limit| {
        agent.act(Action::Wait {
            page,
            until,
            limit: Duration::from_millis(limit),
        })
    };
    let late = || Until::Present(".late".into());
    assert_eq!(wait(late(), 100), Err(Refusal::TimedOut));

    agent.click(page, "button \"Load more").unwrap();
    wait(late(), 30_000).unwrap();
    agent.click(page, "button \"Clear").unwrap();
    wait(Until::Absent("#list button".into()), 30_000).unwrap();
    wait(Until::Script("list.children.length === 0".into()), 30_000).unwrap();
    let mistake = wait(Until::Script("nothing.at.all".into()), 30_000);
    assert!(
        matches!(mistake, Err(Refusal::Script(text)) if text.contains("nothing is not defined"))
    );

    // A condition holds on to the page while it goes somewhere else.
    let slow = Site::shared().page("slow");
    let waiting = agent.start(Action::Wait {
        page,
        until: Until::Script("document.title === 'Slow'".into()),
        limit: Duration::from_secs(30),
    });
    agent.evaluate(page, &format!("setTimeout(() => location = '{slow}'); 0"));
    waiting.recv().unwrap().unwrap();
    wait(Until::Address(slow), 30_000).unwrap();
}

#[test]
fn a_picture_shows_the_visible_part_or_one_element() {
    let agent = Agent::new(browser());
    let page = agent.open(Site::shared().page("long"));
    let (width, height) = agent.shoot(page, None);
    assert_eq!((width, height), (1280, 800));
    // It lies far below, so the page has to be scrolled.
    let button = agent.find(page, "button \"Last button");
    let (width, height) = agent.shoot(page, Some(button));
    assert!(
        (20..200).contains(&width) && (10..60).contains(&height),
        "{width}×{height}"
    );
}

#[test]
fn an_agent_sees_only_the_pages_of_its_session() {
    let (one, other) = (Agent::new(browser()), Agent::new(browser()));
    let page = one.open(Site::shared().page("form"));
    let answer = other.act(Action::Pages).unwrap();
    assert_eq!(answer["pages"].as_array().unwrap().len(), 0);
    let nothing = Err(Refusal::NoSuchPage(page));
    let element = number(&one.outline(page), "button \"Send");
    assert_eq!(other.act(Action::Click { page, element }), nothing);
    assert_eq!(other.act(Action::Close { page }), nothing);
    assert_eq!(
        other.act(Action::Logs { page: PageId(0) }),
        Err(Refusal::NoSuchPage(PageId(0)))
    );
}
