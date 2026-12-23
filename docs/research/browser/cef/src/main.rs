//! Off-screen CEF on the same test pages: rate, processor use, input delay, popups and composition.

use std::{
    cell::RefCell,
    collections::HashSet,
    process::ExitCode,
    time::{Duration, Instant},
};

use browser_spike::{
    frames::Picture,
    usage::{cpu_seconds, percentile},
};
use cef::{args::Args, rc::Rc as _, *};

const SIZE: (i32, i32) = (1280, 800);
const WATCH: Duration = Duration::from_secs(5);
const PRESSES: u32 = 60;

#[derive(Default)]
struct Seen {
    paints: u32,
    popups: Vec<(i32, i32)>,
    numbers: HashSet<u32>,
    latest: u32,
    size: (i32, i32),
    copying: Vec<f64>,
    carets: Vec<(i32, i32, i32, i32)>,
    pixels: Vec<u8>,
}

thread_local! {
    static SEEN: RefCell<Seen> = RefCell::default();
}

fn scale() -> f32 {
    std::env::var("SCALE")
        .ok()
        .and_then(|scale| scale.parse().ok())
        .unwrap_or(1.0)
}

wrap_app! {
    struct Program;

    impl App {
        fn on_before_command_line_processing(&self, _process_type: Option<&CefString>, command_line: Option<&mut CommandLine>) {
            let Some(line) = command_line else { return };
            for switch in std::env::var("CEF_FLAGS").unwrap_or_default().split_whitespace() {
                match switch.trim_start_matches("--").split_once('=') {
                    Some((name, value)) => line.append_switch_with_value(Some(&name.into()), Some(&value.into())),
                    None => line.append_switch(Some(&switch.trim_start_matches("--").into())),
                }
            }
        }
    }
}

wrap_render_handler! {
    struct Screen;

    impl RenderHandler {
        fn view_rect(&self, _browser: Option<&mut Browser>, rect: Option<&mut Rect>) {
            if let Some(rect) = rect {
                (rect.width, rect.height) = SIZE;
            }
        }

        fn screen_info(&self, _browser: Option<&mut Browser>, info: Option<&mut ScreenInfo>) -> i32 {
            let Some(info) = info else { return 0 };
            info.device_scale_factor = scale();
            1
        }

        fn on_paint(&self, _browser: Option<&mut Browser>, kind: PaintElementType, _dirty: Option<&[Rect]>, buffer: *const u8, width: i32, height: i32) {
            // SAFETY: CEF passes width * height BGRA pixels that stay valid during this call.
            let pixels = unsafe { std::slice::from_raw_parts(buffer, (width * height * 4) as usize) };
            SEEN.with_borrow_mut(|seen| {
                if kind != PaintElementType::VIEW {
                    seen.popups.push((width, height));
                    return;
                }
                let begun = Instant::now();
                seen.pixels.clear();
                seen.pixels.extend_from_slice(pixels);
                seen.copying.push(begun.elapsed().as_secs_f64() * 1e3);
                let picture = Picture { width: width as usize, height: height as usize, bytes_per_pixel: 4, pixels: std::mem::take(&mut seen.pixels) };
                seen.latest = picture.number(f64::from(scale()));
                seen.numbers.insert(seen.latest);
                seen.pixels = picture.pixels;
                seen.paints += 1;
                seen.size = (width, height);
            });
        }

        fn on_ime_composition_range_changed(&self, _browser: Option<&mut Browser>, _selected: Option<&Range>, bounds: Option<&[Rect]>) {
            if let Some(last) = bounds.and_then(<[Rect]>::last) {
                SEEN.with_borrow_mut(|seen| seen.carets.push((last.x, last.y, last.width, last.height)));
            }
        }
    }
}

wrap_display_handler! {
    struct Titles;

    impl DisplayHandler {
        fn on_title_change(&self, _browser: Option<&mut Browser>, title: Option<&CefString>) {
            if let Some(title) = title.map(ToString::to_string).filter(|title| title.starts_with('{')) {
                println!("codecs {title}");
            }
        }
    }
}

wrap_client! {
    struct Page {
        screen: RenderHandler,
    }

    impl Client {
        fn display_handler(&self) -> Option<DisplayHandler> {
            Some(Titles::new())
        }

        fn render_handler(&self) -> Option<RenderHandler> {
            Some(self.screen.clone())
        }
    }
}

/// Runs the browser's own work until `done`, or for at most `within`.
fn pump(within: Duration, mut done: impl FnMut() -> bool) -> bool {
    let begun = Instant::now();
    while begun.elapsed() < within {
        do_message_loop_work();
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_micros(500));
    }
    false
}

fn visit(url: &str) -> (Browser, BrowserHost) {
    let window = WindowInfo {
        windowless_rendering_enabled: 1,
        ..Default::default()
    };
    let rate = std::env::var("RATE")
        .ok()
        .and_then(|rate| rate.parse().ok())
        .unwrap_or(60);
    let settings = BrowserSettings {
        windowless_frame_rate: rate,
        ..Default::default()
    };
    let mut context =
        request_context_create_context(Some(&RequestContextSettings::default()), None);
    let mut client = Page::new(Screen::new());
    let browser = browser_host_create_browser_sync(
        Some(&window),
        Some(&mut client),
        Some(&url.into()),
        Some(&settings),
        None,
        context.as_mut(),
    )
    .expect("a browser");
    let host = browser.host().expect("a host");
    host.set_focus(1);
    pump(Duration::from_millis(1500), || false);
    (browser, host)
}

fn press(host: &BrowserHost, x: i32, y: i32) {
    let at = MouseEvent { x, y, modifiers: 0 };
    host.send_mouse_move_event(Some(&at), 0);
    host.send_mouse_click_event(Some(&at), MouseButtonType::LEFT, 0, 1);
    host.send_mouse_click_event(Some(&at), MouseButtonType::LEFT, 1, 1);
}

