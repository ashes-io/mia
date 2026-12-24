//! The server's side of the Wayland protocol.

use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, Read as _, Write as _},
    os::{fd::OwnedFd, unix::net::UnixStream},
    sync::Arc,
    thread,
    time::Instant,
};

use smithay::{
    backend::input::{Axis, AxisSource, ButtonState, KeyState},
    delegate_compositor, delegate_cursor_shape, delegate_data_device, delegate_fractional_scale,
    delegate_output, delegate_seat, delegate_shm, delegate_viewporter, delegate_xdg_shell,
    input::{
        Seat, SeatHandler, SeatState,
        keyboard::{FilterResult, KeyboardTarget as _, ModifiersState},
        pointer::{AxisFrame, ButtonEvent, CursorImageStatus, MotionEvent},
    },
    output::{Mode, Output, PhysicalProperties, Subpixel},
    reexports::{
        wayland_protocols::{
            wp::text_input::zv3::server::{
                zwp_text_input_manager_v3::{self, ZwpTextInputManagerV3},
                zwp_text_input_v3::{self, ZwpTextInputV3},
            },
            xdg::shell::server::xdg_toplevel,
        },
        wayland_server::{
            Client, DataInit, Dispatch, Display as Wayland, DisplayHandle, GlobalDispatch, New,
            Resource as _,
            backend::{ClientData, ClientId, DisconnectReason},
            protocol::{wl_buffer::WlBuffer, wl_seat::WlSeat, wl_shm, wl_surface::WlSurface},
        },
    },
    utils::{Logical, Rectangle, SERIAL_COUNTER, Serial},
    wayland::{
        buffer::BufferHandler,
        compositor::{
            BufferAssignment, CompositorClientState, CompositorHandler, CompositorState,
            SurfaceAttributes, with_states,
        },
        cursor_shape::CursorShapeManagerState,
        fractional_scale::{
            FractionalScaleHandler, FractionalScaleManagerState, with_fractional_scale,
        },
        output::OutputHandler,
        selection::{
            SelectionHandler, SelectionSource, SelectionTarget,
            data_device::{
                ClientDndGrabHandler, DataDeviceHandler, DataDeviceState, ServerDndGrabHandler,
                request_data_device_client_selection, set_data_device_focus,
                set_data_device_selection,
            },
        },
        shell::xdg::{
            PopupSurface, PositionerState, ShellClient, SurfaceCachedState, ToplevelSurface,
            XdgShellHandler, XdgShellState,
        },
        shm::{BufferData, ShmHandler, ShmState, with_buffer_contents},
        tablet_manager::TabletSeatHandler,
        viewporter::ViewporterState,
    },
};

use crate::{
    display::{Change, Command, Deed, Shared},
    screen::{
        Button, MenuKey, Modifiers, Picture, Point, Pointer, Popup, Rect, Screen, Size, WindowId,
    },
};

/// How often the display claims to show a new picture. The program draws at that pace.
const REFRESH_MILLIHERTZ: i32 = 60_000;

/// The room a window gets until someone looks at it.
const UNSEEN: Size = Size {
    width: 1280,
    height: 800,
    scale: 1.0,
};

/// Text as programs name it on a clipboard, best first.
const TEXT: [&str; 3] = ["text/plain;charset=utf-8", "text/plain", "UTF8_STRING"];

/// The most that is taken from the program's clipboard.
const COPY_LIMIT: u64 = 16 * 1024 * 1024;

pub(crate) struct Desk {
    shared: Arc<Shared>,
    display: DisplayHandle,
    compositor: CompositorState,
    shell: XdgShellState,
    shm: ShmState,
    seats: SeatState<Self>,
    seat: Seat<Self>,
    data: DataDeviceState,
    opened: Instant,
    windows: BTreeMap<WindowId, Window>,
    last_window: u32,
    text_inputs: Vec<TextInput>,
    /// The window the user types in.
    focused: Option<WindowId>,
    /// The window the mouse is over.
    pointed: Option<WindowId>,
    /// The kind of text the program has just put on the clipboard.
    copied: Option<String>,
    /// To be done when the program has answered.
    asked: Vec<Deed>,
    /// To be done when it has answered once more, because this came after the question.
    asked_later: Vec<Deed>,
}

