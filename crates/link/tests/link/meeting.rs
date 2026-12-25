//! Who is let in, and who is not.

use std::{
    fs,
    io::Write as _,
    os::unix::{fs::PermissionsExt as _, net::UnixListener},
};

use mia_link::{Build, Called, End, Heard, call, end};
use serde_json::json;

use crate::house::{House, admit, build, frame, is_left, rude};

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
    is_left(rude(house.run.path(), &other, "\"Window\""));
    assert!(house.windows.open().is_empty());
}

#[test]
fn whoever_does_not_speak_like_a_window_is_hung_up_on_and_disturbs_nobody() {
    let house = House::new();
    let window = house.window();
    let run = house.run.path();
    let build = build();
    is_left(rude(run, &build, "\"Something else\""));
    // Nobody has so much to say before the two know each other.
    is_left(rude(
        run,
        &build,
        &format!("\"Window\"{}", " ".repeat(5000)),
    ));
    // A message of 1 TiB is announced, with a mask of four bytes.
    let huge = [&[0x82, 0xff][..], &(1_u64 << 40).to_be_bytes()[..], &[0; 4]].concat();
    for nonsense in [&[b'x'; 200][..], &huge] {
        let mut socket = rude(run, &build, "\"Window\"");
        let rude = house.opens();
        socket.get_mut().write_all(nonsense).unwrap();
        is_left(socket);
        assert_eq!(house.closes(), rude);
    }
    let mut socket = rude(run, &build, "\"Window\"");
    let rude = house.opens();
    socket.send(frame(1, b"\"What?\"")).unwrap();
    is_left(socket);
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
