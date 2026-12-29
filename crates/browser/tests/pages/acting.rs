//! What an agent does to a page.

use std::{fs, path::PathBuf};

use mia_browser::{Action, Event, Input, Key, PageId, Refusal, Rules, Size, Until};
use mia_domain::Permit;
use serde_json::{Value, json};

use crate::common::{Agent, PLENTY, Site, browser, eventually, folder};

fn fill(agent: &Agent, page: PageId, field: &str, text: &str) -> Result<Value, Refusal> {
    let element = agent.find(page, field);
    let answer = agent.act(Action::Fill {
        page,
        element,
        text: text.into(),
    });
    answer.map(|mut answer| answer["untrusted_value"].take())
}

fn press(agent: &Agent, page: PageId, key: &str) -> Result<Value, Refusal> {
    agent.act(Action::Press {
        page,
        key: key.into(),
    })
}

#[test]
fn a_form_is_filled_in_and_sent() {
    let agent = Agent::new(browser());
    let page = agent.open(Site::shared().page("form"));
    assert_eq!(
        fill(&agent, page, "textbox \"Name", "王小明"),
        Ok("王小明".into())
    );
    assert_eq!(
        fill(&agent, page, "textbox \"Password", "open sesame"),
        Ok(Value::Null)
    );
    assert_eq!(
        fill(&agent, page, "textbox \"Note", "第一行\nline 2"),
        Ok("第一行\nline 2".into())
    );
    let city = agent.find(page, "combobox \"City");
    let select = |value: &str| {
        agent.act(Action::Select {
            page,
            element: city,
            options: vec![value.into()],
        })
    };
    let answer = select("上海").unwrap();
    assert_eq!(answer["untrusted_selected"], json!(["上海"]));
    assert!(matches!(select("东京"), Err(Refusal::NotUsable { element, .. }) if element == city));
    agent.click(page, "checkbox \"Gift wrap").unwrap();
    let outline = agent.outline(page);
    assert!(outline.contains("checked=true"), "{outline}");
    assert!(!outline.contains("open sesame"), "{outline}");

    agent.click(page, "button \"Send").unwrap();
    let saved = Until::Script("result.textContent".into());
    let wait = Action::Wait {
        page,
        until: saved,
        limit: PLENTY,
    };
    agent.act(wait).unwrap();
    let sent = agent.evaluate(page, "JSON.parse(result.textContent)");
    let expected = json!({
        "name": "王小明",
        "password": "open sesame",
        "city": "sh",
        "gift": "on",
        "note": "第一行\nline 2",
        "locked": "fixed",
    });
    assert_eq!(sent, expected);
}

#[test]
fn every_kind_of_field_takes_text_or_says_why_not() {
    let agent = Agent::new(browser());
    let page = agent.open(Site::shared().page("fields"));
    assert_eq!(
        fill(&agent, page, "Date \"Day", "2026-12-23"),
        Ok("2026-12-23".into())
    );
    assert_eq!(
        fill(&agent, page, "spinbutton \"Amount", "42"),
        Ok("42".into())
    );
    assert_eq!(fill(&agent, page, "textbox \"Letter", ""), Ok("".into()));
    assert_eq!(
        fill(&agent, page, "textbox \"Rich", "新的文字"),
        Ok("新的文字".into())
    );
    for (field, text) in [
        ("Date \"Day", "tomorrow"),
        ("checkbox \"Agree", "yes"),
        ("textbox \"Fixed", "loose"),
        ("textbox \"Off", "on"),
    ] {
        let answer = fill(&agent, page, field, text);
        assert!(
            matches!(answer, Err(Refusal::NotUsable { .. })),
            "{field}: {answer:?}"
        );
    }
}

#[test]
fn keys_reach_the_element_that_has_the_focus() {
    let agent = Agent::new(browser());
    let page = agent.open(Site::shared().page("fields"));
    fill(&agent, page, "textbox \"Search", "browser").unwrap();
    for key in [
        "Control+a",
        "Backspace",
        "m",
        "I",
        "a",
        "ArrowLeft",
        "é",
        "中",
        "Enter",
    ] {
        press(&agent, page, key).unwrap();
    }
    assert_eq!(agent.evaluate(page, "out.textContent"), "searched mIé中a");
    assert_eq!(
        press(&agent, page, "Return"),
        Err(Refusal::UnknownKey("Return".into()))
    );
}