struct Window {
    surface: ToplevelSurface,
    size: Size,
    /// How many want it to draw.
    awake: usize,
    /// Pictures of a sleeping window that the program has not got back. It waits for them.
    kept: Vec<WlBuffer>,
    popups: Vec<PopupWindow>,
}

struct PopupWindow {
    surface: PopupSurface,
    /// Where it lies in the window, without its shadow.
    place: Rectangle<i32, Logical>,
    shown: Option<Popup>,
}

/// The program's end of the input method.
struct TextInput {
    object: ZwpTextInputV3,
    commits: u32,
    /// The program has just moved to another text field.
    entered: bool,
}

impl Desk {
    /// Sets the desk up for the program at the other end of `stream`.
    pub fn new(stream: UnixStream, shared: Arc<Shared>) -> io::Result<(Self, Wayland<Self>)> {
        let wayland = Wayland::<Self>::new().map_err(io::Error::other)?;
        let mut display = wayland.handle();
        display.insert_client(stream, Arc::new(Guest::default()))?;

        let mut seats = SeatState::new();
        let mut seat = seats.new_wl_seat(&display, "mia");
        seat.add_pointer();
        // The user's own layout does not matter: only the keys of lists and menus come this way.
        seat.add_keyboard(Default::default(), 400, 40)
            .map_err(io::Error::other)?;

        let properties = PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::None,
            make: "mia".into(),
            model: "mia".into(),
        };
        let output = Output::new("mia".into(), properties);
        output.create_global::<Self>(&display);
        let mode = Mode {
            size: (UNSEEN.width as i32, UNSEEN.height as i32).into(),
            refresh: REFRESH_MILLIHERTZ,
        };
        output.change_current_state(Some(mode), None, None, Some((0, 0).into()));

