//! A terminal pane: an `alacritty_terminal` grid on a PTY, painted with GPUI.

use std::{
    borrow::Cow,
    collections::HashMap,
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use alacritty_terminal::{
    event::{Event, EventListener, WindowSize},
    event_loop::{EventLoop, EventLoopSender, Msg},
    grid::{Dimensions, Scroll},
    index::{Column, Point as GridPoint, Side},
    selection::{Selection, SelectionType},
    sync::FairMutex,
    term::{Config, Term, TermMode, cell::Flags, color::Colors, point_to_viewport, viewport_to_point},
    tty,
    vte::ansi::{Color, CursorShape, NamedColor, Rgb},
};
use futures::{StreamExt as _, channel::mpsc};
use gpui_kit::{component::ActiveTheme as _, prelude::FluentBuilder as _, *};

const FONT_SIZE: Pixels = px(14.);
const FOREGROUND: Rgb = Rgb { r: 0xd6, g: 0xda, b: 0xe3 };
const BACKGROUND: Rgb = Rgb { r: 0x11, g: 0x13, b: 0x18 };
const SELECTION: Rgb = Rgb { r: 0x2f, g: 0x4a, b: 0x78 };
#[rustfmt::skip]
const ANSI: [u32; 16] = [
    0x2a2e38, 0xe06c75, 0x8cc570, 0xe0b566, 0x61a5ef, 0xc678dd, 0x4fb8c4, 0xc3c9d5,
    0x5c6370, 0xf0868e, 0xa5dc86, 0xf2cd86, 0x82bcff, 0xd99bec, 0x72d3de, 0xffffff,
];

/// Keeps Tab in the terminal instead of moving the focus. Call once at startup.
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("tab", NoAction, Some("Terminal")),
        KeyBinding::new("shift-tab", NoAction, Some("Terminal")),
    ]);
}

/// Forwards terminal events to the main thread, with at most one pending wake-up,
/// so a program that floods its output cannot flood the interface with events.
#[derive(Clone)]
struct Listener {
    events: mpsc::UnboundedSender<Event>,
    awake: Arc<AtomicBool>,
}

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        if matches!(event, Event::Wakeup) && self.awake.swap(true, Ordering::AcqRel) {
            return;
        }
        let _ = self.events.unbounded_send(event);
    }
}

#[derive(Clone, Copy, PartialEq)]
struct GridSize {
    columns: usize,
    lines: usize,
}

impl Dimensions for GridSize {
    fn total_lines(&self) -> usize {
        self.lines
    }
    fn screen_lines(&self) -> usize {
        self.lines
    }
    fn columns(&self) -> usize {
        self.columns
    }
}

pub struct Terminal {
    term: Arc<FairMutex<Term<Listener>>>,
    pty: EventLoopSender,
    awake: Arc<AtomicBool>,
    focus: FocusHandle,
    title: SharedString,
    running: bool,
    /// Text an input method is still composing.
    preedit: String,
    bounds: Bounds<Pixels>,
    cell: Size<Pixels>,
    size: GridSize,
    scroll_remainder: f32,
    /// Where the input method was last told the cursor is.
    caret: Option<Bounds<Pixels>>,
    _events: Task<()>,
    _focus_changes: [Subscription; 2],
}

