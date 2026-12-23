//! Throwaway spike: can GPUI Kit carry a chat workbench, and can it be driven
//! and captured in a container with no GPU and no network?

extern crate gpui_kit as gpui;

use std::{rc::Rc, time::Duration};

use gpui_kit::{
    assets::Assets,
    component::{
        ActiveTheme as _, IconName, Sizable as _, Theme, ThemeMode, TitleBar, VirtualListScrollHandle,
        bubble::Bubble,
        button::{Button, ButtonVariants as _},
        diff::{Diff, DiffFile, DiffState},
        h_flex,
        input::{InputEvent, Textarea, TextareaState},
        message::{Message, MessageAlignment, MessageContent},
        message_scroller::{MessageScroller, MessageScrollerState},
        scroll::ScrollableElement as _,
        sidebar::{Sidebar, SidebarGroup, SidebarHeader, SidebarMenu, SidebarMenuItem},
        text::{TextView, TextViewState},
        v_flex, v_virtual_list,
    },
    prelude::FluentBuilder as _,
    *,
};

const REPLY: &str = include_str!("reply.md");
const CHANGE: &str = include_str!("change.diff");
const ROWS: usize = 10_000;
const ROW_HEIGHT: Pixels = px(30.);
const BOTS: [&str; 4] = ["代码审查 Reviewer", "发布助手 Release", "测试修复 Test fixer", "文档 Docs"];

#[derive(Clone)]
enum Entry {
    User(SharedString),
    /// A finished reply: parsed when it scrolls into view and dropped when it leaves.
    Saved(SharedString),
    /// The reply being streamed, whose parsed state grows with it.
    Bot(Entity<TextViewState>),
}

fn setting(name: &str, default: usize) -> usize {
    std::env::var(name).ok().and_then(|value| value.parse().ok()).unwrap_or(default)
}

struct Workbench {
    bot: usize,
    input: Entity<TextareaState>,
    entries: Vec<Entry>,
    scroller: Entity<MessageScrollerState>,
    diff: Entity<DiffState>,
    row_sizes: Rc<Vec<Size<Pixels>>>,
    row_scroll: VirtualListScrollHandle,
    selected_row: Option<usize>,
    reply: Task<()>,
    _submit: Subscription,
}

