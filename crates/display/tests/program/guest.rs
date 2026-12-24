//! A small Wayland program that writes down what the display tells it.

use std::{
    io::{Read as _, Write as _},
    os::{
        fd::{AsFd as _, OwnedFd},
        unix::net::UnixStream,
    },
};

use rustix::pipe::pipe;
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, delegate_noop,
    event_created_child,
    globals::{GlobalList, GlobalListContents, registry_queue_init},
    protocol::{
        wl_buffer::{self, WlBuffer},
        wl_callback::{self, WlCallback},
        wl_compositor::WlCompositor,
        wl_data_device::{self, WlDataDevice},
        wl_data_device_manager::WlDataDeviceManager,
        wl_data_offer::WlDataOffer,
        wl_data_source::{self, WlDataSource},
        wl_keyboard::{self, WlKeyboard},
        wl_pointer::{self, WlPointer},
        wl_registry::{self, WlRegistry},
        wl_seat::WlSeat,
        wl_shm::{self, WlShm},
        wl_shm_pool::WlShmPool,
        wl_surface::{self, WlSurface},
    },
};
use wayland_protocols::{
    wp::{
        cursor_shape::v1::client::{
            wp_cursor_shape_device_v1::{Shape, WpCursorShapeDeviceV1},
            wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
        },
        fractional_scale::v1::client::{
            wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
            wp_fractional_scale_v1::{self, WpFractionalScaleV1},
        },
        text_input::zv3::client::{
            zwp_text_input_manager_v3::ZwpTextInputManagerV3,
            zwp_text_input_v3::{self, ZwpTextInputV3},
        },
    },
    xdg::shell::client::{
        xdg_popup::{self, XdgPopup},
        xdg_positioner::XdgPositioner,
        xdg_surface::{self, XdgSurface},
        xdg_toplevel::{self, XdgToplevel},
        xdg_wm_base::{self, XdgWmBase},
    },
};

pub struct Guest {
    queue: EventQueue<Told>,
    tasks: QueueHandle<Told>,
    globals: GlobalList,
    pub told: Told,
    pub pointer: WlPointer,
    seat: WlSeat,
    clipboard: WlDataDevice,
}

/// What the display has said, in words.
#[derive(Default)]
pub struct Told {
    words: Vec<String>,
    serial: u32,
    offer: Option<WlDataOffer>,
    /// What others get who paste from this program.
    copied: String,
}

/// A window or popup of the program.
pub struct Window {
    pub surface: WlSurface,
    pub shell: XdgSurface,
}

impl Guest {
    pub fn new(socket: UnixStream) -> Self {
        let connection = Connection::from_socket(socket).unwrap();
        let (globals, queue) = registry_queue_init::<Told>(&connection).unwrap();
        let tasks = queue.handle();
        let seat = globals.bind::<WlSeat, _, _>(&tasks, 8..=9, ()).unwrap();
        let clipboards = globals
            .bind::<WlDataDeviceManager, _, _>(&tasks, 3..=3, ())
            .unwrap();
        seat.get_keyboard(&tasks, ());
        Self {
            pointer: seat.get_pointer(&tasks, ()),
            clipboard: clipboards.get_data_device(&seat, &tasks, ()),
            queue,
            tasks,
            globals,
            told: Told::default(),
            seat,
        }
    }

    /// Everything the display has said since this was asked last.
    pub fn hears(&mut self) -> Vec<String> {
        // The display may begin the first round before it gets an order that came earlier.
        for _ in 0..2 {
            self.queue.roundtrip(&mut self.told).unwrap();
        }
        std::mem::take(&mut self.told.words)
    }

    /// Something that the display offers.
    fn bind<T: Proxy + 'static>(&self, version: u32) -> T
    where
        Told: Dispatch<T, ()>,
    {
        let bound = self.globals.bind(&self.tasks, version..=version, ());
        bound.unwrap()
    }

    /// Opens a window that has not drawn anything yet.
    pub fn window(&self, title: &str) -> (Window, XdgToplevel) {
        let window = self.surface("window");
        let toplevel = window.shell.get_toplevel(&self.tasks, ());
        toplevel.set_title(title.into());
        window.surface.commit();
        (window, toplevel)
    }

