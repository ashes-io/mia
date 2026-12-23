//! PROTOTYPE, to be thrown away. Three structurally different layouts of mia's window:
//!   A  a tree of bots, the session, a panel beside it
//!   B  attention first: a rail of faces, a queue that can be answered in place, the session
//!   C  a wall of live sessions with the decisions in a bar below
//! LOOK=A|B|C THEME=light|dark cargo run --example look

extern crate gpui_kit as gpui;

use std::borrow::Cow;

use gpui_kit::{prelude::FluentBuilder as _, *};

struct Art;

macro_rules! art {
    ($path:expr, $($name:literal),*) => {
        match $path { $(concat!("art/", $name, ".svg") => Some(include_bytes!(concat!("art/", $name, ".svg")).as_slice()),)* _ => None }
    };
}

impl AssetSource for Art {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        let own = art!(path, "head-point", "head-round", "head-tall", "head-fold", "eyes-working", "eyes-idle", "eyes-asking", "eyes-failed", "eyes-paused");
        match own {
            Some(bytes) => Ok(Some(Cow::Borrowed(bytes))),
            None => gpui_kit::assets::AllAssets.load(path),
        }
    }
    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        gpui_kit::assets::AllAssets.list(path)
    }
}

#[derive(Clone, Copy)]
struct Palette { canvas: u32, panel: u32, raised: u32, line: u32, ink: u32, soft: u32, faint: u32, jade: u32, jade_tint: u32, seal: u32, seal_tint: u32, on_seal: u32, add: u32, del: u32, add_tint: u32, del_tint: u32 }
const LIGHT: Palette = Palette { canvas: 0xe9eeeb, panel: 0xfafbfa, raised: 0xffffff, line: 0xd9e0db, ink: 0x17201b, soft: 0x55625a, faint: 0x5f6c64, jade: 0x1f7a5c, jade_tint: 0xdcece4, seal: 0xc4371f, seal_tint: 0xfaeae5, on_seal: 0xffffff, add: 0x23794f, del: 0x9c4a5c, add_tint: 0xe3f2e9, del_tint: 0xf6e8eb };
const DARK: Palette = Palette { canvas: 0x0e1311, panel: 0x141a17, raised: 0x1b2320, line: 0x26302b, ink: 0xe3e9e5, soft: 0x9ba8a0, faint: 0x7f8d85, jade: 0x62c19c, jade_tint: 0x1a2f27, seal: 0xf1694c, seal_tint: 0x33201b, on_seal: 0x1a0d0a, add: 0x74c79c, del: 0xd68a9b, add_tint: 0x18291f, del_tint: 0x2e1e23 };

#[derive(Clone, Copy, PartialEq)]
enum Eyes { Working, Idle, Asking, Failed, Paused }
#[derive(Clone, Copy)]
struct Bot { name: &'static str, line: &'static str, head: &'static str, hue: u32, eyes: Eyes, meta: &'static str }
const BOTS: [Bot; 5] = [
    Bot { name: "阿青", line: "等你决定：现在合并吗？", head: "point", hue: 0x8fc1ac, eyes: Eyes::Asking, meta: "1" },
    Bot { name: "Reviewer", line: "正在读 src/stream.rs", head: "round", hue: 0xe0b04e, eyes: Eyes::Working, meta: "2 个工人" },
    Bot { name: "夜班", line: "明早 8:00 跑回归测试", head: "tall", hue: 0x92a6dc, eyes: Eyes::Idle, meta: "" },
    Bot { name: "Docs", line: "API 限流，9:50 继续", head: "fold", hue: 0xc79bc4, eyes: Eyes::Failed, meta: "" },
    Bot { name: "发布员", line: "已暂停", head: "point", hue: 0xa8b0ab, eyes: Eyes::Paused, meta: "" },
];

fn row() -> Div { div().flex().flex_row().items_center() }
fn col() -> Div { div().flex().flex_col() }
fn icon(name: &str, size: f32, color: u32) -> Svg { svg().path(format!("icons/{name}.svg")).size(px(size)).flex_none().text_color(rgb(color)) }
fn mono() -> Div { div().font_family("JetBrains Mono") }

