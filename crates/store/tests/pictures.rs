//! Pictures of the user's own.

use std::fs;

use mia_domain::PictureId;
use mia_store::{Store, picture_file};
use uuid::Uuid;

fn picture(n: u128) -> PictureId {
    Uuid::from_u128(n).into()
}

#[test]
fn what_a_picture_shows_never_changes() {
    let folder = tempfile::tempdir().unwrap();
    let (store, _) = Store::open(folder.path()).unwrap();
    store.keep_picture(picture(7), b"seven").unwrap();
    assert!(store.keep_picture(picture(7), b"another").is_err());
    let file = picture_file(folder.path(), picture(7));
    assert_eq!(fs::read(file).unwrap(), b"seven");
}

#[test]
fn a_picture_that_nobody_has_is_gone_when_mia_starts_again() {
    let folder = tempfile::tempdir().unwrap();
    let file = picture_file(folder.path(), picture(8));
    let (store, _) = Store::open(folder.path()).unwrap();
    store.keep_picture(picture(8), b"eight").unwrap();
    // Somebody may be about to choose it.
    assert!(file.exists());
    drop(store);
    drop(Store::open(folder.path()).unwrap());
    assert!(!file.exists());
}
