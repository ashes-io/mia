//! mia's window with a workbench in full swing, and no agent behind it.
//!
//!     cargo run -p mia-ui --example window                 # a window to try it in
//!     cargo run -p mia-ui --example window -- <directory>  # pictures of every state it can be in
//!
//! Pictures need no display.

extern crate gpui_kit as gpui;

mod browsing;
#[path = "../../tests/sample/mod.rs"]
#[allow(dead_code, reason = "tests use the rest of it")]
mod sample;
mod scenes;

use std::{path::Path, sync::Arc, time::Duration};

use gpui_kit::{component::ThemeMode, test::TestWindowExt as _, *};
use mia_domain::{Entry, Live, Matter, Passage, Workbench};
use mia_ui::*;
use sample::Backstage;
use scenes::{SCENES, Scene};
use serde_json::{Value, json};
use uuid::Uuid;

/// What a scene changes behind the window's back.
impl Global for Backstage {}

/// What a scene is told through.
struct Shown(Entity<MainWindow>);

impl Global for Shown {}

fn main() {
    match std::env::args().nth(1) {
        Some(directory) => take_pictures(Path::new(&directory)),
        None => application().with_assets(Assets).run(|cx| {
            mia_ui::init(cx);
            let workbench = sample::workbench(cx.language());
            let backstage = Backstage::with(sample::talks(cx.language()));
            write(backstage.clone(), cx);
            MainWindow::open(Ok(Arc::new(workbench)), backstage, None, cx).detach_and_log_err(cx);
        }),
    }
}

/// Has the agent of a running session say something a hundred times a second, over and over.
fn write(backstage: Backstage, cx: &App) {
    let session = sample::id(13);
    let answer = sample::decoder(cx.language()).events.into_iter();
    let answer = answer
        .rev()
        .nth(1)
        .expect("the answer comes before the end");
    let Entry::Passage(Passage::Text(text)) = answer.entry.clone() else {
        unreachable!("the agent has the last word");
    };
    cx.spawn(async move |cx| {
        loop {
            for (end, _) in text.char_indices().step_by(4) {
                cx.background_executor()
                    .timer(Duration::from_millis(10))
                    .await;
                let live = Live {
                    writing: Some(Passage::Text(text[..end].into())),
                    ..Live::default()
                };
                cx.update(|cx| backstage.tell(session, Vec::new(), live, cx));
            }
            let entry = vec![answer.clone()];
            cx.update(|cx| backstage.tell(session, entry, Live::default(), cx));
        }
    })
    .detach();
}

fn take_pictures(directory: &Path) {
    std::fs::create_dir_all(directory).expect("the directory can be created");
    let only = std::env::args().nth(2);
    let text = platform::current_platform(true).text_system();
    for (width, height) in [
        (1400., 860.),
        (1000., 760.),
        (800., 700.),
        (480., 560.),
        (360., 780.),
    ] {
        for theme in [ThemeMode::Light, ThemeMode::Dark] {
            for l in Language::all() {
                for scene in scenes() {
                    let name =
                        [scene.name, &width.to_string(), theme.name(), l.tag()].join("-") + ".png";
                    if only
                        .as_ref()
                        .is_some_and(|only| !only.split(',').any(|part| name.contains(part)))
                    {
                        continue;
                    }
                    let file = directory.join(&name);
                    let (mut cx, window) = open(scene, (width, height), theme, l, text.clone());
                    cx.capture_screenshot(window)
                        .expect("the window is rendered")
                        .save(&file)
                        .expect("the picture is written");
                    println!("{}", file.display());
                }
            }
        }
    }
}

/// Every state there is.
pub fn scenes() -> impl Iterator<Item = &'static Scene> {
    SCENES.iter().chain(browsing::SCENES)
}

/// A window in this state, which needs no display.
pub fn open(
    scene: &Scene,
    size: (f32, f32),
    theme: ThemeMode,
    l: Language,
    text: Arc<dyn PlatformTextSystem>,
) -> (HeadlessAppContext, AnyWindowHandle) {
    let mut cx = HeadlessAppContext::with_platform(
        text,
        Arc::new(Assets),
        platform::current_headless_renderer,
    );
    let mut memory = (scene.memory)();
    memory["frame"] =
        json!({ "x": 0., "y": 0., "width": size.0, "height": size.1, "maximized": false });
    memory["appearance"] = json!(theme);
    memory["language"] = json!(l);
    let scenes::State {
        workbench,
        backstage,
    } = (scene.state)(l);
    let (mut workbench, trouble) = match workbench {
        Ok(workbench) => (workbench, None),
        Err(trouble) => (Workbench::default(), Some(trouble)),
    };
    let page = memory.get("page").cloned();
    let had_panes = memory.get("panes").is_some();
    // mia opens with what waits for the user, but the scene is about this.
    let first = first_pane(&memory).filter(|_| page.is_none());
    workbench.settings.insert("window".into(), memory);
    cx.update(|cx| {
        mia_ui::init(cx);
        cx.set_global(backstage.clone());
        let opening = MainWindow::open(Ok(Arc::new(workbench)), backstage, first, cx);
        cx.spawn(async move |cx| {
            let window = opening.await.expect("the window opens");
            cx.update(|cx| cx.set_global(Shown(window.clone())));
            if let Some(trouble) = trouble {
                window.update(cx, |window, cx| window.show(Err(trouble), cx));
            }
        })
        .detach();
    });
    cx.run_until_parked();
    let window = cx.update(|cx| cx.windows())[0];
    settle(window, &mut cx);
    if let Some(page) = page {
        let page = serde_json::from_value(page).expect("there is such a page");
        let shown = cx.update(|cx| cx.global::<Shown>().0.clone());
        cx.update(|cx| shown.update(cx, |shown, cx| shown.go(page, cx)));
        settle(window, &mut cx);
    } else if had_panes && first.is_none() {
        cx.update_window(window, |_, window, cx| {
            if window.try_find("stage").is_none() {
                window.click("back-to-sessions", cx);
            }
        })
        .expect("the window is open");
        settle(window, &mut cx);
    }
    for act in scene.acts {
        cx.update_window(window, |_, window, cx| act(window, cx))
            .expect("the window is open");
        settle(window, &mut cx);
    }
    (cx, window)
}

/// What is in the first pane that this memory has.
fn first_pane(memory: &Value) -> Option<Matter> {
    let mut node = memory.pointer("/panes/root")?;
    while let Some(first) = node.pointer("/Split/parts/0/node") {
        node = first;
    }
    let shown = node.pointer("/Pane/shows")?;
    let id = |id: &Value| serde_json::from_value::<Uuid>(id.clone()).ok();
    match shown.get("mission") {
        Some(mission) => id(mission).map(|id| Matter::Mission(id.into())),
        None => id(shown).map(|id| Matter::Session(id.into())),
    }
}

/// Lets every movement come to its end.
pub fn settle(window: AnyWindowHandle, cx: &mut HeadlessAppContext) {
    for _ in 0..4 {
        cx.run_until_parked();
        cx.advance_clock(Duration::from_millis(200));
        cx.update_window(window, |_, window, cx| window.render_frame(cx))
            .expect("the window is open");
    }
}
