//! The browser as a program: finding it, starting it, and how it ends.

#[path = "../common/mod.rs"]
mod common;

use std::{
    env, fs, io::Write as _, os::unix::fs::PermissionsExt as _, path::Path, process::Command,
    sync::mpsc,
};

use common::{Agent, PLENTY, Site, eventually, folder, processes};
use mia_browser::{
    Action, Browser, DownloadError, Event, Fetched, NoBrowser, Program, Refusal, Rules, Source,
};
use zip::{ZipWriter, write::SimpleFileOptions};

/// The browser of the test image.
const CHROME: &str = "/opt/chrome-linux64/chrome";

fn open(agent: &Agent, path: &str) -> Result<serde_json::Value, Refusal> {
    agent.act(Action::Open {
        address: Site::shared().page(path),
        page: None,
    })
}

#[test]
fn it_runs_from_the_first_page_to_the_last() {
    let folder = folder();
    let browser = Browser::new(folder.clone());
    assert!(processes(&folder).is_empty());
    let (one, other) = (Agent::new(&browser), Agent::new(&browser));
    let (first, second) = (
        one.open(Site::shared().page("form")),
        other.open(Site::shared().page("long")),
    );
    assert!(!processes(&folder).is_empty());
    for process in processes(&folder) {
        // A dump of the memory would hold what the user typed. At this size none is written.
        let limits = fs::read_to_string(format!("/proc/{}/limits", process.id)).unwrap();
        let dumps = limits
            .lines()
            .find(|line| line.starts_with("Max core file size"));
        let limit = dumps.and_then(|line| line.split_whitespace().nth(4));
        assert_eq!(limit, Some("1"), "{limits}");
    }
    one.act(Action::Close { page: first }).unwrap();
    assert!(other.outline(second).contains("Long page"));
    other.act(Action::Close { page: second }).unwrap();
    eventually(|| processes(&folder).is_empty().then_some(()));

    let third = one.open(Site::shared().page("form"));
    assert!(third > second, "numbers are not used again");
    drop(browser);
    eventually(|| processes(&folder).is_empty().then_some(()));
}

#[test]
fn logins_last_only_in_sessions_that_may_keep_them() {
    let folder = folder();
    let site = Site::shared();
    let lasting = Rules {
        lasting_logins: true,
        ..Rules::default()
    };
    for earlier in ["", "seen=yes"] {
        let browser = Browser::new(folder.clone());
        let agent = Agent::with_rules(&browser, lasting.clone());
        let page = agent.open(site.page("cookie"));
        let outline = agent.outline(page);
        assert!(outline.contains(earlier) && (earlier.is_empty() != outline.contains("seen")));
        agent.open(site.page("cookie?seen=yes; Max-Age=100000"));
        let other = Agent::new(&browser);
        let page = other.open(site.page("cookie"));
        assert!(!other.outline(page).contains("seen"));
    }
}

#[test]
fn a_login_is_not_lost_when_the_last_page_closes() {
    let folder = folder();
    let browser = Browser::new(folder.clone());
    let site = Site::shared();
    let lasting = Rules {
        lasting_logins: true,
        ..Rules::default()
    };
    let agents = [Agent::new(&browser), Agent::with_rules(&browser, lasting)];
    let pages = agents
        .each_ref()
        .map(|agent| agent.open(site.page("cookie?login=mine")));
    for (agent, page) in agents.iter().zip(pages) {
        agent.act(Action::Close { page }).unwrap();
    }
    eventually(|| processes(&folder).is_empty().then_some(()));
    for agent in &agents {
        let page = agent.open(site.page("cookie"));
        let outline = agent.outline(page);
        assert!(outline.contains("login=mine"), "{outline}");
    }
}

#[test]
fn a_browser_that_dies_says_so_and_starts_again_with_the_next_page() {
    let folder = folder();
    let browser = Browser::new(folder.clone());
    let agent = Agent::new(&browser);
    let page = agent.open(Site::shared().page("form"));
    processes(&folder)[0].kill();
    agent.wait_for(|event| (*event == Event::Died).then_some(()));
    assert_eq!(agent.pages(), []);
    let snapshot = Action::Snapshot {
        page,
        within: None,
        limit: None,
    };
    assert_eq!(agent.act(snapshot), Err(Refusal::NoSuchPage(page)));
    let page = agent.open(Site::shared().page("form"));
    assert!(agent.outline(page).contains("Gift wrap"));
}

