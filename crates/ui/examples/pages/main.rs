//! mia's window with a page of a small site on this machine, in a real browser. It writes down
//! every title that the page has. That of the page `echo` is what has been typed into it.
//! Usage: pages [<page of the site>] [<what the window remembers, as JSON>]

use std::{rc::Rc, sync::Arc, thread};

use gpui_kit::*;
use mia_browser::{Action, Browser, Event};
use mia_domain::Matter;
use mia_ui::{ActiveLanguage as _, Assets, MainWindow};
use serde_json::{Value, json};

mod real;
#[path = "../../tests/sample/mod.rs"]
#[allow(dead_code, unused_imports, reason = "tests use the rest of it")]
mod sample;
#[path = "../../../browser/tests/common/site.rs"]
#[allow(dead_code, reason = "tests visit more of it")]
mod site;

use real::Real;
use sample::Backstage;

const SESSION: u128 = 13;

const ECHO: &str = r#"<!doctype html><meta charset="utf-8"><title></title>
<style>body { margin: 0 } textarea { width: 100vw; height: 100vh; font-size: 24px; border: 0 }</style>
<textarea oninput="document.title = value"></textarea>"#;

fn main() {
    let mut arguments = std::env::args().skip(1);
    let page = arguments.next().unwrap_or_else(|| "echo".into());
    let memory = arguments.next().unwrap_or_else(|| "{}".into());
    let mut memory: Value = serde_json::from_str(&memory).expect("it is JSON");
    memory["panes"] = sample::panes(&[&[SESSION]]);
    memory["panel"] = json!("Browser");
    memory["side_open"] = json!(true);
    // It closes without a question, though agents work.
    memory["knows_mia_goes_on"] = json!(true);

    let site = site::Site::shared();
    site.put("echo", ECHO);
    let folder = std::env::temp_dir().join(format!("mia-pages-{}", std::process::id()));
    let browser = Arc::new(Browser::new(folder.clone()));
    write_titles(&browser);
    let address = site.page(&page);
    let open = Action::Open {
        address,
        page: None,
    };
    browser.act(sample::id(SESSION), open, |opened| {
        opened.expect("the page opens");
    });

    let behind = browser.clone();
    application().with_assets(Assets).run(move |cx| {
        mia_ui::init(cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        let l = cx.language();
        let mut workbench = sample::workbench(l);
        workbench.settings.insert("window".into(), memory);
        let mut backstage = Backstage::with(sample::talks(l));
        backstage.real_browser = Some(Rc::new(Real(behind)));
        let session = Matter::Session(sample::id(SESSION));
        MainWindow::open(Ok(Arc::new(workbench)), backstage, Some(session), cx)
            .detach_and_log_err(cx);
    });

    // Closing the window leaves no program behind.
    drop(browser);
    std::fs::remove_dir_all(folder).ok();
}

fn write_titles(browser: &Arc<Browser>) {
    let events = browser.subscribe();
    let browser = Arc::downgrade(browser);
    thread::spawn(move || {
        while let Some(event) = events.next_blocking() {
            if let Event::Pages(session) = event
                && let Some(browser) = browser.upgrade()
                && let Some(page) = browser.pages(session).first()
            {
                println!("{}", page.title);
            }
        }
    });
}