#[test]
fn an_element_is_pressed_only_if_a_user_could_do_it() {
    let agent = Agent::new(browser());
    let page = agent.open(Site::shared().page("fields"));
    let behind = agent.find(page, "button \"Behind");
    let covered = Refusal::Covered {
        element: behind,
        by: "<div class=\"veil\">".into(),
    };
    let click = |element| agent.act(Action::Click { page, element }).map(drop);
    assert_eq!(click(behind), Err(covered));
    let tiny = agent.find(page, "button \"Tiny");
    assert!(matches!(click(tiny), Err(Refusal::NotUsable { .. })));

    let vanishing = agent.find(page, "button \"Vanish");
    assert_eq!(click(vanishing), Ok(()));
    assert_eq!(click(vanishing), Err(Refusal::StaleRef(vanishing)));
    assert_eq!(click(9_999), Err(Refusal::StaleRef(9_999)));
    // The same place in another document is another element.
    agent
        .act(Action::Open {
            address: Site::shared().page("fields"),
            page: Some(page),
        })
        .unwrap();
    assert_eq!(click(behind), Err(Refusal::StaleRef(behind)));
    assert!(agent.find(page, "button \"Behind") > 0);
}

#[test]
fn frames_of_other_sites_can_be_used_like_the_page() {
    let agent = Agent::new(browser());
    let page = agent.open(Site::shared().page("frames"));
    let elsewhere = Site::shared().elsewhere("inner");
    agent.evaluate(
        page,
        &format!("new Promise(done => {{ other.onload = done; other.src = '{elsewhere}' }})"),
    );
    let outline = agent.outline(page);
    let numbers = |start: &str| -> Vec<u32> {
        let lines = outline.lines().filter(|line| line.contains(start));
        lines
            .map(|line| crate::common::number(line, start))
            .collect()
    };
    let (fields, buttons) = (numbers("textbox \"Code"), numbers("button \"Apply"));
    assert_eq!((fields.len(), buttons.len()), (2, 2), "{outline}");
    for (field, button) in fields.into_iter().zip(buttons) {
        let text = format!("码 {field}");
        agent
            .act(Action::Fill {
                page,
                element: field,
                text,
            })
            .unwrap();
        agent
            .act(Action::Click {
                page,
                element: button,
            })
            .unwrap();
    }
    let outline = agent.outline(page);
    for host in ["127.0.0.1", "localhost"] {
        let received = outline
            .lines()
            .find(|line| line.contains(&format!("at {host}")));
        assert!(
            received.is_some_and(|line| line.contains("received 码")),
            "{outline}"
        );
    }
}

#[test]
fn the_page_and_boxes_in_it_scroll() {
    let agent = Agent::new(browser());
    let page = agent.open(Site::shared().page("long"));
    let scroll = |element, down| {
        let answer = agent.act(Action::Scroll {
            page,
            element,
            down,
        });
        answer.unwrap()["scrolled"]["top"].as_i64().unwrap()
    };
    assert_eq!(scroll(None, 500.0), 500);
    assert_eq!(scroll(None, -200.0), 300);
    agent.evaluate(page, "document.body.insertAdjacentHTML('afterbegin', `<div id=box style='height:100px;overflow:auto'><button>In a box</button><div style='height:900px'></div></div>`)");
    let inside = agent.find(page, "button \"In a box");
    assert_eq!(scroll(Some(inside), 150.0), 150);
    assert_eq!(agent.evaluate(page, "box.scrollTop"), 150);
}

#[test]
fn a_script_returns_its_value_or_its_mistake() {
    let agent = Agent::new(browser());
    let page = agent.open(Site::shared().page("form"));
    assert_eq!(
        agent.evaluate(page, "({ a: [1, '二'] })"),
        json!({ "a": [1, "二"] })
    );
    assert_eq!(
        agent.evaluate(page, "Promise.resolve(document.title)"),
        "Order form"
    );
    assert_eq!(agent.evaluate(page, "undefined"), Value::Null);
    let answer = agent.act(Action::Evaluate {
        page,
        script: "null.nothing".into(),
    });
    assert!(matches!(answer, Err(Refusal::Script(text)) if text.contains("TypeError")));
}

#[test]
fn a_page_that_hangs_can_be_opened_again() {
    let agent = Agent::new(browser());
    let page = agent.open(Site::shared().page("fields"));
    assert_eq!(
        agent.click(page, "button \"Hang"),
        Err(Refusal::Unresponsive)
    );
    let address = Site::shared().page("form");
    agent
        .act(Action::Open {
            address,
            page: Some(page),
        })
        .unwrap();
    assert!(agent.outline(page).contains("Gift wrap"));
}

