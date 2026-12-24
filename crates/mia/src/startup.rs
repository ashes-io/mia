//! What a launcher on X11 waits for: which window its start has led to. Until it knows, it shows
//! that something is starting, and only the time in its token lets a window take the focus.

use x11rb::{
    CURRENT_TIME,
    connection::Connection as _,
    protocol::xproto::{
        ClientMessageEvent, ConnectionExt as _, CreateWindowAux, EventMask, WindowClass,
    },
    wrapper::ConnectionExt as _,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Brings `window` to the front and ends the start with this id.
pub fn finish(display: &str, window: u32, startup_id: &str) -> Result<()> {
    let (x11, screen) = x11rb::connect(Some(display))?;
    let root = x11.setup().roots[screen].root;
    let atom = |name: &str| {
        Ok::<_, Box<dyn std::error::Error>>(x11.intern_atom(false, name.as_bytes())?.reply()?.atom)
    };

    let data = [1, time(startup_id).unwrap_or(CURRENT_TIME), 0, 0, 0];
    let front = ClientMessageEvent::new(32, window, atom("_NET_ACTIVE_WINDOW")?, data);
    let to_manager = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
    x11.send_event(false, root, to_manager, front)?;

    // The message goes out in pieces of 20 bytes, which belong together because they come from
    // the same window.
    let sender = x11.generate_id()?;
    let only_input = WindowClass::INPUT_ONLY;
    x11.create_window(
        0,
        sender,
        root,
        0,
        0,
        1,
        1,
        0,
        only_input,
        0,
        &CreateWindowAux::new(),
    )?;
    let quoted = startup_id.replace('\\', "\\\\").replace('"', "\\\"");
    let message = format!("remove: ID=\"{quoted}\"\0");
    let mut kind = atom("_NET_STARTUP_INFO_BEGIN")?;
    for piece in message.as_bytes().chunks(20) {
        let mut data = [0; 20];
        data[..piece.len()].copy_from_slice(piece);
        let event = ClientMessageEvent::new(8, sender, kind, data);
        x11.send_event(false, root, EventMask::PROPERTY_CHANGE, event)?;
        kind = atom("_NET_STARTUP_INFO")?;
    }
    x11.sync()?;
    Ok(())
}

/// When the user did what led to the start. The id ends with it.
fn time(startup_id: &str) -> Option<u32> {
    let (_, time) = startup_id.rsplit_once("_TIME")?;
    time.parse().ok()
}
