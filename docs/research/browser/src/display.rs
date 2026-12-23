//! A private Wayland display whose only client is the browser and whose only screen is this program.
//!
//! The browser runs as an ordinary visible program and hands over finished pixels: no picture codec,
//! and its lists, cursors and input method work as on any desktop.

use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex, MutexGuard, mpsc},
    time::{Duration, Instant},
};

use smithay::{
    backend::input::{Axis, AxisSource, ButtonState, KeyState},
    delegate_compositor, delegate_cursor_shape, delegate_data_device, delegate_fractional_scale,
    delegate_output, delegate_seat, delegate_shm, delegate_viewporter, delegate_xdg_shell,
    input::{
        Seat, SeatHandler, SeatState,
        keyboard::FilterResult,
        pointer::{AxisFrame, ButtonEvent, CursorImageStatus, MotionEvent},
    },
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    reexports::{
        wayland_protocols::{
            wp::text_input::zv3::server::{
                zwp_text_input_manager_v3::{self, ZwpTextInputManagerV3},
                zwp_text_input_v3::{self, ZwpTextInputV3},
            },
            xdg::shell::server::xdg_toplevel,
        },
        wayland_server::{
            Client, DataInit, Dispatch, Display as Wayland, DisplayHandle, GlobalDispatch,
            ListeningSocket, New, Resource,
            backend::{ClientData, ClientId, DisconnectReason, ObjectId},
            protocol::{
                wl_buffer::WlBuffer, wl_output::WlOutput, wl_seat::WlSeat, wl_shm,
                wl_surface::WlSurface,
            },
        },
    },
    utils::{Rectangle, SERIAL_COUNTER, Serial, Transform},
    wayland::{
        buffer::BufferHandler,
        compositor::{
            BufferAssignment, CompositorClientState, CompositorHandler, CompositorState,
            SurfaceAttributes, TraversalAction, with_states, with_surface_tree_downward,
        },
        cursor_shape::CursorShapeManagerState,
        fractional_scale::{
            FractionalScaleHandler, FractionalScaleManagerState, with_fractional_scale,
        },
        output::OutputHandler,
        selection::{
            SelectionHandler,
            data_device::{
                ClientDndGrabHandler, DataDeviceHandler, DataDeviceState, ServerDndGrabHandler,
            },
        },
        shell::xdg::{
            PopupSurface, PositionerState, SurfaceCachedState, ToplevelSurface, XdgShellHandler,
            XdgShellState, XdgToplevelSurfaceData,
        },
        shm::{ShmHandler, ShmState, with_buffer_contents},
        tablet_manager::TabletSeatHandler,
        viewporter::ViewporterState,
    },
};
use tokio::sync::watch;

use crate::frames::Picture;

pub type WindowId = u32;

const REFRESH: Duration = Duration::from_micros(16_667);

pub struct Window {
    pub id: WindowId,
    pub title: String,
    pub picture: Option<Picture>,
    pub pictures: u32,
    surface: ToplevelSurface,
}

/// A list, menu or bubble the browser shows over a window, placed in the window's logical pixels.
pub struct Popup {
    pub over: WindowId,
    pub at: (i32, i32),
    pub picture: Option<Picture>,
    surface: PopupSurface,
}

#[derive(Default)]
pub struct Screen {
    pub windows: Vec<Window>,
    pub popups: Vec<Popup>,
    pub cursor: String,
    /// Where the page draws its caret: x, y, width and height in logical pixels.
    pub caret: Option<(i32, i32, i32, i32)>,
}

impl Screen {
    pub fn window(&self, id: WindowId) -> Option<&Window> {
        self.windows.iter().find(|window| window.id == id)
    }
}

/// Linux input codes of the mouse buttons.
pub const LEFT: u32 = 0x110;
pub const RIGHT: u32 = 0x111;

pub enum Command {
    Press {
        window: WindowId,
        x: f64,
        y: f64,
        button: u32,
    },
    /// Turns the wheel by this many notches over the last place the pointer moved to.
    Scroll {
        notches: f64,
    },
    Move {
        window: WindowId,
        x: f64,
        y: f64,
    },
    /// Keys by their Linux input codes, held together and then released.
    Keys {
        window: WindowId,
        codes: Vec<u32>,
    },
    Compose(String),
    Commit(String),
    Resize {
        window: WindowId,
        width: i32,
        height: i32,
    },
}

