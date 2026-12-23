//! Finds which earlier navigation stops clicks from arriving.

use browser_spike::{
    browser::Browser,
    engine::Drawing,
    tools::{Agent, Tool},
};
use serde_json::json;

#[tokio::main]
async fn main() {
    let chrome = std::path::PathBuf::from(
        std::env::var("CHROME").unwrap_or_else(|_| "/opt/chrome-linux64/chrome".into()),
    );
    for before in [
        "none",
        "http://nowhere.invalid/",
        "http://site:9/",
        "https://site:8080/",
        "nonsense://x",
        "mailto:a@b",
        "tel:1",
    ] {
        let browser = Browser::start(
            &chrome,
            &[],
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
        let call = async |tool| {
            agent
                .call(serde_json::from_value::<Tool>(tool).expect("a tool"))
                .await
        };
        let page = call(json!({ "tool": "open", "url": "http://site:8080/p/form" }))
            .await
            .expect("opens")["page"]["id"]
            .clone();
        if before != "none" {
            println!(
                "  {before}: {:?}",
                call(json!({ "tool": "open", "page": page, "url": before }))
                    .await
                    .map_err(|e| e.to_string())
            );
        }
        let mut arrived = 0;
        for _ in 0..10 {
            call(json!({ "tool": "open", "page": page, "url": "http://site:8080/p/react" }))
                .await
                .expect("opens");
            call(json!({ "tool": "snapshot", "page": page }))
                .await
                .expect("reads");
            let session = browser
                .state()
                .pages
                .values()
                .next()
                .expect("a page")
                .session
                .clone();
            for kind in ["mousePressed", "mouseReleased"] {
                let press =
                    json!({ "type": kind, "x": 300, "y": 300, "button": "left", "clickCount": 1 });
                browser
                    .cdp
                    .send(&session, "Input.dispatchMouseEvent", press)
                    .await
                    .expect("presses");
            }
            arrived += call(json!({ "tool": "evaluate", "page": page, "script": "count" }))
                .await
                .expect("runs")["value"]
                .as_u64()
                .unwrap_or_default();
        }
        println!("after {before}: {arrived} of 10 clicks arrived");
    }
}