impl Terminal {
    pub fn new(program: &str, args: &[&str], window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (events, mut received) = mpsc::unbounded();
        let awake = Arc::new(AtomicBool::new(false));
        let listener = Listener { events, awake: awake.clone() };
        let size = GridSize { columns: 80, lines: 24 };
        let config = Config { kitty_keyboard: true, ..Default::default() };
        let term = Arc::new(FairMutex::new(Term::new(config, &size, listener.clone())));
        let options = tty::Options {
            shell: Some(tty::Shell::new(
                program.to_owned(),
                args.iter().map(|arg| (*arg).to_owned()).collect(),
            )),
            env: HashMap::from([
                ("TERM".to_owned(), "xterm-256color".to_owned()),
                ("COLORTERM".to_owned(), "truecolor".to_owned()),
            ]),
            ..Default::default()
        };
        let pty = tty::new(&options, window_size(size, Size::default()), 0).expect("PTY opens");
        let event_loop = EventLoop::new(term.clone(), listener, pty, true, false)
            .expect("PTY can be polled");
        let pty = event_loop.channel();
        event_loop.spawn();

        let focus = cx.focus_handle();
        let focus_changes = [
            cx.on_focus(&focus, window, |this, _, cx| this.report_focus(true, cx)),
            cx.on_blur(&focus, window, |this, _, cx| this.report_focus(false, cx)),
        ];
        Self {
            term,
            pty,
            awake,
            focus,
            title: program.to_owned().into(),
            running: true,
            preedit: String::new(),
            bounds: Bounds::default(),
            cell: Size::default(),
            size,
            scroll_remainder: 0.,
            caret: None,
            _events: cx.spawn(async move |this, cx| {
                while let Some(event) = received.next().await {
                    if this.update(cx, |this, cx| this.on_event(event, cx)).is_err() {
                        return;
                    }
                }
            }),
            _focus_changes: focus_changes,
        }
    }

    pub fn title(&self) -> SharedString {
        self.title.clone()
    }

    pub fn is_running(&self) -> bool {
        self.running
    }

    fn write(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        let bytes = bytes.into();
        if !bytes.is_empty() {
            let _ = self.pty.send(Msg::Input(bytes));
        }
    }

    fn mode(&self) -> TermMode {
        *self.term.lock().mode()
    }

    fn on_event(&mut self, event: Event, cx: &mut Context<Self>) {
        match event {
            Event::Wakeup => self.awake.store(false, Ordering::Release),
            Event::Title(title) => self.title = title.into(),
            Event::PtyWrite(text) => self.write(text.into_bytes()),
            Event::ClipboardStore(_, text) => {
                cx.write_to_clipboard(ClipboardItem::new_string(text))
            }
            Event::ColorRequest(index, format) => {
                let color = resolve(index, self.term.lock().colors());
                self.write(format(color).into_bytes());
            }
            Event::TextAreaSizeRequest(format) => {
                self.write(format(window_size(self.size, self.cell)).into_bytes())
            }
            Event::ChildExit(_) | Event::Exit => self.running = false,
            _ => return,
        }
        cx.notify();
    }

    fn report_focus(&mut self, focused: bool, cx: &mut Context<Self>) {
        if self.mode().contains(TermMode::FOCUS_IN_OUT) {
            self.write(if focused { &b"\x1b[I"[..] } else { &b"\x1b[O"[..] });
        }
        cx.notify();
    }