    /// Opens a popup of this size, which wants to lie below a point of its parent.
    pub fn popup(&self, parent: &Window, at: (i32, i32), size: (i32, i32)) -> (Window, XdgPopup) {
        use wayland_protocols::xdg::shell::client::xdg_positioner::{
            Anchor, ConstraintAdjustment, Gravity,
        };
        let shell = self.bind::<XdgWmBase>(3);
        let place = shell.create_positioner(&self.tasks, ());
        place.set_size(size.0, size.1);
        place.set_anchor_rect(at.0, at.1, 1, 1);
        place.set_anchor(Anchor::TopLeft);
        place.set_gravity(Gravity::BottomRight);
        place
            .set_constraint_adjustment(ConstraintAdjustment::SlideX | ConstraintAdjustment::SlideY);
        let popup = self.surface("popup");
        let role = popup
            .shell
            .get_popup(Some(&parent.shell), &place, &self.tasks, ());
        popup.surface.commit();
        (popup, role)
    }

    fn surface(&self, name: &'static str) -> Window {
        let tasks = &self.tasks;
        let compositor = self.bind::<WlCompositor>(4);
        let scales = self.bind::<WpFractionalScaleManagerV1>(1);
        let shell = self.bind::<XdgWmBase>(3);
        let surface = compositor.create_surface(tasks, name);
        scales.get_fractional_scale(&surface, tasks, ());
        Window {
            shell: shell.get_xdg_surface(&surface, tasks, ()),
            surface,
        }
    }

    /// Fills a window with pixels of blue, green, red and opacity.
    pub fn draw(&self, window: &Window, (width, height): (i32, i32), pixel: [u8; 4]) {
        let shared = self.bind::<WlShm>(1);
        let mut memory = tempfile::tempfile().unwrap();
        // A few bytes between the rows belong to nobody.
        let mut row = pixel.repeat(width as usize);
        row.extend([7; 8]);
        memory.write_all(&row.repeat(height as usize)).unwrap();
        let length = row.len() as i32 * height;
        let pool = shared.create_pool(memory.as_fd(), length, &self.tasks, ());
        let format = wl_shm::Format::Argb8888;
        let stride = row.len() as i32;
        let buffer = pool.create_buffer(0, width, height, stride, format, &self.tasks, ());
        window.surface.attach(Some(&buffer), 0, 0);
        window.surface.frame(&self.tasks, ());
        window.surface.commit();
    }

    /// Shows a cursor of the system over the window that the mouse has entered.
    pub fn show_cursor(&self, shape: Shape) {
        let shapes = self.bind::<WpCursorShapeManagerV1>(1);
        let device = shapes.get_pointer(&self.pointer, &self.tasks, ());
        device.set_shape(self.told.serial, shape);
    }

    /// Puts text on the clipboard.
    pub fn copy(&mut self, text: &str) {
        let clipboards = self.bind::<WlDataDeviceManager>(3);
        let source = clipboards.create_data_source(&self.tasks, ());
        source.offer("text/html".into());
        source.offer("text/plain".into());
        self.told.copied = text.to_owned();
        self.clipboard
            .set_selection(Some(&source), self.told.serial);
    }

    /// The text that is on the clipboard.
    pub fn paste(&mut self) -> String {
        let offer = self.told.offer.clone().expect("something can be pasted");
        let (reads, writes) = pipe().unwrap();
        offer.receive("text/plain;charset=utf-8".into(), writes.as_fd());
        self.queue.flush().unwrap();
        drop(writes);
        let mut text = String::new();
        std::fs::File::from(reads)
            .read_to_string(&mut text)
            .unwrap();
        text
    }

    /// Begins to type into a field.
    pub fn field(&self) -> ZwpTextInputV3 {
        let inputs = self.bind::<ZwpTextInputManagerV3>(1);
        inputs.get_text_input(&self.seat, &self.tasks, ())
    }
}

impl Told {
    fn hear(&mut self, words: impl Into<String>) {
        self.words.push(words.into());
    }
}

fn name(surface: &WlSurface) -> &'static str {
    surface.data::<&'static str>().unwrap()
}

/// Writes down some of the events that objects of this kind get.
macro_rules! hears {
    ($kind:ty, $data:ty, |$told:pat_param, $object:pat_param| { $($event:pat => $do:expr),* $(,)? }) => {
        impl Dispatch<$kind, $data> for Told {
            fn event(
                $told: &mut Self,
                $object: &$kind,
                event: <$kind as wayland_client::Proxy>::Event,
                _: &$data,
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
                match event {
                    $($event => $do,)*
                    _ => {}
                }
            }
        }
    };
}