#[test]
fn a_crashed_page_says_so_and_can_be_opened_again() {
    let folder = folder();
    let browser = Browser::new(folder.clone());
    let agent = Agent::new(&browser);
    let page = agent.open(Site::shared().page("form"));
    for process in processes(&folder).iter().filter(|process| process.is_page) {
        process.kill();
    }
    eventually(|| agent.pages()[0].crashed.then_some(()));
    let snapshot = Action::Snapshot {
        page,
        within: None,
        limit: None,
    };
    assert_eq!(agent.act(snapshot), Err(Refusal::PageCrashed));
    let again = Action::Open {
        address: Site::shared().page("form"),
        page: Some(page),
    };
    agent.act(again).unwrap();
    assert!(agent.outline(page).contains("Gift wrap"));
    assert!(!agent.pages()[0].crashed);
}

#[test]
fn a_browser_that_does_not_start_is_explained_in_its_own_words() {
    let folder = folder();
    let browser = Browser::new(folder.clone());
    let agent = Agent::new(&browser);
    let missing = folder.join("nothing");
    browser.programs().choose(Some(missing.clone()));
    let refusal = Refusal::NoBrowser(NoBrowser::ChosenMissing(missing));
    assert_eq!(open(&agent, "form"), Err(refusal));

    let broken = folder.join("broken");
    write_program(&broken, "echo 'cannot open libmissing.so' >&2; exit 3");
    browser.programs().choose(Some(broken));
    let said = "cannot open libmissing.so".into();
    let refusal = Refusal::NoBrowser(NoBrowser::Failed { said });
    assert_eq!(open(&agent, "form"), Err(refusal));

    browser.programs().choose(Some(CHROME.into()));
    assert!(open(&agent, "form").is_ok());
}

/// Runs a test of this program again by itself, in surroundings that only a new process can have.
/// Returns whether this is that second run.
fn is_in(surroundings: &[&str], test: &str) -> bool {
    const AGAIN: &str = "MIA_TEST_AGAIN";
    if env::var_os(AGAIN).is_some() {
        return true;
    }
    let (program, arguments) = surroundings.split_first().expect("something to run it in");
    let output = Command::new(program)
        .args(arguments)
        .arg(env::current_exe().unwrap())
        .args(["--exact", test, "--nocapture"])
        .env(AGAIN, "yes")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout) + String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success() && text.contains("1 passed"),
        "{text}"
    );
    false
}

#[test]
fn without_a_sandbox_it_does_not_start_and_says_why() {
    // User spaces, which a sandbox is made of, can only be nested so deep.
    let nest =
        "if unshare -U true; then exec unshare -Uc sh -c \"$0\" \"$0\" \"$@\"; fi; exec \"$@\"";
    let test = "without_a_sandbox_it_does_not_start_and_says_why";
    if !is_in(&["sh", "-c", nest, nest], test) {
        return;
    }
    let browser = Browser::new(folder());
    let agent = Agent::new(&browser);
    match open(&agent, "form") {
        Err(Refusal::NoBrowser(NoBrowser::NoSandbox { said })) => println!("{said}"),
        answer => panic!("{answer:?}"),
    }
}

#[test]
fn a_browser_can_be_downloaded_where_there_is_none() {
    let bare = ["env", "PATH=/usr/bin:/bin"];
    if !is_in(&bare, "a_browser_can_be_downloaded_where_there_is_none") {
        return;
    }
    let folder = folder();
    let browser = Browser::new(folder.clone());
    let programs = browser.programs();
    let agent = Agent::new(&browser);
    match programs.find() {
        Err(NoBrowser::NotFound { looked_for }) => {
            assert!(looked_for.iter().any(|it| it == "chromium"));
        }
        found => panic!("{found:?}"),
    }
    assert!(matches!(
        open(&agent, "form"),
        Err(Refusal::NoBrowser(NoBrowser::NotFound { .. }))
    ));

    let site = Site::shared();
    programs.use_mirror(Some(site.page("index.json")));
    site.put("index.json", index("9.0.10.1", &site.page("nothing here")));
    assert!(matches!(
        download(&browser),
        Err(DownloadError::Unreachable(_))
    ));

    site.put("chrome.zip", archive());
    for version in ["9.0.10.1", "10.0.0.2"] {
        site.put("index.json", index(version, &site.page("chrome.zip")));
        let program = download(&browser).unwrap();
        let source = Source::Downloaded {
            version: version.into(),
        };
        assert_eq!(program.source, source);
        assert_eq!(programs.find(), Ok(program));
        assert_eq!(newer(&browser), Ok(None));
        site.put("index.json", index("10.0.0.10", ""));
        assert_eq!(newer(&browser), Ok(Some("10.0.0.10".into())));
    }
    assert!(open(&agent, "form").is_ok(), "the copy runs");
    let copies = fs::read_dir(folder.join("programs")).unwrap();
    assert_eq!(copies.count(), 1, "the older one is gone");
}

