//! Everything mia's screens are made of, on one page.
//!
//!     cargo run -p mia-ui --example gallery                 # a window to try it all in
//!     cargo run -p mia-ui --example gallery -- <directory>  # pictures in both themes and languages
//!
//! Pictures need no display.

extern crate gpui_kit as gpui;

use std::{path::Path, sync::Arc, time::Duration};

use gpui_kit::{
    assets::IconName,
    component::{
        Icon, IndexPath, Root, StyledExt as _, ThemeMode, WindowExt as _, button::Button,
        checkbox::Checkbox, dialog::DialogButtonProps, input::InputState, menu::DropdownMenu as _,
        select::SelectState, switch::Switch,
    },
    prelude::*,
    test::TestWindowExt as _,
    *,
};
use jiff::SignedDuration;
use mia_domain::{
    Answer, Choice, Decision, Eyes, Face, OptionKind, OptionSpec, OptionValue, Selection,
};
use mia_ui::*;

actions!(gallery, [Ask, AcceptEdits, FullAccess]);

const PAGE: Size<Pixels> = size(px(1240.), px(1210.));
const OVERLAY: Size<Pixels> = size(px(1240.), px(560.));

struct Gallery {
    appearance: usize,
    language: usize,
    mode: usize,
    panel: usize,
    session: usize,
    row: usize,
    notify: bool,
    chosen: Selection,
    name: Entity<InputState>,
    agent: Entity<SelectState<Vec<&'static str>>>,
}

