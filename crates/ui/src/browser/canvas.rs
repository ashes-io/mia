use std::{ops::Range, time::Duration};

use gpui_kit::{
    component::menu::{PopupMenu, PopupMenuItem},
    prelude::*,
    *,
};
use mia_browser::{Event, Go, Input, Key, Menu, PageId, Pointer, Size as PageSize};

use super::{
    BrowserView, Web,
    keys::{button_of, key_of, modifiers_of},
    layers::Layers,
};
use crate::{ActiveLanguage as _, ActivePalette as _, ActiveZoom as _, pt};

const CONTEXT: &str = "Page";

/// Leaves the keys to the page that the window has a use for elsewhere.
pub(crate) fn init(cx: &mut App) {
    let keys = ["tab", "shift-tab", "ctrl-c"];
    cx.bind_keys(keys.map(|key| KeyBinding::new(key, NoAction, Some(CONTEXT))));
}

/// How long the ring stays where the agent has pressed.
const RING: Duration = Duration::from_millis(900);

/// How far a page scrolls for one notch of the wheel, in pixels.
const NOTCH: f32 = 120.;

/// Shows what a page draws and passes on what the user does with it. The page draws only while the
/// canvas itself is on screen.
pub struct PageCanvas {
    web: Entity<Web>,
    page: PageId,
    focus: FocusHandle,
    /// `None` until the page can be shown, while it is not on screen, and once it has gone.
    view: Option<Box<dyn BrowserView>>,
    /// In how many places it is on screen. There are two for the moment in which it moves.
    places: usize,
    size: Option<PageSize>,
    /// How many points of the window a point of the page is.
    zoom: f32,
    origin: Point<Pixels>,
    layers: Layers,
    cursor: CursorStyle,
    /// Where the page draws its text cursor.
    caret: Option<Bounds<Pixels>>,
    /// Text that an input method is still composing.
    composing: String,
    pointer: Point<Pixels>,
    /// A button went down on the page and is still held.
    is_held: bool,
    /// Where the agent has just pressed, and which press that was.
    ring: Option<(mia_browser::Point, usize)>,
    presses: usize,
    menu: Option<(Point<Pixels>, Entity<PopupMenu>, Subscription)>,
    _focus_subscriptions: [Subscription; 2],
}

impl PageCanvas {
    pub fn new(
        web: &Entity<Web>,
        page: PageId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.subscribe_in(web, window, Self::hear).detach();
        let focus = cx.focus_handle();
        let focus_subscriptions = [
            cx.on_focus(&focus, window, |_, _, cx| cx.notify()),
            cx.on_blur(&focus, window, |_, _, cx| cx.notify()),
        ];
        Self {
            web: web.clone(),
            page,
            focus,
            view: None,
            places: 0,
            size: None,
            zoom: 1.,
            origin: Point::default(),
            layers: Layers::default(),
            cursor: CursorStyle::Arrow,
            caret: None,
            composing: String::new(),
            pointer: Point::default(),
            is_held: false,
            ring: None,
            presses: 0,
            menu: None,
            _focus_subscriptions: focus_subscriptions,
        }
    }

    pub fn page(&self) -> PageId {
        self.page
    }

    /// The way to the page itself, while it is on screen.
    pub fn view(&self) -> Option<&dyn BrowserView> {
        self.view.as_deref()
    }

