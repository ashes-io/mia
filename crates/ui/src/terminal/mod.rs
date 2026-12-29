//! Terminals on screen: a pane that shows a program and passes on what the user does.

mod boxes;
mod find;
mod layout;
#[cfg(test)]
mod tests;
mod theme;

use std::{ops::Range, sync::Arc, time::Duration};

use gpui_kit::*;
use mia_terminal::{
    Event, Half, Key, KeyAction, KeyPress, Link, MouseAction, Position, Scroll, SelectionKind,
    Size as TerminalSize, Terminal,
};

use find::Finding;
use layout::{Frame, Geometry, Overlay, WideCharacters};
pub use theme::TerminalTheme;

use crate::ActiveLanguage as _;

actions!(
    terminal,
    [
        CopySelection,
        PasteClipboard,
        FindText,
        ScrollPageUp,
        ScrollPageDown,
        ScrollToTop,
        ScrollToBottom,
    ]
);

pub(crate) const CONTEXT: &str = "Terminal";

/// What the user typed or pasted while waiting for the terminal to arrive.
pub(crate) enum PendingInput {
    KeyDown(KeyDownEvent),
    KeyUp(KeyUpEvent),
    Text(String),
    Paste(Option<ClipboardItem>),
}

/// Binds the few keys that a terminal keeps for itself.
pub(crate) fn init(cx: &mut App) {
    let context = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("ctrl-shift-c", CopySelection, context),
        KeyBinding::new("ctrl-shift-v", PasteClipboard, context),
        KeyBinding::new("shift-insert", PasteClipboard, context),
        KeyBinding::new("ctrl-shift-f", FindText, context),
        KeyBinding::new("shift-pageup", ScrollPageUp, context),
        KeyBinding::new("shift-pagedown", ScrollPageDown, context),
        KeyBinding::new("shift-home", ScrollToTop, context),
        KeyBinding::new("shift-end", ScrollToBottom, context),
        // The window has a use for these, but here they are the program's.
        KeyBinding::new("tab", NoAction, context),
        KeyBinding::new("shift-tab", NoAction, context),
        KeyBinding::new("ctrl-c", NoAction, context),
    ]);
}

/// What a pane asks of the window around it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TerminalPaneEvent {
    /// The user wants to see this address. A program chose it, so it is untrusted.
    OpenLink(String),
    /// The user pastes something that is no text.
    Paste(ClipboardItem),
}

/// Shows a terminal and takes the user's input for it. The program belongs to the terminal and
/// not to the pane, so a pane can be closed and another opened at any time.
pub struct TerminalPane {
    terminal: Arc<Terminal>,
    theme: TerminalTheme,
    focus: FocusHandle,
    /// Whether what the user types goes to the program, as it was last told.
    focused: bool,
    geometry: Option<Geometry>,
    wide: WideCharacters,
    /// Whether there is earlier output to scroll back to.
    has_history: bool,
    /// Text an input method is still composing.
    preedit: String,
    /// Where the input method was last told the cursor is.
    caret: Option<Bounds<Pixels>>,
    cursor_on: bool,
    blinking: Option<Task<()>>,
    /// The key that is held down.
    held: Option<Key>,
    drag: Option<Drag>,
    pointer: Point<Pixels>,
    /// Parts of a line the wheel has turned.
    wheel: f32,
    /// The link that a click opens.
    link: Option<Link>,
    finding: Option<Finding>,
    _events: Task<()>,
    _subscriptions: [Subscription; 3],
}

/// What moving the mouse means until its button is released.
enum Drag {
    Select {
        /// Scrolls while the mouse is beyond the edge.
        scrolling: Option<Task<()>>,
    },
    Program(mia_terminal::MouseButton),
}

const PADDING: Point<Pixels> = Point {
    x: px(10.),
    y: px(8.),
};
const BLINK: Duration = Duration::from_millis(530);
const DRAG_SCROLL: Duration = Duration::from_millis(50);

