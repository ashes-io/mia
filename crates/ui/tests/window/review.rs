//! Looking through what a worker has changed, in the panel beside its session.

use std::{collections::HashMap, fs, path::PathBuf, sync::Arc};

use gpui_kit::{
    Role as Part, TestAppContext,
    test::{TestQueryExt as _, TestWindowExt as _},
};
use mia_domain::*;
use mia_git::Git;
use mia_ui::*;
use serde_json::{Value, json};

use crate::{
    repository,
    sample::{self, Backstage, id},
    user::User,
};

pub const WORKER: u128 = 12;

/// The window with a worker's changes open.
pub struct Open<'a> {
    pub user: User<'a>,
    review: Review,
    lines: HashMap<PathBuf, String>,
}

/// The worker on the stream decoder is done, and the panel beside it is open.
pub async fn open(cx: &mut TestAppContext) -> Open<'_> {
    let (review, lines) = sample::changes::review(Language::EN);
    let compared = lines.clone();
    let compare = move |file: &ChangedFile| Ok(compared[&file.path].clone());
    let user = opened(WORKER, json!({}), review.clone(), compare, cx).await;
    Open {
        user,
        review,
        lines,
    }
}

/// The window with this session on the stage, and with what it and the worker have changed.
pub async fn opened<'a>(
    session: u128,
    notes: Value,
    review: Review,
    compare: impl Fn(&ChangedFile) -> std::result::Result<String, Refused> + 'static,
    cx: &'a mut TestAppContext,
) -> User<'a> {
    let workbench = sample::workbench(Language::EN);
    opened_in(workbench, session, notes, review, compare, cx).await
}

async fn opened_in<'a>(
    mut workbench: Workbench,
    session: u128,
    notes: Value,
    review: Review,
    compare: impl Fn(&ChangedFile) -> std::result::Result<String, Refused> + 'static,
    cx: &'a mut TestAppContext,
) -> User<'a> {
    let mut sessions = workbench.sessions.iter_mut();
    let worker = sessions.find(|it| it.id == id(WORKER)).unwrap();
    sample::changes::leave(worker, review.changes.extent());
    let memory = json!({
        "language": "English", "panes": sample::panes(&[&[session]]),
        "panel": "Changes", "side_open": true,
    });
    workbench.settings.insert("window".into(), memory);
    workbench.settings.insert("reviews".into(), notes);
    let backstage = Backstage::default();
    backstage.compares(compare);
    for session in [WORKER, session] {
        backstage.has_changed(id(session), Ok(review.clone()));
    }
    let mut user = User::with(Ok(Arc::new(workbench)), backstage, cx).await;
    user.resize(1400., 1200.);
    user
}

impl User<'_> {
    /// The lines of the open file that are on screen, without their numbers.
    fn lines(&mut self) -> Vec<String> {
        self.see(|window| {
            let lines = window.find_all_by_role(Part::Label);
            let lines = lines.iter().filter(|line| line.visible());
            lines
                .filter_map(|line| line.value().map(str::to_owned))
                .collect()
        })
    }

    fn reads(&mut self, line: &str) -> bool {
        self.lines().iter().any(|it| it == line)
    }

    /// The file that is selected in the tree.
    fn selected(&mut self) -> String {
        self.see(|window| {
            let entries = window.find_all_by_role(Part::TreeItem);
            let selected = entries.iter().find(|it| it.selected() == Some(true));
            selected
                .and_then(|it| it.label())
                .unwrap_or_default()
                .into()
        })
    }
}

