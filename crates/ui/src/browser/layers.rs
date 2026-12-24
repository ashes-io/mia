use std::sync::Arc;

use gpui_kit::*;
use mia_browser::{Picture, Screen};

const BYTES_PER_PIXEL: u32 = 4;

/// What a page shows, as the graphics card has it: its picture, then its popups from the lowest
/// to the highest.
#[derive(Default)]
pub struct Layers(Vec<Layer>);

struct Layer {
    picture: Arc<Picture>,
    texture: DynamicTexture,
    /// How far from the corner of the page it lies.
    at: Point<Pixels>,
}

impl Layers {
    /// Shows this from now on, `zoom` times as large as the page is laid out. Only what has changed
    /// goes to the graphics card.
    pub fn take(&mut self, screen: &Screen, zoom: f32, window: &mut Window) {
        let page = screen
            .picture
            .iter()
            .map(|picture| (Point::default(), picture));
        let popups = screen.popups.iter().map(|popup| {
            let length = |length: f64| px(length as f32 * zoom);
            let at = point(length(popup.at.x), length(popup.at.y));
            (at, &popup.picture)
        });
        let mut old = std::mem::take(&mut self.0).into_iter();
        for (at, picture) in page.chain(popups) {
            let texture = match old.next() {
                None => load(picture, window),
                Some(layer) if Arc::ptr_eq(&layer.picture, picture) => Some(layer.texture),
                Some(layer) => replace(layer, picture, window),
            };
            // Without a graphics card, as in a test, there is nothing to paint.
            self.0.extend(texture.map(|texture| Layer {
                picture: picture.clone(),
                texture,
                at,
            }));
        }
        old.for_each(|layer| layer.texture.remove());
    }

    /// Paints over `bounds`, one pixel of a picture on one of the screen.
    pub fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        let scale = window.scale_factor();
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for layer in &self.0 {
                let length = |pixels: u32| px(pixels as f32 / scale);
                let size = size(length(layer.picture.width), length(layer.picture.height));
                let place = Bounds::new(bounds.origin + layer.at, size);
                window.paint_dynamic_texture(place, layer.texture).ok();
            }
        });
    }
}

impl Drop for Layers {
    fn drop(&mut self) {
        self.0.iter().for_each(|layer| layer.texture.remove());
    }
}

fn extent(picture: &Picture) -> Size<DevicePixels> {
    size(picture.width.into(), picture.height.into())
}

fn load(picture: &Picture, window: &mut Window) -> Option<DynamicTexture> {
    let row = picture.width * BYTES_PER_PIXEL;
    let texture = window.create_dynamic_texture(extent(picture), &picture.pixels, row);
    texture.ok()
}

fn replace(old: Layer, picture: &Picture, window: &mut Window) -> Option<DynamicTexture> {
    let size = extent(picture);
    if extent(&old.picture) == size {
        let row = picture.width * BYTES_PER_PIXEL;
        let all = Bounds::new(Point::default(), size);
        let updated = window.update_dynamic_texture(old.texture, all, &picture.pixels, row);
        if updated.is_ok() {
            return Some(old.texture);
        }
    }
    old.texture.remove();
    load(picture, window)
}