#[derive(Clone)]
pub struct Display {
    screen: Arc<Mutex<Screen>>,
    commands: mpsc::Sender<Command>,
    changed: Arc<watch::Sender<()>>,
}

impl Display {
    /// Opens the display on a socket at `socket` and serves it on a thread of its own.
    pub fn open(socket: &Path, size: (i32, i32), scale: f64) -> Self {
        let listening =
            ListeningSocket::bind_absolute(socket.to_owned()).expect("the socket is free");
        let (commands, received) = mpsc::channel();
        let display = Self {
            screen: Arc::default(),
            commands,
            changed: Arc::new(watch::channel(()).0),
        };
        let serving = display.clone();
        std::thread::spawn(move || serve(&listening, &serving, &received, size, scale));
        display
    }

    pub fn screen(&self) -> MutexGuard<'_, Screen> {
        self.screen.lock().unwrap()
    }

    pub fn send(&self, command: Command) {
        self.commands
            .send(command)
            .expect("the display is served until the program ends");
    }

    /// Tells its receiver after every change of the screen.
    pub fn changes(&self) -> watch::Receiver<()> {
        self.changed.subscribe()
    }

    pub async fn until<T>(
        &self,
        within: Duration,
        ready: impl Fn(&Screen) -> Option<T>,
    ) -> Option<T> {
        let mut changes = self.changes();
        tokio::time::timeout(within, async {
            loop {
                changes.mark_unchanged();
                if let Some(found) = ready(&self.screen()) {
                    return Some(found);
                }
                changes.changed().await.ok()?;
            }
        })
        .await
        .unwrap_or_default()
    }
}

struct Desk {
    display: Display,
    compositor: CompositorState,
    shell: XdgShellState,
    shm: ShmState,
    seats: SeatState<Self>,
    data: DataDeviceState,
    size: (i32, i32),
    scale: f64,
    next_window: WindowId,
    text_inputs: Vec<TextInput>,
}

struct TextInput {
    object: ZwpTextInputV3,
    commits: u32,
    /// The browser has just moved to another text field.
    entered: bool,
}

impl Desk {
    fn change(&self, change: impl FnOnce(&mut Screen)) {
        change(&mut self.display.screen());
        self.display.changed.send_replace(());
    }

    /// Sends text to the focused field: unfinished text to show, or finished text to insert.
    fn write(&self, text: &str, finished: bool) {
        for input in &self.text_inputs {
            let end = text.len() as i32;
            if finished {
                input.object.commit_string(Some(text.to_owned()));
            } else {
                input.object.preedit_string(Some(text.to_owned()), end, end);
            }
            input.object.done(input.commits);
        }
    }
}

impl BufferHandler for Desk {
    fn buffer_destroyed(&mut self, _buffer: &WlBuffer) {}
}