fn face(bot: Bot, size: f32) -> Div {
    let eyes = match bot.eyes { Eyes::Working => "working", Eyes::Idle => "idle", Eyes::Asking => "asking", Eyes::Failed => "failed", Eyes::Paused => "paused" };
    div().relative().flex_none().size(px(size))
        .child(svg().absolute().inset_0().size(px(size)).path(format!("art/head-{}.svg", bot.head)).text_color(rgb(bot.hue)))
        .child(svg().absolute().inset_0().size(px(size)).path(format!("art/eyes-{eyes}.svg")).text_color(rgb(0x17201b)))
}

struct Look { variant: String, p: Palette }

impl Look {
    fn chip(&self, text: &'static str) -> Div {
        row().gap(px(5.)).px(px(8.)).h(px(24.)).rounded(px(6.)).text_size(px(12.)).text_color(rgb(self.p.soft)).border_1().border_color(rgb(self.p.line)).child(text)
    }
    fn button(&self, text: &'static str, strong: bool) -> Div {
        let p = self.p;
        row().justify_center().px(px(12.)).h(px(28.)).rounded(px(6.)).text_size(px(13.)).font_weight(FontWeight::MEDIUM)
            .when(strong, |d| d.bg(rgb(p.seal)).text_color(rgb(p.on_seal)))
            .when(!strong, |d| d.bg(rgb(p.raised)).border_1().border_color(rgb(p.line)).text_color(rgb(p.ink)))
            .child(text)
    }
    fn label(&self, text: &'static str, count: &'static str, hot: bool) -> Div {
        let p = self.p;
        row().justify_between().px(px(10.)).pt(px(16.)).pb(px(6.)).text_size(px(12.)).font_weight(FontWeight::MEDIUM)
            .text_color(rgb(if hot { p.seal } else { p.faint })).child(text).child(count)
    }
    fn title_bar(&self) -> Div {
        let p = self.p;
        row().h(px(42.)).flex_none().px(px(14.)).justify_between()
            .child(row().gap(px(8.)).w(px(250.))
                .child(div().size(px(22.)).rounded(px(6.)).bg(rgb(p.seal)).flex().items_center().justify_center()
                    .child(svg().path("art/head-point.svg").size(px(15.)).text_color(rgb(p.on_seal))))
                .child(div().font_weight(FontWeight::BOLD).text_size(px(15.)).child("mia")))
            .child(row().w(px(420.)).h(px(28.)).px(px(10.)).gap(px(8.)).rounded(px(7.)).bg(rgb(p.panel)).border_1().border_color(rgb(p.line)).text_size(px(13.)).text_color(rgb(p.faint))
                .child(icon("search", 14., p.faint)).child(div().flex_1().child("搜索，或让某个 bot 做点什么")).child(mono().text_size(px(11.)).child("Ctrl K")))
            .child(row().w(px(250.)).justify_end().gap(px(14.)).child(icon("sun-moon", 16., p.soft)).child(icon("bell", 16., p.soft)).child(icon("settings-2", 16., p.soft)))
    }
    fn child_row(&self, state: &'static str, color: u32, title: &'static str, meta: &'static str) -> Div {
        let p = self.p;
        row().h(px(28.)).pl(px(46.)).pr(px(10.)).gap(px(8.)).text_size(px(13.)).text_color(rgb(p.soft))
            .child(icon(state, 13., color)).child(div().flex_1().min_w_0().truncate().child(title)).child(div().text_size(px(12.)).text_color(rgb(p.faint)).child(meta))
    }
    fn bot_row(&self, bot: Bot, selected: bool) -> Div {
        let p = self.p;
        row().h(px(48.)).px(px(10.)).gap(px(10.)).rounded(px(8.)).when(selected, |d| d.bg(rgb(p.panel)).shadow_xs())
            .child(face(bot, 30.))
            .child(col().flex_1().min_w_0()
                .child(div().text_size(px(14.)).font_weight(FontWeight::MEDIUM).child(bot.name))
                .child(div().text_size(px(12.)).truncate().text_color(rgb(if bot.eyes == Eyes::Asking { p.seal } else { p.faint })).child(bot.line)))
            .child(if bot.eyes == Eyes::Asking {
                row().justify_center().size(px(18.)).rounded_full().bg(rgb(p.seal)).text_color(rgb(p.on_seal)).text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).child(bot.meta)
            } else { div().text_size(px(12.)).text_color(rgb(p.faint)).child(bot.meta) })
    }
    fn session_header(&self) -> Div {
        let p = self.p;
        row().h(px(52.)).flex_none().px(px(20.)).justify_between().border_b_1().border_color(rgb(p.line))
            .child(row().gap(px(10.)).child(face(BOTS[0], 26.))
                .child(col().child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child("修复流式解码器"))
                    .child(row().gap(px(6.)).text_size(px(12.)).text_color(rgb(p.faint)).child(icon("git-branch", 12., p.faint)).child("shop-web / fix-decoder"))))
            .child(row().gap(px(8.)).child(self.chip("Opus 5.6 · 高"))
                .child(row().h(px(28.)).p(px(2.)).rounded(px(7.)).bg(rgb(p.canvas)).text_size(px(12.))
                    .child(row().h_full().px(px(10.)).rounded(px(5.)).bg(rgb(p.raised)).shadow_xs().font_weight(FontWeight::MEDIUM).child("聊天"))
                    .child(row().h_full().px(px(10.)).text_color(rgb(p.soft)).child("终端")))
                .child(icon("ellipsis", 16., p.soft)))
    }
    fn tool(&self, name: &'static str, what: &'static str, tail: Div) -> Div {
        let p = self.p;
        row().h(px(30.)).gap(px(8.)).text_size(px(13.)).text_color(rgb(p.soft)).child(icon(name, 14., p.faint)).child(mono().text_size(px(12.5)).child(what)).child(tail)
    }
    fn transcript(&self) -> Div {
        let p = self.p;
        col().w_full().max_w(px(740.)).mx_auto().px(px(24.)).py(px(22.)).gap(px(14.)).text_size(px(14.5)).line_height(relative(1.65))
            .child(row().justify_end().child(div().max_w(px(520.)).px(px(14.)).py(px(9.)).rounded(px(10.)).bg(rgb(p.canvas)).child("流式回复里有中文时偶尔会崩，查一下原因，修好后补上测试。")))
            .child(div().child("原因找到了：网络分片会把一个汉字的 UTF-8 字节切成两半，解码器却假设每个分片都是完整的字符。我会保留不完整的尾部，等下一片到了再一起解码。"))
            .child(col().child(self.tool("file-pen-line", "src/stream.rs", row().gap(px(6.)).text_size(px(12.)).child(div().text_color(rgb(p.add)).child("+12")).child(div().text_color(rgb(p.del)).child("−3"))))
                .child(self.tool("terminal", "cargo test stream", div().text_size(px(12.)).text_color(rgb(p.jade)).child("128 项通过"))))
            .child(col().rounded(px(10.)).border_1().border_color(rgb(p.line)).overflow_hidden().child(mono().text_size(px(12.5)).line_height(px(21.)).py(px(6.))
                .child(div().px(px(14.)).text_color(rgb(p.soft)).child("  fn push(&mut self, chunk: &[u8]) -> String {"))
                .child(div().px(px(14.)).bg(rgb(p.del_tint)).text_color(rgb(p.del)).child("−     String::from_utf8(chunk.to_vec()).unwrap()"))
                .child(div().px(px(14.)).bg(rgb(p.add_tint)).text_color(rgb(p.add)).child("+     self.pending.extend_from_slice(chunk);"))
                .child(div().px(px(14.)).bg(rgb(p.add_tint)).text_color(rgb(p.add)).child("+     take_complete_chars(&mut self.pending)"))
                .child(div().px(px(14.)).text_color(rgb(p.soft)).child("  }"))))
            .child(row().items_start().gap(px(10.)).child(face(BOTS[1], 24.)).child(col().gap(px(2.)).child(div().text_size(px(12.5)).text_color(rgb(p.faint)).child("Reviewer 回答了你的提问"))
                .child(div().child("改动没问题。建议再加一个四字节表情的用例。"))))
            .child(self.decision(false))
    }
    fn decision(&self, compact: bool) -> Div {
        let p = self.p;
        col().gap(px(10.)).p(px(14.)).rounded(px(10.)).bg(rgb(p.seal_tint)).text_size(px(14.))
            .when(compact, |d| d.child(row().gap(px(8.)).child(face(BOTS[0], 24.)).child(div().text_size(px(12.5)).text_color(rgb(p.soft)).child("阿青 · 修复流式解码器"))))
            .child(div().font_weight(FontWeight::MEDIUM).child("测试都过了，现在合并到 main 吗？"))
            .when(!compact, |d| d.child(div().text_size(px(13.)).text_color(rgb(p.soft)).child("改了 2 个文件，和 main 没有冲突。")))
            .child(row().gap(px(8.)).child(self.button("合并", true)).child(self.button("先看改动", false)).child(self.button("再等等", false)))
    }
    fn composer(&self) -> Div {
        let p = self.p;
        div().flex_none().w_full().max_w(px(740.)).mx_auto().px(px(24.)).pb(px(18.))
            .child(col().rounded(px(12.)).bg(rgb(p.raised)).border_1().border_color(rgb(p.line)).shadow_sm()
                .child(div().px(px(14.)).pt(px(12.)).pb(px(18.)).text_size(px(14.)).text_color(rgb(p.faint)).child("回复阿青，或直接回答上面的问题"))
                .child(row().px(px(10.)).pb(px(10.)).justify_between()
                    .child(row().gap(px(6.)).child(self.chip("先问再做")).child(self.chip("附件")))
                    .child(row().justify_center().size(px(28.)).rounded(px(7.)).bg(rgb(p.ink)).child(icon("arrow-up", 15., p.panel)))))
    }
    fn session(&self) -> Div {
        col().flex_1().min_w_0().bg(rgb(self.p.panel)).child(self.session_header())
            .child(div().flex_1().min_h_0().overflow_hidden().flex().flex_col().justify_end().child(self.transcript())).child(self.composer())
    }
    fn item(&self, state: &'static str, color: u32, number: &'static str, title: &'static str, meta: &'static str) -> Div {
        let p = self.p;
        row().h(px(34.)).px(px(10.)).gap(px(8.)).text_size(px(13.)).child(icon(state, 14., color)).child(mono().text_size(px(11.5)).text_color(rgb(p.faint)).child(number))
            .child(div().flex_1().min_w_0().truncate().child(title)).child(div().text_size(px(12.)).text_color(rgb(p.faint)).child(meta))
    }
    fn side_panel(&self) -> Div {
        let p = self.p;
        let tab = |name: &'static str, on: bool| row().h_full().px(px(4.)).text_size(px(13.)).when(on, |d| d.font_weight(FontWeight::SEMIBOLD).border_b_2().border_color(rgb(p.ink))).when(!on, |d| d.text_color(rgb(p.soft))).child(name);
        col().w(px(330.)).flex_none().bg(rgb(p.panel)).border_l_1().border_color(rgb(p.line))
            .child(row().h(px(52.)).flex_none().px(px(12.)).gap(px(14.)).border_b_1().border_color(rgb(p.line)).child(tab("事项", true)).child(tab("改动", false)).child(tab("浏览器", false)).child(tab("资料", false)))
            .child(col().px(px(6.)).child(self.label("需要你", "1", true)).child(self.item("circle-question-mark", p.seal, "#12", "修复流式解码器", "2 分"))
                .child(self.label("进行中", "2", false)).child(self.item("loader", p.jade, "#14", "补四字节表情的测试", "6 分")).child(self.item("loader", p.jade, "#15", "整理错误类型", "1 分"))
                .child(self.label("等待外部", "1", false)).child(self.item("hourglass", p.faint, "#9", "等 CI 跑完再发版", "1 小时"))
                .child(self.label("计划", "2", false)).child(self.item("circle-dashed", p.faint, "#16", "给解码器写基准测试", "")).child(self.item("circle-dashed", p.faint, "#17", "更新 README 的示例", "")))
    }
    fn variant_a(&self) -> Div {
        let p = self.p;
        row().items_stretch().flex_1().min_h_0()
            .child(col().w(px(272.)).flex_none().px(px(8.)).pb(px(10.)).child(self.label("机器人", "5", false))
                .child(self.bot_row(BOTS[0], true))
                .child(self.child_row("loader", p.jade, "补四字节表情的测试", "6 分")).child(self.child_row("loader", p.jade, "整理错误类型", "1 分"))
                .child(self.bot_row(BOTS[1], false)).child(self.bot_row(BOTS[2], false)).child(self.bot_row(BOTS[3], false)).child(self.bot_row(BOTS[4], false))
                .child(self.label("项目", "2", false)).child(self.item("folder", p.faint, "", "shop-web", "")).child(self.item("folder", p.faint, "", "mia", ""))
                .child(div().flex_1())
                .child(row().px(px(10.)).gap(px(18.)).text_size(px(13.)).text_color(rgb(p.soft)).child("消息").child("自动化").child("新建 bot")))
            .child(row().items_stretch().flex_1().min_w_0().rounded_tl(px(12.)).overflow_hidden().border_t_1().border_l_1().border_color(rgb(p.line)).child(self.session()).child(self.side_panel()))
    }
    fn variant_b(&self) -> Div {
        let p = self.p;
        let rail = |bot: Bot, on: bool| div().relative().p(px(5.)).rounded(px(12.)).when(on, |d| d.bg(rgb(p.panel)).shadow_xs()).child(face(bot, 38.))
            .when(bot.eyes == Eyes::Asking, |d| d.child(div().absolute().top(px(3.)).right(px(3.)).size(px(11.)).rounded_full().bg(rgb(p.seal)).border_2().border_color(rgb(p.canvas))));
        let busy = |bot: Bot, title: &'static str, now: &'static str, time: &'static str| row().h(px(52.)).px(px(12.)).gap(px(10.)).child(face(bot, 26.))
            .child(col().flex_1().min_w_0().child(div().truncate().text_size(px(13.5)).child(title)).child(div().truncate().text_size(px(12.)).text_color(rgb(p.faint)).child(now))).child(div().text_size(px(12.)).text_color(rgb(p.faint)).child(time));
        row().items_stretch().flex_1().min_h_0()
            .child(col().w(px(66.)).flex_none().items_center().gap(px(6.)).pt(px(8.)).pb(px(14.)).child(rail(BOTS[0], true)).child(rail(BOTS[1], false)).child(rail(BOTS[2], false)).child(rail(BOTS[3], false)).child(rail(BOTS[4], false))
                .child(row().justify_center().size(px(38.)).rounded(px(12.)).border_1().border_dashed().border_color(rgb(p.faint)).child(icon("plus", 16., p.faint))).child(div().flex_1())
                .child(col().items_center().gap(px(18.)).child(icon("messages-square", 18., p.soft)).child(icon("calendar-clock", 18., p.soft)).child(icon("folder", 18., p.soft))))
            .child(row().items_stretch().flex_1().min_w_0().rounded_tl(px(12.)).overflow_hidden().border_t_1().border_l_1().border_color(rgb(p.line)).bg(rgb(p.panel))
                .child(col().w(px(350.)).flex_none().border_r_1().border_color(rgb(p.line)).px(px(10.))
                    .child(div().px(px(10.)).pt(px(16.)).text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).child("两件事等你决定"))
                    .child(col().pt(px(12.)).gap(px(8.)).child(self.decision(true))
                        .child(col().gap(px(8.)).p(px(14.)).rounded(px(10.)).bg(rgb(p.seal_tint)).text_size(px(14.)).child(row().gap(px(8.)).child(face(BOTS[3], 24.)).child(div().text_size(px(12.5)).text_color(rgb(p.soft)).child("Docs · 想运行一条命令")))
                            .child(mono().text_size(px(12.5)).child("npm publish --dry-run")).child(row().gap(px(8.)).child(self.button("允许", true)).child(self.button("拒绝", false)))))
                    .child(self.label("进行中", "3", false)).child(busy(BOTS[1], "检查 PR 214", "正在读 src/stream.rs", "6 分")).child(busy(BOTS[0], "补四字节表情的测试", "正在运行 cargo test", "4 分")).child(busy(BOTS[0], "整理错误类型", "正在写 src/error.rs", "1 分"))
                    .child(self.label("等待外部", "1", false)).child(busy(BOTS[2], "发版 0.9", "等 CI 跑完", "1 小时")))
                .child(self.session()))
    }
    fn tile(&self, bot: Bot, title: &'static str, lines: &[(&'static str, u32)], hot: bool) -> Div {
        let p = self.p;
        col().flex_1().min_w_0().rounded(px(10.)).overflow_hidden().bg(rgb(p.panel)).border_1().border_color(rgb(if hot { p.seal } else { p.line }))
            .child(row().h(px(38.)).flex_none().px(px(12.)).gap(px(8.)).border_b_1().border_color(rgb(p.line)).child(face(bot, 22.)).child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).child(title)).child(div().flex_1()).child(div().text_size(px(12.)).text_color(rgb(p.faint)).child(bot.name)))
            .child(mono().flex_1().p(px(12.)).text_size(px(12.5)).line_height(px(20.)).children(lines.iter().map(|&(text, color)| div().truncate().text_color(rgb(color)).child(text))))
    }
    /// The chosen combination: attention first, a session in Terminal mode, the changes beside it.
    fn variant_d(&self) -> Div {
        let p = self.p;
        let rail = |bot: Bot| div().relative().p(px(5.)).child(face(bot, 38.))
            .when(bot.eyes == Eyes::Asking, |d| d.child(div().absolute().top(px(3.)).right(px(3.)).size(px(11.)).rounded_full().bg(rgb(p.seal)).border_2().border_color(rgb(p.canvas))));
        let busy = |bot: Bot, title: &'static str, now: &'static str, time: &'static str, on: bool| row().h(px(52.)).px(px(10.)).gap(px(10.)).rounded(px(8.)).when(on, |d| d.bg(rgb(p.canvas))).child(face(bot, 26.))
            .child(col().flex_1().min_w_0().child(div().truncate().text_size(px(13.5)).child(title)).child(div().truncate().text_size(px(12.)).text_color(rgb(p.faint)).child(now))).child(div().text_size(px(12.)).text_color(rgb(p.faint)).child(time));
        let t = |text: &'static str, color: u32| div().truncate().text_color(rgb(color)).child(text);
        let tab = |bot: Bot, name: &'static str, on: bool| row().h(px(30.)).px(px(10.)).gap(px(7.)).rounded(px(7.)).text_size(px(13.)).when(on, |d| d.bg(rgb(p.canvas)).font_weight(FontWeight::MEDIUM)).when(!on, |d| d.text_color(rgb(p.soft))).child(face(bot, 18.)).child(name);
        let line = |old: &'static str, text: &'static str, kind: i8| row().px(px(10.)).when(kind > 0, |d| d.bg(rgb(p.add_tint)).text_color(rgb(p.add))).when(kind < 0, |d| d.bg(rgb(p.del_tint)).text_color(rgb(p.del))).when(kind == 0, |d| d.text_color(rgb(p.soft)))
            .child(div().w(px(30.)).text_color(rgb(p.faint)).child(old)).child(div().truncate().child(text));
        let file = |name: &'static str, add: &'static str, del: &'static str, on: bool| row().h(px(32.)).mx(px(8.)).px(px(8.)).gap(px(8.)).rounded(px(6.)).when(on, |d| d.bg(rgb(p.canvas))).text_size(px(13.)).child(icon("file-code", 14., p.faint)).child(div().flex_1().truncate().child(name)).child(div().text_size(px(12.)).text_color(rgb(p.add)).child(add)).child(div().text_size(px(12.)).text_color(rgb(p.del)).child(del));
        row().items_stretch().flex_1().min_h_0()
            .child(col().w(px(66.)).flex_none().items_center().gap(px(6.)).pt(px(4.)).pb(px(14.))
                .child(div().relative().mb(px(6.)).child(row().justify_center().size(px(44.)).rounded(px(12.)).bg(rgb(p.panel)).shadow_xs().child(icon("inbox", 20., p.ink))))
                .children(BOTS.iter().map(|&bot| rail(bot)))
                .child(row().justify_center().size(px(38.)).rounded(px(12.)).border_1().border_dashed().border_color(rgb(p.faint)).child(icon("plus", 16., p.faint))).child(div().flex_1())
                .child(col().items_center().gap(px(18.)).child(icon("messages-square", 18., p.soft)).child(icon("calendar-clock", 18., p.soft)).child(icon("folder", 18., p.soft))))
            .child(row().items_stretch().flex_1().min_w_0().rounded_tl(px(12.)).overflow_hidden().border_t_1().border_l_1().border_color(rgb(p.line)).bg(rgb(p.panel))
                .child(col().w(px(310.)).flex_none().border_r_1().border_color(rgb(p.line)).px(px(8.))
                    .child(div().px(px(10.)).pt(px(16.)).pb(px(10.)).text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).child("1 件事等你决定")).child(self.decision(true))
                    .child(self.label("进行中", "3", false)).child(busy(BOTS[1], "检查 PR 214", "正在读 src/stream.rs", "6 分", false)).child(busy(BOTS[0], "补四字节表情的测试", "正在运行 cargo test", "4 分", true)).child(busy(BOTS[0], "整理错误类型", "正在写 src/error.rs", "1 分", false))
                    .child(self.label("等待外部", "2", false)).child(busy(BOTS[2], "发版 0.9", "等 CI 跑完", "1 小时", false)).child(busy(BOTS[3], "更新接口文档", "API 限流，9:50 继续", "", false)))
                .child(col().flex_1().min_w_0()
                    .child(row().h(px(46.)).flex_none().px(px(10.)).gap(px(4.)).border_b_1().border_color(rgb(p.line)).child(tab(BOTS[0], "补四字节表情的测试", true)).child(tab(BOTS[0], "修复流式解码器", false)).child(div().flex_1())
                        .child(row().h(px(26.)).p(px(2.)).rounded(px(7.)).bg(rgb(p.canvas)).text_size(px(12.)).child(row().h_full().px(px(9.)).text_color(rgb(p.soft)).child("聊天")).child(row().h_full().px(px(9.)).rounded(px(5.)).bg(rgb(p.raised)).shadow_xs().font_weight(FontWeight::MEDIUM).child("终端"))))
                    .child(mono().flex_1().p(px(16.)).text_size(px(13.)).line_height(px(21.))
                        .child(t("> 给 take_complete_chars 补一个四字节表情的用例", p.soft)).child(t("", p.ink))
                        .child(t("● 我先看现有的测试怎么写。", p.ink)).child(t("", p.ink)).child(t("● Read(src/stream.rs)", p.ink)).child(t("  ⎿  Read 86 lines", p.soft)).child(t("", p.ink))
                        .child(t("● Update(src/stream.rs)", p.ink)).child(t("  ⎿  Updated with 14 additions", p.soft)).child(t("", p.ink))
                        .child(t("● Bash(cargo test emoji)", p.ink)).child(t("  ⎿  test four_byte_emoji ... ok", p.jade)).child(t("     test split_at_every_byte ... ok", p.jade)).child(t("", p.ink)).child(t("✻ Checking the whole suite… (4m 02s)", p.jade)))
                    .child(row().h(px(34.)).flex_none().px(px(14.)).gap(px(14.)).border_t_1().border_color(rgb(p.line)).text_size(px(12.)).text_color(rgb(p.faint)).child(row().gap(px(5.)).child(icon("git-branch", 12., p.faint)).child("shop-web / emoji-test")).child("Opus 5.6 · 高").child(div().flex_1()).child(row().gap(px(5.)).child(icon("mail", 12., p.faint)).child("1 条消息等这一回合结束"))))
                .child(col().w(px(400.)).flex_none().border_l_1().border_color(rgb(p.line))
                    .child(row().h(px(46.)).flex_none().px(px(14.)).gap(px(16.)).border_b_1().border_color(rgb(p.line)).text_size(px(13.)).child(row().h_full().border_b_2().border_color(rgb(p.ink)).font_weight(FontWeight::SEMIBOLD).child("改动")).child(div().text_color(rgb(p.soft)).child("浏览器")).child(div().text_color(rgb(p.soft)).child("事项")).child(div().flex_1()).child(icon("x", 15., p.soft)))
                    .child(col().py(px(8.)).child(file("src/stream.rs", "+26", "−3", true)).child(file("tests/emoji.rs", "+14", "", false)))
                    .child(mono().flex_1().border_t_1().border_color(rgb(p.line)).pt(px(6.)).text_size(px(12.)).line_height(px(20.))
                        .child(line("12", "fn push(&mut self, chunk: &[u8])", 0)).child(line("13", "String::from_utf8(chunk.to_vec())", -1)).child(line("", "self.pending.extend_from_slice(chunk);", 1)).child(line("", "take_complete_chars(&mut self.pending)", 1)).child(line("14", "}", 0)).child(line("15", "", 0)).child(line("16", "#[test]", 0)).child(line("", "fn four_byte_emoji() {", 1)).child(line("", "    let bytes = \"🐱\".as_bytes();", 1)).child(line("", "    for cut in 1..4 {", 1)))
                    .child(row().flex_none().p(px(12.)).gap(px(8.)).border_t_1().border_color(rgb(p.line)).child(row().flex_1().justify_center().h(px(30.)).rounded(px(7.)).bg(rgb(p.ink)).text_color(rgb(p.panel)).text_size(px(13.)).font_weight(FontWeight::MEDIUM).child("合并到 main")).child(self.button("开 PR", false)).child(self.button("丢弃", false)))))
    }
    fn variant_c(&self) -> Div {
        let p = self.p;
        let a = [("● Update(src/stream.rs)", p.ink), ("  ⎿ Updated with 12 additions and 3 removals", p.soft), ("● Bash(cargo test stream)", p.ink), ("  ⎿ test result: ok. 128 passed", p.jade), ("", p.ink), ("  Merge into main now?", p.ink), ("  ❯ 1. Merge", p.seal), ("    2. Show the changes", p.soft)];
        let b = [("› 检查 PR 214 的错误处理", p.soft), ("", p.ink), ("• Explored", p.ink), ("  └ Read src/stream.rs, src/error.rs", p.soft), ("• Working (6m 12s • esc to interrupt)", p.jade)];
        let c = [("$ cargo test emoji", p.ink), ("   Compiling shop-web v0.9.0", p.soft), ("test four_byte_emoji ... ok", p.jade), ("test split_at_every_byte ... ok", p.jade)];
        let d = [("  正在写 src/error.rs", p.soft), ("  pub enum StreamError {", p.ink), ("      Truncated { pending: usize },", p.ink), ("  }", p.ink)];
        col().flex_1().min_h_0().px(px(12.)).pb(px(12.)).gap(px(10.))
            .child(row().gap(px(18.)).h(px(44.)).flex_none().children(BOTS.iter().map(|&bot| row().gap(px(7.)).text_size(px(13.)).child(face(bot, 26.)).child(bot.name))))
            .child(row().items_stretch().flex_1().gap(px(10.)).child(self.tile(BOTS[0], "修复流式解码器", &a, true)).child(self.tile(BOTS[1], "检查 PR 214", &b, false)))
            .child(row().items_stretch().flex_1().gap(px(10.)).child(self.tile(BOTS[0], "补四字节表情的测试", &c, false)).child(self.tile(BOTS[0], "整理错误类型", &d, false)))
            .child(row().flex_none().h(px(60.)).px(px(16.)).gap(px(12.)).rounded(px(10.)).bg(rgb(p.seal_tint)).child(face(BOTS[0], 30.)).child(div().flex_1().text_size(px(14.)).font_weight(FontWeight::MEDIUM).child("测试都过了，现在合并到 main 吗？"))
                .child(self.button("合并", true)).child(self.button("先看改动", false)).child(self.button("再等等", false)).child(div().text_size(px(12.)).text_color(rgb(p.faint)).child("1 / 2")))
    }
}