        display.create_global::<Self, ZwpTextInputManagerV3, ()>(1, ());
        CursorShapeManagerState::new::<Self>(&display);
        FractionalScaleManagerState::new::<Self>(&display);
        ViewporterState::new::<Self>(&display);
        let desk = Self {
            shared,
            compositor: CompositorState::new::<Self>(&display),
            shell: XdgShellState::new::<Self>(&display),
            shm: ShmState::new::<Self>(&display, vec![]),
            data: DataDeviceState::new::<Self>(&display),
            display,
            seats,
            seat,
            opened: Instant::now(),
            windows: BTreeMap::new(),
            last_window: 0,
            text_inputs: Vec::new(),
            focused: None,
            pointed: None,
            copied: None,
            asked: Vec::new(),
            asked_later: Vec::new(),
        };
        Ok((desk, wayland))
    }

    pub fn obey(&mut self, command: Command) {
        match command {
            Command::Resize(window, size) => self.resize(window, size),
            Command::Wake(window) => self.wake(window),
            Command::Sleep(window) => {
                if let Some(window) = self.windows.get_mut(&window) {
                    window.awake -= 1;
                }
            }
            Command::Focus(window) => self.focus(window),
            Command::Point(window, at, pointer, held) => {
                if matches!(pointer, Pointer::Press(_)) {
                    self.focus(window);
                }
                self.hold(held);
                self.point(window, at, pointer);
            }
            Command::Key(window, key) => {
                self.focus(window);
                self.press(key);
            }
            Command::Offer(text) => {
                let kinds = TEXT.map(str::to_owned).to_vec();
                set_data_device_selection(&self.display, &self.seat, kinds, text.into());
            }
            Command::Then(window, deed) => self.then(window, deed),
            Command::Close => {}
        }
    }

    fn resize(&mut self, window: WindowId, size: Size) {
        let Some(window) = self.windows.get_mut(&window) else {
            return;
        };
        window.size = size;
        set_scale(window.surface.wl_surface(), size.scale);
        window
            .surface
            .with_pending_state(|state| state.size = Some(room(size).size));
        window.surface.send_pending_configure();
    }

    fn wake(&mut self, id: WindowId) {
        let time = self.time();
        let Some(window) = self.windows.get_mut(&id) else {
            return;
        };
        window.awake += 1;
        window.kept.drain(..).for_each(|buffer| buffer.release());
        shown(window.surface.wl_surface(), time);
        for popup in &window.popups {
            shown(popup.surface.wl_surface(), time);
        }
    }

    fn focus(&mut self, window: WindowId) {
        let surface = self.windows.get(&window).map(|window| {
            let surface = window.surface.wl_surface();
            surface.clone()
        });
        if self.focused != Some(window)
            && let (Some(surface), Some(keyboard)) = (surface, self.seat.get_keyboard())
        {
            keyboard.set_focus(self, Some(surface), SERIAL_COUNTER.next_serial());
        }
    }

    /// Tells the program which keys are held, without pressing them in a page.
    fn hold(&mut self, held: Modifiers) {
        let state = ModifiersState {
            alt: held.alt,
            ctrl: held.control,
            logo: held.meta,
            shift: held.shift,
            ..ModifiersState::default()
        };
        let (Some(keyboard), Some(window)) = (self.seat.get_keyboard(), self.focused) else {
            return;
        };
        if keyboard.set_modifier_state(state) != 0
            && let Some(window) = self.windows.get(&window)
        {
            let surface = window.surface.wl_surface().clone();
            let (seat, state) = (self.seat.clone(), keyboard.modifier_state());
            surface.modifiers(&seat, self, state, SERIAL_COUNTER.next_serial());
        }
    }

    fn point(&mut self, id: WindowId, at: Point, what: Pointer) {
        let (Some(window), Some(pointer)) = (self.windows.get(&id), self.seat.get_pointer()) else {
            return;
        };
        let popup = window.popups.iter().rev().find_map(|popup| {
            let shown = popup.shown.as_ref()?;
            let place = popup.place.contains((at.x as i32, at.y as i32));
            place.then(|| (popup.surface.wl_surface().clone(), shown.at))
        });
        let (surface, origin) =
            popup.unwrap_or_else(|| (window.surface.wl_surface().clone(), Point::default()));
        self.pointed = Some(id);

        let time = self.time();
        let motion = MotionEvent {
            location: (at.x, at.y).into(),
            serial: SERIAL_COUNTER.next_serial(),
            time,
        };
        pointer.motion(self, Some((surface, (origin.x, origin.y).into())), &motion);
        pointer.frame(self);
        let (button, state) = match what {
            Pointer::Move => return,
            Pointer::Press(button) => (button, ButtonState::Pressed),
            Pointer::Release(button) => (button, ButtonState::Released),
            Pointer::Wheel { right, down } => {
                let mut frame = AxisFrame::new(time).source(AxisSource::Wheel);
                for (axis, notches) in [(Axis::Horizontal, right), (Axis::Vertical, down)] {
                    if notches != 0.0 {
                        // Programs follow the 120ths of a notch. The older value goes with them.
                        frame = frame
                            .v120(axis, (notches * 120.0).round() as i32)
                            .value(axis, notches * 10.0);
                    }
                }
                pointer.axis(self, frame);
                pointer.frame(self);
                return;
            }
        };
        // Numbered as in the kernel's list of input codes.
        let button = match button {
            Button::Left => 0x110,
            Button::Right => 0x111,
            Button::Middle => 0x112,
        };
        let event = ButtonEvent {
            serial: SERIAL_COUNTER.next_serial(),
            time,
            button,
            state,
        };
        pointer.button(self, &event);
        pointer.frame(self);
    }

    fn press(&mut self, key: MenuKey) {
        let Some(keyboard) = self.seat.get_keyboard() else {
            return;
        };
        let code: u32 = match key {
            MenuKey::Escape => 1,
            MenuKey::Enter => 28,
            MenuKey::Home => 102,
            MenuKey::Up => 103,
            MenuKey::PageUp => 104,
            MenuKey::Left => 105,
            MenuKey::Right => 106,
            MenuKey::End => 107,
            MenuKey::Down => 108,
            MenuKey::PageDown => 109,
        };
        for state in [KeyState::Pressed, KeyState::Released] {
            let (serial, time) = (SERIAL_COUNTER.next_serial(), self.time());
            // Keyboard layouts number keys eight above the kernel's codes.
            keyboard.input::<(), _>(self, (code + 8).into(), state, serial, time, |_, _, _| {
                FilterResult::Forward
            });
        }
    }

    fn then(&mut self, window: WindowId, deed: Deed) {
        if !self.asked.is_empty() {
            self.asked_later.push(deed);
        } else if let Some(window) = self.windows.get(&window)
            && ask(&window.surface.client())
        {
            self.asked.push(deed);
        } else {
            deed();
        }
    }

    /// Reads what the program has just copied, if it has.
    pub fn fetch_copied(&mut self) {
        let Some(kind) = self.copied.take() else {
            return;
        };
        let Ok((reads, writes)) = rustix::pipe::pipe() else {
            return;
        };
        if request_data_device_client_selection(&self.seat, kind, writes).is_err() {
            return;
        }
        let shared = self.shared.clone();
        // The program sends it whenever it likes, or never.
        let _ = thread::Builder::new()
            .name("clipboard".into())
            .spawn(move || {
                let mut text = Vec::new();
                let read = File::from(reads).take(COPY_LIMIT).read_to_end(&mut text);
                if read.is_ok() && !text.is_empty() {
                    let text = String::from_utf8_lossy(&text).into_owned();
                    shared.tell(Change::Copied(text));
                }
            });
    }

    /// Milliseconds since the display was opened, as events count them.
    fn time(&self) -> u32 {
        self.opened.elapsed().as_millis() as u32
    }

    fn window_of(&self, surface: &WlSurface) -> Option<WindowId> {
        self.windows
            .iter()
            .find(|(_, window)| {
                window.surface.wl_surface() == surface
                    || window
                        .popups
                        .iter()
                        .any(|popup| popup.surface.wl_surface() == surface)
            })
            .map(|(id, _)| *id)
    }

    fn change(&self, window: WindowId, change: impl FnOnce(&mut Screen)) {
        if let Some(screen) = self.shared.screens().get_mut(&window) {
            change(screen);
        }
        self.shared.tell(Change::Drawn(window));
    }

    fn show_popups(&self, id: WindowId) {
        let popups = self.windows.get(&id).into_iter().flat_map(|window| {
            let shown = |popup: &PopupWindow| popup.shown.clone();
            window.popups.iter().filter_map(shown)
        });
        let popups = popups.collect();
        self.change(id, |screen| screen.popups = popups);
    }

    /// Shows text that is being composed in the focused field.
    fn compose_nothing(&self) {
        for input in &self.text_inputs {
            input.object.preedit_string(Some(String::new()), 0, 0);
            input.object.done(input.commits);
        }
    }
}

