//! A live page inside a native GPUI window, beside native controls.
//!
//! Usage: pane <page of the test site>. Prints one line of rates and delays per second.

use std::{
    ops::Range,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use browser_spike::{
    browser::{Browser, PageId},
    display::{Command, Display, LEFT, RIGHT, WindowId},
    engine::Drawing,
    frames::Picture,
    tools::{Agent, Tool},
    usage::{cpu_seconds, percentile},
};
use gpui_kit::{
    component::{ActiveTheme as _, TitleBar, h_flex, v_flex},
    *,
};

/// One picture of the browser's, placed in the page's logical pixels.
struct Layer {
    image: Arc<RenderImage>,
    at: (f32, f32),
    size: (f32, f32),
}

struct Pane {
    display: Display,
    window: WindowId,
    focus: FocusHandle,
    page: Option<Layer>,
    popups: Vec<Layer>,
    size: Size<Pixels>,
    origin: Point<Pixels>,
    unfinished: String,
    pressed: Option<Instant>,
    delays: Vec<f64>,
    painted: u32,
    caret: Option<(i32, i32, i32, i32)>,
}

impl Pane {
    fn new(display: Display, window: WindowId, browser: u32, cx: &mut Context<Self>) -> Self {
        let mut changes = display.changes();
        cx.spawn(async move |this, cx| {
            while changes.changed().await.is_ok() && this.update(cx, |_, cx| cx.notify()).is_ok() {}
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let (mut since, mut theirs, mut ours) = (Instant::now(), cpu_seconds(browser), cpu_seconds(0));
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let seconds = since.elapsed().as_secs_f64();
                since = Instant::now();
                let (their_time, our_time) = (cpu_seconds(browser), cpu_seconds(0));
                let printed = this.update(cx, |pane, _| {
                    println!(
                        "painted {:.0}/s, browser {:.2} cores, window {:.2} cores, press to paint {:.1} ms (median of {})",
                        f64::from(std::mem::take(&mut pane.painted)) / seconds,
                        (their_time - theirs) / seconds,
                        (our_time - ours) / seconds,
                        percentile(&mut pane.delays, 0.5),
                        pane.delays.len(),
                    );
                    pane.delays.clear();
                });
                if printed.is_err() {
                    break;
                }
                (theirs, ours) = (their_time, our_time);
            }
        })
        .detach();
        Self {
            display,
            window,
            focus: cx.focus_handle(),
            page: None,
            popups: vec![],
            size: Size::default(),
            origin: Point::default(),
            unfinished: String::new(),
            pressed: None,
            delays: vec![],
            painted: 0,
            caret: None,
        }
    }

    /// Takes new pictures from the display and frees the ones they replace.
    fn update_layers(&mut self, scale: f32, window: &mut Window) {
        let mut screen = self.display.screen();
        if self.caret != screen.caret {
            self.caret = screen.caret;
            window.invalidate_character_coordinates();
        }
        let page = screen.windows.iter_mut().find(|w| w.id == self.window);
        if let Some(picture) = page.and_then(|w| w.picture.take()) {
            let old = self.page.replace(layer(picture, (0, 0), scale, false));
            free(old, window);
            self.painted += 1;
            if let Some(pressed) = self.pressed.take() {
                self.delays.push(pressed.elapsed().as_secs_f64() * 1e3);
            }
        }
        let over = screen
            .popups
            .iter()
            .filter(|popup| popup.over == self.window);
        if over.clone().count() != self.popups.len()
            || over.clone().any(|popup| popup.picture.is_some())
        {
            self.popups
                .drain(..)
                .for_each(|old| free(Some(old), window));
            // shortcut: copies every popup whenever one changes, keep them by surface in the product
            self.popups = over
                .filter_map(|popup| {
                    let picture = popup.picture.as_ref()?;
                    let copy = Picture {
                        pixels: picture.pixels.clone(),
                        ..*picture
                    };
                    Some(layer(copy, popup.at, scale, true))
                })
                .collect();
        }
    }

    fn inside(&self, position: Point<Pixels>) -> (f64, f64) {
        let place = position - self.origin;
        (f64::from(place.x.as_f32()), f64::from(place.y.as_f32()))
    }

    fn press(&mut self, position: Point<Pixels>, button: u32) {
        let (x, y) = self.inside(position);
        self.pressed = Some(Instant::now());
        self.display.send(Command::Press {
            window: self.window,
            x,
            y,
            button,
        });
    }
}

fn free(old: Option<Layer>, window: &mut Window) {
    if let Some(old) = old {
        // It only fails for an image that was never painted.
        let _ = window.drop_image(old.image);
    }
}

fn layer(picture: Picture, at: (i32, i32), scale: f32, see_through: bool) -> Layer {
    let (width, height) = (picture.width as u32, picture.height as u32);
    let mut pixels = picture.pixels;
    if see_through {
        // Wayland multiplies colours by their opacity; GPUI expects them plain.
        for pixel in pixels.as_chunks_mut::<4>().0 {
            let opacity = u16::from(pixel[3]).max(1);
            for channel in &mut pixel[..3] {
                *channel = (u16::from(*channel) * 255 / opacity).min(255) as u8;
            }
        }
    }
    let buffer =
        image::RgbaImage::from_raw(width, height, pixels).expect("four bytes for every pixel");
    Layer {
        image: Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])),
        at: (at.0 as f32, at.1 as f32),
        size: (width as f32 / scale, height as f32 / scale),
    }
}

