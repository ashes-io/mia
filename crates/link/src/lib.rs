//! The link between mia's service, which does the work, and the windows, which show it.
//!
//! Each end is called after what it has to do with. The service has [`Windows`]: it lets them in
//! and answers them with its engine. A window has the [`Service`], which offers what the engine
//! offers, with the same [`Answer`](mia_engine::Answer)s and [`Follower`](mia_engine::Follower)s.
//!
//! ```no_run
//! # use std::{path::Path, sync::Arc};
//! # use mia_engine::Engine;
//! # use mia_link::*;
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
//! Everything goes over a socket in the folder that mia has for the time it runs. Both ends first
//! say in one line of JSON which [`Build`] they are, and the caller says in a second one what it
//! wants. That and [`End`] are all that different builds understand of each other.
//!
//! After that both ends send frames: a length, the number of a question, and what is said about
//! it. The window asks with a number of its own and the service answers under that number, once or
//! again and again. One thread for each window waits for all that it has asked and writes it. If
//! the window does not read, that thread stands still, and what is new comes together in the
//! engine's followers, so it goes over in one piece later.
//!
//! A page of the browser has a connection of its own for each window that shows it, on which its
//! pictures are handed over as shared memory.
//!
//! The workbench goes over as the entries that are others than before. The link finds those by
//! comparing: the engine shares what it has not changed.

mod download;
mod edits;
mod errands;
mod frames;
mod hearing;
mod meeting;
mod pages;
mod questions;
mod reply;
mod service;
mod windows;

pub use meeting::{Build, Called, Caller, End, call, end};
pub use pages::PageView;
pub use reply::Reply;
pub use service::{Browsing, Presence, Service};
pub use windows::{Heard, WindowId, Windows};