impl Window {
    /// Finds the place of a popup that is in the list, and tells the program.
    fn place(&mut self, surface: &PopupSurface, positioner: PositionerState) {
        let parent = surface.get_parent_surface();
        let mut popups = self.popups.iter();
        // A popup may open from another one. Its place is then counted from there.
        let outer = popups.find(|popup| Some(popup.surface.wl_surface()) == parent.as_ref());
        let from = outer.map(|popup| popup.place.loc).unwrap_or_default();
        // It has to fit into the window, because nothing outside is shown.
        let mut inside = room(self.size);
        inside.loc -= from;
        let mut place = positioner.get_unconstrained_geometry(inside);
        surface.with_pending_state(|state| state.geometry = place);
        place.loc += from;
        if let Some(popup) = self
            .popups
            .iter_mut()
            .find(|popup| popup.surface == *surface)
        {
            popup.place = place;
        }
    }
}

fn room(size: Size) -> Rectangle<i32, Logical> {
    Rectangle::from_size((size.width as i32, size.height as i32).into())
}

fn set_scale(surface: &WlSurface, scale: f64) {
    with_states(surface, |states| {
        with_fractional_scale(states, |fraction| fraction.set_preferred_scale(scale));
    });
}

/// Lets the program answer when it has taken in everything until now. Fails if it has gone.
fn ask(program: &ShellClient) -> bool {
    program.send_ping(SERIAL_COUNTER.next_serial()).is_ok()
}

/// Tells the program that its last picture was shown, so that it can draw the next.
fn shown(surface: &WlSurface, time: u32) {
    with_states(surface, |states| {
        let mut attributes = states.cached_state.get::<SurfaceAttributes>();
        for callback in attributes.current().frame_callbacks.drain(..) {
            callback.done(time);
        }
    });
}

