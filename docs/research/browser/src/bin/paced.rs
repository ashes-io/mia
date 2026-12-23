//! Lets the viewer set the pace: one command draws a frame and returns its picture.

use std::{
    collections::HashSet,
    path::Path,
    time::{Duration, Instant},
};

use base64::{Engine, prelude::BASE64_STANDARD};
use browser_spike::{
    browser::Browser,
    cdp::CdpError,
    engine::Drawing,
    frames::decode,
    tools::{Agent, Tool},
    usage::{cpu_seconds, percentile},
};
use serde_json::json;

const PACE: Duration = Duration::from_micros(16_667);

#[tokio::main]
async fn main() {
    let flags = [
        "--enable-begin-frame-control",
        "--run-all-compositor-stages-before-draw",
        "--disable-new-content-rendering-timeout",
        "--disable-threaded-animation",
        "--disable-threaded-scrolling",
        "--disable-checker-imaging",
    ];
    let chrome = Path::new("/opt/chrome-headless-shell-linux64/chrome-headless-shell");
    println!(
        "content\tscale\tformat\tpictures/s\tshown/s\tkB each\tframe ms p50\tp95\tbrowser cores\tour cores\tdelay ms p50\tp95"
    );
    for scale in [1.0, 2.0] {
        for (content, format, quality) in [
            ("motion", "jpeg", 80),
            ("motion", "png", 0),
            ("rich", "jpeg", 80),
            ("rich", "png", 0),
        ] {
            let mut browser = Browser::start(
                chrome,
                &flags.map(str::to_owned),
                Drawing::Captured {
                    width: 1280,
                    height: 800,
                },
                scale,
            )
            .await
            .expect("starts");
            browser.paced = true;
            browser.follow_pages().await.expect("answers");
            let agent = Agent {
                browser: &browser,
                context: browser.new_context().await.expect("a context"),
            };
            let page = browser
                .new_page(&agent.context, "about:blank")
                .await
                .expect("a page");
            let session = browser.state().pages[&page].session.clone();
            let mut shot = json!({ "format": format, "optimizeForSpeed": true });
            if format == "jpeg" {
                shot["quality"] = quality.into();
            }
            let frame = async || {
                let answer = loop {
                    match browser
                        .cdp
                        .call(
                            &session,
                            "HeadlessExperimental.beginFrame",
                            json!({ "screenshot": shot }),
                            Duration::from_secs(5),
                        )
                        .await
                    {
                        Err(CdpError::Refused { message, .. }) if message.contains("pending") => {
                            tokio::time::sleep(Duration::from_millis(1)).await
                        }
                        answer => break answer?,
                    }
                };
                Ok::<_, CdpError>(
                    answer["screenshotData"]
                        .as_str()
                        .map(|data| BASE64_STANDARD.decode(data).unwrap_or_default()),
                )
            };
            let show = async |name: &str| {
                let url = format!("http://site:8080/p/{name}");
                let opening = agent.call(Tool::Open {
                    url,
                    page: Some(page),
                });
                tokio::pin!(opening);
                loop {
                    tokio::select! {
                        opened = &mut opening => { opened.expect("opens"); break }
                        drawn = frame() => { drawn.expect("draws"); tokio::time::sleep(PACE).await }
                    }
                }
            };
            show(content).await;
            for _ in 0..30 {
                frame().await.expect("draws");
            }
            let (tree, own, begun) = (cpu_seconds(browser.pid), cpu_seconds(0), Instant::now());
            let (mut sizes, mut shown, mut times) = (vec![], HashSet::new(), vec![]);
            let mut clock = tokio::time::interval(PACE);
            clock.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            while begun.elapsed() < Duration::from_secs(5) {
                clock.tick().await;
                let started = Instant::now();
                if let Some(bytes) = frame().await.expect("draws") {
                    shown.insert(decode(&bytes).number(scale));
                    sizes.push(bytes.len());
                }
                times.push(started.elapsed().as_secs_f64() * 1e3);
            }
            let seconds = begun.elapsed().as_secs_f64();
            let (tree, own) = (cpu_seconds(browser.pid) - tree, cpu_seconds(0) - own);

            show("react").await;
            let mut delays = vec![];
            for press in 1..=60u32 {
                let started = Instant::now();
                let mut sent = vec![];
                for kind in ["mousePressed", "mouseReleased"] {
                    sent.push(browser.cdp.send(&session, "Input.dispatchMouseEvent", json!({ "type": kind, "x": 600.0 * scale, "y": 500.0 * scale, "button": "left", "clickCount": 1 })));
                }
                while started.elapsed() < Duration::from_secs(2) {
                    if frame()
                        .await
                        .expect("draws")
                        .is_some_and(|bytes| decode(&bytes).number(scale) >= press)
                    {
                        delays.push(started.elapsed().as_secs_f64() * 1e3);
                        break;
                    }
                }
                tokio::time::sleep(Duration::from_millis(40 + u64::from(press * 7 % 23))).await;
            }
            println!(
                "{content}\t{scale}\t{format} {quality}\t{:.0}\t{:.0}\t{:.0}\t{:.1}\t{:.1}\t{:.2}\t{:.2}\t{:.1}\t{:.1}\t({} of 60 seen)",
                sizes.len() as f64 / seconds,
                shown.len() as f64 / seconds,
                sizes.iter().sum::<usize>() as f64 / sizes.len().max(1) as f64 / 1e3,
                percentile(&mut times, 0.5),
                percentile(&mut times, 0.95),
                tree / seconds,
                own / seconds,
                percentile(&mut delays, 0.5),
                percentile(&mut delays, 0.95),
                delays.len(),
            );
        }
    }
}