impl XdgShellHandler for Desk {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.shell
    }

    /// Every window is full screen, where the browser hides its own tabs and address bar.
    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        surface.with_pending_state(|state| {
            state.states.set(xdg_toplevel::State::Activated);
            state.states.set(xdg_toplevel::State::Fullscreen);
            state.size = Some(self.size.into());
        });
        surface.send_configure();
        self.next_window += 1;
        let id = self.next_window;
        self.change(|screen| {
            screen.windows.push(Window {
                id,
                title: String::new(),
                picture: None,
                pictures: 0,
                surface,
            })
        });
    }

    fn title_changed(&mut self, surface: ToplevelSurface) {
        let title = with_states(surface.wl_surface(), |states| {
            states
                .data_map
                .get::<XdgToplevelSurfaceData>()
                .and_then(|data| data.lock().unwrap().title.clone())
        });
        self.change(|screen| {
            if let Some(window) = screen
                .windows
                .iter_mut()
                .find(|window| window.surface == surface)
            {
                window.title = title.unwrap_or_default();
            }
        });
    }

    fn toplevel_destroyed(&mut self, surface: ToplevelSurface) {
        self.change(|screen| screen.windows.retain(|window| window.surface != surface));
    }

    /// The browser leaves full screen before it can be minimized, which is how an unseen page is stopped.
    fn unfullscreen_request(&mut self, surface: ToplevelSurface) {
        surface.with_pending_state(|state| state.states.unset(xdg_toplevel::State::Fullscreen));
        surface.send_configure();
    }

    fn fullscreen_request(&mut self, surface: ToplevelSurface, _output: Option<WlOutput>) {
        surface.with_pending_state(|state| state.states.set(xdg_toplevel::State::Fullscreen));
        surface.send_configure();
    }

    fn new_popup(&mut self, surface: PopupSurface, positioner: PositionerState) {
        let Some(parent) = surface.get_parent_surface() else {
            return;
        };
        self.change(|screen| {
            // A popup may open from another popup; it then moves with that one.
            let from_popup = screen
                .popups
                .iter()
                .find(|popup| *popup.surface.wl_surface() == parent)
                .map(|popup| (popup.over, popup.at));
            let from_window = screen
                .windows
                .iter()
                .find(|window| *window.surface.wl_surface() == parent)
                .map(|window| (window.id, (0, 0)));
            let Some((over, (x, y))) = from_popup.or(from_window) else {
                return;
            };
            // Placed inside the window, because nothing can be drawn outside the pane.
            let inside = screen
                .window(over)
                .and_then(|window| window.surface.current_state().size)
                .map(|size| Rectangle::new((-x, -y).into(), size));
            let place = inside.map_or_else(
                || positioner.get_geometry(),
                |inside| positioner.get_unconstrained_geometry(inside),
            );
            surface.with_pending_state(|state| state.geometry = place);
            let _ = surface.send_configure();
            screen.popups.push(Popup {
                over,
                at: (x + place.loc.x, y + place.loc.y),
                picture: None,
                surface,
            });
        });
    }

    fn popup_destroyed(&mut self, surface: PopupSurface) {
        self.change(|screen| screen.popups.retain(|popup| popup.surface != surface));
    }

    fn grab(&mut self, _surface: PopupSurface, _seat: WlSeat, _serial: Serial) {}

    fn reposition_request(
        &mut self,
        surface: PopupSurface,
        positioner: PositionerState,
        token: u32,
    ) {
        let place = positioner.get_geometry();
        surface.with_pending_state(|state| state.geometry = place);
        surface.send_repositioned(token);
    }
}

impl CompositorHandler for Desk {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        &client
            .get_data::<Guest>()
            .expect("every client is given this data")
            .0
    }

    fn commit(&mut self, surface: &WlSurface) {
        let (buffer, shadow) = with_states(surface, |states| {
            with_fractional_scale(states, |fraction| fraction.set_preferred_scale(self.scale));
            let shadow = states
                .cached_state
                .get::<SurfaceCachedState>()
                .current()
                .geometry
                .map_or((0, 0), |inner| (inner.loc.x, inner.loc.y));
            (
                states
                    .cached_state
                    .get::<SurfaceAttributes>()
                    .current()
                    .buffer
                    .take(),
                shadow,
            )
        });
        let Some(BufferAssignment::NewBuffer(buffer)) = buffer else {
            return;
        };
        // The picture is copied, so the browser gets its buffer back at once.
        let picture = with_buffer_contents(&buffer, |start, length, layout| {
            let (width, height, stride) = (
                layout.width as usize,
                layout.height as usize,
                layout.stride as usize,
            );
            let offset = layout.offset as usize;
            if !matches!(
                layout.format,
                wl_shm::Format::Argb8888 | wl_shm::Format::Xrgb8888
            ) || offset + stride * height > length
            {
                return None;
            }
            let mut pixels = Vec::with_capacity(width * height * 4);
            for row in 0..height {
                // SAFETY: the row lies inside the pool, checked above, and the browser leaves a buffer
                // alone between handing it over and getting it back.
                pixels.extend_from_slice(unsafe {
                    std::slice::from_raw_parts(start.add(offset + row * stride), width * 4)
                });
            }
            Some(Picture {
                width,
                height,
                bytes_per_pixel: 4,
                pixels,
            })
        });
        buffer.release();
        let Ok(Some(picture)) = picture else { return };
        self.change(|screen| {
            if let Some(window) = screen
                .windows
                .iter_mut()
                .find(|window| window.surface.wl_surface() == surface)
            {
                window.picture = Some(picture);
                window.pictures += 1;
            } else if let Some(popup) = screen
                .popups
                .iter_mut()
                .find(|popup| popup.surface.wl_surface() == surface)
            {
                if popup.picture.is_none() {
                    popup.at = (popup.at.0 - shadow.0, popup.at.1 - shadow.1);
                }
                popup.picture = Some(picture);
            }
        });
    }
}