impl TerminalPane {
    pub fn new(
        terminal: Arc<Terminal>,
        theme: TerminalTheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        terminal.set_palette(theme.palette);
        let focus = cx.focus_handle();
        let subscriptions = [
            cx.on_focus(&focus, window, Self::update_focus),
            cx.on_blur(&focus, window, Self::update_focus),
            cx.observe_window_activation(window, Self::update_focus),
        ];
        let events = terminal.subscribe();
        Self {
            terminal,
            theme,
            focus,
            focused: false,
            geometry: None,
            wide: WideCharacters::new(),
            has_history: false,
            preedit: String::new(),
            caret: None,
            cursor_on: true,
            blinking: None,
            held: None,
            drag: None,
            pointer: Point::default(),
            wheel: 0.,
            link: None,
            finding: None,
            _events: cx.spawn(async move |pane, cx| {
                while let Some(event) = events.next().await {
                    if pane.update(cx, |_, cx| on_event(event, cx)).is_err() {
                        return;
                    }
                }
            }),
            _subscriptions: subscriptions,
        }
    }

    pub fn terminal(&self) -> &Arc<Terminal> {
        &self.terminal
    }

    pub fn set_theme(&mut self, theme: TerminalTheme, cx: &mut Context<Self>) {
        if self.theme == theme {
            return;
        }
        self.terminal.set_palette(theme.palette);
        self.theme = theme;
        self.wide.clear();
        cx.notify();
    }

