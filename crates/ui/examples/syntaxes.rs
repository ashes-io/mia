//! Writes down whose definitions colour the code that mia shows, for the package to bring along:
//! `syntaxes <folder>` makes a file there for each licence, below a folder named after its kind.

use std::{env, fs, path::PathBuf};

fn main() -> std::io::Result<()> {
    let folder = PathBuf::from(env::args_os().nth(1).expect("the folder to write to"));
    let listing = two_face::acknowledgement::listing();
    for licence in listing.for_syntaxes().iter().chain(listing.for_themes()) {
        let of = folder.join(format!("{:?}", licence.ty));
        fs::create_dir_all(&of)?;
        // `syntaxes/01_Packages/Rust/LICENSE.txt` is that of Rust.
        let place = licence.rel_path.parent().unwrap_or(&licence.rel_path);
        let name = place.to_string_lossy().replace(['/', '\\'], " ");
        fs::write(of.join(name), &licence.text)?;
    }
    Ok(())
}