#[gpui_kit::test]
async fn the_files_are_a_tree_and_the_open_one_is_read_line_by_line(cx: &mut TestAppContext) {
    let mut user = open(cx).await.user;
    let propose = user.find("Open a pull request").bounds();
    let more = user.find("More").bounds();
    assert!(
        (propose.top() - more.top()).abs() < gpui_kit::px(4.),
        "more button must never wrap onto an orphan row: propose={propose:?}, more={more:?}"
    );
    user.click("Enlarge");
    let merge = user.find("Merge into main").bounds();
    let propose = user.find("Open a pull request").bounds();
    let more = user.find("More").bounds();
    assert!(
        (merge.top() - propose.top()).abs() < gpui_kit::px(4.)
            && (merge.top() - more.top()).abs() < gpui_kit::px(4.),
        "wide review footer actions share one row: merge={merge:?}, propose={propose:?}, more={more:?}"
    );
    user.click("Back to the side");
    let expected = [
        "crates/decoder",
        "src",
        "lib.rs, 14 added, 5 removed",
        "lossy.rs, deleted, 0 added, 3 removed",
        "tail.rs, new, 15 added, 0 removed",
        "tests",
        "data",
        "split.bin, new",
        "stream.rs, 9 added, 0 removed",
    ];
    assert_eq!(user.names(Part::TreeItem)[..expected.len()], expected);
    assert_eq!(user.selected(), "lib.rs, 14 added, 5 removed");
    assert!(user.sees("7 files  ·  +39 −9"), "{}", user.everything());
    assert!(user.sees("main has moved on, and this still fits into it"));
    assert!(user.sees("2 files you had changed but not committed when it began are not in here"));
    assert!(user.reads("mod tail;"));
    // What is the same is folded until the user wants to see it.
    let unchanged = "    CutOff,";
    assert!(!user.reads(unchanged));
    user.click("The whole file");
    assert!(user.reads(unchanged));

    user.click("split.bin, new");
    assert!(user.sees("Not a text: 18.4 KB"));
    assert!(user.lines().is_empty());
}

#[gpui_kit::test]
async fn one_key_leads_from_change_to_change_and_from_file_to_file(cx: &mut TestAppContext) {
    let mut user = open(cx).await.user;
    let library = "lib.rs, 14 added, 5 removed";
    // The keyboard is where the user writes to the agent, and stays there. The library has six
    // groups of changed lines.
    user.press("f7 f7 f7 f7 f7 f7");
    assert_eq!(user.selected(), library);
    user.press("f7");
    assert_eq!(user.selected(), "lossy.rs, deleted, 0 added, 3 removed");
    user.press("f7");
    assert_eq!(user.selected(), "tail.rs, new, 15 added, 0 removed");
    user.press("shift-f7 shift-f7");
    assert_eq!(user.selected(), library);
    assert!(user.reads("            false => Err(Error::CutOff),"));
}

#[gpui_kit::test]
async fn a_file_counts_as_seen_until_it_changes(cx: &mut TestAppContext) {
    let Open {
        mut user, review, ..
    } = open(cx).await;
    user.click("lib.rs, 14 added, 5 removed");
    user.press("space");
    assert!(user.sees("7 files  ·  +39 −9  ·  1 of 7 seen"));
    assert_eq!(user.selected(), "lossy.rs, deleted, 0 added, 3 removed");
    user.press("space");
    let seen = "lib.rs, 14 added, 5 removed, seen";
    assert!(user.sees(seen));
    let kept = user.kept("reviews").unwrap();

    let mut changes = Changes::clone(&review.changes);
    changes.files[1].after = Some("3".into());
    let changed = Review {
        changes: Arc::new(changes),
        ..review
    };
    let backstage = user.backstage.clone();
    let tell = |user: &mut User, review: Review| {
        user.act(|_, cx| backstage.changes(id(WORKER), Ok(review), cx));
    };
    tell(&mut user, changed);
    assert!(!user.sees(seen));
    assert!(user.sees("lossy.rs, deleted, 0 added, 3 removed, seen"));

    // It is known when mia is started again.
    let (review, _) = sample::changes::review(Language::EN);
    let compare = |_: &ChangedFile| Err(Hurdle::Changed.into());
    let cx = user.cx;
    let mut user = opened(WORKER, kept, review, compare, cx).await;
    assert!(user.sees(seen));
}

#[gpui_kit::test]
async fn the_user_stays_where_they_are_while_the_worker_goes_on(cx: &mut TestAppContext) {
    let Open {
        mut user,
        review,
        mut lines,
    } = open(cx).await;
    user.click("stream.rs, 9 added, 0 removed");
    assert!(user.reads("fn a_character_can_be_split() {"));

    let path = PathBuf::from("crates/decoder/tests/stream.rs");
    let old = lines.remove(&path).unwrap();
    let new = old.replace("a_character_can_be_split", "characters_can_be_split");
    let mut changes = Changes::clone(&review.changes);
    changes.files.retain(|file| file.path != *"README.md");
    let file = changes.files.iter_mut().find(|file| file.path == path);
    file.unwrap().after = Some("3".into());
    user.backstage.compares(move |_| Ok(new.clone()));
    let review = Review {
        changes: Arc::new(changes),
        ..review
    };
    let backstage = user.backstage.clone();
    user.act(|_, cx| backstage.changes(id(WORKER), Ok(review), cx));
    assert_eq!(user.selected(), "stream.rs, 9 added, 0 removed");
    assert!(user.reads("fn characters_can_be_split() {"));
    assert!(!user.sees("README.md, 1 added, 1 removed"));
}