impl Render for Look {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let p = self.p;
        col().size_full().bg(rgb(p.canvas)).text_color(rgb(p.ink)).font_family("Instrument Sans").text_size(px(14.)).child(self.title_bar())
            .child(match self.variant.as_str() { "B" => self.variant_b(), "C" => self.variant_c(), "D" => self.variant_d(), _ => self.variant_a() })
    }
}

fn main() {
    let variant = std::env::var("LOOK").unwrap_or("A".into());
    let p = if std::env::var("THEME").as_deref() == Ok("dark") { DARK } else { LIGHT };
    gpui_kit::application().with_assets(Art).run(move |cx| {
        gpui_kit::init(cx);
        cx.text_system().add_fonts(vec![
            Cow::Borrowed(include_bytes!("fonts/InstrumentSans-Regular.ttf")), Cow::Borrowed(include_bytes!("fonts/InstrumentSans-Medium.ttf")),
            Cow::Borrowed(include_bytes!("fonts/InstrumentSans-SemiBold.ttf")), Cow::Borrowed(include_bytes!("fonts/InstrumentSans-Bold.ttf")),
            Cow::Borrowed(include_bytes!("fonts/JetBrainsMono-Regular.ttf")), Cow::Borrowed(include_bytes!("fonts/JetBrainsMono-Medium.ttf")), Cow::Borrowed(include_bytes!("fonts/JetBrainsMono-Bold.ttf")),
        ]).expect("fonts load");
        let options = WindowOptions { window_bounds: Some(WindowBounds::Windowed(Bounds { origin: point(px(0.), px(0.)), size: size(px(1440.), px(900.)) })), app_id: Some("look".into()), titlebar: None, ..Default::default() };
        gpui_kit::open_window(options, cx, move |_, cx| cx.new(|_| Look { variant, p })).detach_and_log_err(cx);
    });
}