    fn hear(
        &mut self,
        _: &Entity<Web>,
        event: &Event,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            Event::Drawn(page) if *page == self.page => cx.notify(),
            // Perhaps it can be shown by now.
            Event::Pages(_) if self.view.is_none() => cx.notify(),
            Event::Pressed(page, at) if *page == self.page => {
                self.presses += 1;
                let press = self.presses;
                self.ring = Some((*at, press));
                cx.spawn(async move |canvas, cx| {
                    cx.background_executor().timer(RING).await;
                    canvas
                        .update(cx, |canvas, cx| {
                            canvas.ring.take_if(|(_, last)| *last == press);
                            cx.notify();
                        })
                        .ok();
                })
                .detach();
                cx.notify();
            }
            Event::Menu(page, menu) if *page == self.page => {
                self.open_menu(menu.clone(), window, cx);
            }
            _ => {}
        }
    }

    fn input(&self, input: Input) {
        if let Some(view) = &self.view {
            view.input(input);
        }
    }

    fn point(&mut self, at: Point<Pixels>, pointer: Pointer, held: Modifiers) {
        self.pointer = at;
        let at = (at - self.origin).map(|length| f64::from(length) / f64::from(self.zoom));
        let at = mia_browser::Point { x: at.x, y: at.y };
        self.input(Input::Pointer(at, pointer, modifiers_of(held)));
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        self.menu = None;
        match (event.button, button_of(event.button)) {
            (_, Some(button)) => {
                self.is_held = true;
                self.point(event.position, Pointer::Press(button), event.modifiers);
            }
            (MouseButton::Navigate(direction), _) => self.go(match direction {
                NavigationDirection::Back => Go::Back,
                NavigationDirection::Forward => Go::Forward,
            }),
            _ => {}
        }
        cx.stop_propagation();
    }

    /// Follows the mouse over the page, and anywhere while a button is held.
    fn on_mouse_move(&mut self, event: &MouseMoveEvent, is_over: bool) {
        if is_over || self.is_held {
            self.point(event.position, Pointer::Move, event.modifiers);
        }
    }

    fn on_mouse_up(&mut self, event: &MouseUpEvent) {
        if let Some(button) = button_of(event.button).filter(|_| self.is_held) {
            self.is_held = false;
            self.point(event.position, Pointer::Release(button), event.modifiers);
        }
    }

    fn on_scroll(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        // A notch of an ordinary wheel comes as three lines.
        let notches = match event.delta {
            ScrollDelta::Lines(lines) | ScrollDelta::Pages(lines) => lines / 3.,
            ScrollDelta::Pixels(pixels) => pixels.map(|length| f32::from(length) / NOTCH),
        };
        let wheel = Pointer::Wheel {
            right: -f64::from(notches.x),
            down: -f64::from(notches.y),
        };
        self.point(event.position, wheel, event.modifiers);
        cx.stop_propagation();
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = key_of(&event.keystroke) else {
            return;
        };
        self.press(key, cx);
        // Otherwise the text that the key types would come once more.
        cx.stop_propagation();
    }

    fn on_key_up(&mut self, event: &KeyUpEvent, _: &mut Window, _: &mut Context<Self>) {
        if let Some(key) = key_of(&event.keystroke) {
            self.input(Input::KeyUp(key));
        }
    }

    fn press(&mut self, key: Key, cx: &mut App) {
        let held = key.modifiers;
        let pastes = held.control && key.name.eq_ignore_ascii_case("v")
            || held.shift && key.name == "Insert";
        if pastes
            && let Some(view) = &self.view
            && let Some(text) = cx.read_from_clipboard().and_then(|item| item.text())
        {
            view.offer(text);
        }
        self.input(Input::KeyDown(key));
    }

    /// Presses and releases the keys, as in `Control+c`.
    fn strike(&mut self, keys: &str, cx: &mut App) {
        if let Some(key) = Key::parse(keys) {
            self.press(key.clone(), cx);
            self.input(Input::KeyUp(key));
        }
    }

    fn go(&self, to: Go) {
        if let Some(view) = &self.view {
            view.go(to);
        }
    }

    /// Offers what can be done where the user pressed the right button. The page has no menu of
    /// its own there.
    fn open_menu(&mut self, menu: Menu, window: &mut Window, cx: &mut Context<Self>) {
        let web = self.web.read(cx);
        let Some((session, page)) = web.find(self.page) else {
            return;
        };
        let (can_go_back, can_go_forward) = (page.can_go_back, page.can_go_forward);
        let this = cx.weak_entity();
        let web = self.web.clone();
        let popup = PopupMenu::build(
            window,
            cx,
            crate::live_menu(move |popup, l, _, _| {
                let entry =
                    |name: &'static str, can: bool, act: fn(&mut Self, &mut Context<Self>)| {
                        let this = this.clone();
                        PopupMenuItem::new(name)
                            .disabled(!can)
                            .on_click(move |_, _, cx| {
                                this.update(cx, act).ok();
                            })
                    };
                let popup = match menu.link.clone() {
                    None => popup,
                    Some(link) => {
                        let (address, web) = (link.clone(), web.clone());
                        let open =
                            PopupMenuItem::new(l.link_in_new_page()).on_click(move |_, _, cx| {
                                web.update(cx, |web, cx| web.open(session, Some(&link), cx));
                            });
                        let copy = PopupMenuItem::new(l.copy_link()).on_click(move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(address.clone()));
                        });
                        popup.item(open).item(copy).separator()
                    }
                };
                popup
                    .item(entry(l.copy_text(), menu.can_copy, |canvas, cx| {
                        canvas.strike("Control+c", cx);
                    }))
                    .item(entry(l.paste_text(), menu.can_paste, |canvas, cx| {
                        canvas.strike("Control+v", cx);
                    }))
                    .separator()
                    .item(entry(l.page_back(), can_go_back, |canvas, _| {
                        canvas.go(Go::Back)
                    }))
                    .item(entry(l.page_forward(), can_go_forward, |canvas, _| {
                        canvas.go(Go::Forward);
                    }))
                    .item(entry(l.page_reload(), true, |canvas, _| {
                        canvas.go(Go::Reload)
                    }))
            }),
        );
        popup.focus_handle(cx).focus(window, cx);
        let closing = cx.subscribe_in(&popup, window, |canvas, _, _: &DismissEvent, window, cx| {
            canvas.menu = None;
            window.focus(&canvas.focus, cx);
            cx.notify();
        });
        self.menu = Some((self.pointer, popup, closing));
        cx.notify();
    }

    /// Fits the page to `bounds`, and takes over what it shows now.
    fn lay_out(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        // A page grows with the rest of mia, and stays sharp.
        self.zoom = cx.zoom().factor();
        self.origin = bounds.origin;
        let whole = |length: Pixels| (f32::from(length) / self.zoom).floor().max(1.) as u32;
        let size = PageSize {
            width: whole(bounds.size.width),
            height: whole(bounds.size.height),
            scale: (window.scale_factor() * self.zoom).into(),
        };
        let is_other_size = self.size.replace(size) != Some(size);
        match &self.view {
            Some(view) if is_other_size => view.resize(size),
            Some(_) => {}
            None => self.view = Web::view(&self.web, self.page, size, cx),
        }
        let Some(view) = &self.view else { return };
        let screen = view.screen();
        self.cursor = cursor_of(screen.cursor);
        let caret = screen.caret.map(|caret| {
            let at = self.in_window(caret.at);
            let length = |length: f64| px(length as f32 * self.zoom);
            Bounds::new(
                at,
                gpui_kit::size(length(caret.width), length(caret.height)),
            )
        });
        if caret != self.caret {
            self.caret = caret;
            window.invalidate_character_coordinates();
        }
        self.layers.take(&screen, self.zoom, window);
    }

    /// Where a point of the page is in the window.
    fn in_window(&self, at: mia_browser::Point) -> Point<Pixels> {
        let length = |length: f64| px(length as f32 * self.zoom);
        self.origin + point(length(at.x), length(at.y))
    }

    /// The picture of the page, and what the mouse and the input method do there.
    fn picture(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.entity();
        let focus = self.focus.clone();
        let lay_out = {
            let this = this.clone();
            move |bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
                this.update(cx, |this, cx| this.lay_out(bounds, window, cx));
                window.insert_hitbox(bounds, HitboxBehavior::Normal)
            }
        };
        canvas(lay_out, move |bounds, hitbox, window, cx| {
            let state = this.read(cx);
            window.set_cursor_style(state.cursor, &hitbox);
            state.layers.paint(bounds, window);
            window.handle_input(&focus, ElementInputHandler::new(bounds, this.clone()), cx);
            // On the window, because a drag goes on beyond the page.
            window.on_mouse_event({
                let this = this.clone();
                move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble {
                        let is_over = hitbox.is_hovered(window);
                        this.update(cx, |this, _| this.on_mouse_move(event, is_over));
                    }
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble {
                    this.update(cx, |this, _| this.on_mouse_up(event));
                }
            });
        })
        .size_full()
    }

    /// Shows where the agent has pressed.
    fn ring(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let (at, press) = self.ring?;
        let blue = cx.palette().blue.sign;
        let place = self.in_window(at) - self.origin;
        // It stands around the place, whatever its size.
        let around = div()
            .absolute()
            .left(place.x)
            .top(place.y)
            .size_0()
            .flex()
            .items_center()
            .justify_center();
        let ring = move |grown: f32| {
            div()
                .id("ring")
                .test_support()
                .flex_none()
                .size(pt(16. + 20. * grown))
                .rounded_full()
                .border_2()
                .border_color(blue.alpha(1. - grown * grown))
        };
        Some(match cx.reduce_motion() {
            true => around.child(ring(0.5)).into_any_element(),
            false => around
                .with_animation(
                    ("ring", press),
                    Animation::new(RING).with_easing(ease_out_quint()),
                    move |around, grown| around.child(ring(grown)),
                )
                .into_any_element(),
        })
    }

    /// Lets go of the page as soon as the canvas is missing in a frame. No one else has to know who
    /// shows it and where.
    fn hold_while_on_screen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let leave = move |_: &mut Place, cx: &mut App| {
            let leave = |canvas: &mut Self, _: &mut Context<Self>| {
                canvas.places -= 1;
                if canvas.places == 0 {
                    canvas.view = None;
                    canvas.layers = Layers::default();
                }
            };
            this.update(cx, leave).ok();
        };
        let mut is_new = false;
        window.use_keyed_state("place", cx, |_, cx| {
            is_new = true;
            cx.on_release(leave).detach();
            Place
        });
        self.places += usize::from(is_new);
    }
}

