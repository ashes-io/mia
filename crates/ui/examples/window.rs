//! mia's window with a workbench in full swing, and no agent behind it.
//!
//!     cargo run -p mia-ui --example window                 # a window to try it in
//!     cargo run -p mia-ui --example window -- <directory>  # pictures of every state it can be in
//!
//! Pictures need no display.

extern crate gpui_kit as gpui;

#[path = "../tests/sample/models.rs"]
mod models;
#[path = "../tests/sample/mod.rs"]
mod sample;

use std::{path::Path, sync::Arc, time::Duration};

use gpui_kit::{
    component::ThemeMode,
    test::{TestQueryExt as _, TestWindowExt as _},
    *,
};
use mia_domain::Workbench;
use mia_ui::*;
use sample::CELIA;
use serde_json::{Value, json};
use uuid::Uuid;

/// A state of the window, reached the way a user reaches it.
struct Scene {
    name: &'static str,
    state: fn(Language) -> std::result::Result<Workbench, Trouble>,
    /// What the window remembers.
    memory: fn() -> Value,
    act: fn(&mut Window, &mut App),
}

const NOTHING: fn(&mut Window, &mut App) = |_, _| {};

const SCENES: [Scene; 21] = [
    Scene {
        name: "inbox",
        state: |l| Ok(sample::workbench(l)),
        memory: || opened(&[13, 12]),
        act: NOTHING,
    },
    Scene {
        name: "decision",
        state: |l| Ok(sample::workbench(l)),
        memory: || opened(&[12, 13, 101]),
        act: NOTHING,
    },
    Scene {
        name: "bot",
        state: |l| Ok(sample::workbench(l)),
        memory: || {
            let mut memory = opened(&[101]);
            memory["place"] = json!({ "Bot": Uuid::from_u128(CELIA) });
            memory
        },
        act: NOTHING,
    },
    Scene {
        name: "grid",
        state: |l| Ok(sample::workbench(l)),
        memory: || {
            let mut memory = opened(&[13, 14, 15, 20]);
            memory["grid"] = json!(true);
            memory
        },
        act: NOTHING,
    },
    Scene {
        name: "search",
        state: |l| Ok(sample::workbench(l)),
        memory: || opened(&[13, 12]),
        act: |window, cx| window.press("ctrl-k", cx),
    },
    Scene {
        name: "found",
        state: |l| Ok(sample::workbench(l)),
        memory: || opened(&[13, 12]),
        act: |window, cx| {
            window.press("ctrl-k", cx);
            let query = cx.language().pick("dec", "解码");
            window.input(query, cx);
        },
    },
    Scene {
        name: "drawer",
        state: |l| Ok(sample::workbench(l)),
        memory: || opened(&[13, 12]),
        act: |window, cx| window.press("ctrl-2", cx),
    },
    Scene {
        name: "menu",
        state: |l| Ok(sample::workbench(l)),
        memory: || opened(&[13, 12]),
        act: |window, cx| window.click("look", cx),
    },
    Scene {
        name: "news",
        state: |l| Ok(sample::workbench(l)),
        memory: || opened(&[13, 12]),
        act: |window, cx| window.click("bell", cx),
    },
    Scene {
        name: "projects",
        state: |l| Ok(sample::workbench(l)),
        memory: || json!({ "place": { "Page": "Projects" } }),
        act: NOTHING,
    },
    Scene {
        name: "removal",
        state: |l| Ok(sample::workbench(l)),
        memory: || json!({ "place": { "Page": "Projects" } }),
        act: |window, cx| {
            let project = ElementId::Uuid(Uuid::from_u128(1));
            window
                .within("projects")
                .within(project)
                .click("remove", cx);
        },
    },
    Scene {
        name: "welcome",
        state: |_| Ok(Workbench::default()),
        memory: || json!({}),
        act: NOTHING,
    },
    Scene {
        name: "quiet",
        state: |l| {
            let mut workbench = sample::workbench(l);
            workbench.items.clear();
            workbench.sessions.clear();
            Ok(workbench)
        },
        memory: || json!({}),
        act: NOTHING,
    },
    Scene {
        name: "crowded",
        state: |l| Ok(crowded(l)),
        memory: || opened(&[13, 14, 15, 151, 12, 17, 20, 101, 102, 103]),
        act: NOTHING,
    },
    Scene {
        name: "general",
        state: |l| Ok(sample::workbench(l)),
        memory: || set_at(json!("General")),
        act: NOTHING,
    },
    Scene {
        name: "providers",
        state: |l| Ok(with_models(l)),
        memory: || set_at(json!("Providers")),
        act: NOTHING,
    },
    Scene {
        name: "no-providers",
        state: |l| Ok(sample::workbench(l)),
        memory: || set_at(json!("Providers")),
        act: NOTHING,
    },
    Scene {
        name: "provider",
        state: |l| Ok(with_models(l)),
        memory: || set_at(json!({ "Provider": Uuid::from_u128(6) })),
        act: |window, cx| {
            press_on(["Address", "地址"], window, cx);
            window.input("?", cx);
            window.press("enter", cx);
        },
    },
    Scene {
        name: "new-provider",
        state: |l| Ok(sample::workbench(l)),
        memory: || set_at(json!("NewProvider")),
        act: |window, cx| window.click(("preset", 0usize), cx),
    },
    Scene {
        name: "missing",
        state: |l| Ok(sample::workbench(l)),
        memory: || json!({ "place": { "Page": "Messages" } }),
        act: NOTHING,
    },
    Scene {
        name: "trouble",
        state: |_| {
            Err(Trouble {
                cause: Cause::Damaged("file is not a database".into()),
                folder: "/home/you/.local/share/mia".into(),
            })
        },
        memory: || json!({}),
        act: NOTHING,
    },
];