#[gpui_kit::test]
async fn text_is_found_in_the_open_file_also_where_it_is_folded(cx: &mut TestAppContext) {
    let mut user = open(cx).await.user;
    user.click("lib.rs, 14 added, 5 removed");
    user.press("ctrl-f");
    user.type_in("cutoff");
    assert!(user.sees("1 of 3"));
    assert!(user.reads("    CutOff,"));
    user.press("enter enter");
    assert!(user.sees("3 of 3"));
    user.press("enter");
    assert!(user.sees("1 of 3"));
    user.press("shift-enter escape");
    assert!(!user.sees("3 of 3"));
}

#[gpui_kit::test]
async fn nobody_looks_at_changes_that_are_not_on_screen(cx: &mut TestAppContext) {
    let mut user = open(cx).await.user;
    let is_followed = |user: &User| user.backstage.is_followed(id(WORKER));
    assert!(is_followed(&user));
    user.click("Items");
    assert!(!is_followed(&user));
    user.click("Changes");
    assert!(is_followed(&user));
    user.click("Side panel");
    assert!(!is_followed(&user));
}

#[gpui_kit::test]
async fn what_mia_cannot_tell_is_said(cx: &mut TestAppContext) {
    let mut user = open(cx).await.user;
    let backstage = user.backstage.clone();
    let say = |user: &mut User, hurdle: Hurdle| {
        user.act(|_, cx| backstage.changes(id(WORKER), Err(hurdle.into()), cx));
    };
    say(&mut user, Hurdle::NotTrusted);
    assert!(user.sees("The changes cannot be shown"));
    assert!(user.sees("You have not trusted the project"));
    say(&mut user, Hurdle::Gone);
    assert!(user.sees("No changes"));
    say(&mut user, Hurdle::NoRepository);
    assert!(user.sees("Changes need Git"));
    assert!(!user.sees("The changes cannot be shown"));
}

#[gpui_kit::test]
async fn the_home_of_a_bot_leads_to_the_changes_of_its_workers(cx: &mut TestAppContext) {
    let (review, lines) = sample::changes::review(Language::EN);
    let compare = move |file: &ChangedFile| Ok(lines[&file.path].clone());
    let home = 100 + sample::CELIA;
    let mut user = opened(home, json!({}), review, compare, cx).await;
    assert!(user.sees("Changes of workers"));
    let worker = "Fix the stream decoder, shop-web  ·  Done  ·  Changes wait for you, 12 min";
    user.click_in("workers", worker);
    assert_eq!(user.selected(), "lib.rs, 14 added, 5 removed");
}

/// What is not committed in the project's own folder, and its lines.
fn in_place() -> (
    Review,
    impl Fn(&ChangedFile) -> std::result::Result<String, Refused>,
) {
    let (review, lines) = sample::changes::review(Language::EN);
    let review = Review {
        standing: Standing::InPlace {
            branch: Some("main".into()),
        },
        ..review
    };
    (review, move |file: &ChangedFile| {
        Ok(lines[&file.path].clone())
    })
}

#[gpui_kit::test]
async fn a_session_in_the_project_gets_comments_on_what_is_not_committed(cx: &mut TestAppContext) {
    let direct = 20;
    let (review, compare) = in_place();
    let mut user = opened(direct, json!({}), review, compare, cx).await;
    assert!(user.sees("7 files  ·  +39 −9"));
    assert!(user.sees("Everything not committed yet in shop-web  ·  main"));
    // It is the user's folder: nobody merges or discards anything there.
    assert!(user.see(|window| window.try_find("landing")).is_none());

    user.click("README.md, 1 added, 1 removed");
    user.press("enter f7 c");
    user.type_in("Not needed.");
    user.press("enter");
    user.click("Send 1 comment to Claude Code");
    let asked = user.asked();
    let [Command::Session(SessionCommand::Say { session, words, .. })] = &asked[..] else {
        panic!("{asked:?}");
    };
    assert_eq!(*session, id(direct));
    assert!(words.text.ends_with("\n\nNot needed."), "{words:?}");
    assert!(!user.sees("Not needed."));
}