/// Exists for as long as a canvas is on screen in one place.
struct Place;

/// Cursors by their names in CSS.
fn cursor_of(name: &str) -> CursorStyle {
    match name {
        "pointer" => CursorStyle::PointingHand,
        "text" => CursorStyle::IBeam,
        "vertical-text" => CursorStyle::IBeamCursorForVerticalLayout,
        "crosshair" | "cell" => CursorStyle::Crosshair,
        "grab" | "all-scroll" | "move" => CursorStyle::OpenHand,
        "grabbing" => CursorStyle::ClosedHand,
        "not-allowed" | "no-drop" => CursorStyle::OperationNotAllowed,
        "context-menu" => CursorStyle::ContextualMenu,
        "alias" => CursorStyle::DragLink,
        "copy" => CursorStyle::DragCopy,
        "col-resize" => CursorStyle::ResizeColumn,
        "row-resize" => CursorStyle::ResizeRow,
        "e-resize" | "w-resize" | "ew-resize" => CursorStyle::ResizeLeftRight,
        "n-resize" | "s-resize" | "ns-resize" => CursorStyle::ResizeUpDown,
        "nw-resize" | "se-resize" | "nwse-resize" => CursorStyle::ResizeUpLeftDownRight,
        "ne-resize" | "sw-resize" | "nesw-resize" => CursorStyle::ResizeUpRightDownLeft,
        _ => CursorStyle::Arrow,
    }
}

