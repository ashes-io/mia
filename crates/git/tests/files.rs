//! Which files there are to name, and which a worker gets although git ignores them.

mod common;

use std::{fs, path::Path};

use common::{User, project, read, session, write};
use mia_domain::Worktree;

#[test]
fn a_project_has_all_files_but_those_that_git_ignores() {
    let user = User::new();
    write(&user.project, ".gitignore", "/target\n.env\n");
    write(&user.project, "src/家.rs", "fn main() {}");
    user.commit_all(&user.project, "More files");
    for ignored in [".env", "target/debug/app"] {
        write(&user.project, ignored, "secret");
    }
    write(&user.project, "src/not added.rs", "");

    let files = user.mia().files(&project(&user.project)).unwrap();
    for file in [".gitignore", "src/家.rs", "src/not added.rs"] {
        assert!(files.iter().any(|it| it == file), "{file}: {files:?}");
    }
    assert!(!files.iter().any(|it| it.contains("target") || it == ".env"));
}

#[test]
fn a_project_within_a_repository_has_only_its_own_files() {
    let user = User::new();
    let app = user.project.join("apps/shop");
    write(&app, "cart.rs", "");
    user.commit_all(&user.project, "An app");
    let git = user.mia();
    let shop = project(&app);
    assert_eq!(git.files(&shop).unwrap(), ["cart.rs"]);

    let worktree = git.plan(&shop, session(1), "Fix it", &user.worktrees);
    let worktree = worktree.unwrap();
    git.ensure(&worktree).unwrap();
    write(&worktree.folder, "till.rs", "");
    let mut files = git.files_of(&worktree).unwrap();
    files.sort();
    assert_eq!(files, ["cart.rs", "till.rs"]);
}

impl User {
    /// A new worktree of the project after it has been given what git ignores.
    #[track_caller]
    fn supplied(&self) -> Worktree {
        let worktree = self.worktree();
        let git = self.mia();
        git.bring_ignored(&project(&self.project), &worktree)
            .unwrap();
        worktree
    }
}

/// The files that git ignores in this folder.
fn ignored(user: &User, folder: &Path) -> Vec<String> {
    let args = ["ls-files", "--others", "--ignored", "--exclude-standard"];
    let files = user.git(folder, &args);
    files.lines().map(str::to_owned).collect()
}

#[test]
fn a_worker_gets_the_ignored_files_that_the_project_names() {
    let user = User::new();
    let project = &user.project;
    write(
        project,
        ".gitignore",
        ".env*\nsecrets.json\n/vendor/\nnode_modules/\n",
    );
    write(
        project,
        ".worktreeinclude",
        "# What the tests need\n.env*\n!.env.old\nconfig/secrets.json\nvendor/**/keys.txt\nREADME.md\nnotes.txt\n",
    );
    user.commit_all(project, "What to ignore");
    for file in [
        ".env",
        ".env.old",
        "apps/shop/.env.local",
        "config/secrets.json",
        "vendor/pay/keys.txt",
        "vendor/pay/large.bin",
        // It belongs to a package, and a folder with nothing else would look like all of them.
        "node_modules/pack/.env",
        "secrets.json",
        // Git does not ignore this one: the user has just not committed it.
        "notes.txt",
    ] {
        write(project, file, file);
    }

    let worktree = user.supplied();
    assert_eq!(
        ignored(&user, &worktree.path),
        [
            ".env",
            "apps/shop/.env.local",
            "config/secrets.json",
            "vendor/pay/keys.txt"
        ]
    );
    assert_eq!(
        read(&worktree.path, "config/secrets.json"),
        "config/secrets.json"
    );
    assert!(!worktree.path.join("notes.txt").exists());
    // They are no changes, and nobody is asked before they go with the worktree.
    let git = user.mia();
    assert!(git.changes(&worktree).unwrap().files.is_empty());
    git.remove(&worktree, &Default::default()).unwrap();
    assert!(!worktree.path.exists());
    assert_eq!(read(project, ".env"), ".env");
}

#[test]
fn nothing_comes_along_that_the_worker_could_commit() {
    let user = User::new();
    // The worker does not have this list, because it is not committed.
    write(&user.project, ".gitignore", ".env\n");
    write(&user.project, ".worktreeinclude", ".env\n");
    write(&user.project, ".env", "KEY=secret");
    let worktree = user.supplied();
    assert!(!worktree.path.join(".env").exists());
}

#[test]
fn a_folder_that_is_named_comes_along_as_a_whole() {
    let user = User::new();
    write(&user.project, ".gitignore", "node_modules/\n");
    write(&user.project, ".worktreeinclude", "node_modules/\n");
    user.commit_all(&user.project, "What to ignore");
    write(&user.project, "node_modules/pack/cli.js", "");
    write(&user.project, "node_modules/pack/.env", "");
    let worktree = user.supplied();
    let files = ["node_modules/pack/.env", "node_modules/pack/cli.js"];
    assert!(files.iter().all(|file| worktree.path.join(file).is_file()));
}

#[test]
fn what_the_worker_has_already_stays_and_what_is_missing_comes_back() {
    let user = User::new();
    write(&user.project, ".gitignore", ".env*\n");
    write(&user.project, ".worktreeinclude", ".env*\n");
    user.commit_all(&user.project, "What to ignore");
    write(&user.project, ".env", "PORT=1");
    let worktree = user.supplied();
    write(&worktree.path, ".env", "PORT=2");
    write(&user.project, ".env.test", "PORT=3");
    let git = user.mia();
    git.bring_ignored(&project(&user.project), &worktree)
        .unwrap();
    assert_eq!(read(&worktree.path, ".env"), "PORT=2");
    assert_eq!(read(&worktree.path, ".env.test"), "PORT=3");
}

#[cfg(unix)]
#[test]
fn links_do_not_lead_out_of_the_worktree() {
    use std::os::unix::fs::symlink;

    let user = User::new();
    let elsewhere = user.folder.join("elsewhere");
    write(&user.folder, "shared.env", "PORT=1");
    fs::create_dir(&elsewhere).unwrap();
    // In what is committed, the folder `config` is a link to another place.
    symlink(&elsewhere, user.project.join("config")).unwrap();
    write(&user.project, ".gitignore", "*.env\n/packs/\n");
    write(&user.project, ".worktreeinclude", "*.env\n/packs\n");
    user.commit_all(&user.project, "A link");
    fs::remove_file(user.project.join("config")).unwrap();
    write(&user.project, "config/a.env", "");

    symlink("../shared.env", user.project.join("b.env")).unwrap();
    write(&user.project, "packs/tool/run.js", "run");
    fs::create_dir(user.project.join("packs/bin")).unwrap();
    symlink("../tool/run.js", user.project.join("packs/bin/run")).unwrap();

    let worktree = user.supplied();
    assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);
    // The worker may write to it, so it is no link to the user's file.
    assert!(!worktree.path.join("b.env").is_symlink());
    assert_eq!(read(&worktree.path, "b.env"), "PORT=1");
    // One within the project goes on leading to what lies beside it.
    let link = fs::read_link(worktree.path.join("packs/bin/run")).unwrap();
    assert_eq!(link, Path::new("../tool/run.js"));
}
