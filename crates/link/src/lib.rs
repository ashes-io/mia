//! The link between mia's service, which does the work, and the windows, which show it.
//!
//! Each end is called after what it has to do with. The service has [`Windows`]: it lets them in
//! and answers them with its engine. A window has the [`Service`], which offers what the engine
//! offers, with the same [`Answer`](mia_news::Answer)s and [`Follower`](mia_news::Follower)s.
//!
//! The service's end is there with the feature `service`, and pages of the browser with the
//! feature `browser`. A window without either, such as on a phone, needs nothing of the engine.
//!
//! ```no_run
//! # use std::{path::Path, sync::Arc};
//! # #[cfg(feature = "service")]
//! # use mia_engine::Engine;
//! # use mia_link::*;
//! # #[cfg(feature = "service")]
//! # fn the_service(run: &Path, engine: Engine) -> std::io::Result<()> {
//! let windows = Windows::admit(run, Build::of_this_program()?, |heard| match heard {
//!     Heard::Opened(window) => println!("{window:?} is open"),
//!     _ => {}
//! })?;
//! windows.show(Ok(Arc::new(engine)));
//! # Ok(())
//! # }
//! # fn a_window(run: &Path) -> std::io::Result<()> {
//! if let Called::Service(caller) = call(run, &Build::of_this_program()?)? {
//!     let service = caller.open_window(|| Ok(()), |_word, _reply| {})?;
//!     while let Some(state) = service.workbench().next_blocking() {
//!         println!("{state:?}");
//!     }
//! }
//! # Ok(())
//! # }
//! ```
//!
//! # What goes over
//!
//! The two ends speak WebSocket, over a socket in the folder that mia has for the time it runs.
//! Each message is a frame: the number of a question, and what is said about it. First both ends
//! say which [`Build`] they are, and the caller says what it wants. That and [`End`] are all that
//! different builds on one machine understand of each other. Two computers may have different ones
//! for as long as both name the same [`PROTOCOL`](remote::PROTOCOL).
//!
//! After that the window asks with a number of its own and the service answers under that number,
//! once or again and again. One thread for each window waits for all that it has asked and writes
//! it. If the window does not read, that thread stands still, and what is new comes together in
//! the engine's followers, so it goes over in one piece later. The service itself always reads, so
//! the two never wait for each other.
//!
//! A page of the browser has a connection of its own for each window that shows it, so its
//! pictures hold nothing else up.
//!
//! Neither end counts on the other one being on the same machine. Only the module that carries the
//! bytes knows it, and the pictures of a page have a shorter way if it is.
//!
//! The workbench goes over as the entries that are others than before. The link finds those by
//! comparing: the engine shares what it has not changed.

mod carrier;
#[cfg(feature = "service")]
mod download;
mod edits;
#[cfg(feature = "service")]
mod errands;
mod frames;
mod hearing;
mod meeting;
#[cfg(feature = "browser")]
mod pages;
mod questions;
pub mod remote;
mod reply;
mod service;
#[cfg(feature = "service")]
mod windows;

pub use carrier::Carrier;
pub use meeting::{Build, Called, Caller, End, call, call_over, end};
#[cfg(feature = "browser")]
pub use pages::PageView;
#[cfg(feature = "service")]
pub use remote::{Certificate, RemoteDoor};
pub use remote::{
    ConnectError, StoredTarget, call_remote, open_remote_control, open_remote_window, pair_device,
};
pub use reply::Reply;
#[cfg(feature = "browser")]
pub use service::Browsing;
pub use service::{Presence, Service};
#[cfg(feature = "service")]
pub use windows::{Doorway, Heard, WindowId, Windows};