impl Focusable for PageCanvas {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for PageCanvas {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.hold_while_on_screen(window, cx);
        let page = self.web.read(cx).find(self.page);
        let name = page.map(|(_, page)| cx.language().page_name(page));
        let menu = self.menu.as_ref().map(|(at, menu, _)| {
            deferred(
                anchored()
                    .position(*at)
                    .snap_to_window()
                    .child(menu.clone()),
            )
            .with_priority(1)
        });
        div()
            .id("page")
            .role(Role::WebView)
            .aria_label(name.unwrap_or_default())
            .test_support()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .overflow_hidden()
            .on_key_down(cx.listener(Self::on_key_down))
            .on_key_up(cx.listener(Self::on_key_up))
            .on_any_mouse_down(cx.listener(Self::on_mouse_down))
            .on_scroll(cx.listener(Self::on_scroll))
            .child(self.picture(cx))
            .children(self.ring(cx))
            .children(menu)
    }
}

/// Composed text. The page owns the text, so there is no document to report.
impl EntityInputHandler for PageCanvas {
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
        (!self.composing.is_empty()).then(|| 0..self.composing.encode_utf16().count())
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        if !std::mem::take(&mut self.composing).is_empty() {
            self.input(Input::Compose {
                text: String::new(),
                cursor: 0,
            });
        }
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        self.composing.clear();
        self.input(Input::Text(text.to_owned()));
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        self.composing = text.to_owned();
        // The input method counts as Windows does, and the page is told in characters.
        let end = selected.map_or(usize::MAX, |selected| selected.end);
        let mut units = 0;
        let before = text.chars().take_while(|character| {
            units += character.len_utf16();
            units <= end
        });
        let cursor = before.count();
        self.input(Input::Compose {
            text: text.to_owned(),
            cursor,
        });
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
