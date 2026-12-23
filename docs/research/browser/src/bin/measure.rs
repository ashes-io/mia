//! Measures live pictures over the DevTools protocol: rate, size, processor use and input delay.

use std::{
    collections::HashSet,
    path::PathBuf,
    time::{Duration, Instant},
};

use browser_spike::{
    browser::Browser,
    engine::Drawing,
    frames::{Screencast, decode},
    tools::{Agent, Tool},
    usage::{cpu_seconds, percentile},
    user::User,
};
use serde_json::json;

const WATCH: Duration = Duration::from_secs(5);
const PRESSES: u32 = 60;

#[tokio::main]
async fn main() {
    let site = std::env::var("SITE").unwrap_or_else(|_| "http://site:8080".into());
    let chrome = PathBuf::from(
        std::env::var("CHROME").unwrap_or_else(|_| "/opt/chrome-linux64/chrome".into()),
    );
    let extra: Vec<String> = std::env::var("CHROME_FLAGS")
        .unwrap_or_default()
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    let save = std::env::var("SAVE").ok();
    println!(
        "engine\tcontent\tscale\tformat\tin flight\tpicture\tpage fps\tshown fps\tkB each\tMB/s\tdecode ms p50\tbrowser cores\tour cores\tdelay ms p50\tp95\tof which decode"
    );
    for scale in [1.0, 2.0] {
        for (content, format, quality, flight) in [
            ("motion", "jpeg", 80, 1),
            ("motion", "jpeg", 80, 3),
            ("motion", "jpeg", 95, 3),
            ("motion", "png", 0, 3),
            ("rich", "jpeg", 80, 3),
            ("rich", "png", 0, 3),
        ] {
            let browser = Browser::start(
                &chrome,
                &extra,
                Drawing::Captured {
                    width: 1280,
                    height: 800,
                },
                scale,
            )
            .await
            .expect("the browser starts");
            browser.follow_pages().await.expect("the browser answers");
            let agent = Agent {
                browser: &browser,
                context: browser.new_context().await.expect("a context"),
            };
            let opened = agent
                .call(Tool::Open {
                    url: format!("{site}/p/{content}"),
                    page: None,
                })
                .await
                .expect("opens");
            let page = opened["page"]["id"].as_u64().expect("an id") as u32;
            let session = browser.state().pages[&page].session.clone();
            let script = |text: &'static str| {
                let agent = &agent;
                async move {
                    agent
                        .call(Tool::Evaluate {
                            page,
                            script: text.into(),
                        })
                        .await
                        .expect("runs")["value"]
                        .take()
                }
            };
            let mut options =
                json!({ "format": format, "maxFramesInFlight": flight, "sendLastFrame": true });
            if format == "jpeg" {
                options["quality"] = quality.into();
            }

            let mut cast = Screencast::start(&browser.cdp, &session, options.clone())
                .await
                .expect("starts");
            tokio::time::sleep(Duration::from_millis(500)).await;
            let first = script("frames").await;
            let (browser_cpu, our_cpu, begun) =
                (cpu_seconds(browser.pid), cpu_seconds(0), Instant::now());
            let (mut sizes, mut shown, mut decoding, mut picture_size) =
                (vec![], HashSet::new(), vec![], (0, 0));
            while begun.elapsed() < WATCH {
                let Ok(Some(shot)) = tokio::time::timeout(WATCH, cast.next()).await else {
                    break;
                };
                let decode_begun = Instant::now();
                let picture = decode(&shot.bytes);
                decoding.push(decode_begun.elapsed().as_secs_f64() * 1e3);
                sizes.push(shot.bytes.len());
                shown.insert(picture.number(scale));
                picture_size = (picture.width, picture.height);
                if let Some(folder) = save.as_ref().filter(|_| sizes.len() == 60) {
                    std::fs::write(
                        format!("{folder}/{content}-{scale}x-{quality}.{format}"),
                        &shot.bytes,
                    )
                    .expect("writes");
                }
            }
            let seconds = begun.elapsed().as_secs_f64();
            let (browser_cpu, our_cpu) = (
                cpu_seconds(browser.pid) - browser_cpu,
                cpu_seconds(0) - our_cpu,
            );
            let page_fps = (script("frames").await.as_f64().unwrap_or_default()
                - first.as_f64().unwrap_or_default())
                / seconds;
            cast.stop().await.expect("stops");

            agent
                .call(Tool::Open {
                    url: format!("{site}/p/react"),
                    page: Some(page),
                })
                .await
                .expect("opens");
            let mut cast = Screencast::start(&browser.cdp, &session, options)
                .await
                .expect("starts");
            let user = User {
                browser: &browser,
                page,
            };
            let (mut delays, mut arrivals) = (vec![], vec![]);
            // Let the first picture of the still page through before pressing.
            while tokio::time::timeout(Duration::from_millis(500), cast.next())
                .await
                .is_ok()
            {}
            for press in 1..=PRESSES {
                let begun = Instant::now();
                let watching = async {
                    while let Some(shot) = cast.next().await {
                        if decode(&shot.bytes).number(scale) >= press {
                            delays.push(begun.elapsed().as_secs_f64() * 1e3);
                            arrivals.push(shot.at.duration_since(begun).as_secs_f64() * 1e3);
                            return;
                        }
                    }
                };
                let (seen, pressed) = tokio::join!(
                    tokio::time::timeout(Duration::from_secs(2), watching),
                    user.press(600.0, 500.0)
                );
                pressed.expect("presses");
                if seen.is_err() {
                    delays.push(f64::NAN);
                }
                // An uneven pause, so presses do not fall into step with the display clock.
                tokio::time::sleep(Duration::from_millis(40 + u64::from(press * 7 % 23))).await;
            }
            let kilobytes = sizes.iter().sum::<usize>() as f64 / sizes.len().max(1) as f64 / 1e3;
            println!(
                "{}\t{content}\t{scale}\t{format} {quality}\t{flight}\t{}x{}\t{page_fps:.0}\t{:.0}\t{kilobytes:.0}\t{:.1}\t{:.1}\t{:.2}\t{:.2}\t{:.0}\t{:.0}\t{:.0}",
                chrome.file_name().unwrap_or_default().display(),
                picture_size.0,
                picture_size.1,
                shown.len() as f64 / seconds,
                sizes.iter().sum::<usize>() as f64 / seconds / 1e6,
                percentile(&mut decoding, 0.5),
                browser_cpu / seconds,
                our_cpu / seconds,
                percentile(&mut delays, 0.5),
                percentile(&mut delays, 0.95),
                percentile(&mut delays, 0.5) - percentile(&mut arrivals, 0.5),
            );
        }
    }
}
