//! The folder and the socket through which agents reach mia.

use std::{
    fs,
    io::ErrorKind,
    os::unix::{
        fs::PermissionsExt as _,
        net::{UnixListener, UnixStream},
    },
    thread,
};

use crate::{Mia, session, worker};
use mia_bridge::Bridge;

#[test]
fn only_the_owner_can_reach_the_socket() {
    let folder = tempfile::tempdir().unwrap();
    let run = folder.path().join("run");
    fs::create_dir(&run).unwrap();
    fs::set_permissions(&run, fs::Permissions::from_mode(0o755)).unwrap();
    let bridge = Bridge::open(&run, |_| {}).unwrap();
    let [(_, socket), _] = bridge.grant(session(1), worker());
    let mode = |path: &str| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(run.to_str().unwrap()), 0o700);
    assert_eq!(mode(&socket), 0o600);
}

#[test]
fn a_second_mia_does_not_take_the_socket_of_a_running_one() {
    let mia = Mia::start();
    let folder = mia.folder.path().join("run");
    let second = Bridge::open(&folder, |_| {});
    assert_eq!(
        second.err().map(|error| error.kind()),
        Some(ErrorKind::AddrInUse)
    );

    drop(mia.bridge);
    Bridge::open(&folder, |_| {}).unwrap();
}

#[test]
fn a_socket_left_behind_by_a_crash_is_replaced() {
    let folder = tempfile::tempdir().unwrap();
    let socket = folder.path().join("mia.sock");
    // The file stays when its listener goes.
    drop(UnixListener::bind(&socket).unwrap());
    // A program that another test starts at this moment has the listener too, until it is itself.
    while UnixStream::connect(&socket).is_ok() {
        thread::yield_now();
    }
    Bridge::open(folder.path(), |_| {}).unwrap();
}
