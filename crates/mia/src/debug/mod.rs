//! Lets other programs of the user see and use mia's window. The window and the engine know nothing
//! of this.

mod desk;
mod elements;
mod hands;
mod picture;

use std::{io, rc::Rc};

use async_channel::Receiver;
use gpui_kit::{App, AsyncApp};
use mia_bridge::{DebugCall, Debugging, Responder, ToolResult};

use crate::{Places, window::Mia};
use desk::Desk;

/// Where programs come in that want to see and use the window.
pub struct Door {
    debugging: Debugging,
    calls: Receiver<(DebugCall, Responder<ToolResult>)>,
}

impl Door {
    pub fn open(places: &Places) -> io::Result<Self> {
        let (tell, calls) = async_channel::unbounded();
        let debugging = Debugging::open(&places.run, &places.data, move |call, answer| {
            // If mia is about to end, the answer is dropped, which says so.
            let _ = tell.try_send((call, answer));
        })?;
        Ok(Self { debugging, calls })
    }

    /// Does what the programs want until mia ends.
    pub fn serve(self, mia: Rc<Mia>, cx: &mut App) {
        let desk = Rc::new(Desk::new(move |cx: &AsyncApp| {
            let shown = mia.window.borrow().as_ref()?.upgrade()?;
            Some(shown.read_with(cx, |shown, _| shown.handle()))
        }));
        cx.spawn(async move |cx| {
            let Self { debugging, calls } = self;
            while let Ok((call, answer)) = calls.recv().await {
                let desk = desk.clone();
                // One may wait for what another one does.
                cx.spawn(async move |cx| {
                    let result = desk.answer(call, cx).await;
                    // They may have lost patience.
                    let _ = answer.send(result.unwrap_or_else(ToolResult::error));
                })
                .detach();
            }
            drop(debugging);
        })
        .detach();
    }
}