impl Gallery {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            appearance: 0,
            language: 0,
            mode: 1,
            panel: 0,
            session: 0,
            row: 1,
            notify: true,
            chosen: Selection::default(),
            name: cx.new(|cx| {
                let hint = cx.language().pick("Name, such as Celia", "名字，比如阿青");
                InputState::new(window, cx).placeholder(hint)
            }),
            agent: cx.new(|cx| {
                let agents = vec!["Claude Code", "Codex", "Pi", "Antigravity CLI"];
                SelectState::new(agents, Some(IndexPath::new(0)), window, cx)
            }),
        }
    }

    /// Lets a control change one field of the gallery.
    fn set<T: 'static>(
        cx: &Context<Self>,
        field: fn(&mut Self) -> &mut T,
    ) -> impl Fn(T, &mut App) + Clone + 'static {
        let gallery = cx.entity().downgrade();
        move |value, cx| {
            let _ = gallery.update(cx, |gallery, cx| {
                *field(gallery) = value;
                cx.notify();
            });
        }
    }

    fn head(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let (appearance, language) = (
            Self::set(cx, |gallery| &mut gallery.appearance),
            Self::set(cx, |gallery| &mut gallery.language),
        );
        div()
            .h_flex()
            .gap(px(10.))
            .child(mark(px(26.), cx))
            .child(div().heading().child("mia"))
            .child(div().flex_1())
            .child(choice(
                "appearance",
                [
                    l.pick("System", "跟随系统"),
                    l.pick("Light", "浅色"),
                    l.pick("Dark", "深色"),
                ],
                self.appearance,
                move |nth, _, cx| {
                    appearance(nth, cx);
                    let mode = [None, Some(ThemeMode::Light), Some(ThemeMode::Dark)][nth];
                    choose_appearance(mode, cx);
                },
                cx,
            ))
            .child(choice(
                "language",
                [l.pick("System", "跟随系统"), "English", "中文"],
                self.language,
                move |nth, _, cx| {
                    language(nth, cx);
                    let chosen = [None, Some(Language::English), Some(Language::Chinese)][nth];
                    choose_language(chosen, cx);
                },
                cx,
            ))
    }

    /// The column that shows what needs the user, as the window will have it.
    fn inbox(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let answer = |text: &str, recommended| Answer {
            text: text.into(),
            recommended,
            ..Answer::default()
        };
        let merge = Decision {
            question: l
                .pick(
                    "All tests pass. Merge into main now?",
                    "测试都过了，现在合并到 main 吗？",
                )
                .into(),
            answers: vec![
                answer(l.pick("Merge", "合并"), true),
                answer(l.pick("Show diff", "先看改动"), false),
                answer(l.pick("Not yet", "再等等"), false),
            ],
            ..Decision::default()
        };
        let publish = Decision {
            question: l
                .pick("Docs wants to run a command", "Docs 想运行一条命令")
                .into(),
            answers: vec![
                answer(l.pick("Allow", "允许"), true),
                answer(l.pick("Deny", "拒绝"), false),
            ],
            ..Decision::default()
        };
        let select = Self::set(cx, |gallery| &mut gallery.row);
        let faces = faces(4);
        let minutes = |minutes| l.elapsed(SignedDuration::from_mins(minutes));
        let row =
            |nth: usize, face: usize, eyes, title: &'static str, detail: &'static str, time| {
                let select = select.clone();
                Row::new(("row", nth), title, move |_, _, cx| select(nth, cx))
                    .icon(BotFace::new("face", faces[face], eyes, px(26.)))
                    .detail(detail)
                    .time(minutes(time))
                    .selected(self.row == nth)
            };

        div()
            .v_flex()
            .child(
                div()
                    .heading()
                    .px(px(10.))
                    .pt(px(16.))
                    .pb(px(10.))
                    .child(l.needs_you(2)),
            )
            .child(
                div()
                    .v_flex()
                    .gap(px(8.))
                    .child(DecisionCard::new("merge", merge, |_, _, _| {}).asker(
                        BotFace::new("face", faces[0], Eyes::NeedsYou, px(26.)),
                        l.pick("Celia · Fix the stream decoder", "阿青 · 修复流式解码器"),
                    ))
                    .child(
                        DecisionCard::new("publish", publish, |_, _, _| {})
                            .command("npm publish --dry-run")
                            .detail(l.pick(
                                "In shop-web. Nothing is uploaded.",
                                "在 shop-web 里运行，不会真的上传。",
                            )),
                    ),
            )
            .child(section_label(l.pick("In progress", "进行中"), 3, cx))
            .child(row(
                0,
                1,
                Eyes::Working,
                l.pick("Review PR 214", "检查 PR 214"),
                l.pick("Reading src/stream.rs", "正在读 src/stream.rs"),
                6,
            ))
            .child(row(
                1,
                0,
                Eyes::Working,
                l.pick("Test four-byte emoji", "补四字节表情的测试"),
                l.pick("Running cargo test", "正在运行 cargo test"),
                4,
            ))
            .child(row(
                2,
                0,
                Eyes::Unknown,
                l.pick("Sort out the error types", "整理错误类型"),
                l.pick("No signal from the agent", "没有收到 agent 的信号"),
                0,
            ))
            .child(section_label(l.pick("Waiting", "等待外部"), 2, cx))
            .child(row(
                3,
                2,
                Eyes::Idle,
                l.pick("Release 0.9", "发版 0.9"),
                l.pick("Until CI is done", "等 CI 跑完"),
                60,
            ))
            .child(row(
                4,
                3,
                Eyes::Paused,
                l.pick("Update the API docs", "更新接口文档"),
                l.pick("Usage limit, resumes at 9:50", "API 限流，9:50 继续"),
                60 * 26,
            ))
    }

    fn colours(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette();
        let swatch = |name: &'static str, fill: Rgba, text: Rgba| {
            div()
                .h(px(52.))
                .p(px(8.))
                .rounded(px(8.))
                .border_1()
                .border_color(p.line)
                .bg(fill)
                .text_color(text)
                .label()
                .child(name)
        };
        div().grid().grid_cols(7).gap(px(8.)).children([
            swatch("canvas", p.canvas, p.ink),
            swatch("panel", p.panel, p.soft),
            swatch("raised", p.raised, p.faint),
            swatch("line", p.line, p.ink),
            swatch("ink", p.ink, p.panel),
            swatch("soft", p.soft, p.panel),
            swatch("faint", p.faint, p.panel),
            swatch("jade", p.jade, p.panel),
            swatch("jade tint", p.jade_tint, p.jade),
            swatch("seal", p.seal, p.on_seal),
            swatch("seal tint", p.seal_tint, p.seal),
            swatch("added", p.added_tint, p.added),
            swatch("removed", p.removed_tint, p.removed),
        ])
    }

    fn type_scale(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let p = cx.palette();
        let reading = l.pick(
            "Found it: the network can split a character's UTF-8 bytes in half, while the decoder \
             takes every chunk for complete text. I will keep the incomplete tail and decode it \
             with the next chunk.",
            "原因找到了：网络分片会把一个汉字的 UTF-8 字节切成两半，解码器却假设每个分片都是完整的\
             字符。我会保留不完整的尾部，等下一片到了再一起解码。",
        );
        let line = |set: fn(Div) -> Div, sample: &'static str| {
            let size = set(div()).text_style().font_size.map(|size| match size {
                AbsoluteLength::Pixels(size) => format!("{}", f32::from(size)),
                AbsoluteLength::Rems(_) => unreachable!("mia sets its sizes in pixels"),
            });
            div()
                .flex()
                .gap(px(14.))
                .child(
                    set(div())
                        .font_family(SANS)
                        .font_weight(FontWeight::NORMAL)
                        .text_size(px(12.))
                        .text_color(p.faint)
                        .w(px(20.))
                        .flex_none()
                        .children(size),
                )
                .child(set(div()).flex_1().min_w_0().child(sample))
        };
        div()
            .v_flex()
            .gap(px(8.))
            .child(line(
                TextSize::heading,
                l.pick("One thing needs you", "1 件事等你决定"),
            ))
            .child(line(TextSize::reading, reading))
            .child(line(
                TextSize::name,
                l.pick("Fix the stream decoder", "修复流式解码器 stream decoder"),
            ))
            .child(line(
                TextSize::code,
                "take_complete_chars(\"中文🐱\") -> (&str, &[u8]) != 0O 1lI",
            ))
            .child(line(
                TextSize::label,
                l.pick("Opus 5.6 · high · 6 min", "Opus 5.6 · 高 · 6 分"),
            ))
    }

    fn faces(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let p = cx.palette();
        let everyone = faces(32);
        let states =
            Eyes::ALL.into_iter().enumerate().map(|(nth, eyes)| {
                div()
                    .v_flex()
                    .flex_1()
                    .items_center()
                    .gap(px(8.))
                    .child(div().h_flex().items_end().gap(px(6.)).children(
                        [18., 26., 30., 38.].map(|size| {
                            BotFace::new(
                                ("state", nth * 100 + size as usize),
                                everyone[nth],
                                eyes,
                                px(size),
                            )
                        }),
                    ))
                    .child(div().label().text_color(p.faint).child(l.eyes(eyes)))
            });
        div()
            .v_flex()
            .gap(px(16.))
            .child(div().h_flex().gap(px(8.)).children(states))
            .children(everyone.chunks(16).enumerate().map(|(line, faces)| {
                div()
                    .h_flex()
                    .justify_between()
                    .children(faces.iter().enumerate().map(move |(nth, face)| {
                        BotFace::new(("face", line * 16 + nth), *face, Eyes::Idle, px(38.))
                    }))
            }))
    }

    /// A control for an option of each kind, as a model may have them.
    fn options(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let effort = |value: &str, label: &str| Choice {
            value: value.into(),
            label: label.into(),
        };
        let effort = OptionKind::Choice(vec![
            effort("low", l.pick("Low", "低")),
            effort("high", l.pick("High", "高")),
        ]);
        let temperature = OptionKind::Number {
            min: 0.,
            max: 2.,
            step: 0.1,
        };
        let specs = [
            ("effort", l.pick("Effort", "思考强度"), effort, Some("high")),
            (
                "fast",
                l.pick("Fast mode", "快速模式"),
                OptionKind::Switch,
                None,
            ),
            (
                "temperature",
                l.pick("Temperature", "温度"),
                temperature,
                None,
            ),
            (
                "stop",
                l.pick("Stop word", "停止词"),
                OptionKind::Text,
                None,
            ),
        ];
        let controls = specs.map(|(id, label, kind, default)| {
            let spec = OptionSpec {
                id: id.into(),
                label: label.into(),
                kind,
                default: default.map(|it| OptionValue::Text(it.into())),
            };
            let gallery = cx.entity().downgrade();
            let on_change = move |value: Option<OptionValue>, _: &mut Window, cx: &mut App| {
                let _ = gallery.update(cx, |gallery, cx| {
                    let options = &mut gallery.chosen.options;
                    match value {
                        Some(value) => options.insert(id.into(), value),
                        None => options.remove(id),
                    };
                    cx.notify();
                });
            };
            let value = self.chosen.options.get(id);
            let control = option_control(id, &spec, value, on_change, window, cx);
            div()
                .v_flex()
                .flex_1()
                .gap(px(4.))
                .child(div().label().text_color(cx.palette().soft).child(label))
                .child(control)
        });
        div().flex().gap(px(14.)).children(controls)
    }

    fn controls(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let options = self.options(window, cx).into_any_element();
        let l = cx.language();
        let p = cx.palette();
        let faces = faces(2);
        let mode = Self::set(cx, |gallery| &mut gallery.mode);
        let panel = Self::set(cx, |gallery| &mut gallery.panel);
        let session = Self::set(cx, |gallery| &mut gallery.session);
        let notify = Self::set(cx, |gallery| &mut gallery.notify);
        let row = || div().h_flex().gap(px(8.));
        let tab = |face, eyes, title: &'static str| SessionTab {
            picture: BotFace::new("face", face, eyes, px(18.)).into_any_element(),
            title: title.into(),
        };

        div()
            .v_flex()
            .gap(px(14.))
            .child(
                row()
                    .child(main_button(
                        "merge-main",
                        l.pick("Merge into main", "合并到 main"),
                    ))
                    .child(button("open-pr", l.pick("Open a PR", "开 PR")))
                    .child(discard_button(l))
                    .child(button("busy", l.pick("Fetching", "正在获取")).loading(true))
                    .child(component::Disableable::disabled(
                        button("off", l.pick("Undo", "撤销")),
                        true,
                    ))
                    .child(div().flex_1())
                    .child(icon_button(
                        "alerts",
                        IconName::Bell,
                        l.pick("Notifications", "通知"),
                    ))
                    .child(icon_button(
                        "settings",
                        IconName::Settings2,
                        l.pick("Settings", "设置"),
                    )),
            )
            .child(
                row()
                    .child(chip(
                        "model",
                        l.pick("Opus 5.6 · high", "Opus 5.6 · 高"),
                        cx,
                    ))
                    .child(permission_chip(l, cx))
                    .child(div().flex_1())
                    .child(choice(
                        "mode",
                        [l.pick("Chat", "聊天"), l.pick("Terminal", "终端")],
                        self.mode,
                        move |nth, _, cx| mode(nth, cx),
                        cx,
                    )),
            )
            .child(
                row()
                    .child(
                        div().w(px(220.)).child(
                            text_field(&self.name, l.pick("Name of the bot", "bot 的名字"), cx)
                                .id("name"),
                        ),
                    )
                    .child(div().w(px(180.)).child(select(
                        &self.agent,
                        l.pick("Agent", "agent"),
                        cx,
                    )))
                    .child(div().flex_1())
                    .child(
                        Switch::new("notify")
                            .checked(self.notify)
                            .label(l.pick("Notify me", "通知我"))
                            .on_change(move |&on, _, cx| notify(on, cx)),
                    )
                    .child(div().w(px(8.)))
                    .child(
                        Checkbox::new("trust")
                            .checked(true)
                            .label(l.pick("Trust this project", "信任这个项目")),
                    ),
            )
            .child(options)
            .child(session_tabs(
                "sessions",
                [
                    tab(
                        faces[0],
                        Eyes::Working,
                        l.pick("Test four-byte emoji", "补四字节表情的测试"),
                    ),
                    tab(
                        faces[1],
                        Eyes::Idle,
                        l.pick("Fix the stream decoder", "修复流式解码器"),
                    ),
                ],
                self.session,
                move |nth, _, cx| session(nth, cx),
                |_, _, _| {},
                &ScrollHandle::new(),
                cx,
            ))
            .child(panel_tabs(
                "panel",
                [
                    l.pick("Changes", "改动"),
                    l.pick("Browser", "浏览器"),
                    l.pick("Items", "事项"),
                ],
                self.panel,
                move |nth, _, cx| panel(nth, cx),
                cx,
            ))
            .child(
                div().v_flex().children(
                    [("src/stream.rs", "+26"), ("tests/emoji.rs", "+14")]
                        .into_iter()
                        .enumerate()
                        .map(|(nth, (file, lines))| {
                            Row::new(("file", nth), file, |_, _, _| {})
                                .icon(
                                    Icon::new(IconName::FileCode)
                                        .size(px(14.))
                                        .text_color(p.faint),
                                )
                                .time(lines)
                                .selected(nth == 0)
                        }),
                ),
            )
    }
}