    fn update_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focused = self.focus.is_focused(window) && window.is_window_active();
        if focused != self.focused {
            self.focused = focused;
            self.terminal.focus(focused);
            cx.notify();
        }
    }

    fn press_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let Some(key) = key_of(&event.keystroke) else {
            return false;
        };
        let repeated = event.is_held || self.held == Some(key);
        self.held = Some(key);
        let action = if repeated {
            KeyAction::Repeat
        } else {
            KeyAction::Press
        };
        self.show_cursor(cx);
        self.terminal
            .press(&key_press(key, &event.keystroke, action))
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        // Text comes back through the input handler, where composed text arrives too.
        if self.press_key(event, cx) {
            cx.stop_propagation();
        }
    }

    pub(crate) fn replay(
        &mut self,
        pending: Vec<PendingInput>,
        preedit: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for item in pending {
            match item {
                PendingInput::KeyDown(event) => {
                    if !self.press_key(&event, cx)
                        && event.keystroke.modifiers.is_subset_of(&Modifiers::shift())
                        && let Some(text) = &event.keystroke.key_char
                    {
                        self.preedit.clear();
                        self.terminal.type_text(text);
                        self.show_cursor(cx);
                    }
                }
                PendingInput::KeyUp(event) => self.on_key_up(&event, window, cx),
                PendingInput::Text(text) => {
                    self.preedit.clear();
                    self.terminal.type_text(&text);
                    self.show_cursor(cx);
                }
                PendingInput::Paste(item) => self.paste_item(item, cx),
            }
        }
        if !preedit.is_empty() {
            self.preedit = preedit;
            cx.notify();
        }
    }

    fn on_key_up(&mut self, event: &KeyUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.held = None;
        if let Some(key) = key_of(&event.keystroke) {
            self.terminal
                .press(&key_press(key, &event.keystroke, KeyAction::Release));
        }
    }

    /// Starts the blinking over, so that the cursor can be seen while typing.
    fn show_cursor(&mut self, cx: &mut Context<Self>) {
        self.cursor_on = true;
        self.blinking = None;
        cx.notify();
    }

    fn copy(&mut self, _: &CopySelection, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.terminal.selected_text() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn paste_clipboard(&mut self, _: &PasteClipboard, _: &mut Window, cx: &mut Context<Self>) {
        self.paste_item(cx.read_from_clipboard(), cx);
    }

    fn paste_item(&mut self, item: Option<ClipboardItem>, cx: &mut Context<Self>) {
        let Some(item) = item else { return };
        let is_text = |entry: &ClipboardEntry| matches!(entry, ClipboardEntry::String(_));
        match item.text() {
            Some(text) if item.entries().iter().any(is_text) => self.terminal.paste(&text),
            _ => cx.emit(TerminalPaneEvent::Paste(item)),
        }
        self.show_cursor(cx);
    }

    /// Scrolls, or leaves the key to a program that has nothing to scroll back to.
    fn scroll(&mut self, scroll: Scroll, cx: &mut Context<Self>) {
        if self.has_history {
            self.terminal.scroll(scroll);
            cx.notify();
        } else {
            cx.propagate();
        }
    }

    fn cell_at(&self, position: Point<Pixels>) -> Option<(Position, Half)> {
        let (cell, across) = self.geometry?.cell_at(position);
        Some((
            cell,
            if across < 0.5 {
                Half::Left
            } else {
                Half::Right
            },
        ))
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        let Some((cell, half)) = self.cell_at(event.position) else {
            return;
        };
        let Some(button) = button_of(event.button) else {
            return;
        };
        self.pointer = event.position;
        if self.terminal.mouse(
            MouseAction::Press(button),
            cell,
            modifiers_of(event.modifiers),
        ) {
            self.drag = Some(Drag::Program(button));
            return;
        }
        match button {
            mia_terminal::MouseButton::Left if event.modifiers.control => {
                if let Some(link) = self.terminal.link_at(cell) {
                    cx.emit(TerminalPaneEvent::OpenLink(link.uri));
                }
            }
            mia_terminal::MouseButton::Left => {
                if event.modifiers.shift && self.terminal.selected_text().is_some() {
                    self.terminal.extend_selection(cell, half);
                } else {
                    let kind = match event.click_count {
                        2 => SelectionKind::Words,
                        3.. => SelectionKind::Lines,
                        _ => SelectionKind::Cells,
                    };
                    self.terminal.select(kind, cell, half);
                }
                self.drag = Some(Drag::Select { scrolling: None });
            }
            mia_terminal::MouseButton::Middle => {
                #[cfg(any(target_os = "linux", target_os = "freebsd"))]
                self.paste_item(cx.read_from_primary(), cx);
                #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
                self.paste_item(cx.read_from_clipboard(), cx);
            }
            mia_terminal::MouseButton::Right => {}
        }
        cx.notify();
    }

    /// Follows the mouse over the pane, and anywhere while a button is held.
    fn on_mouse_move(&mut self, event: &MouseMoveEvent, over: bool, cx: &mut Context<Self>) {
        let Some((cell, half)) = self.cell_at(event.position) else {
            return;
        };
        self.pointer = event.position;
        match &mut self.drag {
            Some(Drag::Program(button)) => {
                let action = MouseAction::Drag(*button);
                self.terminal
                    .mouse(action, cell, modifiers_of(event.modifiers));
            }
            Some(Drag::Select { .. }) => {
                self.terminal.extend_selection(cell, half);
                self.scroll_while_dragging(cx);
                cx.notify();
            }
            None if over => {
                self.terminal
                    .mouse(MouseAction::Move, cell, modifiers_of(event.modifiers));
                self.update_link(event.modifiers.control, cx);
            }
            None => {}
        }
    }

    /// Goes on scrolling and selecting for as long as the mouse is above or below the pane.
    fn scroll_while_dragging(&mut self, cx: &mut Context<Self>) {
        let beyond = self.lines_beyond_edge() != 0;
        let Some(Drag::Select { scrolling }) = &mut self.drag else {
            return;
        };
        if !beyond {
            *scrolling = None;
        } else if scrolling.is_none() {
            *scrolling = Some(cx.spawn(async move |pane, cx| {
                loop {
                    cx.background_executor().timer(DRAG_SCROLL).await;
                    let scrolled = pane.update(cx, |pane, cx| {
                        pane.terminal
                            .scroll(Scroll::Lines(pane.lines_beyond_edge()));
                        if let Some((cell, half)) = pane.cell_at(pane.pointer) {
                            pane.terminal.extend_selection(cell, half);
                        }
                        cx.notify();
                    });
                    if scrolled.is_err() {
                        return;
                    }
                }
            }));
        }
    }

    /// How far the mouse is above (positive) or below the cells.
    fn lines_beyond_edge(&self) -> i32 {
        let Some(geometry) = self.geometry else {
            return 0;
        };
        let line = (self.pointer.y - geometry.origin.y) / geometry.cell.height;
        if line < 0. {
            (-line).ceil() as i32
        } else if line > geometry.lines as f32 {
            -((line - geometry.lines as f32).ceil() as i32)
        } else {
            0
        }
    }

    fn on_mouse_up(&mut self, event: &MouseUpEvent, cx: &mut Context<Self>) {
        match self.drag.take() {
            Some(Drag::Program(button)) => {
                if let Some((cell, _)) = self.cell_at(event.position) {
                    let action = MouseAction::Release(button);
                    self.terminal
                        .mouse(action, cell, modifiers_of(event.modifiers));
                }
            }
            Some(Drag::Select { .. }) => {
                #[cfg(any(target_os = "linux", target_os = "freebsd"))]
                if let Some(text) = self.terminal.selected_text() {
                    cx.write_to_primary(ClipboardItem::new_string(text));
                }
                #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
                let _ = cx;
            }
            None => {}
        }
    }

    fn on_scroll(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let (Some(geometry), Some((cell, _))) = (self.geometry, self.cell_at(event.position))
        else {
            return;
        };
        self.wheel += event.delta.pixel_delta(geometry.cell.height).y / geometry.cell.height;
        let lines = self.wheel.trunc();
        self.wheel -= lines;
        self.terminal
            .wheel(lines as i32, cell, modifiers_of(event.modifiers));
        cx.stop_propagation();
        cx.notify();
    }

    /// Marks the link under the mouse while Ctrl says that a click would open it.
    fn update_link(&mut self, control: bool, cx: &mut Context<Self>) {
        let cell = self.cell_at(self.pointer).filter(|_| control);
        let link = cell.and_then(|(cell, _)| self.terminal.link_at(cell));
        if link != self.link {
            self.link = link;
            cx.notify();
        }
    }

    /// Fits the terminal to `bounds` and lays out what it shows.
    fn lay_out(
        &mut self,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Frame, CursorStyle) {
        let geometry = Geometry::new(bounds, &self.theme, window);
        self.geometry = Some(geometry);
        let device = |length: Pixels| (f32::from(length) * window.scale_factor()).round() as u16;
        // While something is dragged, the place may change with every movement. The program draws
        // itself anew once, when that is over.
        if !cx.has_active_drag() {
            self.terminal.resize(TerminalSize {
                columns: geometry.columns as u16,
                lines: geometry.lines as u16,
                cell_width: device(geometry.cell.width),
                cell_height: device(geometry.cell.height),
            });
        }

        let screen = self.terminal.screen();
        self.has_history = screen.history > 0;
        let focused = self.focused && self.terminal.exit().is_none();
        self.blink(
            focused && screen.cursor.is_some_and(|cursor| cursor.blinking),
            cx,
        );
        let caret = screen.cursor.map(|cursor| {
            geometry.area(
                Position {
                    line: cursor.line,
                    column: cursor.column,
                },
                cursor.width,
            )
        });
        if caret != self.caret {
            self.caret = caret;
            window.invalidate_character_coordinates();
        }

        let overlay = Overlay {
            focused,
            cursor_on: self.cursor_on,
            preedit: &self.preedit,
            link: self.link.as_ref().map_or(&[], |link| &link.cells),
        };
        let frame = Frame::new(
            &screen,
            geometry,
            &self.theme,
            overlay,
            &mut self.wide,
            window,
        );
        let pointer = match (&self.link, screen.mouse) {
            (Some(_), _) => CursorStyle::PointingHand,
            (None, true) => CursorStyle::Arrow,
            (None, false) => CursorStyle::IBeam,
        };
        (frame, pointer)
    }

    fn blink(&mut self, blinks: bool, cx: &mut Context<Self>) {
        if !blinks {
            self.cursor_on = true;
            self.blinking = None;
        } else if self.blinking.is_none() {
            self.blinking = Some(cx.spawn(async move |pane, cx| {
                loop {
                    cx.background_executor().timer(BLINK).await;
                    let blinked = pane.update(cx, |pane, cx| {
                        pane.cursor_on = !pane.cursor_on;
                        cx.notify();
                    });
                    if blinked.is_err() {
                        return;
                    }
                }
            }));
        }
    }
}

