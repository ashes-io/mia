//! Whether the user can see where the keyboard is, judged by the pixels.

use std::{sync::Arc, time::Duration};

use gpui_kit::{
    AnyElement, App, AppContext as _, Context, HeadlessAppContext, IntoElement, ParentElement as _,
    Render, ScrollHandle, Styled as _, Window,
    component::{Root, ThemeMode},
    div, platform, px, size,
    test::TestWindowExt as _,
};
use mia_domain::{Answer, Decision, Eyes, Face};
use mia_ui::*;

type Build = fn(&mut Window, &mut App) -> AnyElement;

const CONTROLS: [(&str, Build); 9] = [
    ("button", |_, _| button("it", "Open").into_any_element()),
    ("main button", |_, _| {
        main_button("it", "Merge").into_any_element()
    }),
    ("icon button", |_, _| {
        icon_button("it", gpui_kit::assets::IconName::Bell, "Notifications").into_any_element()
    }),
    ("chip", |_, cx| {
        chip("it", "Ask first", cx).into_any_element()
    }),
    ("choice", |_, cx| {
        choice("it", ["Chat", "Terminal"], 0, |_, _, _| {}, cx).into_any_element()
    }),
    ("panel tabs", |_, cx| {
        panel_tabs("it", ["Changes", "Items"], 0, |_, _, _| {}, cx).into_any_element()
    }),
    ("session tabs", |_, cx| {
        let tab = SessionTab {
            picture: BotFace::new("face", Face::for_new_bot(&[]), Eyes::Idle, px(18.))
                .into_any_element(),
            title: "Review".into(),
        };
        let scroll = ScrollHandle::new();
        session_tabs("it", [tab], 0, |_, _, _| {}, |_, _, _| {}, &scroll, cx).into_any_element()
    }),
    ("row", |_, _| {
        Row::new("it", "Review", |_, _, _| {}).into_any_element()
    }),
    ("decision", |_, _| {
        let decision = Decision {
            question: "Merge?".into(),
            answers: vec![Answer {
                text: "Merge".into(),
                recommended: true,
                ..Answer::default()
            }],
            ..Decision::default()
        };
        DecisionCard::new("it", decision, |_, _, _| {}).into_any_element()
    }),
];

struct Page(Build);

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .p(px(12.))
            .bg(cx.palette().panel)
            .child((self.0)(window, cx))
    }
}

#[test]
fn every_control_shows_a_jade_ring_when_the_keyboard_reaches_it() {
    let mut cx = HeadlessAppContext::with_platform(
        platform::current_platform(true).text_system(),
        Arc::new(Assets),
        platform::current_headless_renderer,
    );
    cx.update(mia_ui::init);
    for mode in [ThemeMode::Light, ThemeMode::Dark] {
        cx.update(|cx| choose_appearance(Some(mode), cx));
        for (name, build) in CONTROLS {
            let window = cx
                .open_window(size(px(240.), px(130.)), |window, cx| {
                    let page = cx.new(|_| Page(build));
                    cx.new(|cx| Root::new(page, window, cx))
                })
                .expect("a window opens")
                .into();
            // New decisions slide in.
            cx.advance_clock(Duration::from_secs(1));
            let mut jade_after = |key: Option<&str>| {
                cx.update_window(window, |_, window, cx| {
                    window.render_frame(cx);
                    if let Some(key) = key {
                        window.press(key, cx);
                    }
                    window.render_frame(cx);
                })
                .expect("the window is open");
                let picture = cx
                    .capture_screenshot(window)
                    .expect("the window is rendered");
                let jade = Palette::of(mode).jade;
                let jade = [jade.r, jade.g, jade.b].map(|c| (c * 255.).round() as u8);
                picture
                    .pixels()
                    .filter(|pixel| {
                        pixel.0[..3]
                            .iter()
                            .zip(jade)
                            .all(|(a, b)| a.abs_diff(b) < 4)
                    })
                    .count()
            };
            assert_eq!(jade_after(None), 0, "{name} in {mode:?}, without focus");
            // The top edge alone of the smallest control is longer than this.
            let ring = jade_after(Some("tab"));
            assert!(ring > 60, "{name} in {mode:?}, focused: {ring}");
        }
    }
}