/// The first faces that new bots get.
fn faces(count: usize) -> Vec<Face> {
    let mut faces = Vec::new();
    for _ in 0..count {
        faces.push(Face::for_new_bot(&faces));
    }
    faces
}

fn discard_button(l: Language) -> Button {
    button("discard", l.pick("Discard", "丢弃")).on_click(move |_, window, cx| {
        window.open_alert_dialog(cx, move |dialog, _, _| {
            dialog
                .confirm()
                .title(l.pick("Discard the changes in 2 files?", "丢弃 2 个文件的改动？"))
                .description(l.pick(
                    "40 added lines in src/stream.rs and tests/emoji.rs will be lost.",
                    "src/stream.rs 和 tests/emoji.rs 里新增的 40 行会丢失。",
                ))
                .button_props(
                    DialogButtonProps::default()
                        .ok_text(l.pick("Discard 2 files", "丢弃 2 个文件"))
                        .cancel_text(l.pick("Keep them", "保留")),
                )
        });
    })
}

fn permission_chip(l: Language, cx: &App) -> impl IntoElement {
    chip("permission", l.pick("Ask first", "先问再做"), cx).dropdown_menu(move |menu, _, _| {
        menu.menu_with_check(l.pick("Ask first", "先问再做"), true, Box::new(Ask))
            .menu_with_check(
                l.pick("Accept edits", "允许改文件"),
                false,
                Box::new(AcceptEdits),
            )
            .menu_with_check(
                l.pick("Full access", "全部允许"),
                false,
                Box::new(FullAccess),
            )
    })
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let p = cx.palette();
        let panel = || {
            div()
                .v_flex()
                .rounded(px(12.))
                .bg(p.panel)
                .border_1()
                .border_color(p.line)
        };
        let section = |title: &'static str, content: AnyElement| {
            let title = div()
                .label()
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.faint)
                .child(title);
            panel().gap(px(14.)).p(px(20.)).child(title).child(content)
        };
        let nothing = empty_state(
            l.needs_you(0),
            l.pick(
                "Three bots are at work. You will hear from them here.",
                "三个 bot 正在干活，有事会在这里告诉你。",
            ),
            cx,
        );
        let column = div()
            .v_flex()
            .w(px(310.))
            .flex_none()
            .gap(px(16.))
            .child(panel().px(px(8.)).pb(px(12.)).child(self.inbox(cx)))
            .child(panel().flex_1().justify_center().child(nothing));
        let sections = div()
            .v_flex()
            .flex_1()
            .min_w_0()
            .gap(px(16.))
            .child(section(
                l.pick("Controls", "控件"),
                self.controls(window, cx).into_any_element(),
            ))
            .child(section(
                l.pick("Faces", "面孔"),
                self.faces(cx).into_any_element(),
            ))
            .child(section(
                l.pick("Type", "字体"),
                self.type_scale(cx).into_any_element(),
            ))
            .child(section(
                l.pick("Colours", "颜色"),
                self.colours(cx).into_any_element(),
            ));
        div()
            .id("gallery")
            .size_full()
            .overflow_y_scroll()
            .bg(p.canvas)
            .text_color(p.ink)
            .name()
            .child(
                div()
                    .v_flex()
                    .gap(px(16.))
                    .p(px(24.))
                    .child(panel().px(px(16.)).py(px(10.)).child(self.head(cx)))
                    .child(div().flex().gap(px(16.)).child(column).child(sections)),
            )
    }
}