/// Copies a finished picture out of the memory shared with the program.
fn copy(buffer: &WlBuffer, opaque: bool) -> Option<Picture> {
    with_buffer_contents(buffer, |start, length, layout| {
        let mut pixels = pixels(start, length, layout)?;
        for pixel in pixels.as_chunks_mut::<4>().0 {
            match pixel[3] {
                255 => {}
                _ if opaque || layout.format == wl_shm::Format::Xrgb8888 => pixel[3] = 255,
                0 => {}
                // Wayland multiplies colours by their opacity.
                opacity => {
                    for colour in &mut pixel[..3] {
                        *colour = (u16::from(*colour) * 255 / u16::from(opacity)).min(255) as u8;
                    }
                }
            }
        }
        Some(Picture {
            width: layout.width as u32,
            height: layout.height as u32,
            pixels,
        })
    })
    .ok()?
}

/// The rows of a buffer without the gaps between them. `None` if it is not laid out as it claims.
fn pixels(start: *const u8, length: usize, layout: BufferData) -> Option<Vec<u8>> {
    let known = [wl_shm::Format::Argb8888, wl_shm::Format::Xrgb8888];
    let offset = usize::try_from(layout.offset).ok()?;
    let stride = usize::try_from(layout.stride).ok()?;
    let height = usize::try_from(layout.height).ok()?;
    let row = usize::try_from(layout.width).ok()?.checked_mul(4)?;
    let end = stride.checked_mul(height)?.checked_add(offset)?;
    if !known.contains(&layout.format) || row > stride || end > length {
        return None;
    }
    #[expect(unsafe_code, reason = "shared memory is only reachable by address")]
    // SAFETY: `end` lies within the `length` bytes that are mapped at `start` for as long as this
    // runs. The program has handed the buffer over and leaves it alone until it is released.
    let memory = unsafe { std::slice::from_raw_parts(start.add(offset), end - offset) };
    let rows = memory.chunks(stride.max(1)).map(|line| &line[..row]);
    Some(rows.collect::<Vec<_>>().concat())
}

impl CompositorHandler for Desk {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        let guest = client.get_data::<Guest>();
        &guest.expect("the only client was given this").0
    }

    fn commit(&mut self, surface: &WlSurface) {
        let (buffer, geometry) = with_states(surface, |states| {
            let mut attributes = states.cached_state.get::<SurfaceAttributes>();
            let mut cached = states.cached_state.get::<SurfaceCachedState>();
            let geometry = cached.current().geometry;
            (attributes.current().buffer.take(), geometry)
        });
        let time = self.time();
        let Some(id) = self.window_of(surface) else {
            // Something without a window, such as a cursor. It is never shown.
            if let Some(BufferAssignment::NewBuffer(buffer)) = buffer {
                buffer.release();
            }
            shown(surface, time);
            return;
        };
        let window = self.windows.get_mut(&id).expect("it was just found");
        set_scale(surface, window.size.scale);
        let Some(BufferAssignment::NewBuffer(buffer)) = buffer else {
            if window.awake > 0 {
                shown(surface, time);
            }
            return;
        };

        let popup = window
            .popups
            .iter_mut()
            .find(|popup| popup.surface.wl_surface() == surface);
        let picture = copy(&buffer, popup.is_none()).map(Arc::new);
        let is_popup = popup.is_some();
        if let (Some(popup), Some(picture)) = (popup, &picture) {
            let shadow = geometry.unwrap_or_default().loc;
            let corner = popup.place.loc - shadow;
            popup.shown = Some(Popup {
                at: Point {
                    x: corner.x.into(),
                    y: corner.y.into(),
                },
                picture: picture.clone(),
            });
        }
        if window.awake > 0 {
            buffer.release();
            shown(surface, time);
        } else {
            window.kept.push(buffer);
        }
        // A program that knows its size may still go back to one of its own, for instance when it
        // has asked for something else at the same moment.
        let wanted = Some(room(window.size).size);
        let is_told = window.surface.current_state().size == wanted;
        if !is_popup && is_told && geometry.is_some_and(|taken| Some(taken.size) != wanted) {
            window.surface.send_configure();
        }
        if is_popup {
            self.show_popups(id);
        } else if picture.is_some() {
            self.change(id, |screen| screen.picture = picture);
        }
    }
}

