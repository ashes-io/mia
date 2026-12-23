//! Shows ordinary Chrome windows on the private display and checks what a viewer needs from them.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use browser_spike::{
    browser::{Browser, PageId},
    display::{Command, Display, LEFT, RIGHT, Screen, WindowId},
    frames::Picture,
    tools::{Agent, Tool, ToolError},
    usage::{cpu_seconds, percentile},
};
use serde_json::{Value, json};

const SITE: &str = "http://site:8080/p";
const SOON: Duration = Duration::from_secs(3);

struct View<'a> {
    agent: Agent<'a>,
    display: &'a Display,
}

impl View<'_> {
    async fn call(&self, tool: Value) -> Result<Value, ToolError> {
        self.agent
            .call(serde_json::from_value::<Tool>(tool).expect("a known tool"))
            .await
    }

    async fn script(&self, page: PageId, script: &str) -> Value {
        self.call(json!({ "tool": "evaluate", "page": page, "script": script }))
            .await
            .map_or_else(
                |error| json!(error.to_string()),
                |mut value| value["value"].take(),
            )
    }

    /// Opens a page in a window of its own and finds that window by a title only this call knows.
    async fn open(&self, name: &str) -> (PageId, WindowId) {
        let page = self
            .agent
            .browser
            .new_page(&self.agent.context, "about:blank")
            .await
            .expect("a page");
        let mark = format!("mia page {page}");
        self.script(page, &format!("document.title = {}", json!(mark)))
            .await;
        let window = self
            .display
            .until(SOON, |screen| {
                screen
                    .windows
                    .iter()
                    .find(|w| w.title.starts_with(&mark))
                    .map(|w| w.id)
            })
            .await;
        self.go(page, name).await;
        (page, window.expect("the page has a window"))
    }

    async fn go(&self, page: PageId, name: &str) {
        self.call(json!({ "tool": "open", "page": page, "url": format!("{SITE}/{name}") }))
            .await
            .expect("opens");
    }
}

fn number(screen: &Screen, window: WindowId, scale: f64) -> u32 {
    screen
        .window(window)
        .and_then(|w| w.picture.as_ref())
        .map_or(0, |picture| picture.number(scale))
}

