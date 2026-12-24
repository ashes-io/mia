//! Everything mia's screens are made of, on one page.
//!
//!     cargo run -p mia-ui --example gallery                 # a window to try it all in
//!     cargo run -p mia-ui --example gallery -- <directory>  # pictures in both themes and languages
//!
//! Pictures need no display.

extern crate gpui_kit as gpui;

use std::{path::Path, sync::Arc, time::Duration};

use gpui_kit::{
    component::{
        IndexPath, Root, StyledExt as _, ThemeMode, WindowExt as _, button::Button,
        checkbox::Checkbox, dialog::DialogButtonProps, input::InputState, menu::DropdownMenu as _,
        select::SelectState, switch::Switch,
    },
    prelude::*,
    test::TestWindowExt as _,
    *,
};
use jiff::SignedDuration;
use mia_domain::{
    AgentTile, Animal, Answer, Character, Choice, ModelSpec, OptionKind, OptionSpec, OptionValue,
    Person, Portrait, Presence, Selection, TileColor,
};
use mia_ui::*;

actions!(gallery, [Ask, AcceptEdits, FullAccess]);

const PAGE: Size<Pixels> = size(px(1100.), px(2050.));
const OVERLAY: Size<Pixels> = size(px(1100.), px(460.));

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
            chosen: Selection {
                model: Some("claude-opus".into()),
                ..Selection::default()
            },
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
            .gap(pt(8.))
            .child(mark(pt(26.)))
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
        let merge = l.pick(
            "All tests pass. Merge into main now?",
            "测试都过了，现在合并到 main 吗？",
        );
        let merge_answers = vec![
            answer(l.pick("Merge", "合并"), true),
            answer(l.pick("Show diff", "先看改动"), false),
            answer(l.pick("Not yet", "再等等"), false),
        ];
        let publish = l.pick("Docs wants to run a command", "Docs 想运行一条命令");
        let publish_answers = vec![
            answer(l.pick("Allow", "允许"), true),
            answer(l.pick("Deny", "拒绝"), false),
        ];
        let select = Self::set(cx, |gallery| &mut gallery.row);
        let bots = portraits(4);
        let minutes = |minutes| l.elapsed(SignedDuration::from_mins(minutes));
        let row =
            |nth: usize, bot: usize, presence, title: &'static str, detail: &'static str, time| {
                let select = select.clone();
                Row::new(("row", nth), title, move |_, _, cx| select(nth, cx))
                    .icon(portrait(bots[bot], pt(26.)))
                    .sign(Sign::of(presence))
                    .detail(detail)
                    .time(minutes(time))
                    .selected(self.row == nth)
            };

        div()
            .v_flex()
            .child(
                div()
                    .title()
                    .font_weight(STRONG)
                    .px(pt(6.))
                    .pt(pt(8.))
                    .pb(pt(8.))
                    .child(l.pick("Two things need you", "2 件事等你决定")),
            )
            .child(
                div()
                    .v_flex()
                    .gap(pt(6.))
                    .child(
                        DecisionCard::choice("merge", merge, merge_answers, |_, _, _| {})
                            .asker(
                                Some(bots[0]),
                                l.pick("Celia", "阿青"),
                                Some(l.pick("Fix the stream decoder", "修复流式解码器").into()),
                            )
                            .on_open(|_, _| {}),
                    )
                    .child(
                        DecisionCard::choice("publish", publish, publish_answers, |_, _, _| {})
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
                Presence::Working,
                l.pick("Review PR 214", "检查 PR 214"),
                l.pick("Reading src/stream.rs", "正在读 src/stream.rs"),
                6,
            ))
            .child(row(
                1,
                0,
                Presence::Working,
                l.pick("Test four-byte emoji", "补四字节表情的测试"),
                l.pick("Running cargo test", "正在运行 cargo test"),
                4,
            ))
            .child(row(
                2,
                0,
                Presence::Unknown,
                l.pick("Sort out the error types", "整理错误类型"),
                l.pick("No signal from the agent", "没有收到 agent 的信号"),
                0,
            ))
            .child(section_label(l.pick("Waiting", "等待外部"), 2, cx))
            .child(row(
                3,
                2,
                Presence::Idle,
                l.pick("Release 0.9", "发版 0.9"),
                l.pick("Until CI is done", "等 CI 跑完"),
                60,
            ))
            .child(row(
                4,
                3,
                Presence::Paused,
                l.pick("Update the API docs", "更新接口文档"),
                l.pick("Usage limit, resumes at 9:50", "API 限流，9:50 继续"),
                60 * 26,
            ))
    }

    fn colours(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette();
        let swatch = |name: &'static str, fill: Rgba, text: Rgba| {
            div()
                .h(pt(32.))
                .px(pt(8.))
                .py(pt(6.))
                .rounded(radius::CONTROL)
                .border_1()
                .border_color(p.line)
                .bg(fill)
                .text_color(text)
                .label()
                .child(name)
        };
        let tones = [
            ("blue", p.blue),
            ("coral", p.coral),
            ("amber", p.amber),
            ("green", p.green),
            ("red", p.red),
            ("violet", p.violet),
            ("teal", p.teal),
            ("plain", p.plain),
        ];
        let tones = tones.map(|(name, tone)| {
            let disc = |color: Rgba| div().size(pt(12.)).rounded_full().bg(color);
            div()
                .h_flex()
                .gap(pt(6.))
                .child(disc(tone.sign))
                .child(div().list().text_color(tone.text).child(name))
        });
        let surfaces = [
            swatch("ground", p.ground, p.ink),
            swatch("tile", p.tile, p.ink),
            swatch("pane", p.pane, p.ink),
            swatch("card", p.card, p.ink),
            swatch("well", p.well, p.ink),
            swatch("said", p.said, p.ink),
            swatch("hover", p.hover, p.ink),
            swatch("quiet", p.quiet, p.ink),
            swatch("pressed", p.pressed, p.ink),
            swatch("place", p.place, p.ink),
            swatch("track", p.track, p.ink),
            swatch("line", p.line, p.ink),
            swatch("strong_line", p.strong_line, p.ink),
            swatch("ink", p.ink, p.pane),
            swatch("soft", p.soft, p.pane),
            swatch("faint", p.faint, p.pane),
            swatch("main", p.main.ground, p.main.on),
            swatch("waits", p.waits.ground, p.waits.on),
            swatch("added_line", p.added_line, p.green.text),
            swatch("removed_line", p.removed_line, p.red.text),
        ];
        div()
            .v_flex()
            .gap(pt(12.))
            .child(div().grid().grid_cols(7).gap(pt(6.)).children(surfaces))
            .child(div().h_flex().justify_between().children(tones))
    }

    /// What things lie on, from the deepest to the highest.
    fn surfaces(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let sample = |name: &'static str| {
            let name = div().label().child(name);
            div().flex_1().h(pt(52.)).p(pt(8.)).child(name)
        };
        div()
            .flex()
            .gap(pt(16.))
            .p(pt(4.))
            .child(sample("pane").pane(cx))
            .child(sample("well").well(cx))
            .child(sample("card").card(cx))
            .child(sample("field_card").field_card(cx))
            .child(sample("floating").floating(cx))
    }

    /// Every icon, thin and filled.
    fn icons(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette();
        let icons = Icon::ALL.iter().map(|icon| {
            div()
                .h_flex()
                .gap(pt(4.))
                .text_color(p.soft)
                .child(icon.regular())
                .child(icon.filled().text_color(p.ink))
        });
        div()
            .flex()
            .flex_wrap()
            .gap_x(pt(16.))
            .gap_y(pt(10.))
            .children(icons)
    }

    /// How things stand, what is being done, and who or what is known by a picture.
    fn signs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let p = cx.palette();
        let row = || div().h_flex().flex_wrap().gap_x(pt(16.)).gap_y(pt(8.));
        let line = |picture: AnyElement, words: &'static str| {
            div()
                .h_flex()
                .gap(pt(6.))
                .list()
                .text_color(p.soft)
                .child(picture)
                .child(words)
        };
        let signs = [
            (Sign::AtWork, l.pick("At work", "进行中")),
            (Sign::NeedsYou, l.pick("Needs you", "等你决定")),
            (Sign::Waiting, l.pick("Waits for others", "等别人")),
            (Sign::Planned, l.pick("Planned", "打算做")),
            (Sign::Done, l.pick("Done", "做完了")),
            (Sign::Failed, l.pick("Failed", "失败")),
            (Sign::Stopped, l.pick("Stopped", "已停止")),
            (Sign::Unknown, l.pick("Unknown", "状态未知")),
        ];
        let signs = signs.map(|(it, words)| line(sign(it, pt(14.), cx), words));
        let works = Work::ALL.map(|work| work_icon(work, cx));
        let pills = row()
            .child(pill(
                sign(Sign::AtWork, pt(13.), cx),
                l.pick("Fix the stream decoder", "修复流式解码器"),
                cx,
            ))
            .child(pill(
                agent_tile(CLAUDE, pt(13.)),
                l.pick("Test four-byte emoji", "补四字节表情的测试"),
                cx,
            ))
            .child(pill(
                Icon::Branch.regular().text_color(p.violet.sign),
                "fix/decoder",
                cx,
            ));
        let agents = [
            CLAUDE,
            AgentTile {
                letter: 'X',
                color: TileColor::Graphite,
            },
            AgentTile {
                letter: 'π',
                color: TileColor::Violet,
            },
            AgentTile {
                letter: 'A',
                color: TileColor::Sky,
            },
        ];
        let agents = [16., 30.].map(|size| {
            let agents = agents.map(|tile| agent_tile(tile, pt(size)));
            div().h_flex().gap(pt(6.)).children(agents)
        });
        div()
            .v_flex()
            .gap(pt(12.))
            .child(row().children(signs))
            .child(row().children(works).child(pills))
            .child(
                row()
                    .child(mark(pt(28.)))
                    .child(user_picture(l.pick("Lin", "林"), None, pt(28.), cx))
                    .children(agents),
            )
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
                AbsoluteLength::Rems(size) => format!("{}", size.0 * 16.),
                AbsoluteLength::Pixels(_) => unreachable!("mia sets its sizes in points"),
            });
            div()
                .flex()
                .gap(pt(12.))
                .child(
                    set(div())
                        .font_family(SANS)
                        .font_weight(PLAIN)
                        .text_size(pt(10.))
                        .text_color(p.faint)
                        .w(pt(22.))
                        .flex_none()
                        .children(size),
                )
                .child(set(div()).flex_1().min_w_0().child(sample))
        };
        div()
            .v_flex()
            .gap(pt(6.))
            .child(line(
                TextSize::greeting,
                l.pick("What shall we do today?", "今天做点什么？"),
            ))
            .child(line(
                TextSize::heading,
                l.pick("One thing needs you", "1 件事等你决定"),
            ))
            .child(line(
                TextSize::title,
                l.pick(
                    "All tests pass. Merge into main now?",
                    "测试都过了，现在合并到 main 吗？",
                ),
            ))
            .child(line(
                TextSize::pane_title,
                l.pick("Test four-byte emoji", "补四字节表情的测试"),
            ))
            .child(line(TextSize::reading, reading))
            .child(line(
                |it| it.list().font_weight(STRONG),
                l.pick("Fix the stream decoder", "修复流式解码器 stream decoder"),
            ))
            .child(line(
                TextSize::list,
                l.pick("Fix the stream decoder", "修复流式解码器 stream decoder"),
            ))
            .child(line(
                TextSize::detail,
                l.pick("Show the changes first", "先看改动 Show the changes"),
            ))
            .child(line(
                TextSize::second,
                l.pick("Reading src/stream.rs", "正在读 src/stream.rs"),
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

    /// A model that has an option of each kind.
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
        let specs = specs.map(|(id, label, kind, default)| OptionSpec {
            id: id.into(),
            label: label.into(),
            kind,
            default: default.map(|it| OptionValue::Text(it.into())),
        });
        let model = |id: &str, name: &str, options: &[OptionSpec]| ModelSpec {
            id: id.into(),
            name: name.into(),
            context_window: None,
            output_limit: None,
            options: Some(options.to_vec()),
        };
        let models = [
            model("claude-opus", "Claude Opus", &specs),
            model("claude-haiku", "Claude Haiku", &specs[1..]),
        ];
        let gallery = cx.entity().downgrade();
        let on_change = move |selection, _: &mut Window, cx: &mut App| {
            let _ = gallery.update(cx, |gallery, cx| {
                gallery.chosen = selection;
                cx.notify();
            });
        };
        let control = model_control("model", &models, &self.chosen, on_change, window, cx);
        div().w(pt(316.)).child(control)
    }

    fn controls(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let options = self.options(window, cx).into_any_element();
        let l = cx.language();
        let p = cx.palette();
        let bots = portraits(2);
        let mode = Self::set(cx, |gallery| &mut gallery.mode);
        let panel = Self::set(cx, |gallery| &mut gallery.panel);
        let session = Self::set(cx, |gallery| &mut gallery.session);
        let notify = Self::set(cx, |gallery| &mut gallery.notify);
        let row = || div().h_flex().gap(pt(6.));
        let tab = |bot, presence, title: &'static str| SessionTab {
            picture: match Sign::of(presence) {
                Some(state) => sign(state, pt(14.), cx),
                None => portrait(bot, pt(17.)).into_any_element(),
            },
            title: title.into(),
        };

        div()
            .v_flex()
            .gap(pt(12.))
            .child(
                row()
                    .child(main_button(
                        "merge-main",
                        l.pick("Merge into main", "合并到 main"),
                    ))
                    .child(button("open-pr", l.pick("Open a PR", "开 PR")))
                    .child(discard_button(l))
                    .child(small_button("small", l.pick("How to install", "怎样安装")))
                    .child(button("busy", l.pick("Fetching", "正在获取")).loading(true))
                    .child(component::Disableable::disabled(
                        button("off", l.pick("Undo", "撤销")),
                        true,
                    ))
                    .child(div().flex_1())
                    .child(icon_button(
                        "alerts",
                        Icon::News,
                        l.pick("Notifications", "通知"),
                    ))
                    .child(icon_button(
                        "settings",
                        Icon::Settings,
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
                        div().w(pt(184.)).child(
                            text_field(&self.name, l.pick("Name of the bot", "bot 的名字"), cx)
                                .id("name"),
                        ),
                    )
                    .child(div().w(pt(148.)).child(select(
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
                    .child(div().w(pt(6.)))
                    .child(
                        Checkbox::new("trust")
                            .checked(true)
                            .label(l.pick("Trust this project", "信任这个项目")),
                    ),
            )
            .child(options)
            .child(
                row()
                    .child(work_tag(
                        Icon::Read,
                        l.pick("Read 2 files", "读了 2 个文件"),
                        cx,
                    ))
                    .child(work_tag(
                        Icon::Search,
                        l.pick("Searched emoji", "搜索 emoji"),
                        cx,
                    ))
                    .child(work_tag(
                        Icon::Thought,
                        l.pick("Thought for 8 s", "想了 8 秒"),
                        cx,
                    ))
                    .child(tag("worker", cx))
                    .child(tag(l.pick("hands over work", "交代任务"), cx))
                    .child(count_badge(1, cx))
                    .child(count_badge(12, cx)),
            )
            .child(session_tabs(
                "sessions",
                [
                    tab(
                        bots[0],
                        Presence::Working,
                        l.pick("Test four-byte emoji", "补四字节表情的测试"),
                    ),
                    tab(
                        bots[1],
                        Presence::Idle,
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
                                .icon(Icon::Changes.regular().text_color(p.faint))
                                .time(lines)
                                .selected(nth == 0)
                        }),
                ),
            )
    }
}

const CLAUDE: AgentTile = AgentTile {
    letter: 'C',
    color: TileColor::Orange,
};

impl Gallery {
    /// Everybody, the sizes in which they are shown, and their banners.
    fn portraits(&self, cx: &App) -> impl IntoElement {
        let l = cx.language();
        let row = || div().flex().flex_wrap().items_end().gap(pt(8.));
        let sizes = [17., 20., 24., 26., 30., 32., 33., 40., 52.];
        let in_sizes = |character: Character| {
            row().children(sizes.map(|size| portrait(Portrait::Drawn(character), pt(size))))
        };
        let words = |name: &'static str, about: &'static str, cx: &App| {
            let soft = Tones::of(Character::Person(Person::Headphones), cx.palette());
            let about = div()
                .second()
                .text_color(soft.soft_on_banner())
                .child(about);
            div()
                .flex_1()
                .min_w_0()
                .child(div().title().child(name))
                .child(about)
        };
        let banner = |character, height: f32, stands, state, says: &'static str| {
            Banner::new(character, pt(height), stands)
                .child(words(
                    l.pick("Celia", "阿青"),
                    l.pick("Fix the stream decoder", "修复流式解码器"),
                    cx,
                ))
                .child(banner_pill(state, says, cx))
        };
        let banners = [
            banner(
                Character::Person(Person::Headphones),
                48.,
                Stands::Left,
                Presence::NeedsYou,
                l.pick("Needs you", "等你"),
            ),
            banner(
                Character::Animal(Animal::Fox),
                50.,
                Stands::Left,
                Presence::Working,
                l.pick("At work", "进行中"),
            ),
            banner(
                Character::Person(Person::Witch),
                74.,
                Stands::Right,
                Presence::Waiting,
                l.pick("Waits", "在等"),
            ),
            banner(
                Character::Animal(Animal::Dragon),
                82.,
                Stands::Right,
                Presence::Failed,
                l.pick("Failed", "失败"),
            ),
        ];
        let banners = banners.map(|banner| div().w(pt(360.)).pt(pt(24.)).child(banner));
        div()
            .v_flex()
            .gap(pt(12.))
            .child(
                row().children(Character::all().map(|it| portrait(Portrait::Drawn(it), pt(52.)))),
            )
            .child(
                row().children(Character::all().map(|it| portrait(Portrait::Drawn(it), pt(24.)))),
            )
            .child(in_sizes(Character::Person(Person::Pencil)))
            .child(in_sizes(Character::Animal(Animal::Tiger)))
            .child(row().children(banners))
    }
}

fn portraits(count: usize) -> Vec<Portrait> {
    let mut portraits = Vec::new();
    for _ in 0..count {
        portraits.push(Portrait::for_new_bot(None, &portraits));
    }
    portraits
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
        let pane = |cx: &App| div().v_flex().pane(cx);
        let section = |title: &'static str, content: AnyElement, cx: &App| {
            let title = div()
                .label()
                .font_weight(STRONG)
                .text_color(p.faint)
                .child(title);
            pane(cx).gap(pt(12.)).p(pt(16.)).child(title).child(content)
        };
        let nothing = empty_state(
            l.pick("Nothing needs you", "没有等你处理的事"),
            l.pick(
                "Three bots are at work. You will hear from them here.",
                "三个 bot 正在干活，有事会在这里告诉你。",
            ),
            cx,
        );
        let inbox = self.inbox(cx).into_any_element();
        let column = div()
            .v_flex()
            .w(pt(284.))
            .flex_none()
            .gap(pt(6.))
            .child(pane(cx).p(pt(6.)).child(inbox))
            .child(pane(cx).flex_1().justify_center().child(nothing));
        let sections = [
            (
                l.pick("Controls", "控件"),
                self.controls(window, cx).into_any_element(),
            ),
            (
                l.pick("Signs and pictures", "标志和图片"),
                self.signs(cx).into_any_element(),
            ),
            (
                l.pick("Portraits", "头像"),
                self.portraits(cx).into_any_element(),
            ),
            (l.pick("Icons", "图标"), self.icons(cx).into_any_element()),
            (
                l.pick("Type", "字体"),
                self.type_scale(cx).into_any_element(),
            ),
            (
                l.pick("Surfaces", "表面"),
                self.surfaces(cx).into_any_element(),
            ),
            (
                l.pick("Colours", "颜色"),
                self.colours(cx).into_any_element(),
            ),
        ];
        let sections = sections.map(|(title, content)| section(title, content, cx));
        let sections = div()
            .v_flex()
            .flex_1()
            .min_w_0()
            .gap(pt(6.))
            .children(sections);
        div()
            .id("gallery")
            .size_full()
            .overflow_y_scroll()
            .bg(p.ground)
            .text_color(p.ink)
            .list()
            .font_weight(PLAIN)
            .child(
                div()
                    .v_flex()
                    .gap(pt(6.))
                    .p(pt(12.))
                    .child(div().px(pt(6.)).pb(pt(6.)).child(self.head(cx)))
                    .child(div().flex().gap(pt(6.)).child(column).child(sections)),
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
            // Screens have one pixel for each point, or two.
            for (scene, size, scale) in [
                ("page", PAGE, 2.),
                ("page-plain", PAGE, 1.),
                ("menu", OVERLAY, 2.),
                ("dialog", OVERLAY, 2.),
            ] {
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
                cx.simulate_window_scale_factor_change(window, scale);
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