fn on_event(event: Event, cx: &mut Context<TerminalPane>) {
    match event {
        Event::Copy(text) => cx.write_to_clipboard(ClipboardItem::new_string(text)),
        Event::Screen | Event::Title | Event::Exited(_) => cx.notify(),
        // For those who follow the program rather than its screen.
        Event::Bell | Event::Status(_) | Event::Notification { .. } => {}
    }
}

impl EventEmitter<TerminalPaneEvent> for TerminalPane {}

impl Focusable for TerminalPane {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for TerminalPane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let nameless = || cx.language().terminal().into();
        let title = self.terminal.title().unwrap_or_else(nameless);
        let screen = div()
            .id("terminal")
            .role(Role::Terminal)
            .aria_label(title)
            .test_support()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .size_full()
            .px(PADDING.x)
            .py(PADDING.y)
            .bg(layout::hsla(self.theme.palette.background))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::paste_clipboard))
            .on_action(cx.listener(Self::open_find))
            .on_action(
                cx.listener(|pane, _: &ScrollPageUp, _, cx| pane.scroll(Scroll::Pages(1), cx)),
            )
            .on_action(
                cx.listener(|pane, _: &ScrollPageDown, _, cx| pane.scroll(Scroll::Pages(-1), cx)),
            )
            .on_action(cx.listener(|pane, _: &ScrollToTop, _, cx| pane.scroll(Scroll::Top, cx)))
            .on_action(
                cx.listener(|pane, _: &ScrollToBottom, _, cx| pane.scroll(Scroll::Bottom, cx)),
            )
            .on_key_down(cx.listener(Self::on_key_down))
            .on_key_up(cx.listener(Self::on_key_up))
            .on_modifiers_changed(cx.listener(|pane, event: &ModifiersChangedEvent, _, cx| {
                pane.update_link(event.modifiers.control, cx);
            }))
            .on_any_mouse_down(cx.listener(Self::on_mouse_down))
            .on_scroll(cx.listener(Self::on_scroll))
            .child(self.canvas(cx));
        div()
            .size_full()
            .relative()
            .child(screen)
            .children(self.find_bar())
    }
}