#[test]
fn a_download_that_nobody_wants_any_more_leaves_nothing_behind() {
    let folder = folder();
    let browser = Browser::new(folder.clone());
    let site = Site::shared();
    site.put("endless.json", index("1.2.3.4", &site.page("endless")));
    browser
        .programs()
        .use_mirror(Some(site.page("endless.json")));
    let (sender, told) = mpsc::channel();
    let fetch = browser.programs().download(move |fetched| {
        let _ = sender.send(fetched);
    });
    let part = Fetched::Part {
        bytes: 10,
        total: 1_000_000,
    };
    // The bytes may be too few to be worth telling.
    let _ = part;
    eventually(|| {
        folder
            .join("programs/incoming/archive")
            .exists()
            .then_some(())
    });
    drop(fetch);
    assert_eq!(
        told.recv_timeout(PLENTY),
        Err(mpsc::RecvTimeoutError::Disconnected)
    );
    assert_eq!(fs::read_dir(folder.join("programs")).unwrap().count(), 0);
}

fn download(browser: &Browser) -> Result<Program, DownloadError> {
    let (sender, told) = mpsc::channel();
    let _fetch = browser.programs().download(move |fetched| {
        let _ = sender.send(fetched);
    });
    let mut parts = Vec::new();
    loop {
        match told.recv_timeout(PLENTY).unwrap() {
            Fetched::Done(done) => {
                if done.is_ok() {
                    let [.., Fetched::Part { bytes, total }, Fetched::Unpacking] = &parts[..]
                    else {
                        panic!("{parts:?}");
                    };
                    assert_eq!(bytes, total);
                }
                return done;
            }
            part => parts.push(part),
        }
    }
}

fn newer(browser: &Browser) -> Result<Option<String>, DownloadError> {
    let (sender, told) = mpsc::channel();
    browser.programs().check(move |newer| {
        let _ = sender.send(newer);
    });
    told.recv_timeout(PLENTY).unwrap()
}

/// The list of versions in the form that Google gives it.
fn index(version: &str, address: &str) -> String {
    let platform = if cfg!(target_arch = "aarch64") {
        "linux-arm64"
    } else {
        "linux64"
    };
    serde_json::json!({
        "timestamp": "2026-12-01T00:00:00.000Z",
        "channels": {
            "Stable": {
                "channel": "Stable",
                "version": version,
                "revision": "1",
                "downloads": {
                    "chrome": [
                        { "platform": "win64", "url": "http://127.0.0.1:1/" },
                        { "platform": platform, "url": address },
                    ],
                    "chromedriver": [],
                },
            },
            "Beta": { "channel": "Beta", "version": "99.0.0.0", "downloads": { "chrome": [] } },
        },
    })
    .to_string()
}

/// An archive like Google's, whose program leads to the browser of the test image.
fn archive() -> Vec<u8> {
    let mut archive = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().unix_permissions(0o755);
    let folder = if cfg!(target_arch = "aarch64") {
        "chrome-linux-arm64"
    } else {
        "chrome-linux64"
    };
    archive
        .start_file(format!("{folder}/chrome"), options)
        .unwrap();
    write!(archive, "#!/bin/sh\nexec {CHROME} \"$@\"\n").unwrap();
    archive.finish().unwrap().into_inner()
}

fn write_program(path: &Path, script: &str) {
    fs::write(path, format!("#!/bin/sh\n{script}\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}
