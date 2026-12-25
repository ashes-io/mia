//! What a terminal looks like once it is rendered.

use std::sync::Arc;

use gpui_kit::{AppContext as _, HeadlessAppContext, component::ThemeMode, platform, px, size};
use mia_terminal::{Command, Palette, Size as TerminalSize, Terminal};
use mia_ui::{ActiveLanguage as _, Assets, TerminalPane, TerminalTheme};

const CELL: (u32, u32) = (7, 18);
/// Where the first cell is.
const ORIGIN: (u32, u32) = (10, 8);

#[test]
fn every_letter_has_the_same_place_in_its_cell() {
    let command = Command::new("printf").args(["aaaaaaaaaaaaaaaa"]);
    let terminal = Terminal::spawn(&command, TerminalSize::default(), Palette::light())
        .expect("printf starts");
    terminal.wait();

    let mut cx = HeadlessAppContext::with_platform(
        platform::current_platform(true).text_system(),
        Arc::new(Assets),
        platform::current_headless_renderer,
    );
    cx.update(mia_ui::init);
    let window = cx
        .open_window(size(px(400.), px(100.)), |window, cx| {
            let theme = TerminalTheme::of(ThemeMode::Light, cx.language());
            cx.new(|cx| TerminalPane::new(Arc::new(terminal), theme, window, cx))
        })
        .expect("a window opens");
    cx.run_until_parked();
    let picture = cx
        .capture_screenshot(window.into())
        .expect("it is rendered");

    let scale = picture.width() / 400;
    let cell = |column: u32| {
        let (width, height) = (CELL.0 * scale, CELL.1 * scale);
        let (left, top) = (ORIGIN.0 * scale + column * width, ORIGIN.1 * scale);
        let pixels = (0..height).flat_map(|y| (0..width).map(move |x| (left + x, top + y)));
        pixels
            .map(|(x, y)| *picture.get_pixel(x, y))
            .collect::<Vec<_>>()
    };
    let first = cell(1);
    assert!(
        first.iter().any(|pixel| *pixel != first[0]),
        "nothing is drawn"
    );
    for column in 2..15 {
        assert!(
            cell(column) == first,
            "the letter in column {column} is off"
        );
    }
}
