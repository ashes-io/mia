use std::{
    collections::HashSet,
    fs, io,
    io::Write as _,
    path::{Path, PathBuf},
};

use mia_domain::PictureId;
use tempfile::NamedTempFile;

use crate::space_folder::create_folder;

fn folder_in(data: &Path) -> PathBuf {
    data.join("pictures")
}

/// Where a picture of the user's own lies below mia's data folder, whether it is there or not.
pub fn picture_file(data: &Path, picture: PictureId) -> PathBuf {
    folder_in(data).join(format!("{picture}.png"))
}

/// Writes a picture that is not there yet.
pub fn keep(data: &Path, picture: PictureId, image: &[u8]) -> io::Result<()> {
    let folder = folder_in(data);
    create_folder(&folder)?;
    let mut file = NamedTempFile::new_in(&folder)?;
    file.write_all(image)?;
    file.as_file().sync_all()?;
    file.persist_noclobber(picture_file(data, picture))?;
    // The new name is on the disk only once its folder is.
    fs::File::open(folder)?.sync_all()
}

/// Removes all pictures but these. One that cannot be removed only takes room, and gets another
/// chance the next time.
pub fn tidy(data: &Path, used: impl Iterator<Item = PictureId>) {
    let used: HashSet<_> = used.map(|picture| picture_file(data, picture)).collect();
    let files = fs::read_dir(folder_in(data))
        .into_iter()
        .flatten()
        .flatten();
    for file in files.map(|file| file.path()) {
        if !used.contains(&file) {
            let _ = fs::remove_file(file);
        }
    }
}