impl Workbench {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(2, 8)
                .submit_on_enter(true)
                .placeholder("给机器人发消息… Message the bot")
        });
        let submit = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { shift: false, .. } = event {
                this.send(window, cx);
            }
        });
        input.update(cx, |state, cx| state.focus(window, cx));
        let entries: Vec<_> = (1..=setting("SPIKE_TURNS", 1))
            .flat_map(|turn| {
                [
                    Entry::User(format!("#{turn} 流式输出里中文会断开，帮我修一下 stream.rs").into()),
                    Entry::Saved(format!("### 第 {turn} 轮 Turn {turn}\n\n{REPLY}").into()),
                ]
            })
            .collect();
        Self {
            bot: 0,
            input,
            scroller: cx.new(|cx| MessageScrollerState::new(entries.len(), cx)),
            entries,
            diff: cx.new(|cx| DiffState::new(DiffFile::parse(CHANGE).expect("valid diff"), cx)),
            row_sizes: Rc::new(vec![size(px(0.), ROW_HEIGHT); ROWS]),
            row_scroll: VirtualListScrollHandle::new(),
            selected_row: None,
            reply: Task::ready(()),
            _submit: submit,
        }
    }

    fn push(&mut self, entry: Entry, cx: &mut Context<Self>) {
        self.entries.push(entry);
        self.scroller.update(cx, |state, cx| state.append(1, cx));
    }

    /// Posts the composer's text and streams the canned reply in small chunks.
    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().trim().to_string();
        if text.is_empty() {
            return;
        }
        self.input.update(cx, |state, cx| state.set_value("", window, cx));
        self.push(Entry::User(text.into()), cx);
        let reply = cx.new(|cx| TextViewState::markdown("", cx));
        self.push(Entry::Bot(reply.clone()), cx);
        let row = self.entries.len() - 1;
        let text = REPLY.repeat(setting("SPIKE_REPLY_REPEAT", 1));
        let chunk_size = setting("SPIKE_CHUNK", 6);
        self.reply = cx.spawn(async move |this, cx| {
            let characters: Vec<char> = text.chars().collect();
            for chunk in characters.chunks(chunk_size) {
                cx.background_executor().timer(Duration::from_millis(30)).await;
                let chunk: String = chunk.iter().collect();
                reply.update(cx, |state, cx| state.push_str(&chunk, cx));
                let updated = this.update(cx, |this, cx| {
                    this.scroller.update(cx, |state, cx| state.remeasure_items(row..row + 1, cx));
                    cx.notify();
                });
                if updated.is_err() {
                    return;
                }
            }
        });
        cx.notify();
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let bots = BOTS.iter().enumerate().map(|(ix, name)| {
            SidebarMenuItem::new(*name)
                .icon(IconName::Bot)
                .active(self.bot == ix)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.bot = ix;
                    cx.notify();
                }))
        });
        Sidebar::new("bots")
            .w(px(230.))
            .header(SidebarHeader::new().child("mia 工作台"))
            .child(SidebarGroup::new("机器人 Bots").child(SidebarMenu::new().children(bots)))
    }

    fn conversation(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let entries = self.entries.clone();
        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(
                MessageScroller::new("conversation", self.scroller.clone(), move |ix, _, _| {
                    let row = div().w_full().px_6().py_3();
                    match entries.get(ix) {
                        Some(Entry::User(text)) => row.child(
                            Message::new().alignment(MessageAlignment::End).content(
                                MessageContent::new().bubble(Bubble::new().child(text.clone())),
                            ),
                        ),
                        Some(Entry::Saved(source)) => {
                            row.child(TextView::markdown(("reply", ix), source.clone()))
                        }
                        Some(Entry::Bot(state)) => {
                            row.child(TextView::new(state).selectable(true).stream_fade(true))
                        }
                        None => row,
                    }
                })
                .flex_1()
                .w_full(),
            )
            .child(
                h_flex()
                    .p_4()
                    .gap_2()
                    .items_end()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(div().flex_1().child(Textarea::new(&self.input)))
                    .child(Button::new("send").primary().label("发送 Send").on_click(
                        cx.listener(|this, _, window, cx| this.send(window, cx)),
                    )),
            )
    }

    fn inspector(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = v_virtual_list(
            cx.entity(),
            "events",
            self.row_sizes.clone(),
            |this, visible, _, cx| {
                visible
                    .map(|ix| {
                        h_flex()
                            .id(ix)
                            .w_full()
                            .h(ROW_HEIGHT)
                            .px_3()
                            .gap_3()
                            .text_sm()
                            .when(this.selected_row == Some(ix), |row| row.bg(cx.theme().accent))
                            .hover(|row| row.bg(cx.theme().muted))
                            .child(
                                div()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(format!("{:05}", ix + 1)),
                            )
                            .child(format!("工具调用 tool call #{}", ix + 1))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.selected_row = Some(ix);
                                cx.notify();
                            }))
                    })
                    .collect()
            },
        )
        .track_scroll(&self.row_scroll);
        v_flex()
            .w(px(400.))
            .h_full()
            .border_l_1()
            .border_color(cx.theme().border)
            .child(Diff::new(&self.diff).h(px(250.)).w_full())
            .child(
                div()
                    .px_3()
                    .py_2()
                    .border_y_1()
                    .border_color(cx.theme().border)
                    .child(format!("事件 Events · {ROWS}")),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(rows)
                    .vertical_scrollbar(&self.row_scroll),
            )
    }
}

impl Render for Workbench {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                TitleBar::new().child(BOTS[self.bot]).child(
                    Button::new("theme")
                        .ghost()
                        .small()
                        .icon(IconName::Moon)
                        .on_click(|_, window, cx| {
                            let mode = if cx.theme().mode.is_dark() {
                                ThemeMode::Light
                            } else {
                                ThemeMode::Dark
                            };
                            Theme::change(mode, Some(window), cx);
                        }),
                ),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_start()
                    .child(self.sidebar(cx))
                    .child(self.conversation(cx))
                    .child(self.inspector(cx)),
            )
    }
}