impl XdgShellHandler for Desk {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.shell
    }

    fn client_pong(&mut self, program: ShellClient) {
        self.asked.drain(..).for_each(|deed| deed());
        if !self.asked_later.is_empty() && ask(&program) {
            std::mem::swap(&mut self.asked, &mut self.asked_later);
        }
    }

    /// Browsers hide their own tabs and address bar in full screen.
    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        surface.with_pending_state(|state| {
            state.states.set(xdg_toplevel::State::Activated);
            state.states.set(xdg_toplevel::State::Fullscreen);
            state.size = Some(room(UNSEEN).size);
        });
        surface.send_configure();
        self.last_window += 1;
        let id = WindowId(self.last_window);
        let window = Window {
            surface,
            size: UNSEEN,
            awake: 0,
            kept: Vec::new(),
            popups: Vec::new(),
        };
        self.windows.insert(id, window);
        self.shared.screens().insert(id, Screen::default());
    }

    fn title_changed(&mut self, surface: ToplevelSurface) {
        if let Some(window) = self.window_of(surface.wl_surface()) {
            self.shared.tell(Change::Titled(window));
        }
    }

    fn toplevel_destroyed(&mut self, surface: ToplevelSurface) {
        if let Some(id) = self.window_of(surface.wl_surface()) {
            self.windows.remove(&id);
            self.shared.screens().remove(&id);
        }
    }

    /// The window stays as it is, and the program has to be told so.
    fn unfullscreen_request(&mut self, surface: ToplevelSurface) {
        surface.send_configure();
        if let Some(window) = self.window_of(surface.wl_surface()) {
            self.shared.tell(Change::WantsLess(window));
        }
    }

    fn new_popup(&mut self, surface: PopupSurface, positioner: PositionerState) {
        let parent = surface.get_parent_surface();
        let Some(id) = parent.as_ref().and_then(|parent| self.window_of(parent)) else {
            return;
        };
        let window = self.windows.get_mut(&id).expect("it was just found");
        window.popups.push(PopupWindow {
            surface: surface.clone(),
            place: Rectangle::default(),
            shown: None,
        });
        window.place(&surface, positioner);
        // Fails only if the program was already told, which has not happened yet.
        let _ = surface.send_configure();
    }

    fn popup_destroyed(&mut self, surface: PopupSurface) {
        let Some(id) = self.window_of(surface.wl_surface()) else {
            return;
        };
        if let Some(window) = self.windows.get_mut(&id) {
            window.popups.retain(|popup| popup.surface != surface);
        }
        self.show_popups(id);
    }

    /// Lists and menus close by themselves when the user presses elsewhere.
    fn grab(&mut self, _surface: PopupSurface, _seat: WlSeat, _serial: Serial) {}

    fn reposition_request(&mut self, surface: PopupSurface, place: PositionerState, token: u32) {
        let id = self.window_of(surface.wl_surface());
        if let Some(window) = id.and_then(|id| self.windows.get_mut(&id)) {
            window.place(&surface, place);
            surface.send_repositioned(token);
        }
    }
}

impl SeatHandler for Desk {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<Self> {
        &mut self.seats
    }

    fn focus_changed(&mut self, seat: &Seat<Self>, surface: Option<&WlSurface>) {
        let before = self.focused.and_then(|window| self.windows.get(&window));
        for input in &self.text_inputs {
            if let Some(before) = before {
                input.object.leave(before.surface.wl_surface());
            }
            if let Some(surface) = surface {
                input.object.enter(surface);
            }
        }
        self.focused = surface.and_then(|surface| self.window_of(surface));
        // The clipboard is open to the window the user types in.
        let client = surface.and_then(|surface| surface.client());
        set_data_device_focus(&self.display, seat, client);
    }

    fn cursor_image(&mut self, _seat: &Seat<Self>, image: CursorImageStatus) {
        let name = match image {
            CursorImageStatus::Named(cursor) => cursor.name(),
            CursorImageStatus::Hidden => "none",
            // A page's own picture. Its shape says nothing that the user needs.
            CursorImageStatus::Surface(_) => "default",
        };
        if let Some(window) = self.pointed {
            self.change(window, |screen| screen.cursor = name);
        }
    }
}

impl SelectionHandler for Desk {
    type SelectionUserData = Arc<str>;