#[test]
fn files_are_uploaded_from_the_sessions_folder_once_the_user_agrees() {
    let folder = folder();
    let notes = folder.join("笔记.txt");
    fs::write(&notes, "hello upload").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("/etc/passwd", folder.join("link.txt")).unwrap();
    let rules = Rules {
        folder: folder.clone(),
        ..Rules::default()
    };
    let agent = Agent::with_rules(browser(), rules);
    let page = agent.open(Site::shared().page("files"));
    let field = agent.find(page, "button \"Attachment");
    let upload = |element, file: PathBuf| {
        agent.act(Action::Upload {
            page,
            element,
            files: vec![file],
        })
    };
    for outside in [
        "/etc/passwd".into(),
        folder.join("link.txt"),
        folder.join("none.txt"),
        folder.join("../x"),
    ] {
        let answer = upload(Some(field), outside.clone());
        assert_eq!(answer, Err(Refusal::OutsideFolder(outside)));
    }
    let permit = Permit::Upload {
        files: vec![notes.clone()],
        to: "127.0.0.1".into(),
    };
    let asked = Err(Refusal::NeedsPermit(permit.clone()));
    assert_eq!(upload(Some(field), notes.clone()), asked);
    agent.allow(permit);
    let button = agent.find(page, "button \"Upload");
    assert!(matches!(
        upload(Some(button), notes.clone()),
        Err(Refusal::NotUsable { .. })
    ));
    assert_eq!(upload(None, notes.clone()), Err(Refusal::NoFilesWanted));

    // A page may ask for files in answer to a press.
    let answer = agent
        .act(Action::Click {
            page,
            element: field,
        })
        .unwrap();
    assert_eq!(answer["page"]["wants_files"], true);
    let answer = upload(None, notes).unwrap();
    assert_eq!(answer["page"].get("wants_files"), None);
    agent
        .act(Action::Click {
            page,
            element: button,
        })
        .unwrap();
    let sent = eventually(|| {
        let text = agent.evaluate(page, "out.textContent");
        text.as_str()
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    });
    assert!(
        sent.contains("笔记.txt") && sent.contains("hello upload"),
        "{sent}"
    );
}

#[test]
fn a_download_ends_up_in_the_sessions_own_folder() {
    let agent = Agent::new(browser());
    let page = agent.open(Site::shared().page("files"));
    let report = Site::shared().page("report");
    agent.click(page, "link \"Download report").unwrap();
    let answer = agent.act(Action::Open {
        address: report.clone(),
        page: Some(page),
    });
    assert_eq!(answer.unwrap()["downloading"], true);
    let arrived = |event: &Event| match event {
        Event::Downloaded(session, file) if *session == agent.session => Some(file.clone()),
        _ => None,
    };
    let files = [agent.wait_for(arrived), agent.wait_for(arrived)];
    let mut names = files
        .each_ref()
        .map(|file| file.file_name().unwrap().to_owned());
    names.sort();
    assert_eq!(names, ["报告 (2).csv", "报告.csv"]);
    for file in &files {
        assert_eq!(fs::read_to_string(file).unwrap(), "id,name\n1,甲\n");
    }
    let answer = agent.act(Action::Downloads).unwrap();
    let listed = answer["downloads"].as_array().unwrap();
    assert_eq!(listed.len(), 2);
    assert_eq!(
        (&listed[0]["address"], &listed[0]["state"]),
        (&report.into(), &"completed".into())
    );
    assert!(
        files
            .iter()
            .any(|file| listed[0]["file"] == file.to_str().unwrap())
    );
    assert_eq!(
        agent.evaluate(page, "document.title"),
        "Files",
        "the page is still there"
    );
}

#[test]
fn an_action_ends_at_once_when_the_user_takes_over() {
    let agent = Agent::new(browser());
    let page = agent.open(Site::shared().page("fields"));
    agent.evaluate(page, "window.began = 0; 0");
    let endless = agent.start(Action::Evaluate {
        page,
        script: "began = 1, new Promise(() => {})".into(),
    });
    let began = Until::Script("began".into());
    agent
        .act(Action::Wait {
            page,
            until: began,
            limit: PLENTY,
        })
        .unwrap();
    let size = Size {
        width: 900,
        height: 600,
        scale: 1.0,
    };
    let view = agent.browser.view(page, size).unwrap();
    view.input(Input::KeyDown(Key::parse("Escape").unwrap()));
    assert_eq!(endless.recv().unwrap(), Err(Refusal::UserHasControl(page)));
}
