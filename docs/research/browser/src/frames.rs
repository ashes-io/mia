//! Live pictures of a page and the frame number the test pages draw into them.

use std::{sync::Arc, time::Instant};

use base64::{Engine, prelude::BASE64_STANDARD};
use serde_json::{Value, json};
use tokio::sync::broadcast;

use crate::cdp::{Cdp, CdpError, Event};

pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub bytes_per_pixel: usize,
    pub pixels: Vec<u8>,
}

impl Picture {
    /// Reads the 24 squares of 16 CSS pixels in the top left corner.
    pub fn number(&self, scale: f64) -> u32 {
        (0..24).fold(0, |number, bit| {
            let x = ((f64::from(bit) * 16.0 + 8.0) * scale) as usize;
            let y = (8.0 * scale) as usize;
            let bright = self.pixels[(y * self.width + x) * self.bytes_per_pixel + 1] > 127;
            number | u32::from(bright) << bit
        })
    }
}

pub fn decode(bytes: &[u8]) -> Picture {
    if bytes.starts_with(b"\x89PNG") {
        let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
            .read_info()
            .expect("a valid PNG");
        let mut pixels = vec![
            0;
            reader
                .output_buffer_size()
                .expect("a size that fits memory")
        ];
        let info = reader.next_frame(&mut pixels).expect("a complete PNG");
        let (width, height) = (info.width as usize, info.height as usize);
        return Picture {
            width,
            height,
            bytes_per_pixel: info.line_size / width,
            pixels,
        };
    }
    let options = zune_jpeg::zune_core::options::DecoderOptions::default()
        .jpeg_set_out_colorspace(zune_jpeg::zune_core::colorspace::ColorSpace::BGRA);
    let mut decoder = zune_jpeg::JpegDecoder::new_with_options(
        zune_jpeg::zune_core::bytestream::ZCursor::new(bytes),
        options,
    );
    let pixels = decoder.decode().expect("a valid JPEG");
    let (width, height) = decoder.dimensions().expect("a decoded size");
    Picture {
        width,
        height,
        bytes_per_pixel: 4,
        pixels,
    }
}

pub struct Screencast<'a> {
    cdp: &'a Cdp,
    session: String,
    events: broadcast::Receiver<Arc<Event>>,
}

pub struct Shot {
    pub at: Instant,
    pub bytes: Vec<u8>,
}

impl<'a> Screencast<'a> {
    pub async fn start(cdp: &'a Cdp, session: &str, options: Value) -> Result<Self, CdpError> {
        let events = cdp.events();
        cdp.send(session, "Page.startScreencast", options).await?;
        Ok(Self {
            cdp,
            session: session.to_owned(),
            events,
        })
    }

    /// The next picture, acknowledged at once so the browser keeps going.
    pub async fn next(&mut self) -> Option<Shot> {
        loop {
            let event = match self.events.recv().await {
                Ok(event) => event,
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => return None,
            };
            if event.method == "Page.screencastFrame" && event.session == self.session {
                drop(self.cdp.send(
                    &self.session,
                    "Page.screencastFrameAck",
                    json!({ "sessionId": event.params["sessionId"] }),
                ));
                let bytes = BASE64_STANDARD
                    .decode(event.params["data"].as_str().unwrap_or_default())
                    .unwrap_or_default();
                return Some(Shot {
                    at: event.at,
                    bytes,
                });
            }
        }
    }

    pub async fn stop(self) -> Result<Value, CdpError> {
        self.cdp
            .send(&self.session, "Page.stopScreencast", json!({}))
            .await
    }
}