#[gpui_kit::test]
async fn a_bot_in_a_project_shows_its_workers_and_what_is_not_committed(cx: &mut TestAppContext) {
    let mut workbench = sample::workbench(Language::EN);
    sample::joins(&mut workbench, sample::CELIA, 1, SessionState::Idle(None));
    let home = workbench.sessions.last().unwrap().id;
    let worker = workbench.sessions.iter_mut();
    let worker = worker.into_iter().find(|it| it.id == id(WORKER)).unwrap();
    worker.role = Role::Worker {
        space: Space::in_project(id(sample::CELIA), id(1)),
        item: None,
        parent: Some(home),
    };
    let (review, compare) = in_place();
    let home = 1000 + 10 * sample::CELIA + 1;
    let mut user = opened_in(workbench, home, json!({}), review, compare, cx).await;
    assert!(user.sees("Changes of workers"));
    assert!(user.sees("Everything not committed yet in shop-web  ·  main"));
    assert_eq!(user.selected(), "lib.rs, 14 added, 5 removed");
}

/// What mia sees of a real repository.
fn look(git: &Git, worktree: &Worktree) -> (Review, mia_git::Look) {
    let look = git.changes(worktree).unwrap();
    let review = Review {
        changes: look.changes.clone(),
        standing: git.standing(worktree, &look).unwrap(),
    };
    (review, look)
}

#[gpui_kit::test]
async fn changes_in_a_real_repository_are_shown_as_they_are(cx: &mut TestAppContext) {
    let owner = repository::User::new();
    let git = owner.mia();
    let worktree = owner.worktree();
    let at = |name: &str| worktree.path.join(name);
    fs::write(at("README.md"), "# Decoder\n\n读流。\n").unwrap();
    fs::remove_file(at("src/main.rs")).unwrap();
    fs::write(at("a b\tc.rs"), "fn odd() {}").unwrap();
    fs::write(at("logo.png"), [0, 159, 146, 150]).unwrap();
    repository::write(&owner.project, "README.md", "# The decoder\n");
    owner.commit_all(&owner.project, "Rename it");
    let (review, look) = look(&git, &worktree);
    let compare = move |file: &ChangedFile| Ok(git.compare(&look, file).unwrap());
    let mut user = opened(WORKER, json!({}), review, compare, cx).await;

    let expected = [
        "src",
        "main.rs, deleted, 0 added, 1 removed",
        "README.md, 2 added, 0 removed",
        "a b\tc.rs, new, 1 added, 0 removed",
        "logo.png, new",
    ];
    assert_eq!(user.names(Part::TreeItem), expected);
    assert!(user.sees("Conflicts with main in README.md"));
    assert!(user.reads("fn main() {}"));
    user.click("README.md, 2 added, 0 removed");
    assert!(user.reads("读流。"));
    user.click("a b\tc.rs, new, 1 added, 0 removed");
    assert!(user.reads("fn odd() {}"));
    user.click("logo.png, new");
    assert!(user.sees("Not a text: 4 B"));
}

#[gpui_kit::test]
async fn ten_thousand_files_and_fifty_thousand_lines_are_no_trouble(cx: &mut TestAppContext) {
    let owner = repository::User::new();
    let git = owner.mia();
    let worktree = owner.worktree();
    let lines = (0..50_000).map(|nth| format!("let x{nth} = {nth};\n"));
    let lines: String = lines.collect();
    fs::write(worktree.path.join("large.rs"), lines).unwrap();
    for nth in 0..10_000 {
        let folder = worktree.path.join(format!("many/{}", nth % 100));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(format!("{nth}.txt")), "1\n").unwrap();
    }
    let (review, look) = look(&git, &worktree);
    let compare = move |file: &ChangedFile| Ok(git.compare(&look, file).unwrap());
    let mut user = opened(WORKER, json!({}), review, compare, cx).await;
    assert!(user.sees("10,001 files  ·  +60,000 −0"));
    // Only what is on screen is drawn.
    assert!(user.names(Part::TreeItem).len() < 100);
    user.click("many");
    user.click("large.rs, new, 50,000 added, 0 removed");
    assert!(user.reads("let x0 = 0;"));
    assert!(user.lines().len() < 100);
    user.press("ctrl-f");
    user.type_in("x49999 ");
    assert!(user.sees("1 of 1"));
    assert!(user.reads("let x49999 = 49999;"));
}