impl Render for Pane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.update_layers(window.scale_factor(), window);
        let layers: Vec<_> = self
            .page
            .iter()
            .chain(&self.popups)
            .map(|layer| (layer.image.clone(), layer.at, layer.size))
            .collect();
        let (this, focus) = (cx.entity(), self.focus.clone());
        let picture = canvas(
            |_, _, _| (),
            move |bounds, (), window, cx| {
                this.update(cx, |pane, _| {
                    pane.origin = bounds.origin;
                    if pane.size != bounds.size {
                        pane.size = bounds.size;
                        let (width, height) = (
                            bounds.size.width.as_f32() as i32,
                            bounds.size.height.as_f32() as i32,
                        );
                        pane.display.send(Command::Resize {
                            window: pane.window,
                            width,
                            height,
                        });
                    }
                });
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    for (image, at, extent) in layers {
                        let place = Bounds::new(
                            bounds.origin + point(px(at.0), px(at.1)),
                            size(px(extent.0), px(extent.1)),
                        );
                        window
                            .paint_image(place, place, Corners::default(), image, 0, false)
                            .expect("the image fits the atlas");
                    }
                });
                window.handle_input(&focus, ElementInputHandler::new(bounds, this), cx);
            },
        );
        div()
            .size_full()
            .track_focus(&self.focus)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|pane, event: &MouseDownEvent, window, cx| {
                    window.focus(&pane.focus, cx);
                    pane.press(event.position, LEFT);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|pane, event: &MouseDownEvent, _, _| pane.press(event.position, RIGHT)),
            )
            .on_mouse_move(cx.listener(|pane, event: &MouseMoveEvent, _, _| {
                let (x, y) = pane.inside(event.position);
                pane.display.send(Command::Move {
                    window: pane.window,
                    x,
                    y,
                });
            }))
            .on_scroll(cx.listener(|pane, event: &ScrollEvent, _, _| {
                // GPUI reports three lines for one notch.
                let notches = -f64::from(event.delta.pixel_delta(px(1.)).y.as_f32()) / 3.0;
                pane.display.send(Command::Scroll { notches });
            }))
            .child(picture.size_full())
    }
}

/// Text from the keyboard or an input method goes to the page's focused field.
impl EntityInputHandler for Pane {
    fn text_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        None
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: 0..0,
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        (!self.unfinished.is_empty()).then(|| 0..self.unfinished.encode_utf16().count())
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.unfinished.clear();
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        self.unfinished.clear();
        self.display.send(Command::Commit(text.to_owned()));
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        text.clone_into(&mut self.unfinished);
        self.display.send(Command::Compose(text.to_owned()));
    }

    /// Where the page draws its caret, so the input method's list opens beside it.
    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        element: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let (x, y, width, height) = self.display.screen().caret?;
        let place = element.origin + point(px(x as f32), px(y as f32));
        Some(Bounds::new(
            place,
            size(px(width as f32), px(height as f32)),
        ))
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

struct Frame {
    pane: Entity<Pane>,
}

impl Render for Frame {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(TitleBar::new().child("浏览器 Browser"))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_start()
                    .child(div().w(px(160.)).p_3().child("native 原生"))
                    .child(div().flex_1().h_full().child(self.pane.clone())),
            )
    }
}

/// Opens one page in a browser window of its own.
async fn open(browser: &Browser, display: &Display, address: String) -> (PageId, WindowId) {
    browser.follow_pages().await.expect("the browser answers");
    let context = browser.new_context().await.expect("a context");
    let page = browser
        .new_page(&context, "about:blank")
        .await
        .expect("a page");
    let window = display
        .until(Duration::from_secs(5), |screen| {
            screen.windows.first().map(|window| window.id)
        })
        .await
        .expect("a window");
    let agent = Agent { browser, context };
    agent
        .call(Tool::Open {
            url: address,
            page: Some(page),
        })
        .await
        .expect("the page opens");
    (page, window)
}

fn main() {
    let name = std::env::args()
        .nth(1)
        .expect("the name of a page of the test site");
    let scale =
        std::env::var("GPUI_X11_SCALE_FACTOR").map_or(1.0, |text| text.parse().expect("a number"));
    let folder = std::env::temp_dir().join(format!("pane-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder for the socket");
    let socket = folder.join("display");
    let display = Display::open(&socket, (1040, 760), scale);
    let runtime = tokio::runtime::Runtime::new().expect("a runtime");
    let browser = runtime
        .block_on(Browser::start(
            Path::new("/opt/chrome-linux64/chrome"),
            &[],
            Drawing::Display(socket),
            1.0,
        ))
        .expect("the browser starts");
    let (_, shown) = runtime.block_on(open(
        &browser,
        &display,
        format!("http://site:8080/p/{name}"),
    ));
    let pid = browser.pid;
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::centered(None, size(px(1200.), px(800.)), cx)),
                app_id: Some("pane".into()),
                ..TitleBar::window_options()
            };
            gpui_kit::open_window(options, cx, move |_, cx| {
                let pane = cx.new(|cx| Pane::new(display, shown, pid, cx));
                cx.new(|_| Frame { pane })
            })
            .detach_and_log_err(cx);
        });
}
