//! Pictures that are kept as files.

use std::{collections::HashSet, fs};

use mia_domain::{Picture, PictureId};
use mia_store::{Store, find_picture, keep_picture, share_pictures};
use uuid::Uuid;

#[test]
fn a_picture_is_found_under_its_id_and_never_replaced() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path().join("pictures");
    let [png, jpeg] = [
        b"\x89PNG\r\n\x1a\n...".to_vec(),
        b"\xff\xd8\xff...".to_vec(),
    ];
    let [first, second, third] = [1, 2, 3].map(|n| PictureId::from(Uuid::from_u128(n)));
    for (id, content, ending) in [(first, &png, "png"), (second, &jpeg, "jpg")] {
        let picture = Picture::new(content.clone()).unwrap();
        let file = keep_picture(&folder, id, &picture).unwrap();
        assert_eq!(keep_picture(&folder, id, &picture).unwrap(), file);
        assert_eq!(file.extension().unwrap(), ending);
        assert_eq!(find_picture(&folder, id), Some(file));
    }
    let another = Picture::new(jpeg).unwrap();
    assert!(keep_picture(&folder, first, &another).is_err());
    assert_eq!(
        fs::read(find_picture(&folder, first).unwrap()).unwrap(),
        png
    );
    assert_eq!(find_picture(&folder, third), None);
}

#[test]
fn a_picture_of_the_users_own_that_nobody_has_is_gone_when_mia_starts_again() {
    let folder = tempfile::tempdir().unwrap();
    let id = PictureId::from(Uuid::from_u128(8));
    let (store, _) = Store::open(folder.path()).unwrap();
    let picture = Picture::new(b"\x89PNG\r\n\x1a\n...".to_vec()).unwrap();
    store.keep_picture(id, &picture).unwrap();
    // Somebody may be about to choose it.
    let file = find_picture(&store.pictures(), id).unwrap();
    assert!(store.has_picture(id));
    drop(store);
    drop(Store::open(folder.path()).unwrap());
    assert!(!file.exists());
}

#[test]
fn sharing_a_picture_twice_with_the_same_folder_keeps_its_content() {
    let root = tempfile::tempdir().unwrap();
    let own = root.path().join("pictures");
    let shared = root.path().join("session/pictures");
    let png = b"\x89PNG\r\n\x1a\n...".to_vec();
    let id = PictureId::from(Uuid::from_u128(9));
    let picture = Picture::new(png.clone()).unwrap();
    let file = keep_picture(&own, id, &picture).unwrap();

    share_pictures(HashSet::from([file.clone()]), &shared).unwrap();
    share_pictures(HashSet::from([file.clone()]), &shared).unwrap();

    assert_eq!(fs::read(&file).unwrap(), png);
    assert_eq!(fs::read(find_picture(&shared, id).unwrap()).unwrap(), png);
}