impl TerminalPane {
    fn canvas(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let pane = cx.entity();
        let focus = self.focus.clone();
        let lay_out = {
            let pane = pane.clone();
            move |bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
                let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
                (
                    hitbox,
                    pane.update(cx, |pane, cx| pane.lay_out(bounds, window, cx)),
                )
            }
        };
        canvas(
            lay_out,
            move |bounds, (hitbox, (frame, pointer)), window, cx| {
                frame.paint(window);
                window.set_cursor_style(pointer, &hitbox);
                window.handle_input(&focus, ElementInputHandler::new(bounds, pane.clone()), cx);
                // On the window, because a drag goes on beyond the pane.
                window.on_mouse_event({
                    let pane = pane.clone();
                    move |event: &MouseMoveEvent, phase, window, cx| {
                        if phase == DispatchPhase::Bubble {
                            let over = hitbox.is_hovered(window);
                            pane.update(cx, |pane, cx| pane.on_mouse_move(event, over, cx));
                        }
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble {
                        pane.update(cx, |pane, cx| pane.on_mouse_up(event, cx));
                    }
                });
            },
        )
        .size_full()
    }
}

/// Typed and composed text. The program owns the text, so there is no document to report.
impl EntityInputHandler for TerminalPane {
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
        (!self.preedit.is_empty()).then(|| 0..self.preedit.encode_utf16().count())
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.preedit.clear();
        cx.notify();
    }

    fn paste(&mut self, item: ClipboardItem, _: &mut Window, cx: &mut Context<Self>) {
        self.paste_item(Some(item), cx);
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.preedit.clear();
        self.terminal.type_text(text);
        self.show_cursor(cx);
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
        self.caret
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

fn key_of(keystroke: &Keystroke) -> Option<Key> {
    let mut characters = keystroke.key.chars();
    if let (Some(character), None) = (characters.next(), characters.next()) {
        return Some(Key::Char(character));
    }
    Some(match keystroke.key.as_str() {
        "space" => Key::Char(' '),
        "enter" => Key::Enter,
        "tab" => Key::Tab,
        "backspace" => Key::Backspace,
        "escape" => Key::Escape,
        "up" => Key::Up,
        "down" => Key::Down,
        "left" => Key::Left,
        "right" => Key::Right,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "insert" => Key::Insert,
        "delete" => Key::Delete,
        name => Key::Function(name.strip_prefix('f')?.parse().ok()?),
    })
}

fn key_press(key: Key, keystroke: &Keystroke, action: KeyAction) -> KeyPress {
    let modifiers = modifiers_of(keystroke.modifiers);
    KeyPress {
        key,
        modifiers,
        text: keystroke.key_char.clone(),
        action,
    }
}

fn modifiers_of(modifiers: Modifiers) -> mia_terminal::Modifiers {
    let Modifiers {
        shift,
        alt,
        control,
        platform,
        ..
    } = modifiers;
    mia_terminal::Modifiers {
        shift,
        alt,
        control,
        platform,
    }
}

fn button_of(button: MouseButton) -> Option<mia_terminal::MouseButton> {
    match button {
        MouseButton::Left => Some(mia_terminal::MouseButton::Left),
        MouseButton::Middle => Some(mia_terminal::MouseButton::Middle),
        MouseButton::Right => Some(mia_terminal::MouseButton::Right),
        MouseButton::Navigate(_) => None,
    }
}
