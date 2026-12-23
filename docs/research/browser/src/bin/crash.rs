//! Crashes one page and watches how long the browser takes to report it.

use std::time::{Duration, Instant};

use browser_spike::{
    browser::Browser,
    engine::Drawing,
    tools::{Agent, Tool},
};
use serde_json::json;

fn processes() -> Vec<String> {
    std::fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let id: u32 = entry.file_name().to_str()?.parse().ok()?;
            let line = String::from_utf8_lossy(&std::fs::read(entry.path().join("cmdline")).ok()?)
                .replace('\0', " ");
            let kind = line
                .split("--type=")
                .nth(1)
                .and_then(|rest| rest.split(' ').next())
                .unwrap_or(line.split(' ').next()?)
                .to_owned();
            let status = std::fs::read_to_string(entry.path().join("status")).ok()?;
            let state = status
                .lines()
                .find(|line| line.starts_with("State"))?
                .to_owned();
            Some(format!(
                "{id} {kind} {state} {}",
                std::fs::read_to_string(entry.path().join("wchan")).unwrap_or_default()
            ))
        })
        .collect()
}

#[tokio::main]
async fn main() {
    let chrome = std::path::PathBuf::from(
        std::env::var("CHROME").unwrap_or_else(|_| "/opt/chrome-linux64/chrome".into()),
    );
    let extra: Vec<String> = std::env::args().skip(1).collect();
    let browser = Browser::start(
        &chrome,
        &extra,
        Drawing::Captured {
            width: 1280,
            height: 800,
        },
        1.0,
    )
    .await
    .expect("starts");
    browser.follow_pages().await.expect("answers");
    let agent = Agent {
        browser: &browser,
        context: browser.new_context().await.expect("a context"),
    };
    agent
        .call(
            serde_json::from_value::<Tool>(
                json!({ "tool": "open", "url": "http://site:8080/p/form" }),
            )
            .expect("a tool"),
        )
        .await
        .expect("opens");
    let session = browser
        .state()
        .pages
        .values()
        .next()
        .expect("a page")
        .session
        .clone();
    let begun = Instant::now();
    drop(browser.cdp.send(&session, "Page.crash", json!({})));
    let seen = browser
        .until(Duration::from_secs(40), |state| {
            state.pages.values().any(|page| page.crashed).then_some(())
        })
        .await;
    println!(
        "{extra:?}: reported {} after {:?}",
        seen.is_some(),
        begun.elapsed()
    );
    if seen.is_none() {
        println!("{}", processes().join("\n"));
    }
}