/// A window with these sessions open, the first one on the stage.
fn opened(sessions: &[u128]) -> Value {
    let sessions: Vec<_> = sessions.iter().map(|n| Uuid::from_u128(*n)).collect();
    json!({ "tabs": sessions, "recent": sessions })
}

/// Clicks on what goes by one of these names.
fn press_on(names: [&str; 2], window: &mut Window, cx: &mut App) {
    window.render_frame(cx);
    let found = names.iter().find_map(|name| window.try_find_by_label(name));
    let place = found.expect("it is on screen").bounds().center();
    window.drag(place, place, cx);
}

/// A window with this page of the settings open.
fn set_at(spot: Value) -> Value {
    json!({ "place": { "Page": "Settings" }, "settings": spot })
}

fn with_models(l: Language) -> Workbench {
    let mut workbench = sample::workbench(l);
    let (name, value) = models::stored(&models::many());
    workbench.settings.insert(name, value);
    workbench
}

/// Long names and two hundred items.
fn crowded(l: Language) -> Workbench {
    let mut workbench = sample::workbench(l);
    let long = l.pick(
        "Find out why the import of very large files from the shared drive stops halfway \
         through without an error",
        "查清楚从共享盘导入特别大的文件时为什么会在中途停下来而且没有任何错误提示",
    );
    workbench.bots[0].name = l
        .pick(
            "Celia of the Overlong Family Name",
            "名字特别特别长的阿青同学",
        )
        .into();
    workbench.sessions[6].title = long.into();
    workbench.projects[0].name = "shop-web-with-a-very-long-folder-name".into();
    for n in 0..200 {
        let mut item = sample::item(1000 + n, long, 1 + n % 5);
        match n % 4 {
            0 => {
                let question = sample::decision(long, &[long, l.pick("No", "不")]);
                item.ask(question, sample::ago(n as i64)).unwrap();
            }
            1 => item.finish(0, sample::ago(n as i64)).unwrap(),
            _ => item.proceed(sample::ago(n as i64)).unwrap(),
        }
        workbench.items.push(item);
    }
    workbench
}

fn main() {
    match std::env::args().nth(1) {
        Some(directory) => take_pictures(Path::new(&directory)),
        None => application().with_assets(Assets).run(|cx| {
            mia_ui::init(cx);
            let workbench = sample::workbench(cx.language());
            let print = |command, _: &mut App| println!("{command:?}");
            MainWindow::open(Ok(Arc::new(workbench)), print, cx).detach_and_log_err(cx);
        }),
    }
}

fn take_pictures(directory: &Path) {
    std::fs::create_dir_all(directory).expect("the directory can be created");
    let only = std::env::args().nth(2);
    let text = platform::current_platform(true).text_system();
    for (width, height) in [(1400., 860.), (1000., 760.), (800., 700.), (480., 560.)] {
        for theme in [ThemeMode::Light, ThemeMode::Dark] {
            for (l, language) in [(Language::English, "en"), (Language::Chinese, "zh")] {
                for scene in &SCENES {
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
    let (mut workbench, trouble) = match (scene.state)(l) {
        Ok(workbench) => (workbench, None),
        Err(trouble) => (Workbench::default(), Some(trouble)),
    };
    workbench.settings.insert("window".into(), memory);
    cx.update(|cx| {
        mia_ui::init(cx);
        let opening = MainWindow::open(Ok(Arc::new(workbench)), |_, _| {}, cx);
        cx.spawn(async move |cx| {
            let window = opening.await.expect("the window opens");
            if let Some(trouble) = trouble {
                window.update(cx, |window, cx| window.show(Err(trouble), cx));
            }
        })
        .detach();
    });
    cx.run_until_parked();
    let window = cx.update(|cx| cx.windows())[0];
    settle(window, &mut cx);
    cx.update_window(window, |_, window, cx| (scene.act)(window, cx))
        .expect("the window is open");
    settle(window, &mut cx);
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
