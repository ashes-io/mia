//! A code that a phone reads with its camera.

use gpui_kit::{prelude::*, *};
use qrcodegen::{QrCode, QrCodeEcc};

use crate::{pt, radius};

/// How many modules of white it needs around it.
const QUIET: i32 = 4;

/// How wide it is at least, in points.
const WIDTH: f32 = 180.;

/// Draws this text black on white in both themes, because not every camera reads it the other way
/// round. `None` if it is too long for one code.
pub fn qr_code(text: &str, name: &'static str) -> Option<impl IntoElement + use<>> {
    let code = QrCode::encode_text(text, QrCodeEcc::Low).ok()?;
    let across = (code.size() + 2 * QUIET) as f32;
    let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
        // Whole pixels of the screen, so that no edge is blurred.
        let scale = window.scale_factor();
        let module = (f32::from(bounds.size.width) * scale / across).floor();
        let inset = (module * code.size() as f32 / scale / 2.).into();
        let corner = bounds.center() - point(inset, inset);
        let on_screen = |from: Pixels, nth: i32| {
            px(((f32::from(from) * scale).round() + module * nth as f32) / scale)
        };
        for y in 0..code.size() {
            for x in (0..code.size()).filter(|x| code.get_module(*x, y)) {
                let at = point(on_screen(corner.x, x), on_screen(corner.y, y));
                let module = Bounds::new(at, size(px(module / scale), px(module / scale)));
                window.paint_quad(fill(module, black()));
            }
        }
    };
    Some(
        div()
            .id("qr-code")
            .role(Role::Image)
            .aria_label(name)
            .test_support()
            .flex_none()
            .size(pt(across * (WIDTH / across).ceil()))
            .rounded(radius::CARD)
            .bg(white())
            .child(canvas(|_, _, _| (), paint).size_full()),
    )
}
