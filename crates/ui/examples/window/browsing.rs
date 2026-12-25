//! The states of the browser that a picture is taken of.

use gpui_kit::{
    App, Modifiers, MouseButton, Role, Window,
    test::{TestEventExt as _, TestWindowExt as _},
};
use mia_browser::{
    Control, Dialog, DialogKind, DownloadError, Event, Fetched, Menu, NoBrowser, Page, PageId,
    Picture, Point, Refusal, Size, WantsFiles,
};
use mia_ui::Language;
use serde_json::{Value, json};

use super::{
    sample::{self, Backstage, Either as _, Scripted, id, page},
    scenes::{Scene, State, usual, without_browser},
};

/// The session whose agent uses the browser.
const SHOWN: u128 = 13;
const FIRST: PageId = PageId(1);

/// The browser is beside the session.
fn beside() -> Value {
    json!({
        "panes": sample::panes(&[&[SHOWN]]),
        "side_open": true,
        "panel": "Browser",
    })
}

pub const SCENES: &[Scene] = &[
    Scene {
        name: "browser",
        state: browsing,
        memory: beside,
        acts: &[],
    },
    Scene {
        name: "browser-pane",
        state: browsing,
        memory: beside,
        acts: &[|window, cx| {
            let pages = window.within("pages").find_all_by_role(Role::Button);
            let page = pages.first().expect("a page is listed").bounds().center();
            window.change_modifiers(Modifiers::control(), cx);
            window.pointer_down(page, MouseButton::Left, cx);
            window.pointer_up(page, MouseButton::Left, cx);
        }],
    },
    Scene {
        name: "browser-pressed",
        state: browsing,
        memory: beside,
        acts: &[|_, cx| {
            // The ring would be gone before the picture is taken.
            cx.set_reduce_motion(true);
            let at = Point { x: 150., y: 170. };
            cx.global::<Backstage>()
                .browser
                .tell(Event::Pressed(FIRST, at));
        }],
    },
    Scene {
        name: "browser-yours",
        state: |l| {
            let state = with(l, |page| {
                page.control = Control::User { asked: None };
                page.loading = true;
            });
            let session = id(SHOWN);
            let browser = &state.backstage.browser;
            let file = l.either("report.pdf", "季度报告.pdf");
            browser.tell(Event::Downloaded(session, file.into()));
            browser.tell(Event::LedOut(FIRST, "mailto:team@example.com".into()));
            state
        },
        memory: beside,
        acts: &[],
    },
    Scene {
        name: "browser-asked",
        state: |l| {
            let reason = l.either(
                "The staging site wants a login. Please sign in; I go on from the dashboard.",
                "预发布网站要登录。请你登录一下，我接着从仪表盘往下做。",
            );
            with(l, |page| {
                page.control = Control::User {
                    asked: Some(reason.into()),
                };
            })
        },
        memory: beside,
        acts: &[],
    },
    Scene {
        name: "browser-dialog",
        state: |l| {
            with(l, |page| {
                page.dialog = Some(Dialog {
                    kind: DialogKind::Prompt,
                    message: l.either("Name of the new branch", "新分支的名字").into(),
                    suggested: "fix/decoder".into(),
                });
            })
        },
        memory: beside,
        acts: &[],
    },
    Scene {
        name: "browser-files",
        state: |l| with(l, |page| page.wants_files = Some(WantsFiles::Many)),
        memory: beside,
        acts: &[],
    },
    Scene {
        name: "browser-menu",
        state: browsing,
        memory: beside,
        acts: &[
            |window, cx| window.click("page", cx),
            |_, cx| {
                let menu = Menu {
                    link: Some("https://example.com/".into()),
                    can_copy: true,
                    can_paste: false,
                };
                cx.global::<Backstage>()
                    .browser
                    .tell(Event::Menu(FIRST, menu));
            },
        ],
    },
    Scene {
        name: "browser-crashed",
        state: |l| with(l, |page| page.crashed = true),
        memory: beside,
        acts: &[],
    },
    Scene {
        name: "browser-ended",
        state: browsing,
        memory: beside,
        acts: &[|_, cx| cx.global::<Backstage>().browser.dies()],
    },
    Scene {
        name: "browser-empty",
        state: usual,
        memory: beside,
        acts: &[],
    },
    Scene {
        name: "browser-new",
        state: usual,
        memory: beside,
        acts: &[open_page],
    },
    Scene {
        name: "browser-missing",
        state: without_browser,
        memory: beside,
        acts: &[],
    },
    Scene {
        name: "browser-download",
        state: without_browser,
        memory: beside,
        acts: &[
            |window, cx| window.within("browser").click("download", cx),
            |_, cx| {
                let part = Fetched::Part {
                    bytes: 131_000_000,
                    total: 208_000_000,
                };
                cx.global::<Backstage>().browser.fetches(part);
            },
        ],
    },
    Scene {
        name: "browser-failed",
        state: without_browser,
        memory: beside,
        acts: &[
            |window, cx| window.within("browser").click("download", cx),
            |_, cx| {
                let reason = String::from("connection reset by peer");
                let failed = Fetched::Done(Err(DownloadError::Unreachable(reason)));
                cx.global::<Backstage>().browser.fetches(failed);
            },
        ],
    },
    Scene {
        name: "browser-sandbox",
        state: |l| {
            let state = usual(l);
            let said = "No usable sandbox! Update your kernel or see the documentation for more \
                        information on developing with the sandbox.";
            let reason = NoBrowser::NoSandbox { said: said.into() };
            state
                .backstage
                .browser
                .refuses(Some(Refusal::NoBrowser(reason)));
            state
        },
        memory: beside,
        acts: &[open_page],
    },
    Scene {
        name: "browser-chosen",
        state: |l| {
            let state = without_browser(l);
            let gone = NoBrowser::ChosenMissing("/opt/chromium/chrome".into());
            state.backstage.browser.finds(Err(gone));
            state
        },
        memory: beside,
        acts: &[],
    },
];