fn main() {
    env_logger::init();
    gpui_kit::application().with_assets(Assets).run(|cx| {
        gpui_kit::init(cx);
        gui_spike::frames::report(cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(None, size(px(1400.), px(860.)), cx)),
            app_id: Some("gui-spike".into()),
            ..TitleBar::window_options()
        };
        // Upstream GPUI 0.3.0 loses the X11 input method when a window takes focus
        // before the XIM handshake ends, so the delay lets that case be compared.
        let delay = std::env::var("SPIKE_OPEN_DELAY_MS").ok().and_then(|ms| ms.parse().ok());
        cx.spawn(async move |cx| {
            cx.background_executor().timer(Duration::from_millis(delay.unwrap_or(0))).await;
            cx.update(|cx| {
                gpui_kit::open_window(options, cx, |window, cx| {
                    cx.new(|cx| Workbench::new(window, cx))
                })
                .detach_and_log_err(cx);
            });
        })
        .detach();
        cx.activate(true);
    });
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui_kit::{
        AppContext as _, Bounds, HeadlessAppContext, TestAppContext, WindowBounds, WindowOptions,
        assets::Assets,
        platform::{current_headless_renderer, current_platform},
        px, size,
        test::TestWindowExt as _,
    };

    use super::{Entry, Workbench};

    #[gpui_kit::test]
    async fn sending_posts_the_message_and_clears_the_composer(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let opening = cx.update(|cx| {
            gpui_kit::open_window(Default::default(), cx, |window, cx| {
                cx.new(|cx| Workbench::new(window, cx))
            })
        });
        let (window, workbench) = opening.await.expect("window opens");
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            workbench.update(cx, |this, cx| {
                this.input.update(cx, |state, cx| state.focus(window, cx))
            });
            window.input("你好 hello", cx);
            window.press("enter", cx);
        })
        .expect("window is open");
        workbench.read_with(cx, |this, cx| {
            assert_eq!(this.input.read(cx).value(), "");
            assert!(matches!(&this.entries[2], Entry::User(text) if text == "你好 hello"));
        });
    }

    /// Real text shaping and a real renderer, with no display server.
    #[test]
    fn typing_changes_the_offscreen_pixels() {
        let mut cx = HeadlessAppContext::with_platform(
            current_platform(true).text_system(),
            Arc::new(Assets),
            current_headless_renderer,
        );
        cx.update(gpui_kit::init);
        let opened = std::rc::Rc::new(std::cell::RefCell::new(None));
        cx.update(|cx| {
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Default::default(),
                    size: size(px(1400.), px(860.)),
                })),
                focus: false,
                show: false,
                ..Default::default()
            };
            let opening = gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| Workbench::new(window, cx))
            });
            let opened = opened.clone();
            cx.spawn(async move |_| *opened.borrow_mut() = Some(opening.await.expect("opens")))
                .detach();
        });
        cx.run_until_parked();
        let (window, workbench) = opened.take().expect("window opened");
        cx.update_window(window, |_, window, cx| window.render_frame(cx)).expect("open");
        let before = cx.capture_screenshot(window).expect("offscreen renderer");
        cx.update_window(window, |_, window, cx| {
            workbench.update(cx, |this, cx| {
                this.input.update(cx, |state, cx| state.focus(window, cx))
            });
            window.input("你好，世界 hello", cx);
            window.render_frame(cx);
        })
        .expect("open");
        let after = cx.capture_screenshot(window).expect("offscreen renderer");
        assert_eq!(before.dimensions(), after.dimensions());
        assert!(before != after, "typed text must be visible");
        if let Some(path) = std::env::var_os("SPIKE_OFFSCREEN_PNG") {
            after.save(path).expect("saves the PNG");
        }
    }
}