fn main() {
    match std::env::args().nth(1) {
        Some(directory) => take_pictures(Path::new(&directory)),
        None => open_window(),
    }
}

fn open_window() {
    application().with_assets(Assets).run(|cx| {
        mia_ui::init(cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(None, size(PAGE.width, px(860.)), cx)),
            app_id: Some("mia-gallery".into()),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |window, cx| {
            window.set_window_title("mia gallery");
            cx.new(|cx| Gallery::new(window, cx))
        })
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}

fn take_pictures(directory: &Path) {
    std::fs::create_dir_all(directory).expect("the directory can be created");
    let mut cx = HeadlessAppContext::with_platform(
        platform::current_platform(true).text_system(),
        Arc::new(Assets),
        platform::current_headless_renderer,
    );
    cx.update(mia_ui::init);
    for (mode, appearance) in [(ThemeMode::Light, 1), (ThemeMode::Dark, 2)] {
        for (language, name, chosen) in [(Language::English, "en", 1), (Language::Chinese, "zh", 2)]
        {
            cx.update(|cx| {
                choose_appearance(Some(mode), cx);
                choose_language(Some(language), cx);
            });
            for (scene, size) in [("page", PAGE), ("menu", OVERLAY), ("dialog", OVERLAY)] {
                let window = cx
                    .open_window(size, |window, cx| {
                        let gallery = cx.new(|cx| Gallery {
                            appearance,
                            language: chosen,
                            ..Gallery::new(window, cx)
                        });
                        cx.new(|cx| Root::new(gallery, window, cx))
                    })
                    .expect("a window opens")
                    .into();
                settle(window, &mut cx);
                cx.update_window(window, |_, window, cx| match scene {
                    "menu" => window.click("permission", cx),
                    "dialog" => window.click("discard", cx),
                    _ => window.click("name", cx),
                })
                .expect("the window is open");
                settle(window, &mut cx);

                let file = directory.join(format!("{}-{name}-{scene}.png", mode.name()));
                cx.capture_screenshot(window)
                    .expect("the page is rendered")
                    .save(&file)
                    .expect("the picture is written");
                println!("{}", file.display());
            }
        }
    }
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
