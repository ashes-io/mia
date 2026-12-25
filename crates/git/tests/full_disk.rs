//! A disk without room. The test fills the container's shared memory, which other tests use too, so
//! it is a program of its own.

mod common;

use std::{
    fs::{self, File},
    io::Write as _,
};

use common::{User, write};
use mia_git::Error;

#[test]
fn work_is_committed_once_the_disk_has_room_again() {
    let user = User::within("/dev/shm".as_ref()).with_project();
    let worktree = user.worktree();
    write(
        &worktree.path,
        "table.rs",
        "0, 1, 1, 2, 3, 5\n".repeat(1000),
    );
    let git = user.mia();
    let seen = git.changes(&worktree).unwrap().snapshot.clone();

    let filler = user.folder.join("filler");
    let mut file = File::create(&filler).unwrap();
    while file.write_all(&[0; 4096]).is_ok() {}
    let error = git.commit(&worktree, &seen, "Table").unwrap_err();
    let cause = git.cause(&worktree, error);
    assert!(matches!(cause, Error::DiskFull), "{cause:?}");

    drop(file);
    fs::remove_file(filler).unwrap();
    git.commit(&worktree, &seen, "Table").unwrap();
}