hears!(XdgToplevel, (), |told, _| {
    xdg_toplevel::Event::Configure { width, height, states } => {
        let states = states.as_chunks::<4>().0.iter().map(|state| {
            match xdg_toplevel::State::try_from(u32::from_ne_bytes(*state)) {
                Ok(xdg_toplevel::State::Fullscreen) => " in full screen",
                Ok(xdg_toplevel::State::Activated) => " active",
                _ => " and more",
            }
        });
        let states = states.collect::<String>();
        told.hear(format!("be {width}×{height}{states}"));
    },
});
hears!(XdgSurface, (), |_, shell| {
    xdg_surface::Event::Configure { serial } => shell.ack_configure(serial),
});
hears!(XdgPopup, (), |told, _| {
    xdg_popup::Event::Configure { x, y, width, height } => {
        told.hear(format!("popup: be {width}×{height} at {x},{y}"));
    },
});
hears!(XdgWmBase, (), |_, shell| {
    xdg_wm_base::Event::Ping { serial } => shell.pong(serial),
});
hears!(WpFractionalScaleV1, (), |told, _| {
    wp_fractional_scale_v1::Event::PreferredScale { scale } => {
        told.hear(format!("scale {}", f64::from(scale) / 120.0));
    },
});
hears!(WlBuffer, (), |told, buffer| {
    wl_buffer::Event::Release => {
        buffer.destroy();
        told.hear("picture back");
    },
});
hears!(WlCallback, (), |told, _| {
    wl_callback::Event::Done { .. } => told.hear("draw"),
});
hears!(WlPointer, (), |told, _| {
    wl_pointer::Event::Enter { serial, surface, surface_x, surface_y } => {
        told.serial = serial;
        told.hear(format!("mouse: enter {} at {surface_x},{surface_y}", name(&surface)));
    },
    wl_pointer::Event::Leave { surface, .. } => {
        told.hear(format!("mouse: leave {}", name(&surface)));
    },
    wl_pointer::Event::Motion { surface_x, surface_y, .. } => {
        told.hear(format!("mouse: at {surface_x},{surface_y}"));
    },
    wl_pointer::Event::Button { button, state: WEnum::Value(state), .. } => {
        told.hear(format!("mouse: {button:#x} {state:?}"));
    },
    wl_pointer::Event::AxisValue120 { axis: WEnum::Value(axis), value120 } => {
        told.hear(format!("mouse: {axis:?} {value120}"));
    },
});
hears!(WlKeyboard, (), |told, _| {
    wl_keyboard::Event::Enter { serial, surface, .. } => {
        told.serial = serial;
        told.hear(format!("keys: enter {}", name(&surface)));
    },
    wl_keyboard::Event::Leave { surface, .. } => {
        told.hear(format!("keys: leave {}", name(&surface)));
    },
    wl_keyboard::Event::Key { key, state: WEnum::Value(state), .. } => {
        told.hear(format!("keys: {key} {state:?}"));
    },
    wl_keyboard::Event::Modifiers { mods_depressed, .. } => {
        told.hear(format!("keys: hold {mods_depressed}"));
    },
});
hears!(WlDataSource, (), |told, _| {
    wl_data_source::Event::Send { mime_type, fd } => {
        told.hear(format!("copy: {mime_type}"));
        write(fd, &told.copied);
    },
});
hears!(ZwpTextInputV3, (), |told, _| {
    zwp_text_input_v3::Event::Enter { surface } => {
        told.hear(format!("text: enter {}", name(&surface)));
    },
    zwp_text_input_v3::Event::Leave { surface } => {
        told.hear(format!("text: leave {}", name(&surface)));
    },
    zwp_text_input_v3::Event::PreeditString { text, .. } => {
        told.hear(format!("text: compose {:?}", text.unwrap_or_default()));
    },
});

fn write(to: OwnedFd, text: &str) {
    std::fs::File::from(to).write_all(text.as_bytes()).unwrap();
}

impl Dispatch<WlDataDevice, ()> for Told {
    fn event(
        told: &mut Self,
        _: &WlDataDevice,
        event: wl_data_device::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_data_device::Event::Selection { id } = event {
            told.offer = id;
        }
    }

    event_created_child!(Told, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, ()),
    ]);
}

impl Dispatch<WlRegistry, GlobalListContents> for Told {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlSurface, &'static str> for Told {
    fn event(
        _: &mut Self,
        _: &WlSurface,
        _: wl_surface::Event,
        _: &&'static str,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(Told: ignore WlDataOffer);
delegate_noop!(Told: ignore WlSeat);
delegate_noop!(Told: ignore WlShm);
delegate_noop!(Told: WlCompositor);
delegate_noop!(Told: WlDataDeviceManager);
delegate_noop!(Told: WlShmPool);
delegate_noop!(Told: WpCursorShapeDeviceV1);
delegate_noop!(Told: WpCursorShapeManagerV1);
delegate_noop!(Told: WpFractionalScaleManagerV1);
delegate_noop!(Told: XdgPositioner);
delegate_noop!(Told: ZwpTextInputManagerV3);
