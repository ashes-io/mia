//! Reports which codecs play, whether sound reaches the sound server, and what the user agent says.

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
    println!("{}", browser.follow_pages().await.expect("answers"));
    let agent = Agent {
        browser: &browser,
        context: browser.new_context().await.expect("a context"),
    };
    let call = async |tool| {
        agent
            .call(serde_json::from_value::<Tool>(tool).expect("a tool"))
            .await
    };
    let page = call(json!({ "tool": "open", "url": "http://site:8080/p/media" }))
        .await
        .expect("opens")["page"]["id"]
        .clone();
    for script in [
        "codecs",
        "navigator.userAgent",
        "tone.play().then(() => 'playing', e => e.message)",
        "new Promise(r => setTimeout(() => r(tone.currentTime), 1500))",
    ] {
        println!(
            "{script}: {}",
            call(json!({ "tool": "evaluate", "page": page, "script": script }))
                .await
                .map_or_else(|e| e.to_string(), |v| v["value"].to_string())
        );
    }
    let streams = std::process::Command::new("pactl")
        .args(["list", "short", "sink-inputs"])
        .output()
        .expect("pactl runs");
    println!(
        "sound streams: {}",
        String::from_utf8_lossy(&streams.stdout).trim()
    );
}
