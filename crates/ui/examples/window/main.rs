//! mia's window with a workbench in full swing, and no agent behind it.
//!
//!     cargo run -p mia-ui --example window                 # a window to try it in
//!     cargo run -p mia-ui --example window -- <directory>  # pictures of every state it can be in
//!
//! Pictures need no display.

extern crate gpui_kit as gpui;

mod browsing;
#[path = "../../tests/sample/models.rs"]
mod models;
#[path = "../../tests/sample/mod.rs"]
#[allow(dead_code, reason = "tests use the rest of it")]
mod sample;
mod scenes;

use std::{path::Path, sync::Arc, time::Duration};

use gpui_kit::{component::ThemeMode, test::TestWindowExt as _, *};
use mia_domain::{Entry, Live, Passage, Workbench};
use mia_ui::*;
use sample::Backstage;
use scenes::{SCENES, Scene};
use serde_json::json;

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
            MainWindow::open(Ok(Arc::new(workbench)), backstage, cx).detach_and_log_err(cx);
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
    for (width, height) in [(1400., 860.), (1000., 760.), (800., 700.), (480., 560.)] {
        for theme in [ThemeMode::Light, ThemeMode::Dark] {
            for (l, language) in [(Language::English, "en"), (Language::Chinese, "zh")] {
                for scene in SCENES.iter().chain(browsing::SCENES) {
                    let name = format!("{}-{width}-{}-{language}.png", scene.name, theme.name());
                    if only.as_ref().is_some_and(|only| !name.contains(only)) {
                        continue;
                    }
                    let text = text.clone();
                    take_picture(
                        scene,
                        (width, height),
                        theme,
                        l,
                        text,
                        &directory.join(&name),
                    );
                }
            }
        }
    }
}

fn take_picture(
    scene: &Scene,
    size: (f32, f32),
    theme: ThemeMode,
    l: Language,
    text: Arc<dyn PlatformTextSystem>,
    file: &Path,
) {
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
    workbench.settings.insert("window".into(), memory);
    cx.update(|cx| {
        mia_ui::init(cx);
        cx.set_global(backstage.clone());
        let opening = MainWindow::open(Ok(Arc::new(workbench)), backstage, cx);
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
    for act in scene.acts {
        cx.update_window(window, |_, window, cx| act(window, cx))
            .expect("the window is open");
        settle(window, &mut cx);
    }
    cx.capture_screenshot(window)
        .expect("the window is rendered")
        .save(file)
        .expect("the picture is written");
    println!("{}", file.display());
}

/// Lets every movement come to its end.
fn settle(window: AnyWindowHandle, cx: &mut HeadlessAppContext) {
    for _ in 0..4 {
        cx.run_until_parked();
        cx.advance_clock(Duration::from_millis(200));
        cx.update_window(window, |_, window, cx| window.render_frame(cx))
            .expect("the window is open");
    }
}