    fn new_selection(
        &mut self,
        target: SelectionTarget,
        source: Option<SelectionSource>,
        _seat: Seat<Self>,
    ) {
        let kinds = source.map(|source| source.mime_types()).unwrap_or_default();
        if target == SelectionTarget::Clipboard {
            let text = TEXT.iter().find(|kind| kinds.iter().any(|it| it == *kind));
            self.copied = text.map(|kind| (*kind).to_owned());
        }
    }

    fn send_selection(
        &mut self,
        _target: SelectionTarget,
        _kind: String,
        to: OwnedFd,
        _seat: Seat<Self>,
        text: &Arc<str>,
    ) {
        let text = text.clone();
        // The program reads it whenever it likes, or never.
        let _ = thread::Builder::new()
            .name("clipboard".into())
            .spawn(move || File::from(to).write_all(text.as_bytes()));
    }
}

impl GlobalDispatch<ZwpTextInputManagerV3, ()> for Desk {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        manager: New<ZwpTextInputManagerV3>,
        (): &(),
        data: &mut DataInit<'_, Self>,
    ) {
        data.init(manager, ());
    }
}

impl Dispatch<ZwpTextInputManagerV3, ()> for Desk {
    fn request(
        desk: &mut Self,
        _: &Client,
        _: &ZwpTextInputManagerV3,
        request: zwp_text_input_manager_v3::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        if let zwp_text_input_manager_v3::Request::GetTextInput { id, .. } = request {
            desk.text_inputs.push(TextInput {
                object: data.init(id, ()),
                commits: 0,
                entered: false,
            });
        }
    }
}

/// Only the place of the text cursor is of interest. Text itself takes another way.
impl Dispatch<ZwpTextInputV3, ()> for Desk {
    fn request(
        desk: &mut Self,
        _: &Client,
        object: &ZwpTextInputV3,
        request: zwp_text_input_v3::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        use zwp_text_input_v3::Request;

        let mut inputs = desk.text_inputs.iter_mut();
        let Some(input) = inputs.find(|input| input.object == *object) else {
            return;
        };
        let caret = match request {
            Request::Enable => {
                input.entered = true;
                return;
            }
            Request::Commit => {
                input.commits += 1;
                // Chrome says where the text cursor of a new field is only once something is
                // composed there. Nothing is enough, and the page does not notice.
                if std::mem::take(&mut input.entered) {
                    desk.compose_nothing();
                }
                return;
            }
            Request::Destroy => {
                desk.text_inputs.retain(|input| input.object != *object);
                return;
            }
            Request::Disable => None,
            Request::SetCursorRectangle {
                x,
                y,
                width,
                height,
            } => (height > 0).then_some(Rect {
                at: Point {
                    x: x.into(),
                    y: y.into(),
                },
                width: width.into(),
                height: height.into(),
            }),
            _ => return,
        };
        if let Some(window) = desk.focused {
            desk.change(window, |screen| screen.caret = caret);
        }
    }
}

#[derive(Default)]
struct Guest(CompositorClientState);

impl ClientData for Guest {
    fn initialized(&self, _client: ClientId) {}
    fn disconnected(&self, _client: ClientId, _reason: DisconnectReason) {}
}

impl ShmHandler for Desk {
    fn shm_state(&self) -> &ShmState {
        &self.shm
    }
}

impl BufferHandler for Desk {
    fn buffer_destroyed(&mut self, buffer: &WlBuffer) {
        for window in self.windows.values_mut() {
            window.kept.retain(|kept| kept != buffer);
        }
    }
}

impl DataDeviceHandler for Desk {
    fn data_device_state(&self) -> &DataDeviceState {
        &self.data
    }
}

impl TabletSeatHandler for Desk {}
impl FractionalScaleHandler for Desk {}
impl ClientDndGrabHandler for Desk {}
impl ServerDndGrabHandler for Desk {}
impl OutputHandler for Desk {}

delegate_compositor!(Desk);
delegate_xdg_shell!(Desk);
delegate_shm!(Desk);
delegate_seat!(Desk);
delegate_data_device!(Desk);
delegate_output!(Desk);
delegate_cursor_shape!(Desk);
delegate_viewporter!(Desk);
delegate_fractional_scale!(Desk);