#[tokio::main]
async fn main() {
    let scale: f64 = std::env::var("SCALE")
        .ok()
        .and_then(|scale| scale.parse().ok())
        .unwrap_or(1.0);
    let chrome = PathBuf::from(
        std::env::var("CHROME").unwrap_or_else(|_| "/opt/chrome-linux64/chrome".into()),
    );
    let folder = tempfile::tempdir().expect("a folder for the socket");
    let socket = folder.path().join("display");
    let display = Display::open(&socket, (1280, 800), scale);
    let begun = Instant::now();
    let browser = Browser::start(
        &chrome,
        &[],
        browser_spike::engine::Drawing::Display(socket),
        1.0,
    )
    .await
    .expect("starts");
    println!(
        "{} ready after {:?}, scale {scale}",
        browser.follow_pages().await.expect("answers"),
        begun.elapsed()
    );
    let one = View {
        agent: Agent {
            browser: &browser,
            context: browser.new_context().await.expect("a context"),
        },
        display: &display,
    };
    let two = View {
        agent: Agent {
            browser: &browser,
            context: browser.new_context().await.expect("a context"),
        },
        display: &display,
    };

    // Two sessions side by side, each in its own window.
    let begun = Instant::now();
    let ((motion, first), (react, second)) = tokio::join!(one.open("motion"), two.open("react"));
    println!(
        "two pages open after {:?}: page {motion} in window {first}, page {react} in window {second}",
        begun.elapsed()
    );
    println!(
        "page sees {}",
        one.script(
            motion,
            "[innerWidth, innerHeight, devicePixelRatio, navigator.userAgent].join(' ')"
        )
        .await
    );
    println!("infobars or bubbles: {}", display.screen().popups.len());

    // Rate, processor use and input delay.
    for content in ["motion", "rich"] {
        one.go(motion, content).await;
        tokio::time::sleep(Duration::from_millis(700)).await;
        let count = |screen: &Screen| screen.window(first).map_or(0, |w| w.pictures);
        let (tree, own, begun, before) = (
            cpu_seconds(browser.pid),
            cpu_seconds(0),
            Instant::now(),
            count(&display.screen()),
        );
        let mut shown = HashSet::new();
        while begun.elapsed() < Duration::from_secs(5) {
            shown.insert(number(&display.screen(), first, scale));
            tokio::time::sleep(Duration::from_millis(4)).await;
        }
        let seconds = begun.elapsed().as_secs_f64();
        println!(
            "{content}: {:.0} pictures/s, {:.0} different/s, browser {:.2} cores, this program {:.2} cores",
            f64::from(count(&display.screen()) - before) / seconds,
            shown.len() as f64 / seconds,
            (cpu_seconds(browser.pid) - tree) / seconds,
            (cpu_seconds(0) - own) / seconds,
        );
        save(
            &display.screen(),
            first,
            &format!("private-{content}-{scale}x"),
            scale,
        );
    }
    // Ways to stop a page nobody looks at.
    let session = browser.state().pages[&motion].session.clone();
    let window = browser
        .cdp
        .send(&session, "Browser.getWindowForTarget", json!({}))
        .await
        .expect("a window")["windowId"]
        .clone();
    let bounds = async |state: &str| {
        browser
            .cdp
            .send(
                &session,
                "Browser.setWindowBounds",
                json!({ "windowId": window, "bounds": { "windowState": state } }),
            )
            .await
            .map(|_| ())
    };
    let cost = async |what: &str| {
        tokio::time::sleep(Duration::from_millis(700)).await;
        let (tree, begun, before) = (
            cpu_seconds(browser.pid),
            Instant::now(),
            display.screen().window(first).map_or(0, |w| w.pictures),
        );
        tokio::time::sleep(SOON).await;
        let drawn = display.screen().window(first).map_or(0, |w| w.pictures) - before;
        println!(
            "{what}: browser {:.2} cores, {drawn} pictures, page is {}",
            (cpu_seconds(browser.pid) - tree) / begun.elapsed().as_secs_f64(),
            one.script(motion, "document.visibilityState").await
        );
    };
    cost("shown").await;
    println!(
        "{:?} {:?}",
        bounds("normal").await,
        bounds("minimized").await
    );
    cost("minimized").await;
    one.go(motion, "form").await;
    let begun = Instant::now();
    let outline = one
        .call(json!({ "tool": "snapshot", "page": motion }))
        .await
        .expect("reads");
    let send: u32 = outline["untrusted_page_content"]
        .as_str()
        .and_then(|t| {
            t.split("button \"Send\" [ref=")
                .nth(1)?
                .split(']')
                .next()?
                .parse()
                .ok()
        })
        .expect("a reference");
    let clicked = one
        .call(json!({ "tool": "click", "page": motion, "ref": send }))
        .await
        .map(|_| "clicked");
    let shot = one
        .call(json!({ "tool": "screenshot", "page": motion, "ref": null }))
        .await
        .map(|s| s["png_bytes"].clone());
    println!(
        "tools on the window not shown: {:?}, screenshot {:?}, together {:?}",
        clicked.map_err(|e| e.to_string()),
        shot.map_err(|e| e.to_string()),
        begun.elapsed()
    );
    println!(
        "{:?} {:?}",
        bounds("normal").await,
        bounds("fullscreen").await
    );
    one.go(motion, "motion").await;
    cost("shown again").await;
    one.go(motion, "form").await;
    let mut delays = vec![];
    for count in 1..=60u32 {
        let begun = Instant::now();
        display.send(Command::Press {
            window: second,
            x: 600.0,
            y: 500.0,
            button: LEFT,
        });
        let seen = display
            .until(Duration::from_secs(1), |screen| {
                (number(screen, second, scale) >= count).then_some(())
            })
            .await;
        delays.push(if seen.is_some() {
            begun.elapsed().as_secs_f64() * 1e3
        } else {
            f64::NAN
        });
        tokio::time::sleep(Duration::from_millis(40 + u64::from(count * 7 % 23))).await;
    }
    println!(
        "input to picture: p50 {:.1} ms, p95 {:.1} ms",
        percentile(&mut delays, 0.5),
        percentile(&mut delays, 0.95)
    );

    // A list that opens over the page.
    two.go(react, "form").await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    display.send(Command::Press {
        window: second,
        x: 110.0,
        y: 222.0,
        button: LEFT,
    });
    let list = display
        .until(SOON, |screen| {
            screen
                .popups
                .iter()
                .find(|p| p.picture.is_some())
                .map(|p| (p.over, p.at))
        })
        .await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    println!("list opened over window {:?}", list);
    save(
        &display.screen(),
        second,
        &format!("private-list-{scale}x"),
        scale,
    );
    const DOWN: u32 = 108;
    const ENTER: u32 = 28;
    for code in [DOWN, DOWN, ENTER] {
        display.send(Command::Keys {
            window: second,
            codes: vec![code],
        });
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    println!(
        "chosen with the keyboard: {}, lists left {}",
        two.script(react, "document.querySelector('select').value")
            .await,
        display.screen().popups.len()
    );
    let mut cursors = vec![];
    for (x, y) in [
        (150.0, 120.0),
        (110.0, 222.0),
        (150.0, 60.0),
        (900.0, 700.0),
    ] {
        display.send(Command::Move {
            window: second,
            x,
            y,
        });
        tokio::time::sleep(Duration::from_millis(200)).await;
        cursors.push(display.screen().cursor.clone());
    }
    println!("cursor over field, list, heading, empty: {cursors:?}");

    // Chinese through the text input protocol.
    two.go(react, "chinese").await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    for (field, value, y) in [
        ("单行", "line.value", 146.0),
        ("多行", "area.value", 210.0),
        ("富文本", "rich.textContent", 336.0),
    ] {
        display.send(Command::Press {
            window: second,
            x: 300.0,
            y,
            button: LEFT,
        });
        tokio::time::sleep(Duration::from_millis(300)).await;
        let empty = display.screen().caret;
        for unfinished in ["n", "ni h", "ni hao"] {
            display.send(Command::Compose(unfinished.into()));
            tokio::time::sleep(Duration::from_millis(80)).await;
        }
        let during = display.screen().caret;
        let shown = two.script(react, value).await;
        if field == "单行" {
            save(
                &display.screen(),
                second,
                &format!("private-chinese-{scale}x"),
                scale,
            );
        }
        display.send(Command::Commit("你好，世界".into()));
        tokio::time::sleep(Duration::from_millis(150)).await;
        println!(
            "{field}: while composing {shown} at {during:?} (empty {empty:?}), then {} at {:?}",
            two.script(react, value).await,
            display.screen().caret
        );
    }
    println!(
        "composition events: {}",
        two.script(react, "seen.slice(0, 12).join(' ')").await
    );

    // New size.
    let begun = Instant::now();
    display.send(Command::Resize {
        window: second,
        width: 700,
        height: 500,
    });
    let wanted = (
        (700.0 * scale).round() as usize,
        (500.0 * scale).round() as usize,
    );
    let resized = display
        .until(SOON, |screen| {
            screen
                .window(second)?
                .picture
                .as_ref()
                .filter(|p| (p.width, p.height) == wanted)
                .map(|_| ())
        })
        .await;
    println!(
        "resized: {} after {:?}, page sees {}",
        resized.is_some(),
        begun.elapsed(),
        two.script(react, "innerWidth + ' ' + innerHeight").await
    );

    // Tabs and windows the page opens, dialogs, and links that leave the browser.
    two.go(react, "tabs").await;
    let outline = two
        .call(json!({ "tool": "snapshot", "page": react }))
        .await
        .expect("reads");
    let lines = outline["untrusted_page_content"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    for (what, line) in [
        ("new tab", "link \"Open form"),
        ("new window", "button \"Open window"),
    ] {
        let reference: u32 = lines
            .lines()
            .find(|l| l.contains(line))
            .and_then(|l| l.rsplit("[ref=").next()?.trim_end_matches(']').parse().ok())
            .expect("a reference");
        let before: Vec<WindowId> = display.screen().windows.iter().map(|w| w.id).collect();
        let clicked = two
            .call(json!({ "tool": "click", "page": react, "ref": reference }))
            .await
            .expect("clicks");
        tokio::time::sleep(Duration::from_millis(500)).await;
        let windows: Vec<(WindowId, String)> = display
            .screen()
            .windows
            .iter()
            .filter(|w| !before.contains(&w.id))
            .map(|w| (w.id, w.title.clone()))
            .collect();
        let opened = clicked["opened"][0]["id"].clone();
        println!("{what}: page {opened}, new windows {windows:?}");
        let shot = two
            .call(json!({ "tool": "screenshot", "page": react, "ref": null }))
            .await;
        println!(
            "  screenshot of the page behind it: {}",
            shot.map_or_else(|e| e.to_string(), |s| format!("{} bytes", s["png_bytes"]))
        );
        two.call(json!({ "tool": "close", "page": opened }))
            .await
            .expect("closes");
    }
    two.go(react, "dialog").await;
    let before = counts(&display.screen());
    let dialog = two
        .call(json!({ "tool": "evaluate", "page": react, "script": "confirm('Delete 3 files?')" }))
        .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    println!(
        "dialog: {:?}; windows and popups before {before:?}, during {:?}",
        dialog.map_err(|e| e.to_string()),
        counts(&display.screen())
    );
    save(
        &display.screen(),
        second,
        &format!("private-dialog-{scale}x"),
        scale,
    );
    two.call(json!({ "tool": "dialog", "page": react, "accept": true }))
        .await
        .expect("answers");
    let before = counts(&display.screen());
    two.script(react, "location.href = 'tel:123'; 1").await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    println!(
        "link to another program: windows and popups before {before:?}, after {:?}",
        counts(&display.screen())
    );
    save(
        &display.screen(),
        second,
        &format!("private-external-{scale}x"),
        scale,
    );
    let asked = browser.state().pages[&react].left_for.clone();
    for refuse in [false, true] {
        if refuse {
            const ESCAPE: u32 = 1;
            display.send(Command::Keys {
                window: second,
                codes: vec![ESCAPE],
            });
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        two.go(react, "react").await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        display.send(Command::Press {
            window: second,
            x: 300.0,
            y: 300.0,
            button: LEFT,
        });
        tokio::time::sleep(Duration::from_millis(300)).await;
        println!(
            "the protocol named {asked:?}; prompt refused {refuse}: {} presses arrived",
            two.script(react, "count").await
        );
    }
    // The wheel, the page's menu, and the browser's own shortcuts.
    two.go(react, "long").await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    display.send(Command::Move {
        window: second,
        x: 300.0,
        y: 300.0,
    });
    display.send(Command::Scroll { notches: 2.0 });
    tokio::time::sleep(Duration::from_millis(600)).await;
    println!(
        "two notches of the wheel moved the page to {}",
        two.script(react, "scrollY").await
    );
    display.send(Command::Press {
        window: second,
        x: 300.0,
        y: 300.0,
        button: RIGHT,
    });
    tokio::time::sleep(Duration::from_millis(600)).await;
    println!("menu: {:?}", counts(&display.screen()));
    save(
        &display.screen(),
        second,
        &format!("private-menu-{scale}x"),
        scale,
    );
    const CONTROL: u32 = 29;
    for (what, codes) in [
        ("Escape", vec![1]),
        ("Ctrl+T", vec![CONTROL, 20]),
        ("Ctrl+O", vec![CONTROL, 24]),
        ("Ctrl+P", vec![CONTROL, 25]),
        ("F11", vec![87]),
        ("F12", vec![88]),
        ("Ctrl+W", vec![CONTROL, 17]),
    ] {
        display.send(Command::Keys {
            window: second,
            codes,
        });
        tokio::time::sleep(Duration::from_millis(900)).await;
        let page = two.script(react, "innerWidth + ' ' + innerHeight").await;
        println!(
            "after {what}: windows and popups {:?}, pages {}, the page is {page}",
            counts(&display.screen()),
            browser.state().pages.len(),
        );
    }
    save(
        &display.screen(),
        first,
        &format!("private-shortcuts-{scale}x"),
        scale,
    );
    let (react, _) = two.open("form").await;
    two.go(react, "media").await;
    println!("codecs {}", two.script(react, "codecs").await);
    println!("sound: {}", two.script(react, "tone.play().then(() => new Promise(r => setTimeout(() => r(tone.currentTime), 1200)), e => e.message)").await);
    if let Ok(streams) = std::process::Command::new("pactl")
        .args(["list", "short", "sink-inputs"])
        .output()
    {
        println!(
            "sound streams: {}",
            String::from_utf8_lossy(&streams.stdout).trim()
        );
    }
}

fn counts(screen: &Screen) -> (usize, usize) {
    (screen.windows.len(), screen.popups.len())
}

/// Writes the window with its lists drawn over it, as the viewer would.
fn save(screen: &Screen, window: WindowId, name: &str, scale: f64) {
    let Ok(folder) = std::env::var("SAVE") else {
        return;
    };
    let Some(picture) = screen
        .window(window)
        .and_then(|window| window.picture.as_ref())
    else {
        return;
    };
    let mut pixels = picture.pixels.clone();
    for popup in screen.popups.iter().filter(|popup| popup.over == window) {
        if let Some(over) = &popup.picture {
            let at = (
                (f64::from(popup.at.0) * scale).round() as isize,
                (f64::from(popup.at.1) * scale).round() as isize,
            );
            draw_over(&mut pixels, (picture.width, picture.height), over, at);
        }
    }
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        pixel[3] = 255;
    }
    let file = std::fs::File::create(Path::new(&folder).join(format!("{name}.png")))
        .expect("a writable folder");
    let mut encoder = png::Encoder::new(file, picture.width as u32, picture.height as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder
        .write_header()
        .and_then(|mut writer| writer.write_image_data(&pixels))
        .expect("writes");
}

/// Wayland pixels carry colours already multiplied by their opacity.
fn draw_over(
    pixels: &mut [u8],
    (width, height): (usize, usize),
    over: &Picture,
    (left, top): (isize, isize),
) {
    for (index, pixel) in over.pixels.as_chunks::<4>().0.iter().enumerate() {
        let (x, y) = (
            left + (index % over.width) as isize,
            top + (index / over.width) as isize,
        );
        if x < 0 || y < 0 || x >= width as isize || y >= height as isize {
            continue;
        }
        let at = (y as usize * width + x as usize) * 4;
        for channel in 0..3 {
            pixels[at + channel] = pixel[channel].saturating_add(
                (u16::from(pixels[at + channel]) * u16::from(255 - pixel[3]) / 255) as u8,
            );
        }
    }
}
