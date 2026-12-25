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
    if let Some(existing) = find_picture(folder, id) {
        return match fs::read(&existing).ok().as_deref() == Some(picture.content()) {
            true => Ok(existing),
            false => Err(io::ErrorKind::AlreadyExists.into()),
        };
    }
    create_folder(folder)?;
    let path = file(folder, id, picture.kind());
    let mut file = NamedTempFile::new_in(folder)?;
    file.write_all(picture.content())?;
    file.as_file().sync_all()?;
    match file.persist_noclobber(&path) {
        Ok(_) => {
            // The new name is on the disk only once its folder is.
            File::open(folder)?.sync_all()?;
            Ok(path)
        }
        Err(error)
            if error.error.kind() == io::ErrorKind::AlreadyExists
                && fs::read(&path).ok().as_deref() == Some(picture.content()) =>
        {
            Ok(path)
        }
        Err(error) => Err(error.error),
    }
}

/// Puts pictures into another folder of mia's as well, which is created if it does not exist.
pub fn share_pictures(files: HashSet<PathBuf>, folder: &Path) -> io::Result<()> {
    if files.is_empty() {
        return Ok(());
    }
    create_folder(folder)?;
    let mut added = false;
    for file in files {
        let name = file.file_name().unwrap_or_default();
        let shared = folder.join(name);
        // Not every disk can have a file under two names, and copying onto a hard link of the
        // same file would empty it.
        match fs::hard_link(&file, &shared) {
            Ok(()) => added = true,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(_) => {
                let mut copy = NamedTempFile::new_in(folder)?;
                copy.write_all(&fs::read(&file)?)?;
                copy.as_file().sync_all()?;
                match copy.persist_noclobber(&shared) {
                    Ok(_) => added = true,
                    Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => {}
                    Err(error) => return Err(error.error),
                }
            }
        }
    }
    // Their new names are on the disk only once the folder is.
    if added {
        File::open(folder)?.sync_all()?;
    }
    Ok(())
}

fn file(folder: &Path, id: PictureId, kind: PictureKind) -> PathBuf {
    folder.join(format!("{id}.{}", kind.ending()))
}

/// Where the pictures of the user's own are, below mia's data folder.
pub fn folder_in(data: &Path) -> PathBuf {
    data.join("pictures")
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
