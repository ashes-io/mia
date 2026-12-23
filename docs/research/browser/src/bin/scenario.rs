//! Walks the agent and user paths on the test site and prints one line per check.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use browser_spike::{
    browser::{Browser, Control, PageId},
    display::Display,
    engine::{self, Drawing},
    tools::{Agent, Tool, ToolError},
    user::User,
};
use serde_json::{Value, json};

struct Report {
    failed: u32,
}

impl Report {
    fn check(&mut self, name: &str, holds: bool, detail: impl std::fmt::Display) {
        self.failed += u32::from(!holds);
        println!("{} {name}: {detail}", if holds { "ok  " } else { "FAIL" });
    }
}

/// Sends a tool call in the JSON form an agent would.
async fn call(agent: &Agent<'_>, tool: Value) -> Result<Value, ToolError> {
    agent
        .call(serde_json::from_value::<Tool>(tool).expect("a known tool"))
        .await
}

async fn open(agent: &Agent<'_>, url: &str) -> PageId {
    let opened = call(agent, json!({ "tool": "open", "url": url }))
        .await
        .expect("the page opens");
    opened["page"]["id"].as_u64().expect("a page id") as PageId
}

async fn outline(agent: &Agent<'_>, page: PageId) -> String {
    let snapshot = call(agent, json!({ "tool": "snapshot", "page": page }))
        .await
        .expect("a snapshot");
    snapshot["untrusted_page_content"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

/// Stands in for the model: picks the reference on the line it would choose.
fn pick(outline: &str, line: &str) -> u32 {
    let found = outline
        .lines()
        .find(|l| l.trim_start().starts_with(line))
        .unwrap_or_else(|| panic!("no line {line} in\n{outline}"));
    found
        .rsplit("[ref=")
        .next()
        .and_then(|rest| rest.trim_end_matches(']').parse().ok())
        .expect("a reference")
}

async fn script(agent: &Agent<'_>, page: PageId, script: &str) -> Value {
    call(
        agent,
        json!({ "tool": "evaluate", "page": page, "script": script }),
    )
    .await
    .expect("the script runs")["value"]
        .take()
}

/// For every page process: whether it has its own process namespace and a system call filter.
fn sandboxes() -> Vec<(bool, bool)> {
    let namespace = |id: &str| {
        std::fs::read_to_string(format!("/proc/{id}/status"))
            .ok()
            .and_then(|status| {
                let line = status
                    .lines()
                    .find(|line| line.starts_with("NSpid:"))?
                    .split_whitespace()
                    .count();
                Some((line, status.contains("Seccomp:\t2")))
            })
    };
    let own = namespace("self").map_or(0, |(depth, _)| depth);
    std::fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let id = entry.file_name().into_string().ok()?;
            let line = std::fs::read(entry.path().join("cmdline")).ok()?;
            if !String::from_utf8_lossy(&line).contains("--type=renderer") {
                return None;
            }
            namespace(&id).map(|(depth, filtered)| (depth > own, filtered))
        })
        .collect()
}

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
    let mut report = Report { failed: 0 };

    let missing = engine::find(None, "/usr/bin", Path::new("/no/download"));
    report.check(
        "engine missing",
        missing.is_err(),
        missing.err().map(|e| e.to_string()).unwrap_or_default(),
    );

    let begun = Instant::now();
    let scale = std::env::var("SCALE")
        .ok()
        .and_then(|scale| scale.parse().ok())
        .unwrap_or(1.0);
    let socket = tempfile::tempdir().expect("a folder for the socket");
    let drawing = if std::env::var("VIEW").is_ok_and(|view| view == "private") {
        let socket = socket.path().join("display");
        Display::open(&socket, (1280, 800), scale);
        Drawing::Display(socket)
    } else {
        Drawing::Captured {
            width: 1280,
            height: 800,
        }
    };
    // On its own display the browser learns the scale there, and points stay in CSS pixels.
    let scale = if matches!(drawing, Drawing::Display(_)) {
        1.0
    } else {
        scale
    };
    let browser = Browser::start(&chrome, &extra, drawing, scale)
        .await
        .expect("the browser starts");
    let product = browser.follow_pages().await.expect("the browser answers");
    report.check(
        "start",
        true,
        format!("{product} ready in {:?}", begun.elapsed()),
    );

    let one = Agent {
        browser: &browser,
        context: browser.new_context().await.expect("a context"),
    };
    let two = Agent {
        browser: &browser,
        context: browser.new_context().await.expect("a context"),
    };

    // Isolation.
    let (first, second) = (
        format!("{site}/cookie?who=first"),
        format!("{site}/cookie?who=second"),
    );
    let (a, b) = tokio::join!(open(&one, &first), open(&two, &second));
    for (agent, page) in [(&one, a), (&two, b)] {
        call(
            agent,
            json!({ "tool": "open", "page": page, "url": format!("{site}/cookie") }),
        )
        .await
        .expect("the page opens");
    }
    let seen = (
        script(&one, a, "c.textContent").await,
        script(&two, b, "c.textContent").await,
    );
    report.check(
        "separate cookies",
        seen == (json!("who=first"), json!("who=second")),
        format!("{seen:?}"),
    );
    let foreign = call(&one, json!({ "tool": "snapshot", "page": b })).await;
    report.check(
        "other session's page is invisible",
        matches!(foreign, Err(ToolError::NoSuchPage(_))),
        foreign.unwrap_err(),
    );

    let renderers = sandboxes();
    report.check(
        "engine sandbox",
        !renderers.is_empty()
            && renderers
                .iter()
                .all(|(own_namespace, filtered)| *own_namespace && *filtered),
        format!(
            "{} page processes, (own process namespace, system call filter): {renderers:?}",
            renderers.len()
        ),
    );

    // Form.
    let page = open(&one, &format!("{site}/p/form")).await;
    let begun = Instant::now();
    let first = outline(&one, page).await;
    println!(
        "--- form snapshot, {} characters in {:?}\n{first}\n---",
        first.len(),
        begun.elapsed()
    );
    let name = pick(&first, "- textbox \"Name\"");
    call(
        &one,
        json!({ "tool": "fill", "page": page, "ref": name, "text": "张伟" }),
    )
    .await
    .expect("fills");
    call(&one, json!({ "tool": "fill", "page": page, "ref": pick(&first, "- textbox \"Password\""), "text": "hunter2" })).await.expect("fills");
    let chosen = call(&one, json!({ "tool": "select", "page": page, "ref": pick(&first, "- combobox \"City\""), "values": ["sh"] })).await.expect("selects");
    report.check(
        "select",
        chosen["selected"] == json!(["sh"]),
        &chosen["selected"],
    );
    let wrong = call(&one, json!({ "tool": "select", "page": page, "ref": pick(&first, "- combobox \"City\""), "values": ["tokyo"] })).await;
    report.check(
        "select unknown value",
        matches!(wrong, Err(ToolError::NotUsable { .. })),
        wrong.unwrap_err(),
    );
    call(
        &one,
        json!({ "tool": "click", "page": page, "ref": pick(&first, "- checkbox \"Gift wrap\"") }),
    )
    .await
    .expect("clicks");
    let locked = call(&one, json!({ "tool": "fill", "page": page, "ref": pick(&first, "- textbox \"Locked\""), "text": "x" })).await;
    report.check(
        "read-only field",
        matches!(locked, Err(ToolError::NotUsable { .. })),
        locked.unwrap_err(),
    );
    let second = outline(&one, page).await;
    report.check(
        "reference is stable across snapshots",
        pick(&second, "- textbox \"Name\"") == name,
        format!("ref {name} both times"),
    );
    report.check(
        "password is hidden in the snapshot",
        !second.contains("hunter2") && second.contains("(hidden)"),
        second
            .lines()
            .find(|l| l.contains("Password"))
            .unwrap_or_default()
            .trim(),
    );
    call(
        &one,
        json!({ "tool": "click", "page": page, "ref": pick(&second, "- button \"Send\"") }),
    )
    .await
    .expect("clicks");
    let begun = Instant::now();
    call(&one, json!({ "tool": "wait", "page": page, "until": { "present": "#order[aria-busy=false][data-saved]" }, "timeout_ms": 5000 })).await.expect("the form finishes");
    let saved = script(&one, page, "result.textContent").await;
    report.check(
        "wait for a declared state",
        saved.as_str().is_some_and(|s| {
            s.contains("张伟") && s.contains("hunter2") && s.contains("\"gift\":\"on\"")
        }),
        format!("{saved} after {:?}", begun.elapsed()),
    );
    let late = call(&one, json!({ "tool": "wait", "page": page, "until": { "present": "#never" }, "timeout_ms": 300 })).await;
    report.check(
        "wait that never comes true",
        matches!(late, Err(ToolError::WaitTimeout)),
        late.unwrap_err(),
    );

    // Scrolling.
    let page = open(&one, &format!("{site}/p/long")).await;
    let begun = Instant::now();
    let whole = outline(&one, page).await;
    println!(
        "long page snapshot: {} characters in {:?}",
        whole.len(),
        begun.elapsed()
    );
    let scrolled = call(
        &one,
        json!({ "tool": "scroll", "page": page, "ref": null, "down": 900.0 }),
    )
    .await
    .expect("scrolls");
    tokio::time::sleep(Duration::from_millis(300)).await;
    let top = script(&one, page, "Math.round(scrollY)").await;
    report.check(
        "scroll",
        top.as_i64().is_some_and(|top| top > 500),
        format!("{} then {top}", scrolled["scroll"]),
    );
    call(
        &one,
        json!({ "tool": "click", "page": page, "ref": pick(&whole, "- button \"Last button\"") }),
    )
    .await
    .expect("clicks");
    report.check(
        "click scrolls the element into view",
        script(&one, page, "document.title").await == "Reached the end",
        "title changed",
    );

    // Dialogs.
    let page = open(&one, &format!("{site}/p/dialog")).await;
    let lines = outline(&one, page).await;
    let begun = Instant::now();
    let opened = call(
        &one,
        json!({ "tool": "click", "page": page, "ref": pick(&lines, "- button \"Confirm\"") }),
    )
    .await;
    report.check(
        "click that opens a dialog",
        matches!(opened, Err(ToolError::DialogOpen(_))),
        format!("{} in {:?}", opened.unwrap_err(), begun.elapsed()),
    );
    let blocked = call(&one, json!({ "tool": "snapshot", "page": page })).await;
    report.check(
        "other calls name the open dialog",
        matches!(blocked, Err(ToolError::DialogOpen(_))),
        blocked.unwrap_err(),
    );
    call(
        &one,
        json!({ "tool": "dialog", "page": page, "accept": true }),
    )
    .await
    .expect("answers");
    report.check(
        "dialog accepted",
        script(&one, page, "out.textContent").await == "confirm true",
        "confirm true",
    );
    let _ = call(
        &one,
        json!({ "tool": "click", "page": page, "ref": pick(&lines, "- button \"Prompt\"") }),
    )
    .await;
    call(
        &one,
        json!({ "tool": "dialog", "page": page, "accept": true, "text": "终稿" }),
    )
    .await
    .expect("answers");
    report.check(
        "prompt answered",
        script(&one, page, "out.textContent").await == "prompt 终稿",
        "prompt 终稿",
    );

    // Tabs.
    let page = open(&one, &format!("{site}/p/tabs")).await;
    let lines = outline(&one, page).await;
    for button in [
        "- link \"Open form in a new tab\"",
        "- button \"Open window\"",
    ] {
        let clicked = call(
            &one,
            json!({ "tool": "click", "page": page, "ref": pick(&lines, button) }),
        )
        .await
        .expect("clicks");
        let opened = clicked["opened"][0].clone();
        report.check("new tab is reported", opened["opener"] == page, &opened);
        if let Some(id) = opened["id"].as_u64() {
            call(
                &one,
                json!({ "tool": "wait", "page": id, "until": "loaded", "timeout_ms": 3000 }),
            )
            .await
            .expect("loads");
            let inside = outline(&one, id as PageId).await;
            report.check(
                "new tab can be read",
                inside.contains("textbox"),
                inside.lines().next().unwrap_or_default(),
            );
            call(&one, json!({ "tool": "close", "page": id }))
                .await
                .expect("closes");
        }
    }
    let tabs = call(&two, json!({ "tool": "tabs" })).await.expect("tabs");
    report.check(
        "tabs are listed per context",
        tabs.as_array().is_some_and(|t| t.len() == 1),
        tabs.as_array().map_or(0, Vec::len),
    );

    // Files.
    let page = open(&one, &format!("{site}/p/files")).await;
    let lines = outline(&one, page).await;
    call(
        &one,
        json!({ "tool": "click", "page": page, "ref": pick(&lines, "- link \"Download report\"") }),
    )
    .await
    .expect("clicks");
    browser
        .until(Duration::from_secs(5), |s| {
            s.downloads
                .iter()
                .any(|d| d.state == "completed")
                .then_some(())
        })
        .await;
    let downloads = call(&one, json!({ "tool": "downloads" }))
        .await
        .expect("downloads");
    let path = downloads[0]["path"].as_str().unwrap_or_default().to_owned();
    let content = std::fs::read_to_string(&path).unwrap_or_default();
    report.check(
        "download",
        content.contains("甲") && downloads[0]["name"] == "报告.csv",
        &downloads[0],
    );
    let foreign = call(&two, json!({ "tool": "downloads" }))
        .await
        .expect("downloads");
    report.check(
        "downloads are listed per context",
        foreign == json!([]),
        &foreign,
    );
    let field = lines
        .lines()
        .find(|l| l.contains("Attachment") && l.contains("[ref="))
        .expect("the file field");
    let field = pick(&lines, field.trim_start());
    call(
        &one,
        json!({ "tool": "upload", "page": page, "ref": field, "files": [path] }),
    )
    .await
    .expect("uploads");
    call(
        &one,
        json!({ "tool": "click", "page": page, "ref": pick(&lines, "- button \"Upload\"") }),
    )
    .await
    .expect("clicks");
    call(&one, json!({ "tool": "wait", "page": page, "until": { "script": "out.textContent" }, "timeout_ms": 3000 })).await.expect("uploads");
    report.check("upload", true, script(&one, page, "out.textContent").await);
    let chooser = call(&one, json!({ "tool": "click", "page": page, "ref": field }))
        .await
        .is_ok();
    let chooser = chooser
        && browser
            .until(Duration::from_secs(1), |s| s.pages.get(&page)?.file_chooser)
            .await
            .is_some();
    report.check(
        "file chooser is announced, not shown",
        chooser,
        "Page.fileChooserOpened",
    );

    // Frames.
    let page = open(&one, &format!("{site}/p/frames")).await;
    call(
        &one,
        json!({ "tool": "wait", "page": page, "until": "loaded", "timeout_ms": 5000 }),
    )
    .await
    .expect("loads");
    let lines = outline(&one, page).await;
    println!("--- frames snapshot\n{lines}\n---");
    let sessions = browser.state().pages[&page]
        .frames
        .values()
        .map(|f| f.session.clone())
        .collect::<std::collections::HashSet<_>>()
        .len();
    let codes: Vec<u32> = lines
        .lines()
        .filter(|l| l.contains("textbox \"Code\""))
        .map(|l| pick(l, "- textbox"))
        .collect();
    let applies: Vec<u32> = lines
        .lines()
        .filter(|l| l.contains("button \"Apply\""))
        .map(|l| pick(l, "- button"))
        .collect();
    for (nth, (code, apply)) in codes.iter().zip(&applies).enumerate() {
        call(
            &one,
            json!({ "tool": "fill", "page": page, "ref": code, "text": format!("K{nth}") }),
        )
        .await
        .expect("fills");
        call(&one, json!({ "tool": "click", "page": page, "ref": apply }))
            .await
            .expect("clicks");
    }
    let lines = outline(&one, page).await;
    report.check(
        "both frames work",
        codes.len() == 2
            && lines.contains("received K0 at site:8080")
            && lines.contains("received K1 at elsewhere:8080"),
        format!("{sessions} protocol sessions"),
    );

    // Chinese text, typed by the user through an input method.
    let page = open(&one, &format!("{site}/p/chinese")).await;
    let lines = outline(&one, page).await;
    let user = User {
        browser: &browser,
        page,
    };
    for (label, line, field) in [
        ("单行", "- textbox \"单行\"", "line.value"),
        ("多行", "- textbox \"多行\"", "area.value"),
        ("富文本", "- textbox \"富文本\"", "rich.textContent"),
    ] {
        call(
            &one,
            json!({ "tool": "click", "page": page, "ref": pick(&lines, line) }),
        )
        .await
        .expect("clicks");
        let empty = user.caret().await.expect("a caret");
        for unfinished in ["n", "ni h", "ni hao"] {
            user.compose(unfinished).await.expect("composes");
        }
        let during = user.caret().await.expect("a caret");
        user.commit("你好").await.expect("commits");
        let after = user.caret().await.expect("a caret");
        browser.give(page, Control::Agent);
        let value = script(&one, page, field).await;
        let moved =
            during["x"].as_f64() > empty["x"].as_f64() && after["x"].as_f64() > empty["x"].as_f64();
        report.check(
            &format!("input method in {label}"),
            value == "你好" && moved,
            format!("{value}; caret empty {empty} composing {during} after {after}"),
        );
    }
    println!(
        "composition events: {}",
        script(&one, page, "seen.slice(0, 10).join(' ')").await
    );

    // Shared control.
    let page = open(&one, &format!("{site}/p/form")).await;
    let lines = outline(&one, page).await;
    let send = pick(&lines, "- button \"Send\"");
    let user = User {
        browser: &browser,
        page,
    };
    let waiting = async {
        let begun = Instant::now();
        let outcome = call(&one, json!({ "tool": "evaluate", "page": page, "script": "new Promise(r => setTimeout(() => r('finished'), 4000))" })).await;
        (outcome, begun.elapsed())
    };
    let taking = async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        user.press(100.0, 130.0).await.expect("the user can press");
    };
    let ((stopped, after), ()) = tokio::join!(waiting, taking);
    report.check(
        "a running call ends when the user takes over",
        matches!(stopped, Err(ToolError::UserInControl)),
        format!("{} after {after:?}", stopped.unwrap_err()),
    );
    let refused = call(&one, json!({ "tool": "click", "page": page, "ref": send })).await;
    report.check(
        "acting while the user has control",
        matches!(refused, Err(ToolError::UserInControl)),
        refused.unwrap_err(),
    );
    let reading = call(&one, json!({ "tool": "snapshot", "page": page }))
        .await
        .expect("reading still works");
    report.check(
        "reading while the user has control",
        reading["page"]["control"] == "user",
        &reading["page"]["control"],
    );
    user.commit("李娜").await.expect("types");
    let handing = async {
        tokio::time::sleep(Duration::from_millis(400)).await;
        browser.give(page, Control::Agent);
    };
    let (back, ()) = tokio::join!(
        call(
            &one,
            json!({ "tool": "wait", "page": page, "until": "handed_back", "timeout_ms": 5000 })
        ),
        handing
    );
    let filled = script(&one, page, "document.querySelector('[name=name]').value").await;
    report.check(
        "agent continues after the user",
        back.is_ok() && filled == "李娜",
        format!("the field holds {filled}"),
    );

    // Pictures and logs.
    let shot = call(
        &one,
        json!({ "tool": "screenshot", "page": page, "ref": null }),
    )
    .await
    .expect("a screenshot");
    let part = call(
        &one,
        json!({ "tool": "screenshot", "page": page, "ref": send }),
    )
    .await
    .expect("a screenshot");
    report.check(
        "screenshot",
        shot["png_bytes"].as_u64() > part["png_bytes"].as_u64(),
        format!(
            "page {} bytes, element {} bytes",
            shot["png_bytes"], part["png_bytes"]
        ),
    );
    let page = open(&one, &format!("{site}/p/trouble")).await;
    browser
        .until(Duration::from_secs(5), |s| {
            (s.pages.get(&page)?.logs.len() >= 4).then_some(())
        })
        .await;
    let logs = call(&one, json!({ "tool": "logs", "page": page }))
        .await
        .expect("logs");
    println!(
        "--- logs\n{}\n---",
        serde_json::to_string_pretty(&logs).unwrap_or_default()
    );
    let sources: Vec<&str> = logs
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|l| l["source"].as_str())
        .collect();
    report.check(
        "console and network errors",
        ["console", "exception", "network"]
            .iter()
            .all(|s| sources.contains(s)),
        sources.join(","),
    );

    // Stale, covered and hostile elements.
    let lines = outline(&one, page).await;
    let row = pick(&lines, "- button \"Row action\"");
    call(
        &one,
        json!({ "tool": "click", "page": page, "ref": pick(&lines, "- button \"Redraw\"") }),
    )
    .await
    .expect("clicks");
    let stale = call(&one, json!({ "tool": "click", "page": page, "ref": row })).await;
    report.check(
        "removed element",
        matches!(stale, Err(ToolError::StaleRef(_))),
        stale.unwrap_err(),
    );
    let covered = call(
        &one,
        json!({ "tool": "click", "page": page, "ref": pick(&lines, "- button \"Behind\"") }),
    )
    .await;
    report.check(
        "covered element",
        matches!(covered, Err(ToolError::Covered { .. })),
        covered.unwrap_err(),
    );
    call(
        &one,
        json!({ "tool": "open", "page": page, "url": format!("{site}/p/hostile") }),
    )
    .await
    .expect("opens");
    let stale = call(&one, json!({ "tool": "click", "page": page, "ref": row })).await;
    report.check(
        "element of an earlier document",
        matches!(stale, Err(ToolError::StaleRef(_))),
        stale.unwrap_err(),
    );
    let lines = outline(&one, page).await;
    report.check(
        "page text cannot forge an outline line",
        lines.lines().count() == 3,
        format!("\n{lines}"),
    );
    let thrown = call(
        &one,
        json!({ "tool": "evaluate", "page": page, "script": "nothing.here" }),
    )
    .await;
    report.check(
        "script error",
        matches!(thrown, Err(ToolError::Script(_))),
        thrown.unwrap_err(),
    );

    // Navigation errors.
    for url in [
        "http://nowhere.invalid/",
        "http://site:9/",
        "https://site:8080/",
        "tel:1",
        "file:///etc/passwd",
    ] {
        let begun = Instant::now();
        let refused = call(&one, json!({ "tool": "open", "page": page, "url": url })).await;
        report.check(
            "navigation error",
            matches!(refused, Err(ToolError::Navigation { .. })),
            format!(
                "{} in {:?}",
                refused
                    .map(|v| v.to_string())
                    .unwrap_or_else(|e| e.to_string()),
                begun.elapsed()
            ),
        );
    }
    let mut clicked = 0;
    for _ in 0..20 {
        call(
            &one,
            json!({ "tool": "open", "page": page, "url": format!("{site}/p/dialog") }),
        )
        .await
        .expect("opens");
        let lines = outline(&one, page).await;
        clicked += u32::from(
            call(
                &one,
                json!({ "tool": "click", "page": page, "ref": pick(&lines, "- button \"Alert\"") }),
            )
            .await
            .is_err(),
        );
        call(
            &one,
            json!({ "tool": "dialog", "page": page, "accept": true }),
        )
        .await
        .expect("answers");
    }
    report.check(
        "clicks right after opening",
        clicked == 20,
        format!("{clicked} of 20 arrived"),
    );
    let missing = call(
        &one,
        json!({ "tool": "open", "page": page, "url": format!("{site}/p/absent") }),
    )
    .await;
    println!("404: {missing:?}");

    // A page that hangs.
    call(
        &one,
        json!({ "tool": "open", "page": page, "url": format!("{site}/p/trouble") }),
    )
    .await
    .expect("opens");
    let lines = outline(&one, page).await;
    let begun = Instant::now();
    let hung = call(
        &one,
        json!({ "tool": "click", "page": page, "ref": pick(&lines, "- button \"Hang\"") }),
    )
    .await;
    println!(
        "click that hangs the page: {:?} in {:?}",
        hung.as_ref().map_err(ToString::to_string),
        begun.elapsed()
    );
    let begun = Instant::now();
    let hung = call(&one, json!({ "tool": "snapshot", "page": page })).await;
    report.check(
        "page that hangs",
        matches!(hung, Err(ToolError::Unresponsive(_))),
        format!(
            "{} in {:?}",
            hung.map(|v| v.to_string())
                .unwrap_or_else(|e| e.to_string()),
            begun.elapsed()
        ),
    );
    let other = open(&one, &format!("{site}/p/dialog")).await;
    report.check(
        "other pages keep working",
        outline(&one, other).await.contains("Alert"),
        "a second tab answers",
    );
    let session = browser.state().pages[&page].session.clone();
    let begun = Instant::now();
    let stopped = browser
        .cdp
        .call(
            &session,
            "Runtime.terminateExecution",
            json!({}),
            Duration::from_secs(5),
        )
        .await;
    let revived = call(&one, json!({ "tool": "snapshot", "page": page })).await;
    report.check(
        "the hung script can be stopped",
        revived.is_ok(),
        format!(
            "{:?}, page answers after {:?}",
            stopped.is_ok(),
            begun.elapsed()
        ),
    );

    // Crashes.
    drop(browser.cdp.send(&session, "Page.crash", json!({})));
    let noticed = browser
        .until(Duration::from_secs(5), |s| {
            s.pages.get(&page)?.crashed.then_some(())
        })
        .await;
    let crashed = call(&one, json!({ "tool": "snapshot", "page": page })).await;
    report.check(
        "page crash",
        noticed.is_some() && matches!(crashed, Err(ToolError::PageCrashed)),
        crashed.unwrap_err(),
    );
    let again = call(
        &one,
        json!({ "tool": "open", "page": page, "url": format!("{site}/p/form") }),
    )
    .await;
    let again = again.is_ok() && outline(&one, page).await.contains("Order form");
    report.check("crashed page opens again", again, "the same page id works");
    let begun = Instant::now();
    // SAFETY: the process id is the child this program started.
    unsafe { libc::kill(browser.pid as i32, libc::SIGKILL) };
    while browser.cdp.is_open() && begun.elapsed() < Duration::from_secs(5) {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    let gone = call(&one, json!({ "tool": "snapshot", "page": page })).await;
    let noticed = begun.elapsed();
    tokio::time::sleep(Duration::from_millis(100)).await;
    report.check(
        "browser crash",
        gone.is_err(),
        format!(
            "{} noticed after {noticed:?}; exit {:?}",
            gone.unwrap_err(),
            browser.exit().await
        ),
    );

    println!("{} failed", report.failed);
    std::process::exit(i32::from(report.failed > 0));
}