impl ShmHandler for Desk {
    fn shm_state(&self) -> &ShmState {
        &self.shm
    }
}

impl SeatHandler for Desk {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<Self> {
        &mut self.seats
    }

    fn focus_changed(&mut self, _seat: &Seat<Self>, focused: Option<&WlSurface>) {
        for input in &self.text_inputs {
            if let Some(surface) = focused {
                input.object.enter(surface);
            }
        }
    }

    fn cursor_image(&mut self, _seat: &Seat<Self>, image: CursorImageStatus) {
        self.change(|screen| {
            screen.cursor = match image {
                CursorImageStatus::Named(name) => name.name().to_owned(),
                CursorImageStatus::Surface(_) => "a picture".to_owned(),
                CursorImageStatus::Hidden => "none".to_owned(),
            }
        });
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
        let Some(input) = desk
            .text_inputs
            .iter_mut()
            .find(|input| input.object == *object)
        else {
            return;
        };
        match request {
            zwp_text_input_v3::Request::Enable => input.entered = true,
            zwp_text_input_v3::Request::Disable => desk.change(|screen| screen.caret = None),
            zwp_text_input_v3::Request::SetCursorRectangle {
                x,
                y,
                width,
                height,
            } => {
                desk.change(|screen| screen.caret = Some((x, y, width, height)));
            }
            zwp_text_input_v3::Request::Commit => {
                input.commits += 1;
                // The browser says where the caret of a new field is only once text is composed there.
                // Empty text makes it say so, and the page notices nothing.
                if std::mem::take(&mut input.entered) {
                    desk.write("", false);
                }
            }
            zwp_text_input_v3::Request::Destroy => {
                desk.text_inputs.retain(|input| input.object != *object)
            }
            _ => {}
        }
    }
}

impl TabletSeatHandler for Desk {}
impl FractionalScaleHandler for Desk {}
impl SelectionHandler for Desk {
    type SelectionUserData = ();
}
impl DataDeviceHandler for Desk {
    fn data_device_state(&self) -> &DataDeviceState {
        &self.data
    }
}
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

#[derive(Default)]
struct Guest(CompositorClientState);

impl ClientData for Guest {
    fn initialized(&self, _client: ClientId) {}
    fn disconnected(&self, _client: ClientId, _reason: DisconnectReason) {}
}

