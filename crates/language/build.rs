//! Turns the catalogues into code. A mistake in one of them ends the build.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::ExitCode,
};

#[path = "build/texts.rs"]
mod texts;

use texts::{Catalogue, code};

fn main() -> ExitCode {
    println!("cargo::rerun-if-changed=catalogues");
    let folder = Path::new(&env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("catalogues");
    let catalogues: Vec<_> = sorted(&folder)
        .map(|folder| Catalogue {
            language: folder.file_name().unwrap().to_str().unwrap().into(),
            files: sorted(&folder)
                .map(|path| (path.clone(), fs::read_to_string(path).unwrap()))
                .collect(),
        })
        .collect();
    match code(&catalogues) {
        Ok(code) => {
            let place = PathBuf::from(env::var_os("OUT_DIR").unwrap());
            fs::write(place.join("texts.rs"), code).unwrap();
            ExitCode::SUCCESS
        }
        Err(mistake) => {
            println!("cargo::error={mistake}");
            ExitCode::FAILURE
        }
    }
}

fn sorted(folder: &Path) -> impl Iterator<Item = PathBuf> {
    let mut paths: Vec<_> = (fs::read_dir(folder).unwrap())
        .map(|entry| entry.unwrap().path())
        .collect();
    paths.sort();
    paths.into_iter()
}
