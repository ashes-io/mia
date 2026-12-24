use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, Write as _},
    path::{Path, PathBuf},
};

use mia_domain::{Picture, PictureId, PictureKind};
use tempfile::NamedTempFile;

use crate::space_folder::create_folder;

/// The file of a picture that was kept in this folder. `None` if it is no longer there.
pub fn find_picture(folder: &Path, id: PictureId) -> Option<PathBuf> {
    let files = PictureKind::ALL.map(|kind| file(folder, id, kind));
    files.into_iter().find(|file| file.exists())
}

/// Keeps a picture in this folder, which is created if it does not exist, and returns its file. What
/// was kept under an id is never replaced.
pub fn keep_picture(folder: &Path, id: PictureId, picture: &Picture) -> io::Result<PathBuf> {
    if find_picture(folder, id).is_some() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    create_folder(folder)?;
    let path = file(folder, id, picture.kind());
    let mut file = NamedTempFile::new_in(folder)?;
    file.write_all(picture.content())?;
    file.as_file().sync_all()?;
    file.persist_noclobber(&path)?;
    // The new name is on the disk only once its folder is.
    File::open(folder)?.sync_all()?;
    Ok(path)
}

fn file(folder: &Path, id: PictureId, kind: PictureKind) -> PathBuf {
    folder.join(format!("{id}.{}", kind.ending()))
}

/// Where the pictures of the user's own are, below mia's data folder.
pub fn folder_in(data: &Path) -> PathBuf {
    data.join("pictures")
}

/// Where a picture of the user's own lies below mia's data folder, whether it is there or not. It
/// is a PNG.
pub fn picture_file(data: &Path, id: PictureId) -> PathBuf {
    file(&folder_in(data), id, PictureKind::Png)
}

/// Removes all pictures of the user's own but these. One that cannot be removed only takes room,
/// and gets another chance the next time.
pub fn tidy(data: &Path, used: impl Iterator<Item = PictureId>) {
    let folder = folder_in(data);
    let used: HashSet<_> = used.filter_map(|id| find_picture(&folder, id)).collect();
    let files = fs::read_dir(folder).into_iter().flatten().flatten();
    for file in files.map(|file| file.path()) {
        if !used.contains(&file) {
            let _ = fs::remove_file(file);
        }
    }
}