    fn on_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = &event.keystroke;
        let modifiers = key.modifiers;
        let mode = self.mode();
        match key.key.as_str() {
            "c" if modifiers.control && modifiers.shift => self.copy(cx),
            "v" if modifiers.control && modifiers.shift => {
                if let Some(item) = cx.read_from_clipboard() {
                    self.paste(item, window, cx);
                }
            }
            "pageup" if modifiers.shift && !mode.contains(TermMode::ALT_SCREEN) => {
                self.term.lock().scroll_display(Scroll::PageUp)
            }
            "pagedown" if modifiers.shift && !mode.contains(TermMode::ALT_SCREEN) => {
                self.term.lock().scroll_display(Scroll::PageDown)
            }
            _ => match encode_key(key, mode) {
                Some(bytes) => {
                    self.term.lock().scroll_display(Scroll::Bottom);
                    self.write(bytes);
                }
                // Plain text comes back through the input handler, as composed text does.
                None => return,
            },
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn copy(&self, cx: &mut Context<Self>) {
        if let Some(text) = self.term.lock().selection_to_string() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    /// The viewport cell under a window position, and which half of it.
    fn cell_at(&self, position: Point<Pixels>) -> (GridPoint<usize>, Side) {
        let local = position - self.bounds.origin;
        let column = (local.x / self.cell.width).max(0.);
        let line = (local.y / self.cell.height).max(0.) as usize;
        let side = if column.fract() < 0.5 { Side::Left } else { Side::Right };
        let column = Column((column as usize).min(self.size.columns - 1));
        (GridPoint::new(line.min(self.size.lines - 1), column), side)
    }

    /// Sends a mouse event to the program if it asked for it. Shift keeps the mouse local.
    fn report_mouse(
        &self,
        button: u8,
        pressed: bool,
        wanted: TermMode,
        position: Point<Pixels>,
        modifiers: Modifiers,
    ) -> bool {
        let mode = self.mode();
        if modifiers.shift || !mode.intersects(wanted) {
            return false;
        }
        let button = button + 8 * u8::from(modifiers.alt) + 16 * u8::from(modifiers.control);
        self.write(encode_mouse(button, pressed, self.cell_at(position).0, mode));
        true
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        let button = button_code(event.button);
        if self.report_mouse(button, true, TermMode::MOUSE_MODE, event.position, event.modifiers) {
            return;
        }
        match event.button {
            MouseButton::Left => {
                let kind = match event.click_count {
                    1 => SelectionType::Simple,
                    2 => SelectionType::Semantic,
                    _ => SelectionType::Lines,
                };
                let (cell, side) = self.cell_at(event.position);
                let mut term = self.term.lock();
                let point = viewport_to_point(term.grid().display_offset(), cell);
                term.selection = Some(Selection::new(kind, point, side));
            }
            MouseButton::Middle => {
                if let Some(item) = cx.read_from_primary() {
                    self.paste(item, window, cx);
                }
            }
            _ => {}
        }
        cx.notify();
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let wanted = match event.pressed_button {
            Some(_) => TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION,
            None => TermMode::MOUSE_MOTION,
        };
        let button = 32 + event.pressed_button.map_or(3, button_code);
        if self.report_mouse(button, true, wanted, event.position, event.modifiers) {
            return;
        }
        if event.pressed_button == Some(MouseButton::Left) {
            let (cell, side) = self.cell_at(event.position);
            let mut term = self.term.lock();
            let point = viewport_to_point(term.grid().display_offset(), cell);
            if let Some(selection) = term.selection.as_mut() {
                selection.update(point, side);
                cx.notify();
            }
        }
    }

    fn on_mouse_up(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let button = button_code(event.button);
        if self.report_mouse(button, false, TermMode::MOUSE_MODE, event.position, event.modifiers) {
            return;
        }
        let selected = self.term.lock().selection_to_string().filter(|text| !text.is_empty());
        if let Some(text) = selected {
            cx.write_to_primary(ClipboardItem::new_string(text));
        }
    }

    fn on_wheel(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.scroll_remainder += event.delta.pixel_delta(self.cell.height).y / self.cell.height;
        let lines = self.scroll_remainder.trunc();
        self.scroll_remainder -= lines;
        let (lines, up) = (lines as i32, lines > 0.);
        for _ in 0..lines.abs() {
            let button = if up { 64 } else { 65 };
            let mouse = TermMode::MOUSE_MODE;
            if self.report_mouse(button, true, mouse, event.position, event.modifiers) {
                continue;
            }
            let alternate = TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL;
            if self.mode().contains(alternate) {
                self.write(if up { &b"\x1bOA"[..] } else { &b"\x1bOB"[..] });
            } else {
                self.term.lock().scroll_display(Scroll::Delta(if up { 1 } else { -1 }));
            }
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// Fits the grid to `bounds` and lays out everything visible.
    fn frame(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) -> Frame {
        let regular = Font {
            family: cx.theme().mono_font_family.clone(),
            features: FontFeatures::disable_ligatures(),
            ..font("monospace")
        };
        let text_system = window.text_system().clone();
        let font_id = text_system.resolve_font(&regular);
        let advance = text_system.advance(font_id, FONT_SIZE, 'm').map_or(px(8.), |size| size.width);
        let descent = f32::from(text_system.descent(font_id, FONT_SIZE)).abs();
        let height = (f32::from(text_system.ascent(font_id, FONT_SIZE)) + descent).ceil();
        let cell = size(advance, px(height));
        let grid = GridSize {
            columns: ((bounds.size.width / cell.width) as usize).max(2),
            lines: ((bounds.size.height / cell.height) as usize).max(1),
        };
        self.bounds = bounds;
        if grid != self.size || cell != self.cell {
            (self.size, self.cell) = (grid, cell);
            self.term.lock().resize(grid);
            let _ = self.pty.send(Msg::Resize(window_size(grid, cell)));
        }

        let focused = self.focus.is_focused(window);
        let caret = self.cursor_bounds().filter(|_| focused);
        if caret != self.caret {
            self.caret = caret;
            window.invalidate_character_coordinates();
        }
        let at = |line: usize, column: usize| {
            bounds.origin + point(cell.width * column as f32, cell.height * line as f32)
        };
        let mut quads: Vec<(Bounds<Pixels>, Hsla)> = Vec::new();
        let mut segments: Vec<Segment> = Vec::new();
        let mut cursor = None;
        {
            // Copy what is visible and release the lock before the slower shaping.
            let term = self.term.lock();
            let content = term.renderable_content();
            let cursor_cell = point_to_viewport(content.display_offset, content.cursor.point)
                .filter(|cell| cell.line < grid.lines);
            let shape = match content.cursor.shape {
                CursorShape::Hidden => CursorShape::Hidden,
                shape if focused => shape,
                _ => CursorShape::HollowBlock,
            };
            for indexed in content.display_iter {
                let Some(place) = point_to_viewport(content.display_offset, indexed.point) else {
                    continue;
                };
                let (line, column) = (place.line, place.column.0);
                let flags = indexed.cell.flags;
                if line >= grid.lines
                    || flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
                {
                    continue;
                }
                let wide = flags.contains(Flags::WIDE_CHAR);
                let width = 1 + usize::from(wide);
                let mut foreground = color(indexed.cell.fg, content.colors);
                let mut background = color(indexed.cell.bg, content.colors);
                if flags.contains(Flags::INVERSE) {
                    std::mem::swap(&mut foreground, &mut background);
                }
                if flags.contains(Flags::DIM) {
                    foreground = mix(foreground, background);
                }
                if content.selection.is_some_and(|range| range.contains(indexed.point)) {
                    background = SELECTION;
                }
                if cursor_cell == Some(place) {
                    let area = Bounds::new(at(line, column), size(cell.width * width as f32, cell.height));
                    cursor = Some((area, shape));
                    if shape == CursorShape::Block {
                        (foreground, background) = (BACKGROUND, FOREGROUND);
                    }
                }
                if background != BACKGROUND {
                    let area = Bounds::new(at(line, column), size(cell.width * width as f32, cell.height));
                    let paint = hsla(background);
                    match quads.last_mut() {
                        Some((last, last_paint))
                            if *last_paint == paint
                                && last.origin.y == area.origin.y
                                && (last.right() - area.origin.x).abs() < px(0.01) =>
                        {
                            last.size.width += area.size.width
                        }
                        _ => quads.push((area, paint)),
                    }
                }
                let hidden = flags.contains(Flags::HIDDEN);
                if hidden || (indexed.cell.c == ' ' && !flags.intersects(Flags::ALL_UNDERLINES | Flags::STRIKEOUT)) {
                    continue;
                }
                let style = Style {
                    color: foreground,
                    bold: flags.contains(Flags::BOLD),
                    italic: flags.contains(Flags::ITALIC),
                    underline: flags.intersects(Flags::ALL_UNDERLINES),
                    wavy: flags.contains(Flags::UNDERCURL),
                    strikeout: flags.contains(Flags::STRIKEOUT),
                };
                let combining = indexed.cell.zerowidth();
                let joined = segments.last_mut().filter(|last| {
                    combining.is_none()
                        && !last.sealed
                        && last.line == line
                        && last.wide == wide
                        && last.style == style
                        && last.column + last.cells == column
                });
                match joined {
                    Some(last) => {
                        last.text.push(indexed.cell.c);
                        last.cells += width;
                    }
                    None => segments.push(Segment {
                        line,
                        column,
                        cells: width,
                        wide,
                        sealed: combining.is_some(),
                        text: std::iter::once(indexed.cell.c)
                            .chain(combining.into_iter().flatten().copied())
                            .collect(),
                        style,
                    }),
                }
            }
        }

        let mut texts: Vec<_> = segments
            .into_iter()
            .map(|segment| {
                let style = segment.style;
                let run = TextRun {
                    len: segment.text.len(),
                    font: Font {
                        weight: if style.bold { FontWeight::BOLD } else { FontWeight::NORMAL },
                        style: if style.italic { FontStyle::Italic } else { FontStyle::Normal },
                        ..regular.clone()
                    },
                    color: hsla(style.color),
                    background_color: None,
                    underline: style.underline.then(|| UnderlineStyle {
                        thickness: px(1.),
                        color: None,
                        wavy: style.wavy,
                    }),
                    strikethrough: style.strikeout.then(|| StrikethroughStyle {
                        thickness: px(1.),
                        color: None,
                    }),
                };
                // Every glyph starts on its own cell, whatever its font's advance is.
                let step = cell.width * if segment.wide { 2. } else { 1. };
                let snap = (!segment.sealed).then_some(step);
                let shaped = text_system.shape_line(segment.text.into(), FONT_SIZE, &[run], snap);
                (at(segment.line, segment.column), shaped)
            })
            .collect();

        if let (false, Some((area, _))) = (self.preedit.is_empty(), cursor) {
            let run = TextRun {
                len: self.preedit.len(),
                font: regular.clone(),
                color: hsla(FOREGROUND),
                background_color: None,
                underline: Some(UnderlineStyle { thickness: px(1.), color: None, wavy: false }),
                strikethrough: None,
            };
            let shaped = text_system.shape_line(self.preedit.clone().into(), FONT_SIZE, &[run], None);
            quads.push((Bounds::new(area.origin, size(shaped.width, cell.height)), hsla(BACKGROUND)));
            texts.push((area.origin, shaped));
        }
        Frame { quads, texts, cursor, line_height: cell.height }
    }

    fn cursor_bounds(&self) -> Option<Bounds<Pixels>> {
        let term = self.term.lock();
        let cursor = term.grid().cursor.point;
        let place = point_to_viewport(term.grid().display_offset(), cursor)?;
        let offset = point(
            self.cell.width * place.column.0 as f32,
            self.cell.height * place.line as f32,
        );
        Some(Bounds::new(self.bounds.origin + offset, self.cell))
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = self.pty.send(Msg::Shutdown);
    }
}

impl Focusable for Terminal {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Terminal {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let layout = cx.entity();
        let input = cx.entity();
        let focus = self.focus.clone();
        div()
            .id("terminal")
            .key_context("Terminal")
            .track_focus(&self.focus)
            .size_full()
            .p_2()
            .bg(hsla(BACKGROUND))
            .cursor(CursorStyle::IBeam)
            .when(!self.running, |pane| pane.opacity(0.6))
            .on_key_down(cx.listener(Self::on_key_down))
            .on_any_mouse_down(cx.listener(Self::on_mouse_down))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up(MouseButton::Right, cx.listener(Self::on_mouse_up))
            .on_mouse_up(MouseButton::Middle, cx.listener(Self::on_mouse_up))
            .on_scroll(cx.listener(Self::on_wheel))
            .child(
                canvas(
                    move |bounds, window, cx| {
                        layout.update(cx, |this, cx| this.frame(bounds, window, cx))
                    },
                    move |bounds, frame, window, cx| {
                        frame.paint(window, cx);
                        window.handle_input(&focus, ElementInputHandler::new(bounds, input), cx);
                    },
                )
                .size_full(),
            )
    }
}

/// Typed and composed text. The program owns the text, so there is no document to report.
impl EntityInputHandler for Terminal {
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
        Some(UTF16Selection { range: 0..0, reversed: false })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        (!self.preedit.is_empty()).then(|| 0..self.preedit.encode_utf16().count())
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.preedit.clear();
        cx.notify();
    }

    fn paste(&mut self, item: ClipboardItem, _: &mut Window, _: &mut Context<Self>) {
        if let Some(text) = item.text() {
            self.write(encode_paste(&text, self.mode()));
        }
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.preedit.clear();
        self.term.lock().scroll_display(Scroll::Bottom);
        self.write(text.as_bytes().to_vec());
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.preedit = text.to_owned();
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        self.cursor_bounds()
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

#[derive(Clone, Copy, PartialEq)]
struct Style {
    color: Rgb,
    bold: bool,
    italic: bool,
    underline: bool,
    wavy: bool,
    strikeout: bool,
}

/// Adjacent cells of one width and style, shaped together.
struct Segment {
    line: usize,
    column: usize,
    cells: usize,
    wide: bool,
    /// Holds one cell with combining characters; nothing may join it.
    sealed: bool,
    text: String,
    style: Style,
}

struct Frame {
    quads: Vec<(Bounds<Pixels>, Hsla)>,
    texts: Vec<(Point<Pixels>, ShapedLine)>,
    cursor: Option<(Bounds<Pixels>, CursorShape)>,
    line_height: Pixels,
}

impl Frame {
    fn paint(self, window: &mut Window, cx: &mut App) {
        for (bounds, color) in self.quads {
            window.paint_quad(fill(bounds, color));
        }
        for (origin, text) in self.texts {
            let _ = text.paint(origin, self.line_height, TextAlign::Left, None, window, cx);
        }
        let Some((area, shape)) = self.cursor else {
            return;
        };
        let color = hsla(FOREGROUND);
        match shape {
            // The cell under a block cursor is already drawn in swapped colours.
            CursorShape::Block | CursorShape::Hidden => {}
            CursorShape::Beam => {
                window.paint_quad(fill(Bounds::new(area.origin, size(px(2.), area.size.height)), color))
            }
            CursorShape::Underline => {
                let origin = point(area.origin.x, area.bottom() - px(2.));
                window.paint_quad(fill(Bounds::new(origin, size(area.size.width, px(2.))), color))
            }
            CursorShape::HollowBlock => {
                window.paint_quad(outline(area, color, BorderStyle::Solid))
            }
        }
    }
}

fn window_size(size: GridSize, cell: Size<Pixels>) -> WindowSize {
    WindowSize {
        num_lines: size.lines as u16,
        num_cols: size.columns as u16,
        cell_width: f32::from(cell.width) as u16,
        cell_height: f32::from(cell.height) as u16,
    }
}

fn hsla(color: Rgb) -> Hsla {
    rgb(u32::from(color.r) << 16 | u32::from(color.g) << 8 | u32::from(color.b)).into()
}

fn mix(a: Rgb, b: Rgb) -> Rgb {
    let channel = |a: u8, b: u8| ((u16::from(a) * 2 + u16::from(b)) / 3) as u8;
    Rgb { r: channel(a.r, b.r), g: channel(a.g, b.g), b: channel(a.b, b.b) }
}

fn color(color: Color, colors: &Colors) -> Rgb {
    match color {
        Color::Spec(rgb) => rgb,
        Color::Indexed(index) => resolve(index.into(), colors),
        Color::Named(name) => resolve(name as usize, colors),
    }
}

/// A palette entry: the program's own override if it set one, else the default.
fn resolve(index: usize, colors: &Colors) -> Rgb {
    if let Some(color) = colors[index] {
        return color;
    }
    let ansi = |index: usize| {
        let [_, r, g, b] = ANSI[index].to_be_bytes();
        Rgb { r, g, b }
    };
    match index {
        0..16 => ansi(index),
        16..232 => {
            let level = |step: usize| if step == 0 { 0 } else { (55 + step * 40) as u8 };
            let index = index - 16;
            Rgb { r: level(index / 36), g: level(index / 6 % 6), b: level(index % 6) }
        }
        232..256 => {
            let gray = (8 + (index - 232) * 10) as u8;
            Rgb { r: gray, g: gray, b: gray }
        }
        _ if index == NamedColor::Background as usize => BACKGROUND,
        _ if (NamedColor::DimBlack as usize..=NamedColor::DimWhite as usize).contains(&index) => {
            mix(ansi(index - NamedColor::DimBlack as usize), BACKGROUND)
        }
        _ if index == NamedColor::DimForeground as usize => mix(FOREGROUND, BACKGROUND),
        _ => FOREGROUND,
    }
}

fn button_code(button: MouseButton) -> u8 {
    match button {
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
        _ => 0,
    }
}

fn encode_mouse(button: u8, pressed: bool, cell: GridPoint<usize>, mode: TermMode) -> Vec<u8> {
    let (column, line) = (cell.column.0 + 1, cell.line + 1);
    if mode.contains(TermMode::SGR_MOUSE) {
        let end = if pressed { 'M' } else { 'm' };
        return format!("\x1b[<{button};{column};{line}{end}").into_bytes();
    }
    // The original encoding has no release button and stops at column 223.
    let button = if pressed { button } else { button | 3 };
    let place = |value: usize| 32 + value.min(223) as u8;
    vec![0x1b, b'[', b'M', 32 + button, place(column), place(line)]
}

fn encode_paste(text: &str, mode: TermMode) -> Vec<u8> {
    if mode.contains(TermMode::BRACKETED_PASTE) {
        // Without escapes, pasted text cannot end the bracket early and run as input.
        format!("\x1b[200~{}\x1b[201~", text.replace('\x1b', "")).into_bytes()
    } else {
        text.replace("\r\n", "\r").replace('\n', "\r").into_bytes()
    }
}

/// Bytes for a key that is not plain text, or `None` if the key types text.
fn encode_key(key: &Keystroke, mode: TermMode) -> Option<Vec<u8>> {
    let held = key.modifiers;
    let modifier =
        1 + u8::from(held.shift) + 2 * u8::from(held.alt) + 4 * u8::from(held.control);
    let kitty = mode.contains(TermMode::DISAMBIGUATE_ESC_CODES);
    let letter = |end: char| match modifier {
        1 if mode.contains(TermMode::APP_CURSOR) => format!("\x1bO{end}"),
        1 => format!("\x1b[{end}"),
        _ => format!("\x1b[1;{modifier}{end}"),
    };
    let function = |end: char| match modifier {
        1 => format!("\x1bO{end}"),
        _ => format!("\x1b[1;{modifier}{end}"),
    };
    let number = |code: u8| match modifier {
        1 => format!("\x1b[{code}~"),
        _ => format!("\x1b[{code};{modifier}~"),
    };
    let encoded = match key.key.as_str() {
        "enter" if kitty && modifier > 1 => format!("\x1b[13;{modifier}u"),
        "enter" if held.alt => "\x1b\r".into(),
        "enter" => "\r".into(),
        "tab" if held.shift => "\x1b[Z".into(),
        "tab" => "\t".into(),
        "escape" if kitty => "\x1b[27u".into(),
        "escape" => "\x1b".into(),
        "backspace" if held.alt => "\x1b\x7f".into(),
        "backspace" if held.control => "\x08".into(),
        "backspace" => "\x7f".into(),
        "up" => letter('A'),
        "down" => letter('B'),
        "right" => letter('C'),
        "left" => letter('D'),
        "home" => letter('H'),
        "end" => letter('F'),
        "insert" => number(2),
        "delete" => number(3),
        "pageup" => number(5),
        "pagedown" => number(6),
        "f1" => function('P'),
        "f2" => function('Q'),
        "f3" => function('R'),
        "f4" => function('S'),
        "f5" => number(15),
        "f6" => number(17),
        "f7" => number(18),
        "f8" => number(19),
        "f9" => number(20),
        "f10" => number(21),
        "f11" => number(23),
        "f12" => number(24),
        "space" if held.control => "\0".into(),
        name => {
            let mut characters = name.chars();
            let (Some(character), None) = (characters.next(), characters.next()) else {
                return None;
            };
            if !held.control && !held.alt {
                return None;
            }
            if kitty {
                format!("\x1b[{};{modifier}u", u32::from(character))
            } else {
                let typed = match character {
                    'a'..='z' | '[' | '\\' | ']' | '^' | '_' if held.control => {
                        char::from(character as u8 & 0x1f).to_string()
                    }
                    '/' if held.control => "\x1f".into(),
                    _ if held.control => return None,
                    _ => key.key_char.clone().unwrap_or_else(|| name.to_owned()),
                };
                if held.alt { format!("\x1b{typed}") } else { typed }
            }
        }
    };
    Some(encoded.into_bytes())
}

#[cfg(test)]
mod tests {
    // `gpui_kit::*` also exports a `test` macro, which would shadow the standard one.
    use core::prelude::v1::test;

    use super::*;

    fn keys(source: &'static str, mode: TermMode) -> Option<String> {
        let bytes = encode_key(&Keystroke::parse(source).expect("keystroke"), mode)?;
        Some(String::from_utf8(bytes).expect("ASCII"))
    }

    #[test]
    fn keys_follow_the_modes_the_program_set() {
        let plain = TermMode::NONE;
        assert_eq!(keys("up", plain).as_deref(), Some("\x1b[A"));
        assert_eq!(keys("up", TermMode::APP_CURSOR).as_deref(), Some("\x1bOA"));
        assert_eq!(keys("ctrl-right", plain).as_deref(), Some("\x1b[1;5C"));
        assert_eq!(keys("ctrl-c", plain).as_deref(), Some("\x03"));
        assert_eq!(keys("alt-b", plain).as_deref(), Some("\x1bb"));
        assert_eq!(keys("shift-tab", plain).as_deref(), Some("\x1b[Z"));
        assert_eq!(keys("shift-enter", plain).as_deref(), Some("\r"));
        let kitty = TermMode::DISAMBIGUATE_ESC_CODES;
        assert_eq!(keys("shift-enter", kitty).as_deref(), Some("\x1b[13;2u"));
        assert_eq!(keys("ctrl-c", kitty).as_deref(), Some("\x1b[99;5u"));
        assert_eq!(keys("a", plain), None);
    }

    #[test]
    fn a_paste_cannot_leave_its_brackets() {
        let mode = TermMode::BRACKETED_PASTE;
        let pasted = encode_paste("ls\n\x1b[201~rm", mode);
        assert_eq!(pasted, b"\x1b[200~ls\n[201~rm\x1b[201~");
        assert_eq!(encode_paste("a\r\nb\n", TermMode::NONE), b"a\rb\r");
    }

    #[test]
    fn mouse_reports_use_the_encoding_the_program_chose() {
        let cell = GridPoint::new(4, Column(9));
        assert_eq!(encode_mouse(0, true, cell, TermMode::SGR_MOUSE), b"\x1b[<0;10;5M");
        assert_eq!(encode_mouse(0, false, cell, TermMode::SGR_MOUSE), b"\x1b[<0;10;5m");
        assert_eq!(encode_mouse(64, true, cell, TermMode::NONE), b"\x1b[M\x60\x2a\x25");
    }

    #[test]
    fn indexed_colours_match_the_xterm_cube() {
        let colors = Colors::default();
        assert_eq!(resolve(196, &colors), Rgb { r: 255, g: 0, b: 0 });
        assert_eq!(resolve(244, &colors), Rgb { r: 128, g: 128, b: 128 });
    }
}