fn main() -> ExitCode {
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    let args = Args::new();
    let mut program = Program::new();
    let code = execute_process(
        Some(args.as_main_args()),
        Some(&mut program),
        std::ptr::null_mut(),
    );
    if code >= 0 {
        return ExitCode::from(code as u8);
    }
    let settings = Settings {
        windowless_rendering_enabled: 1,
        no_sandbox: i32::from(std::env::var("NO_SANDBOX").is_ok()),
        root_cache_path: std::env::temp_dir()
            .join("cef-spike")
            .to_str()
            .unwrap_or_default()
            .into(),
        ..Default::default()
    };
    let begun = Instant::now();
    assert_eq!(
        initialize(
            Some(args.as_main_args()),
            Some(&settings),
            Some(&mut program),
            std::ptr::null_mut()
        ),
        1,
        "CEF starts"
    );
    let ready = begun.elapsed();
    let site = std::env::var("SITE").unwrap_or_else(|_| "http://site:8080".into());

    for content in ["motion", "rich"] {
        let (moving, _) = visit(&format!("{site}/p/{content}"));
        SEEN.with_borrow_mut(|seen| *seen = Seen::default());
        let (tree, own, begun) = (
            cpu_seconds(std::process::id()),
            cpu_seconds(0),
            Instant::now(),
        );
        pump(WATCH, || false);
        let seconds = begun.elapsed().as_secs_f64();
        let (tree, own) = (cpu_seconds(std::process::id()) - tree, cpu_seconds(0) - own);
        let (shown, paints, size, mut copying) = SEEN.with_borrow_mut(|seen| {
            (
                seen.numbers.len(),
                seen.paints,
                seen.size,
                std::mem::take(&mut seen.copying),
            )
        });
        if let Ok(folder) = std::env::var("SAVE") {
            SEEN.with_borrow(|seen| {
                save(
                    &format!("{folder}/cef-{content}-{}x.png", scale()),
                    &seen.pixels,
                    seen.size,
                )
            });
        }
        moving.host().expect("a host").close_browser(1);
        println!(
            "cef\t{content}\t{}\t{}x{}\tpaints {:.0}/s\tshown {:.0}/s\tcopy {:.2} ms\tchild cores {:.2}\town cores {:.2}",
            scale(),
            size.0,
            size.1,
            f64::from(paints) / seconds,
            shown as f64 / seconds,
            percentile(&mut copying, 0.5),
            (tree - own) / seconds,
            own / seconds,
        );
    }

    let (_react, host) = visit(&format!("{site}/p/react"));
    SEEN.with_borrow_mut(|seen| seen.latest = 0);
    let mut delays = Vec::new();
    for count in 1..=PRESSES {
        let begun = Instant::now();
        press(&host, 600, 500);
        let changed = pump(Duration::from_secs(2), || {
            SEEN.with_borrow(|seen| seen.latest >= count)
        });
        delays.push(if changed {
            begun.elapsed().as_secs_f64() * 1e3
        } else {
            f64::NAN
        });
        pump(
            Duration::from_millis(40 + u64::from(count * 7 % 23)),
            || false,
        );
    }
    host.close_browser(1);
    println!(
        "cef\t{}\tstart {ready:?}\tdelay p50 {:.0} ms\tp95 {:.0} ms",
        scale(),
        percentile(&mut delays, 0.5),
        percentile(&mut delays, 0.95)
    );

    let (_form, host) = visit(&format!("{site}/p/form"));
    SEEN.with_borrow_mut(|seen| *seen = Seen::default());
    press(&host, 120, 206);
    pump(Duration::from_millis(1500), || false);
    SEEN.with_borrow(|seen| println!("select popup painted: {:?}", seen.popups));
    host.close_browser(1);

    let (_media, host) = visit(&format!("{site}/p/media"));
    host.close_browser(1);

    let (_chinese, host) = visit(&format!("{site}/p/chinese"));
    press(&host, 200, 130);
    pump(Duration::from_millis(300), || false);
    for unfinished in ["n", "ni h", "ni hao"] {
        let end = unfinished.len() as u32;
        let whole = Range { from: 0, to: end };
        let line = CompositionUnderline {
            range: whole.clone(),
            ..Default::default()
        };
        host.ime_set_composition(
            Some(&unfinished.into()),
            Some(&[line]),
            Some(&Range {
                from: u32::MAX,
                to: u32::MAX,
            }),
            Some(&Range { from: end, to: end }),
        );
        pump(Duration::from_millis(150), || false);
    }
    host.ime_commit_text(
        Some(&"你好".into()),
        Some(&Range {
            from: u32::MAX,
            to: u32::MAX,
        }),
        0,
    );
    pump(Duration::from_millis(300), || false);
    SEEN.with_borrow(|seen| {
        println!("composition boxes: {:?}", seen.carets);
        if let Ok(folder) = std::env::var("SAVE") {
            save(
                &format!("{folder}/cef-chinese-{}x.png", scale()),
                &seen.pixels,
                seen.size,
            );
        }
    });
    host.close_browser(1);
    pump(Duration::from_millis(500), || false);
    drop(host);
    shutdown();
    ExitCode::SUCCESS
}

fn save(path: &str, bgra: &[u8], size: (i32, i32)) {
    let mut rgba = bgra.to_vec();
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let file = std::fs::File::create(path).expect("a writable folder");
    let mut encoder = png::Encoder::new(file, size.0 as u32, size.1 as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder
        .write_header()
        .and_then(|mut writer| writer.write_image_data(&rgba))
        .expect("writes");
}
