//! Pictures of the user's own.

use mia_domain::*;
use serde_json::json;

use crate::bench::*;

fn picture(shows: &str) -> Picture {
    Picture::new([b"\x89PNG\r\n\x1a\n", shows.as_bytes()].concat()).unwrap()
}

#[test]
fn the_picture_that_the_user_has_is_there_when_mia_starts_again() {
    let bench = Bench::new();
    let (chosen, tried) = (new_id(), new_id());
    for (id, shows) in [(chosen, "a cat"), (tried, "a dog")] {
        let picture = picture(shows);
        bench.does(Command::KeepPicture { id, picture });
        assert!(bench.has_written(shows));
    }
    bench.does(Command::Set {
        name: UserSettings::NAME.into(),
        value: json!({"name": "Lin", "picture": chosen}),
    });
    let bench = bench.restart();
    assert!(bench.has_written("a cat"));
    assert!(!bench.has_written("a dog"));

    let another = Command::KeepPicture {
        id: chosen,
        picture: picture("a bird"),
    };
    assert!(matches!(bench.tries(another), Err(Refused::NotWritten(_))));
}