fn serve(
    socket: &ListeningSocket,
    shown: &Display,
    commands: &mpsc::Receiver<Command>,
    size: (i32, i32),
    scale: f64,
) {
    let mut wayland = Wayland::<Desk>::new().expect("a display");
    let handle = wayland.handle();
    let mut seats = SeatState::new();
    let mut seat = seats.new_wl_seat(&handle, "mia");
    let pointer = seat.add_pointer();
    let keyboard = seat
        .add_keyboard(Default::default(), 400, 40)
        .expect("the default keyboard layout");
    let output = Output::new(
        "mia".into(),
        PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::None,
            make: "mia".into(),
            model: "pane".into(),
        },
    );
    output.create_global::<Desk>(&handle);
    let physical = (f64::from(size.0) * scale, f64::from(size.1) * scale);
    let mode = Mode {
        size: (physical.0 as i32, physical.1 as i32).into(),
        refresh: 60_000,
    };
    output.change_current_state(
        Some(mode),
        Some(Transform::Normal),
        Some(Scale::Fractional(scale)),
        Some((0, 0).into()),
    );
    handle.create_global::<Desk, ZwpTextInputManagerV3, ()>(1, ());
    CursorShapeManagerState::new::<Desk>(&handle);
    FractionalScaleManagerState::new::<Desk>(&handle);
    ViewporterState::new::<Desk>(&handle);
    let mut desk = Desk {
        display: shown.clone(),
        compositor: CompositorState::new::<Desk>(&handle),
        shell: XdgShellState::new::<Desk>(&handle),
        shm: ShmState::new::<Desk>(&handle, vec![]),
        data: DataDeviceState::new::<Desk>(&handle),
        seats,
        size,
        scale,
        next_window: 0,
        text_inputs: vec![],
    };
    let begun = Instant::now();
    let mut drawn: HashMap<ObjectId, Instant> = HashMap::new();
    loop {
        while let Ok(Some(stream)) = socket.accept() {
            let _ = wayland
                .handle()
                .insert_client(stream, Arc::new(Guest::default()));
        }
        wayland
            .dispatch_clients(&mut desk)
            .expect("the display works");
        let time = begun.elapsed().as_millis() as u32;
        let surface_of = |id: WindowId| {
            shown
                .screen()
                .window(id)
                .map(|window| window.surface.clone())
        };
        while let Ok(command) = commands.try_recv() {
            match command {
                Command::Press { window, x, y, .. } | Command::Move { window, x, y } => {
                    let Some(surface) =
                        surface_of(window).map(|window| window.wl_surface().clone())
                    else {
                        continue;
                    };
                    keyboard.set_focus(
                        &mut desk,
                        Some(surface.clone()),
                        SERIAL_COUNTER.next_serial(),
                    );
                    let motion = MotionEvent {
                        location: (x, y).into(),
                        serial: SERIAL_COUNTER.next_serial(),
                        time,
                    };
                    pointer.motion(&mut desk, Some((surface, (0.0, 0.0).into())), &motion);
                    pointer.frame(&mut desk);
                    if let Command::Press { button, .. } = command {
                        for state in [ButtonState::Pressed, ButtonState::Released] {
                            pointer.button(
                                &mut desk,
                                &ButtonEvent {
                                    serial: SERIAL_COUNTER.next_serial(),
                                    time,
                                    button,
                                    state,
                                },
                            );
                            pointer.frame(&mut desk);
                        }
                    }
                }
                Command::Scroll { notches } => {
                    // The browser follows the 120ths of a notch; the protocol wants the plain value beside them.
                    let wheel = AxisFrame::new(time)
                        .source(AxisSource::Wheel)
                        .v120(Axis::Vertical, (notches * 120.0).round() as i32)
                        .value(Axis::Vertical, notches * 10.0);
                    pointer.axis(&mut desk, wheel);
                    pointer.frame(&mut desk);
                }
                Command::Keys { window, codes } => {
                    let Some(surface) =
                        surface_of(window).map(|window| window.wl_surface().clone())
                    else {
                        continue;
                    };
                    keyboard.set_focus(&mut desk, Some(surface), SERIAL_COUNTER.next_serial());
                    let pressed = codes.iter().map(|code| (code, KeyState::Pressed));
                    let released = codes.iter().rev().map(|code| (code, KeyState::Released));
                    for (code, state) in pressed.chain(released) {
                        // The key map numbers keys eight above the kernel's codes.
                        keyboard.input::<(), _>(
                            &mut desk,
                            (code + 8).into(),
                            state,
                            SERIAL_COUNTER.next_serial(),
                            time,
                            |_, _, _| FilterResult::Forward,
                        );
                    }
                }
                Command::Compose(text) => desk.write(&text, false),
                Command::Commit(text) => desk.write(&text, true),
                Command::Resize {
                    window,
                    width,
                    height,
                } => {
                    if let Some(surface) = surface_of(window) {
                        surface
                            .with_pending_state(|state| state.size = Some((width, height).into()));
                        surface.send_configure();
                    }
                }
            }
        }
        // A window draws its next picture only after being told that the last one was shown.
        let surfaces: Vec<WlSurface> = {
            let screen = shown.screen();
            let windows = screen
                .windows
                .iter()
                .map(|window| window.surface.wl_surface().clone());
            windows
                .chain(
                    screen
                        .popups
                        .iter()
                        .map(|popup| popup.surface.wl_surface().clone()),
                )
                .collect()
        };
        for surface in surfaces {
            let last = drawn.entry(surface.id()).or_insert(begun);
            if last.elapsed() < REFRESH {
                continue;
            }
            // Counting from the planned time keeps the average rate exact.
            *last = (*last + REFRESH).max(Instant::now() - REFRESH / 4);
            with_surface_tree_downward(
                &surface,
                (),
                |_, _, ()| TraversalAction::DoChildren(()),
                |_, states, ()| {
                    for callback in states
                        .cached_state
                        .get::<SurfaceAttributes>()
                        .current()
                        .frame_callbacks
                        .drain(..)
                    {
                        callback.done(time);
                    }
                },
                |_, _, ()| true,
            );
        }
        let _ = wayland.flush_clients();
        // shortcut: polls instead of waiting on the sockets, replace with an event loop in the product
        std::thread::sleep(Duration::from_micros(200));
    }
}
