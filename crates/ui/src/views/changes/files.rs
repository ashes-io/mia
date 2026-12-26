//! The changed files as a tree, however many there are.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    ffi::OsStr,
    path::{Path, PathBuf},
};

use gpui_kit::{SharedString, base::TreeItem};
use mia_domain::ChangedFile;

/// The changed files as they are listed.
#[derive(Default)]
pub struct Files {
    pub all: Vec<ChangedFile>,
    /// Which file an entry of the tree stands for. Folders are not in it.
    nth: HashMap<SharedString, usize>,
    /// The files as they stand in the tree, from top to bottom.
    order: Vec<SharedString>,
}

impl Files {
    pub fn new(all: &[ChangedFile]) -> Self {
        let entries = all.iter().enumerate();
        let mut files = Self {
            nth: entries.map(|(nth, file)| (id(file), nth)).collect(),
            all: all.to_vec(),
            order: Vec::with_capacity(all.len()),
        };
        let tree = files.tree(&HashSet::new(), |_| SharedString::default());
        list(&tree, &mut files.order);
        files
    }

    pub fn get(&self, id: &SharedString) -> Option<&ChangedFile> {
        self.nth.get(id).map(|nth| &self.all[*nth])
    }

    /// The entries of the tree. Folders come before files, and a folder that holds nothing but
    /// another folder is one entry with it.
    pub fn tree(
        &self,
        folded: &HashSet<SharedString>,
        say: impl Fn(&ChangedFile) -> SharedString,
    ) -> Vec<TreeItem> {
        let mut root = Folder::default();
        for file in &self.all {
            let mut names = file.path.iter();
            let name = names.next_back().unwrap_or_default();
            let folder = names.fold(&mut root, |folder, name| {
                folder.folders.entry(name).or_default()
            });
            folder.files.insert(name, file);
        }
        root.entries(Path::new(""), folded, &say)
    }

    pub fn first(&self) -> Option<&SharedString> {
        self.order.first()
    }

    pub fn last(&self) -> Option<&SharedString> {
        self.order.last()
    }

    /// The file that is `steps` further down the tree, if there is one.
    pub fn next(&self, from: &SharedString, steps: isize) -> Option<&SharedString> {
        let here = self.order.iter().position(|id| id == from)?;
        self.order.get(here.checked_add_signed(steps)?)
    }

    /// The next file in tree order that has not been seen yet, wrapping around to the top.
    pub fn next_unseen(
        &self,
        from: &SharedString,
        mut is_seen: impl FnMut(&ChangedFile) -> bool,
    ) -> Option<&SharedString> {
        let here = self.order.iter().position(|id| id == from)?;
        let indices = (here + 1..self.order.len()).chain(0..here);
        indices
            .map(|idx| &self.order[idx])
            .find(|id| self.get(id).is_some_and(|file| !is_seen(file)))
    }
}

fn list(entries: &[TreeItem], order: &mut Vec<SharedString>) {
    for entry in entries {
        match entry.is_folder() {
            true => list(&entry.children, order),
            false => order.push(entry.id.clone()),
        }
    }
}

/// What a file is called in the tree and in the user's notes. It tells every two files apart, also
/// those whose names are no text.
pub fn id(file: &ChangedFile) -> SharedString {
    format!("{:?}", file.path).into()
}

#[derive(Default)]
struct Folder<'a> {
    folders: BTreeMap<&'a OsStr, Folder<'a>>,
    files: BTreeMap<&'a OsStr, &'a ChangedFile>,
}

impl Folder<'_> {
    fn entries(
        self,
        path: &Path,
        folded: &HashSet<SharedString>,
        say: &impl Fn(&ChangedFile) -> SharedString,
    ) -> Vec<TreeItem> {
        let folders = self.folders.into_iter().map(|(name, mut folder)| {
            let mut name = PathBuf::from(name);
            while folder.files.is_empty()
                && folder.folders.len() == 1
                && let Some((only, inner)) = folder.folders.pop_first()
            {
                name.push(only);
                folder = inner;
            }
            let path = path.join(&name);
            // A file of the same name can have been there before.
            let id = SharedString::from(format!("{path:?}/"));
            TreeItem::new(id.clone(), name.to_string_lossy().into_owned())
                .expanded(!folded.contains(&id))
                .children(folder.entries(&path, folded, say))
        });
        let files = self.files.values();
        let files = files.map(|file| TreeItem::new(id(file), say(file)));
        folders.chain(files).collect()
    }
}

#[cfg(test)]
mod tests {
    use mia_domain::{ChangeKind, Content, FileKind};

    use super::*;

    fn files(paths: &[&str]) -> Files {
        let file = |path: &&str| ChangedFile {
            path: path.into(),
            kind: ChangeKind::Edited,
            file: FileKind::File,
            was: None,
            content: Content::Binary {
                before: 0,
                after: 0,
            },
            before: None,
            after: None,
        };
        Files::new(&paths.iter().map(file).collect::<Vec<_>>())
    }

    /// The tree as it would be drawn.
    fn drawn(files: &Files) -> Vec<String> {
        fn draw(entries: &[TreeItem], depth: usize, lines: &mut Vec<String>) {
            for entry in entries {
                lines.push("  ".repeat(depth) + &entry.label);
                draw(&entry.children, depth + 1, lines);
            }
        }
        let tree = files.tree(&HashSet::new(), |file| {
            let name = file.path.file_name().unwrap();
            name.to_string_lossy().into_owned().into()
        });
        let mut lines = Vec::new();
        draw(&tree, 0, &mut lines);
        lines
    }

    #[test]
    fn folders_come_first_and_lonely_ones_share_a_line() {
        let files = files(&[
            "README.md",
            "crates/ui/src/a.rs",
            "crates/ui/src/views/b.rs",
            "docs/adr/1.md",
        ]);
        let expected = [
            "crates/ui/src",
            "  views",
            "    b.rs",
            "  a.rs",
            "docs/adr",
            "  1.md",
            "README.md",
        ];
        assert_eq!(drawn(&files), expected);
    }

    #[test]
    fn a_file_and_the_folder_in_its_place_are_two_entries() {
        let files = files(&["a", "a/b"]);
        let tree = files.tree(&HashSet::new(), |_| SharedString::default());
        assert_eq!(tree.len(), 2);
        assert_ne!(tree[0].id, tree[1].id);
        assert!(files.get(&tree[0].id).is_none());
        assert_eq!(files.get(&tree[1].id).unwrap().path, Path::new("a"));
    }

    #[test]
    fn one_goes_from_file_to_file_as_they_are_listed() {
        let files = files(&["a.rs", "src/b.rs", "z.rs"]);
        let next = |path: &str, steps| {
            let next = files.next(&format!("{path:?}").into(), steps);
            next.map(|id| files.get(id).unwrap().path.to_str().unwrap())
        };
        assert_eq!(next("src/b.rs", 1), Some("a.rs"));
        assert_eq!(next("a.rs", -1), Some("src/b.rs"));
        assert_eq!(next("src/b.rs", -1), None);
        assert_eq!(next("z.rs", 1), None);
    }
}
