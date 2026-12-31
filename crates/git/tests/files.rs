//! Which files there are to name.

mod common;

use common::{User, project, session, write};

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
