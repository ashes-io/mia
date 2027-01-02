//! What windows and the service say to each other beside what the engine is asked.

#[path = "../../link/tests/recording/mod.rs"]
mod recording;

use mia_domain::RemoteStatus;
use mia_service::{Request, Word};

use self::recording::Recording;

#[test]
fn what_is_said_beside_the_engine_is_as_it_was_recorded() {
    let mut all = Recording::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/words.json"));
    all.compare::<Request>("said by a window");
    all.compare::<Word>("said to a window");
    all.compare::<RemoteStatus>("how access from other devices stands");
    all.conclude();
}