/// The agent has opened two pages.
fn browsing(l: Language) -> State {
    with(l, |_| {})
}

/// The same, with something else about the page in front.
fn with(l: Language, change: impl FnOnce(&mut Page)) -> State {
    let state = usual(l);
    let browser: &Scripted = &state.backstage.browser;
    browser.paints(a_page);
    let session = id(SHOWN);
    let other = l.either("Emoji in Unicode", "Unicode 里的表情符号");
    browser.opens(session, page(2, "https://unicode.example/emoji", other));
    let title = l.either("How a stream is decoded", "流是怎么解码的");
    let mut front = page(
        FIRST.0,
        "https://docs.example.com/guide/stream-decoder",
        title,
    );
    front.can_go_back = true;
    change(&mut front);
    browser.opens(session, front);
    state
}

fn open_page(window: &mut Window, cx: &mut App) {
    window.within("browser").click("open-page", cx);
}

/// Something that looks like a page from afar.
fn a_page(size: Size) -> Picture {
    let scale = size.scale;
    let device = |length: f64| (length * scale).round() as usize;
    let (width, height) = (device(size.width.into()), device(size.height.into()));
    let mut pixels = vec![255; width * height * 4];
    let mut fill = |x: f64, y: f64, w: f64, h: f64, [r, g, b]: [u8; 3]| {
        for row in device(y)..device(y + h).min(height) {
            for column in device(x)..device(x + w).min(width) {
                let at = (row * width + column) * 4;
                pixels[at..at + 4].copy_from_slice(&[b, g, r, 255]);
            }
        }
    };
    let room = f64::from(size.width) - 48.;
    fill(0., 0., f64::from(size.width), 48., [28, 60, 96]);
    fill(24., 18., 90., 12., [235, 240, 246]);
    fill(24., 80., room * 0.7, 22., [40, 44, 52]);
    let mut y = 128.;
    while y < f64::from(size.height) {
        let is_code = (y as usize / 24) % 9 == 4;
        if is_code {
            fill(24., y, room, 66., [240, 242, 245]);
            fill(40., y + 18., room * 0.4, 10., [146, 90, 150]);
            fill(40., y + 38., room * 0.55, 10., [90, 120, 150]);
            y += 90.;
        }
        let share = [0.98, 0.94, 1., 0.62, 0.][(y as usize / 24) % 5];
        fill(24., y, room * share, 10., [196, 200, 206]);
        y += 24.;
    }
    Picture {
        width: width as u32,
        height: height as u32,
        pixels,
    }
}
