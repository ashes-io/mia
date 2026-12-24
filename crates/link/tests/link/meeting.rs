//! Who is let in, and who is not.

use std::{
    fs,
    io::Write as _,
    os::unix::{
        fs::PermissionsExt as _,
        net::{UnixListener, UnixStream},
    },
};

use mia_link::{Build, Called, End, Heard, call, end};
use serde_json::json;

use crate::house::{House, admit, build, rest, rude};

#[test]
fn nobody_answers_where_no_service_is() {
    let folder = tempfile::tempdir().unwrap();
    let run = folder.path();
    assert!(matches!(call(run, &build()).unwrap(), Called::Nobody));
    end(run, End::Now).unwrap();

    // What a service has left that was killed says nothing.
    drop(UnixListener::bind(run.join("window.sock")).unwrap());
    assert!(matches!(call(run, &build()).unwrap(), Called::Nobody));
    let (_windows, _heard) = admit(run);
    assert!(matches!(call(run, &build()).unwrap(), Called::Service(_)));
}

#[test]
fn another_build_learns_which_one_it_has_met_and_can_have_it_end() {
    let house = House::new();
    let other = Build::from("another".to_owned());
    let Called::Other(met) = call(house.run.path(), &other).unwrap() else {
        panic!("they cannot speak to each other");
    };
    assert_eq!(met, build());
    for when in [End::WhenIdle, End::Now] {
        end(house.run.path(), when).unwrap();
        assert!(matches!(house.hears(), Heard::End(it) if it == when));
    }

    // If it goes on nevertheless, it is no window.
    let mut stream = UnixStream::connect(house.run.path().join("window.sock")).unwrap();
    writeln!(stream, "{{\"mia\":\"another\"}}\n\"Window\"").unwrap();
    rest(stream);
    assert!(house.windows.open().is_empty());
}

#[test]
fn whoever_does_not_speak_like_a_window_is_hung_up_on_and_disturbs_nobody() {
    let house = House::new();
    let window = house.window();
    let run = house.run.path();
    rest(rude(run, "\"Something else\""));
    rest(rude(run, &"x".repeat(5000)));
    let mut stream = rude(run, "\"Window\"");
    let rude = house.opens();
    // A frame of seven bytes, with the number 1.
    stream
        .write_all(&[7, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0])
        .unwrap();
    stream.write_all(b"\"What?\"").unwrap();
    rest(stream);
    assert_eq!(house.closes(), rude);
    assert_eq!(house.windows.open().len(), 1);
    window.ask(json!("still here"));
    assert!(matches!(house.hears(), Heard::Word { from: Some(_), .. }));
}

#[test]
fn the_socket_belongs_to_the_user_alone() {
    let house = House::new();
    let socket = fs::metadata(house.run.path().join("window.sock")).unwrap();
    assert_eq!(socket.permissions().mode() & 0o777, 0o600);
}