#[gpui_kit::test]
async fn the_changes_can_have_all_the_room(cx: &mut TestAppContext) {
    let mut user = open(cx).await.user;
    let is_side_by_side = |user: &mut User| {
        user.see(|window| {
            let line = |text| {
                window
                    .find_all_by_role(Part::Label)
                    .into_iter()
                    .find(|it| it.visible() && it.value() == Some(text))
                    .unwrap_or_else(|| panic!("missing diff line {text:?}"))
                    .bounds()
            };
            let before = line("use crate::frame::Frame;");
            let after = line("use crate::{frame::Frame, tail::Tail};");
            after.left() > before.right() && (after.top() - before.top()).abs() < gpui_kit::px(4.)
        })
    };
    assert!(
        user.sees("Waits for you, Two things need you")
            && user.sees("Before and after side by side")
    );
    assert!(
        !is_side_by_side(&mut user),
        "narrow side panel starts in unified mode while keeping the toggle visible"
    );
    // Clicking the side-by-side toggle in a narrow panel widens the panel automatically.
    user.click("Before and after side by side");
    assert!(user.sees("Back to the side"));
    assert!(is_side_by_side(&mut user));

    // In the wide view the changed-files tree can be tucked away and brought back.
    user.click("Show or hide changed files");
    assert!(!user.sees("lib.rs, 14 added, 5 removed"));
    user.click("Show or hide changed files");
    assert!(user.sees("lib.rs, 14 added, 5 removed"));

    user.press("escape");
    assert!(user.sees("Enlarge"));
    assert!(!is_side_by_side(&mut user));

    user.click("Enlarge");
    user.wait_to_see("Before and after side by side");
    // The keyboard finds nothing that is out of sight.
    user.press("f6 f6 f6 f6");
    assert!(user.sees("Back to the side"));
    user.click("lib.rs, 14 added, 5 removed");
    user.press("escape");
    assert!(user.sees("Enlarge"));
    // Whoever goes somewhere else sees where they are.
    user.click("Enlarge");
    user.press("ctrl-2");
    assert!(!user.sees("Back to the side"));
}

#[gpui_kit::test]
async fn f7_opens_the_changes_panel_and_space_wraps_to_the_next_unseen_file(
    cx: &mut TestAppContext,
) {
    let mut user = open(cx).await.user;
    user.click("Side panel");
    assert!(!user.sees("7 files  ·  +39 −9"));

    user.press("f7");
    assert!(
        user.sees("7 files  ·  +39 −9"),
        "F7 opens the Changes panel when the active session has changes"
    );
    assert_eq!(user.selected(), "lib.rs, 14 added, 5 removed");

    // Mark tail.rs through stream.rs seen, leave lib.rs and lossy.rs unseen, then mark README.md seen.
    for file in [
        "tail.rs, new, 15 added, 0 removed",
        "stream.rs, 9 added, 0 removed",
        "README.md, 1 added, 1 removed",
    ] {
        user.click(file);
        user.press("space");
    }
    assert_eq!(
        user.selected(),
        "lib.rs, 14 added, 5 removed",
        "Space on the last file wraps around to the first remaining unseen file"
    );
    user.press("space");
    assert_eq!(
        user.selected(),
        "lossy.rs, deleted, 0 added, 3 removed",
        "Space advances to the next unseen file, skipping any already seen"
    );
}

#[gpui_kit::test]
async fn commenting_without_a_selection_holds_back_merge_counts_drafts_and_leads_to_helpers(
    cx: &mut TestAppContext,
) {
    let mut user = open(cx).await.user;
    user.click("lib.rs, 14 added, 5 removed");
    user.press("enter c");
    assert!(
        user.sees("Add comment"),
        "pressing C without a line selection opens an inline comment on the current change"
    );
    assert!(user.sees("Finish or cancel your comment first."));
    assert_eq!(
        user.find("Merge into main").disabled(),
        Some(true),
        "Merge is held back while an unsaved inline comment editor is open"
    );
    assert_eq!(user.find("Open a pull request").disabled(), Some(true));
    user.click("Cancel");

    // The toolbar button opens the same inline comment without requiring a line selection.
    user.click("Comment on change (C)");
    assert!(user.sees("Add comment"));

    user.type_in("Check empty chunk boundary");
    user.press("enter");
    assert!(
        user.sees("lib.rs, 14 added, 5 removed, 1 comment"),
        "file tree shows the pending draft comment count for the file"
    );

    user.click("Delete");
    assert!(user.sees("lib.rs, 14 added, 5 removed"));
    assert!(user.find("Merge into main").disabled() != Some(true));

    user.backstage.drafts.borrow_mut().insert(
        mia_models::Helper::PullRequest,
        mia_models::Draft {
            text: String::new(),
            fallback: None,
        },
    );
    user.click("Open a pull request");
    user.click("Have it written");
    assert!(user.sees(
        "No agent is ready to write this yet. Install or set up an agent in the settings, under Agents."
    ));
}
