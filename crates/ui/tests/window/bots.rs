//! Inspecting and editing a bot's profile and its persistent files.

use std::{fs, path::PathBuf};

use gpui_kit::TestAppContext;
use mia_domain::*;
use mia_ui::Language;

use crate::{
    sample::{self, id},
    user::User,
};

/// Someone who looks at the profile of Celia, who has both files and a topic in her memory.
async fn at_the_profile(cx: &mut TestAppContext) -> User<'_> {
    let mut user = User::of(sample::workbench(Language::EN), cx).await;
    let files = [
        (BotFile::Identity, "You build things.\n"),
        (BotFile::Memory, "- The user likes short names.\n"),
        (BotFile::Topic("releases".into()), "Tags begin with a v.\n"),
    ];
    let files = files.map(|(file, text)| (file, text.to_owned())).into();
    user.backstage
        .files
        .borrow_mut()
        .insert(sample::space(sample::CELIA), files);
    user.resize(1400., 2000.);
    user.open("profile of celia");
    user
}

fn celia(workbench: &Workbench) -> Bot {
    workbench
        .bot(id(sample::CELIA))
        .expect("she is there")
        .clone()
}

fn edited(user: &User) -> Vec<Bot> {
    let asked = user.asked().into_iter();
    asked
        .filter_map(|command| match command {
            Command::Bot(BotCommand::Edit(bot)) => Some(bot),
            _ => None,
        })
        .collect()
}

#[gpui_kit::test]
async fn changes_in_a_profile_are_made_at_once_and_add_up(cx: &mut TestAppContext) {
    let mut user = at_the_profile(cx).await;
    user.act(|window, _| window.activate_window());
    user.click("Change its looks");
    user.click("Witch");
    user.click("Close");
    user.click("Edits files freely, Asks only before it runs a command");
    user.click("Name");
    user.press("ctrl-a");
    user.type_in("Cecilia");
    user.press("enter");
    user.click("Position");
    user.press("ctrl-a");
    user.type_in("Architect");
    user.press("enter");
    user.click("What it is for");
    user.press("ctrl-a");
    user.type_in("Builds bridges.");
    // Whoever goes on elsewhere is done with the sentence.
    user.click("Name");
    assert!(user.sees("Name"));

    let edits = edited(&user);
    assert_eq!(edits.len(), 5, "{edits:#?}");
    let before = celia(&sample::workbench(Language::EN));
    let expected = Bot {
        name: "Cecilia".into(),
        position: "Architect".into(),
        job: "Builds bridges.".into(),
        portrait: Portrait::Drawn(Character::Person(Person::Witch)),
        permission: PermissionMode::AcceptEdits,
        ..before
    };
    assert_eq!(edits.last(), Some(&expected));
}

#[gpui_kit::test]
async fn chance_picks_somebody_whom_no_other_bot_is(cx: &mut TestAppContext) {
    let mut user = at_the_profile(cx).await;
    let bots = sample::workbench(Language::EN).bots;
    let others = bots.iter().filter(|bot| bot.id != id(sample::CELIA));
    let taken: Vec<_> = others.map(|bot| bot.portrait).collect();
    user.click("Change its looks");
    user.click("Anybody");
    // Whoever does not like the first one goes on.
    user.click("Anybody");
    let picked: Vec<_> = edited(&user).iter().map(|bot| bot.portrait).collect();
    assert_eq!(picked.len(), 2);
    assert_ne!(picked[0], picked[1]);
    assert!(picked.iter().all(|it| !taken.contains(it)), "{picked:?}");
}

#[gpui_kit::test]
async fn a_bot_can_have_a_picture_of_the_users_own(cx: &mut TestAppContext) {
    let mut user = at_the_profile(cx).await;
    let choose = |user: &mut User, file: PathBuf| {
        user.click("Choose a picture…");
        (user.cx).simulate_path_prompt_response(|_| Some(vec![file]));
        user.cx.run_until_parked();
    };
    let folder = tempfile::tempdir().unwrap();
    let letter = folder.path().join("letter.txt");
    fs::write(&letter, "Dear Celia").unwrap();
    let photograph = folder.path().join("me.png");
    let lilac = image::Rgb([205, 191, 255]);
    let image = image::RgbImage::from_pixel(40, 30, lilac);
    image.save(&photograph).unwrap();

    user.click("Change its looks");
    choose(&mut user, letter);
    assert!(user.sees("This is no picture that Mia knows. Take a PNG, JPEG or WebP."));
    assert_eq!(edited(&user), []);

    choose(&mut user, photograph);
    assert!(!user.sees("This is no picture that Mia knows. Take a PNG, JPEG or WebP."));
    let [bot] = &edited(&user)[..] else {
        panic!("the bot was changed once");
    };
    let Portrait::Own { picture, tones } = bot.portrait else {
        panic!("{:?}", bot.portrait);
    };
    assert!(user.kept_pictures().iter().any(|(id, _)| *id == picture));
    // It gets the colours of whoever goes best with it.
    assert_eq!(tones, Character::Person(Person::Raincoat));
}

#[gpui_kit::test]
async fn a_profile_says_how_much_the_bot_does_and_leads_to_it(cx: &mut TestAppContext) {
    let mut user = at_the_profile(cx).await;
    let workbench = sample::workbench(Language::EN);
    let done = workbench
        .items
        .iter()
        .filter(|item| item.owner.bot == id(sample::CELIA) && *item.state() == ItemState::Done);
    assert!(user.sees(&format!("Done: {}", done.count())));
    let labels = user.names(gpui_kit::Role::Label);
    assert!(labels.iter().any(|it| it.starts_with("Tokens today: ")));
    user.click("Talk to it");
    assert!(!user.sees("Talk to it"));
    assert!(user.sees("Message"));
}

#[gpui_kit::test]
async fn a_name_that_is_taken_can_be_corrected(cx: &mut TestAppContext) {
    let mut user = at_the_profile(cx).await;
    user.backstage.refuses.replace(Some(Refused::NameTaken));
    user.click("Name");
    user.press("ctrl-a");
    user.type_in("Rowan");
    user.press("enter");
    assert!(user.sees("Another bot has this name"));

    user.backstage.refuses.replace(None);
    user.type_in("a");
    assert!(!user.sees("Another bot has this name"));
    user.press("enter");
    assert_eq!(edited(&user).last().unwrap().name, "Rowana");
}

#[gpui_kit::test]
async fn another_agent_begins_a_new_conversation_only_if_the_user_agrees(cx: &mut TestAppContext) {
    let mut user = at_the_profile(cx).await;
    let mut workbench = sample::workbench(Language::EN);
    let home = id::<SessionId>(100 + sample::CELIA);
    let home = workbench.sessions.iter_mut().find(|it| it.id == home);
    home.unwrap().native_id = Some("her conversation".into());
    user.show(Ok(workbench));

    user.click("Codex, 0.180.0");
    assert!(user.sees("Run Celia with Codex?"));
    user.click("Keep Claude Code");
    assert_eq!(edited(&user), []);

    user.click("Codex, 0.180.0");
    user.click("Change to Codex");
    let [bot] = &edited(&user)[..] else {
        panic!("Celia is changed once");
    };
    assert_eq!(bot.agent.agent, AgentId("codex".into()));
    // Codex has other models.
    assert_eq!(bot.agent.selection, Selection::default());
}

#[gpui_kit::test]
async fn the_files_of_a_bot_can_be_corrected(cx: &mut TestAppContext) {
    let mut user = at_the_profile(cx).await;
    // Beside each of the two that are there stands when somebody last changed it.
    let times = user.names(gpui_kit::Role::Label);
    assert_eq!(times.iter().filter(|name| *name == "2 h").count(), 2);
    user.click("Change Identity");
    user.press("ctrl-a");
    user.type_in("You build bridges.");
    user.click("Save Identity");
    user.click("releases");
    user.click("Change releases");
    user.press("ctrl-a");
    user.type_in("There are no tags.");
    user.press("ctrl-s");

    assert!(user.sees("Change Identity") && user.sees("Change releases"));
    let files = user.backstage.files.borrow()[&sample::space(sample::CELIA)].clone();
    assert_eq!(files[&BotFile::Identity], "You build bridges.");
    assert_eq!(
        files[&BotFile::Topic("releases".into())],
        "There are no tags."
    );
}

/// What the file holds once the user has chosen how to go on.
async fn after_a_conflict(choice: &str, cx: &mut TestAppContext) -> String {
    let mut user = at_the_profile(cx).await;
    user.click("Change Memory");
    user.press("ctrl-a");
    user.type_in("- The user likes long names.");
    let written = |user: &User| {
        let files = user.backstage.files.borrow();
        files[&sample::space(sample::CELIA)][&BotFile::Memory].clone()
    };
    let hers = "- The user likes tea.";
    (user.backstage.files.borrow_mut())
        .get_mut(&sample::space(sample::CELIA))
        .unwrap()
        .insert(BotFile::Memory, hers.into());
    user.click("Save Memory");

    assert!(user.sees("The file has changed while you were writing"));
    assert_eq!(written(&user), hers);
    user.click(choice);
    assert!(!user.sees("The file has changed while you were writing"));
    if user.sees("Save Memory") {
        user.click("Save Memory");
    }
    written(&user)
}

#[gpui_kit::test]
async fn of_two_versions_of_a_file_the_user_can_keep_their_own(cx: &mut TestAppContext) {
    let kept = after_a_conflict("Keep my version", cx).await;
    assert_eq!(kept, "- The user likes long names.");
}

#[gpui_kit::test]
async fn of_two_versions_of_a_file_the_user_can_take_the_other(cx: &mut TestAppContext) {
    let kept = after_a_conflict("Take the one in the file", cx).await;
    assert_eq!(kept, "- The user likes tea.");
}

#[gpui_kit::test]
async fn two_versions_of_a_file_can_be_put_together(cx: &mut TestAppContext) {
    let kept = after_a_conflict("Put both in the editor", cx).await;
    let both = "- The user likes tea.\n\n- The user likes long names.";
    assert_eq!(kept, both);
}

#[gpui_kit::test]
async fn unsaved_words_are_still_there_after_a_look_elsewhere(cx: &mut TestAppContext) {
    let mut user = at_the_profile(cx).await;
    user.click("Change Identity");
    user.press("ctrl-a");
    user.type_in("You build bridges.");
    user.click("Waits for you, Two things need you");
    user.open("profile of rowan");
    user.open("profile of celia");
    user.click("Save Identity");
    let files = user.backstage.files.borrow()[&sample::space(sample::CELIA)].clone();
    assert_eq!(files[&BotFile::Identity], "You build bridges.");
}

#[gpui_kit::test]
async fn what_goes_with_a_bot_is_said_before_it_is_deleted(cx: &mut TestAppContext) {
    let mut user = at_the_profile(cx).await;
    user.click("Delete…");
    let goes = "This goes with it: 5 sessions with everything said there, 4 open items. Its folders \
        with its identity and its notes stay, and so does work of its workers that has not been \
        merged.";
    assert_eq!(user.hears_about("Delete Celia?").as_deref(), Some(goes));
    user.click("Keep Celia");
    assert_eq!(user.asked(), []);
    user.click("Delete…");
    user.click("Delete Celia");
    let celia = id(sample::CELIA);
    assert_eq!(user.asked(), [BotCommand::Delete(celia).into()]);

    // Once she is gone, so is her profile.
    let mut workbench = sample::workbench(Language::EN);
    workbench.bots.retain(|bot| bot.id != celia);
    user.show(Ok(workbench));
    assert!(!user.sees("Change Identity"));
}

#[gpui_kit::test]
async fn a_bot_can_be_paused_in_one_project_from_its_panel(cx: &mut TestAppContext) {
    let mut workbench = sample::workbench(Language::EN);
    let space = Space::in_project(id(sample::CELIA), id(1));
    workbench
        .sessions
        .retain(|session| session.bot() != Some(space.bot));
    sample::joins(&mut workbench, sample::CELIA, 1, SessionState::Working);
    let mut user = User::of(workbench.clone(), cx).await;
    user.open("Celia");

    let pause = |paused| Command::Bot(BotCommand::PauseIn { space, paused });
    user.click("Pause in shop-web");
    assert_eq!(user.asked(), [pause(true)]);

    let celia = workbench
        .bots
        .iter_mut()
        .find(|bot| bot.id == space.bot)
        .unwrap();
    celia.paused_in.insert(space.project);
    user.show(Ok(workbench));
    user.click("Go on in shop-web");
    assert_eq!(user.asked(), [pause(true), pause(false)]);
}

#[gpui_kit::test]
async fn a_project_bots_profile_shows_its_project_identity_and_memory_without_project_switching(
    cx: &mut TestAppContext,
) {
    let mut workbench = sample::workbench(Language::EN);
    let space = Space::in_project(id(sample::CELIA), id(1));
    workbench
        .sessions
        .retain(|session| session.bot() != Some(space.bot));
    sample::joins(&mut workbench, sample::CELIA, 1, SessionState::Working);

    let mut user = User::of(workbench, cx).await;
    let files = [
        (BotFile::Identity, "You lead shop-web.\n".to_owned()),
        (BotFile::Memory, "- Prices are in cents.\n".to_owned()),
    ];
    user.backstage
        .files
        .borrow_mut()
        .insert(space, files.into());
    user.resize(1400., 2000.);
    user.open("profile of celia");

    let page = user.everything();
    assert!(page.contains("You lead shop-web."), "{page}");
    assert!(page.contains("Prices are in cents."), "{page}");
    assert!(user.sees("Memory  ·  shop-web"));
    assert!(!user.sees("No project"));
    assert!(!user.sees("Take out of shop-web"));

    user.click("Change Memory");
    user.press("ctrl-a");
    user.type_in("- Taxes are rounded half-even.");
    user.click("Save Memory");
    assert_eq!(
        user.backstage.files.borrow()[&space][&BotFile::Memory],
        "- Taxes are rounded half-even."
    );
}

#[gpui_kit::test]
async fn a_profile_is_found_by_typing(cx: &mut TestAppContext) {
    let mut user = at_the_profile(cx).await;
    user.open("profile of rowan");
    user.click("What it is for");
    user.press("ctrl-a");
    user.type_in("Reads everything.");
    user.press("enter");
    assert_eq!(edited(&user).last().unwrap().id, id(sample::ROWAN));
}

#[gpui_kit::test]
async fn long_names_and_positions_with_line_breaks_become_one_line(cx: &mut TestAppContext) {
    let mut user = at_the_profile(cx).await;
    user.click("Name");
    user.press("ctrl-a");
    user.type_in("Cecilia");
    user.press("shift-enter");
    user.type_in("  II");
    user.press("enter");
    user.click("Position");
    user.press("ctrl-a");
    user.type_in("Lead");
    user.press("shift-enter");
    user.type_in("  Builder");
    user.press("enter");

    let last = edited(&user).pop().expect("the profile was updated");
    assert_eq!(last.name, "Cecilia II");
    assert_eq!(last.position, "Lead Builder");
}

#[gpui_kit::test]
async fn files_panel_collapses_long_previews_and_shows_verbatim_session_instructions_with_xml_tags(
    cx: &mut TestAppContext,
) {
    let mut user = User::of(sample::workbench(Language::EN), cx).await;
    user.resize(1400., 900.);
    let wrapped_paragraph = "Careful engineering keeps every module small and every public seam explicit so callers never guess hidden invariants. ".repeat(4);
    let long_identity = format!(
        "You build reliable systems.\n\n## How you work\n\n- {wrapped_paragraph}Line twelve stays folded at first."
    );
    let files = [
        (BotFile::Identity, long_identity),
        (BotFile::Memory, "- Prefers short diffs.\n".into()),
    ];
    user.backstage
        .files
        .borrow_mut()
        .insert(sample::space(sample::CELIA), files.into());
    let home = id::<SessionId>(100 + sample::CELIA);
    let raw_prompt = "# You are Celia\n\n<identity>\nYou build reliable systems.\n</identity>\n\n\
                      <memory>\n- Prefers short diffs.\n</memory>\n";
    user.backstage.instructions.borrow_mut().insert(
        home,
        SessionInstructions {
            text: raw_prompt.into(),
            tools: vec!["overview".into(), "start_worker".into(), "ask_user".into()],
        },
    );

    user.open("Celia");
    user.click("Files");
    let folded = user.everything();
    assert!(folded.contains("You build reliable systems."), "{folded}");
    assert!(folded.contains("Prefers short diffs."), "{folded}");
    assert!(user.sees("Prefers short diffs."));
    assert!(
        !folded.contains("Line twelve stays folded at first."),
        "{folded}"
    );
    assert!(user.sees("Show all"));

    user.click("Show all");
    let expanded = user.everything();
    assert!(
        expanded.contains("Line twelve stays folded at first."),
        "{expanded}"
    );
    assert!(user.sees("Show less"));
    user.click("Show less");
    assert!(
        !user
            .everything()
            .contains("Line twelve stays folded at first.")
    );

    user.click("View instructions");
    let dialog = user.everything();
    for expected in [
        "<identity>",
        "</identity>",
        "<memory>",
        "</memory>",
        "overview",
        "start_worker",
        "ask_user",
    ] {
        assert!(
            dialog.contains(expected),
            "missing `{expected}` in:\n{dialog}"
        );
    }

    user.click("Copy");
    let copied = user.cx.read_from_clipboard().and_then(|it| it.text());
    assert_eq!(copied.as_deref(), Some(raw_prompt));
}

#[gpui_kit::test]
async fn starting_a_new_session_with_an_existing_bot_works_from_all_entry_points(
    cx: &mut TestAppContext,
) {
    use gpui_kit::MouseButton;

    let mut workbench = sample::workbench(Language::EN);
    let space = Space::in_project(id(sample::CELIA), id(1));
    workbench
        .sessions
        .retain(|session| session.bot() != Some(space.bot));
    sample::joins(&mut workbench, sample::CELIA, 1, SessionState::Working);
    let mut user = User::of(workbench.clone(), cx).await;
    user.resize(1400., 960.);

    let started = |commands: &[Command]| -> Option<(SessionId, Space)> {
        commands.iter().rev().find_map(|command| match command {
            Command::Bot(BotCommand::StartSession { id, space }) => Some((*id, *space)),
            _ => None,
        })
    };

    // 1. Ctrl+K command palette entry: "New session with Celia".
    user.press("ctrl-k");
    user.type_in("New session with Celia");
    user.press("enter");
    let (palette_id, palette_space) = started(&user.asked()).expect("palette StartSession");
    assert_eq!(palette_space, space);

    // Once the new session arrives in the workbench, it opens automatically.
    let mut line_two = sample::session(
        701,
        Role::Home(space),
        "Investigate flaky retry",
        SessionState::Idle(None),
        1,
    );
    line_two.id = palette_id;
    line_two.project = Some(id(1));
    workbench.sessions.push(line_two);
    user.show(Ok(workbench.clone()));
    assert!(user.sees("Investigate flaky retry"));

    // 2. Pane header "..." menu.
    user.backstage.sent.borrow_mut().clear();
    user.click_in("header", "Session actions");
    user.choose("New session with Celia");
    assert_eq!(started(&user.asked()).map(|(_, s)| s), Some(space));

    // 3. Side panel bot banner icon button.
    user.backstage.sent.borrow_mut().clear();
    user.click("Items");
    user.click("New session with Celia");
    assert_eq!(started(&user.asked()).map(|(_, s)| s), Some(space));

    // 4. Side column session right-click menu.
    user.backstage.sent.borrow_mut().clear();
    let row = user.place_in(
        "column",
        "Investigate flaky retry, Celia (Engineer), Ready, 1 min",
    );
    user.click_at(MouseButton::Right, row);
    user.choose("New session with Celia");
    assert_eq!(started(&user.asked()).map(|(_, s)| s), Some(space));

    // 5. Bot Profile page button.
    user.backstage.sent.borrow_mut().clear();
    user.open("profile of celia");
    user.click("New session with Celia");
    assert_eq!(started(&user.asked()).map(|(_, s)| s), Some(space));
}

#[gpui_kit::test]
async fn concurrent_sessions_of_one_bot_isolate_items_changes_and_work_mode_while_sharing_files(
    cx: &mut TestAppContext,
) {
    use gpui_kit::Modifiers;

    let mut workbench = sample::workbench(Language::EN);
    let space = Space::in_project(id(sample::CELIA), id(1));
    workbench.sessions.clear();
    workbench.items.clear();

    let mut line_a = sample::session(
        801,
        Role::Home(space),
        "Fix checkout totals",
        SessionState::Idle(None),
        5,
    );
    line_a.project = Some(id(1));
    let mut line_b = sample::session(
        802,
        Role::Home(space),
        "Audit webhook retries",
        SessionState::Idle(None),
        2,
    );
    line_b.project = Some(id(1));

    let mut item_a = sample::item(811, "Fix rounding in cart", sample::CELIA);
    item_a.owner = space;
    item_a.session = Some(line_a.id);
    item_a.proceed(sample::ago(4)).unwrap();

    let mut item_b = sample::item(812, "Backoff retry jitter", sample::CELIA);
    item_b.owner = space;
    item_b.session = Some(line_b.id);
    item_b.proceed(sample::ago(1)).unwrap();

    let mut worker_a = sample::session(
        821,
        Role::Worker {
            space,
            item: Some(item_a.id),
            parent: Some(line_a.id),
        },
        "Cart rounding worker",
        SessionState::Working,
        4,
    );
    worker_a.project = Some(id(1));
    worker_a.worktree = Some(Worktree {
        repository: "/work/shop-web/.git".into(),
        path: "/tmp/wt-a".into(),
        folder: "/tmp/wt-a".into(),
        branch: "mia/cart".into(),
        start: CommitId("aaa".into()),
        target: Some("main".into()),
        left_out: 0,
    });

    let mut worker_b = sample::session(
        822,
        Role::Worker {
            space,
            item: Some(item_b.id),
            parent: Some(line_b.id),
        },
        "Retry jitter worker",
        SessionState::Working,
        1,
    );
    worker_b.project = Some(id(1));
    worker_b.worktree = Some(Worktree {
        repository: "/work/shop-web/.git".into(),
        path: "/tmp/wt-b".into(),
        folder: "/tmp/wt-b".into(),
        branch: "mia/retry".into(),
        start: CommitId("bbb".into()),
        target: Some("main".into()),
        left_out: 0,
    });

    workbench.items = vec![item_a, item_b];
    workbench.sessions = vec![line_a, line_b, worker_a, worker_b];

    let mut user = User::of(workbench, cx).await;
    user.backstage.files.borrow_mut().insert(
        space,
        [
            (BotFile::Identity, "You are Celia.\n".into()),
            (BotFile::Memory, "- Shared project rule.\n".into()),
        ]
        .into(),
    );
    user.resize(1600., 960.);

    // Open both concurrent lines side by side.
    user.click_in(
        "column",
        "Fix checkout totals, Celia (Engineer), Ready, 5 min",
    );
    user.click_holding(
        Modifiers::control(),
        "Audit webhook retries, Celia (Engineer), Ready, 2 min",
    );

    let side_text = |user: &mut User| -> String {
        user.see(|window| {
            use gpui_kit::test::TestWindowExt as _;
            window
                .within("side")
                .find_all_by_role(gpui_kit::Role::Button)
                .into_iter()
                .filter_map(|el| el.label().map(str::to_owned))
                .collect::<Vec<_>>()
                .join("\n")
        })
    };

    // Open the side panel (auto-open stays quiet while two panes are split).
    // Active pane is Line B: Items shows only Line B's item, not Line A's item, and lists Line A
    // quietly under Other sessions.
    user.click("Side panel");
    user.click("Items");
    let items_b = side_text(&mut user);
    assert!(items_b.contains("Backoff retry jitter"), "{items_b}");
    assert!(!items_b.contains("Fix rounding in cart"), "{items_b}");
    user.click("Other sessions, 1");
    assert!(side_text(&mut user).contains("Fix checkout totals"));

    // Changes on Line B shows only worker B, not worker A.
    user.click("Changes");
    let changes_b = side_text(&mut user);
    assert!(changes_b.contains("Retry jitter worker"), "{changes_b}");
    assert!(!changes_b.contains("Cart rounding worker"), "{changes_b}");

    // Files shows shared Identity and Memory.
    user.click("Files");
    assert!(user.everything().contains("Shared project rule."));

    // Set Swarm work mode on Line B without affecting Line A.
    let mode_b = user.see(|window| {
        use gpui_kit::test::TestWindowExt as _;
        window
            .within(("pane", 1usize))
            .find_by_label("How it works: Auto")
            .bounds()
            .center()
    });
    user.click_at(gpui_kit::MouseButton::Left, mode_b);
    user.click("Swarm");
    assert!(user.see(|w| {
        use gpui_kit::test::TestWindowExt as _;
        w.within(("pane", 1usize))
            .try_find_by_label("How it works: Swarm")
            .is_some()
    }));
    assert!(user.see(|w| {
        use gpui_kit::test::TestWindowExt as _;
        w.within(("pane", 0usize))
            .try_find_by_label("How it works: Auto")
            .is_some()
    }));

    // Focus Line A: Items & Changes switch strictly to Line A, while Files still shares Memory.
    user.press("alt-left");
    assert!(user.everything().contains("Shared project rule."));
    user.click("Items");
    let items_a = side_text(&mut user);
    assert!(items_a.contains("Fix rounding in cart"), "{items_a}");
    assert!(!items_a.contains("Backoff retry jitter"), "{items_a}");
    user.click("Changes");
    let changes_a = side_text(&mut user);
    assert!(changes_a.contains("Cart rounding worker"), "{changes_a}");
    assert!(!changes_a.contains("Retry jitter worker"), "{changes_a}");
}

#[gpui_kit::test]
async fn files_panel_shows_tiered_memory_searches_promotes_pins_and_refreshes_live(
    cx: &mut TestAppContext,
) {
    let mut workbench = sample::workbench(Language::EN);
    let space = Space::in_project(id(sample::CELIA), id(1));
    workbench.sessions.clear();
    workbench.items.clear();
    if let Some(bot) = workbench.bots.iter_mut().find(|b| b.id == space.bot) {
        bot.template = Some("builder".into());
    }
    let mut home = sample::session(851, Role::Home(space), "", SessionState::Idle(None), 4);
    home.project = Some(id(1));
    home.template = Some("builder".into());
    let home_id = home.id;
    workbench.sessions.push(home);

    let mut user = User::of(workbench.clone(), cx).await;
    user.resize(1500., 1100.);
    user.backstage.files.borrow_mut().insert(
        space,
        [
            (BotFile::Identity, "You engineer shop-web.\n".into()),
            (BotFile::Memory, "- Keep SQL queries indexed.\n".into()),
            (
                BotFile::Topic("migrations".into()),
                "Run online DDL.\n".into(),
            ),
        ]
        .into(),
    );
    user.backstage.project_files.borrow_mut().insert(
        id(1),
        [
            (
                BotFile::ProjectMemory,
                "- Prices are stored in integer cents.\n".into(),
            ),
            (
                BotFile::ProjectTopic("billing".into()),
                "Use half-even rounding.\n".into(),
            ),
        ]
        .into(),
    );

    let make_record = |n: u128,
                       scope: MemoryScope,
                       tier: MemoryTier,
                       content: &str,
                       promotion_candidate: bool| MemoryRecord {
        id: id(n),
        scope,
        tier,
        kind: MemoryKind::Procedural,
        topic: String::new(),
        slot_key: None,
        content: content.into(),
        citations: Vec::new(),
        importance: 0.8,
        pinned: false,
        access_count: 3,
        distinct_sessions: 2,
        promotion_candidate,
        status: MemoryStatus::Active,
        supersedes_id: None,
        superseded_by: None,
        promoted_from_id: None,
        source: MemorySource::Bot,
        source_bot: Some(space.bot),
        source_session: Some(home_id),
        trust: MemoryTrust::AgentVerified,
        created_at: sample::ago(30),
        updated_at: sample::ago(10),
        last_accessed_at: sample::ago(2),
        expires_at: None,
    };
    let role_rec = make_record(
        861,
        MemoryScope::Role {
            template_id: "builder".into(),
            project: None,
        },
        MemoryTier::LongTerm,
        "Always check lock ordering before refactoring pools.",
        false,
    );
    let working_rec = make_record(
        862,
        MemoryScope::Session(home_id),
        MemoryTier::ShortTerm,
        "Checkout discount rounding breaks on 3-decimal currencies.",
        true,
    );
    let project_rec = make_record(
        863,
        MemoryScope::Project(id(1)),
        MemoryTier::LongTerm,
        "Prices are stored in integer cents.",
        false,
    );
    user.backstage.memories.borrow_mut().extend([
        role_rec.clone(),
        working_rec.clone(),
        project_rec,
    ]);

    user.click_in("column", "Celia (Engineer), Ready, 4 min");
    user.click("Files");

    // Primary cards and folded disclosures appear with zero nested tabs.
    let initial = user.everything();
    let place_of = |name: &str| initial.find(name).unwrap();
    assert!(place_of("Identity") < place_of("Search memory…"));
    assert!(place_of("Search memory…") < place_of("Memory  ·  shop-web"));
    assert!(user.sees("Memory  ·  shop-web"), "{initial}");
    assert!(user.sees("Project memory  ·  shop-web"), "{initial}");
    assert!(
        initial.contains("Prices are stored in integer cents."),
        "{initial}"
    );
    assert!(user.sees("Role memory  ·  Engineer"), "{initial}");
    assert!(user.sees("Short-term & working (1)"), "{initial}");
    assert!(user.sees("Project topics"), "{initial}");

    // Unfold Role memory and Short-term & working, then Promote and Pin inline.
    user.click("Role memory  ·  Engineer");
    assert!(
        user.everything()
            .contains("Always check lock ordering before refactoring pools.")
    );
    user.click("Short-term & working (1)");
    assert!(
        user.everything()
            .contains("Checkout discount rounding breaks on 3-decimal currencies.")
    );
    assert!(user.sees("Ready to promote"));

    user.click_in("short-term-memory", "Pin");
    assert!(user.asked().iter().any(|cmd| matches!(
        cmd,
        Command::Memory(MemoryCommand::Pin { id, pinned: true }) if *id == working_rec.id
    )));
    user.click_in("short-term-memory", "Promote");
    assert!(user.asked().iter().any(|cmd| matches!(
        cmd,
        Command::Memory(MemoryCommand::Promote {
            id,
            target_tier: Some(MemoryTier::LongTerm),
            ..
        }) if *id == working_rec.id
    )));

    // Search memory… runs hybrid search after debounce and supports Escape to restore cards.
    user.fill("Search memory…", "integer cents");
    user.cx
        .executor()
        .advance_clock(std::time::Duration::from_millis(220));
    user.cx.run_until_parked();
    let results = user.everything();
    assert!(
        results.contains("Prices are stored in integer cents."),
        "{results}"
    );
    assert!(results.contains("Project"), "{results}");
    assert!(results.contains("Identity"), "{results}");
    assert!(!user.sees("Memory  ·  shop-web"), "{results}");
    user.press("escape");
    assert!(user.sees("Memory  ·  shop-web"));

    // Live refresh picks up external memory updates when Desk notifies while Panel::Files is open.
    user.backstage
        .project_files
        .borrow_mut()
        .get_mut(&id(1))
        .unwrap()
        .insert(
            BotFile::ProjectMemory,
            "- Prices are stored in integer cents.\n- Use UTC everywhere.\n".into(),
        );
    user.show(Ok(workbench));
    assert!(user.everything().contains("Use UTC everywhere."));
}

fn memory_record(
    n: u128,
    scope: MemoryScope,
    tier: MemoryTier,
    content: &str,
    source_bot: Option<BotId>,
    source_session: Option<SessionId>,
) -> MemoryRecord {
    MemoryRecord {
        id: id(n),
        scope,
        tier,
        kind: MemoryKind::Semantic,
        topic: String::new(),
        slot_key: None,
        content: content.into(),
        citations: Vec::new(),
        importance: 0.7,
        pinned: false,
        access_count: 1,
        distinct_sessions: 1,
        promotion_candidate: false,
        status: MemoryStatus::Active,
        supersedes_id: None,
        superseded_by: None,
        promoted_from_id: None,
        source: MemorySource::Bot,
        source_bot,
        source_session,
        trust: MemoryTrust::AgentVerified,
        created_at: sample::ago(20),
        updated_at: sample::ago(5),
        last_accessed_at: sample::ago(1),
        expires_at: None,
    }
}

#[gpui_kit::test]
async fn jumping_to_short_term_memory_search_hits_opens_short_term_section(
    cx: &mut TestAppContext,
) {
    let mut workbench = sample::workbench(Language::EN);
    let space = Space::in_project(id(sample::CELIA), id(1));
    workbench.sessions.clear();
    workbench.items.clear();
    let mut home = sample::session(871, Role::Home(space), "", SessionState::Idle(None), 4);
    home.project = Some(id(1));
    let home_id = home.id;
    workbench.sessions.push(home);

    let mut user = User::of(workbench, cx).await;
    user.resize(1500., 1100.);
    user.backstage.memories.borrow_mut().extend([
        memory_record(
            872,
            MemoryScope::Project(id(1)),
            MemoryTier::ShortTerm,
            "Project sprint note: freeze invoice schema.",
            Some(space.bot),
            Some(home_id),
        ),
        memory_record(
            873,
            MemoryScope::Bot(space),
            MemoryTier::ShortTerm,
            "Bot scratch note: check nightly webhook timeout.",
            Some(space.bot),
            Some(home_id),
        ),
    ]);

    user.click_in("column", "Celia (Engineer), Ready, 4 min");
    user.click("Files");
    assert!(user.sees("Short-term & working (2)"));
    assert!(
        !user
            .everything()
            .contains("Project sprint note: freeze invoice schema.")
    );

    // Jumping on a Project short-term hit clears search and expands Short-term & working.
    user.fill("Search memory…", "freeze invoice");
    user.cx
        .executor()
        .advance_clock(std::time::Duration::from_millis(220));
    user.cx.run_until_parked();
    assert!(
        user.everything()
            .contains("Project sprint note: freeze invoice schema.")
    );
    user.click_in("memory-search-results", "Jump");
    let after_project_jump = user.everything();
    assert!(
        user.sees("Memory  ·  shop-web"),
        "search should clear: {after_project_jump}"
    );
    assert!(
        after_project_jump.contains("Project sprint note: freeze invoice schema."),
        "project short-term section should open: {after_project_jump}"
    );

    // Collapse Short-term & working and verify Bot short-term Jump expands it too.
    user.click("Short-term & working (2)");
    assert!(
        !user
            .everything()
            .contains("Bot scratch note: check nightly webhook timeout.")
    );
    user.fill("Search memory…", "webhook timeout");
    user.cx
        .executor()
        .advance_clock(std::time::Duration::from_millis(220));
    user.cx.run_until_parked();
    user.click_in("memory-search-results", "Jump");
    let after_bot_jump = user.everything();
    assert!(user.sees("Memory  ·  shop-web"), "{after_bot_jump}");
    assert!(
        after_bot_jump.contains("Bot scratch note: check nightly webhook timeout."),
        "bot short-term section should open: {after_bot_jump}"
    );
}

#[gpui_kit::test]
async fn jumping_to_global_memory_search_hit_opens_you_settings_and_clears_search(
    cx: &mut TestAppContext,
) {
    let mut workbench = sample::workbench(Language::EN);
    let space = Space::in_project(id(sample::CELIA), id(1));
    workbench.sessions.clear();
    workbench.items.clear();
    let mut home = sample::session(881, Role::Home(space), "", SessionState::Idle(None), 4);
    home.project = Some(id(1));
    workbench.sessions.push(home);

    let mut user = User::of(workbench, cx).await;
    user.resize(1500., 1100.);
    user.backstage.files.borrow_mut().insert(
        space,
        [(BotFile::Memory, "- Keep SQL queries indexed.\n".into())].into(),
    );
    user.backstage.memories.borrow_mut().push(memory_record(
        882,
        MemoryScope::Global,
        MemoryTier::LongTerm,
        "Always keep changelog entries concise.",
        None,
        None,
    ));

    user.click_in("column", "Celia (Engineer), Ready, 4 min");
    user.click("Files");
    user.fill("Search memory…", "changelog entries");
    user.cx
        .executor()
        .advance_clock(std::time::Duration::from_millis(220));
    user.cx.run_until_parked();
    assert!(
        user.everything()
            .contains("Always keep changelog entries concise.")
    );

    user.click_in("memory-search-results", "Jump");
    let settings_page = user.everything();
    assert!(
        user.sees("Name and picture"),
        "Global jump should open Settings -> You: {settings_page}"
    );
    assert!(
        settings_page.contains("Global memory")
            && settings_page.contains("Always keep changelog entries concise."),
        "{settings_page}"
    );

    // Returning to the session shows Files with the search query cleared.
    user.open("Celia");
    assert!(user.sees("Memory  ·  shop-web"));
    assert!(
        !user
            .everything()
            .contains("Always keep changelog entries concise.")
    );
}

#[gpui_kit::test]
async fn passive_desk_updates_do_not_cancel_in_flight_memory_list_or_search(
    cx: &mut TestAppContext,
) {
    use std::time::Duration;

    let mut workbench = sample::workbench(Language::EN);
    let space = Space::in_project(id(sample::CELIA), id(1));
    workbench.sessions.clear();
    workbench.items.clear();
    if let Some(bot) = workbench.bots.iter_mut().find(|b| b.id == space.bot) {
        bot.template = Some("builder".into());
    }
    let mut home = sample::session(891, Role::Home(space), "", SessionState::Idle(None), 4);
    home.project = Some(id(1));
    home.template = Some("builder".into());
    let home_id = home.id;
    workbench.sessions.push(home);

    let mut user = User::of(workbench.clone(), cx).await;
    user.resize(1500., 1100.);
    user.backstage.memories.borrow_mut().extend([
        memory_record(
            892,
            MemoryScope::Role {
                template_id: "builder".into(),
                project: None,
            },
            MemoryTier::LongTerm,
            "Verify lock ordering before refactoring pools.",
            Some(space.bot),
            Some(home_id),
        ),
        memory_record(
            893,
            MemoryScope::Session(home_id),
            MemoryTier::ShortTerm,
            "Working note: audit retry jitter.",
            Some(space.bot),
            Some(home_id),
        ),
        memory_record(
            894,
            MemoryScope::Project(id(1)),
            MemoryTier::LongTerm,
            "Prices are stored in integer cents.",
            Some(space.bot),
            Some(home_id),
        ),
    ]);
    user.backstage
        .memory_delay
        .set(Some(Duration::from_millis(80)));

    user.click_in("column", "Celia (Engineer), Ready, 4 min");
    user.click("Files");
    let initial_lists = user.backstage.list_memory_calls.get();
    assert_eq!(initial_lists, 2, "expected initial role + short-term list");

    // Repeated passive Desk notifies while list_memory is in flight must not cancel or re-fire it.
    for _ in 0..3 {
        user.cx.executor().advance_clock(Duration::from_millis(20));
        user.cx.run_until_parked();
        user.show(Ok(workbench.clone()));
    }
    assert_eq!(
        user.backstage.list_memory_calls.get(),
        initial_lists,
        "in-flight list_memory must not be canceled or restarted on passive Desk notify"
    );

    // Once the 80 ms RPC finishes, records render and a subsequent Desk notify can refresh again.
    user.cx.executor().advance_clock(Duration::from_millis(30));
    user.cx.run_until_parked();
    assert!(user.sees("Short-term & working (1)"));
    assert!(user.sees("Role memory  ·  Engineer"));

    user.backstage.memories.borrow_mut().push(memory_record(
        895,
        MemoryScope::Session(home_id),
        MemoryTier::ShortTerm,
        "Second working note added after initial load.",
        Some(space.bot),
        Some(home_id),
    ));
    user.show(Ok(workbench.clone()));
    assert_eq!(user.backstage.list_memory_calls.get(), initial_lists + 2);
    user.cx.executor().advance_clock(Duration::from_millis(100));
    user.cx.run_until_parked();
    assert!(user.sees("Short-term & working (2)"));

    // Passive Desk notifies during debounce or in-flight search_memory must not cancel or spam it.
    user.fill("Search memory…", "integer cents");
    user.cx.executor().advance_clock(Duration::from_millis(60));
    user.cx.run_until_parked();
    user.show(Ok(workbench.clone()));
    assert_eq!(
        user.backstage.search_memory_calls.get(),
        0,
        "passive Desk notify must not bypass search debounce"
    );

    user.cx.executor().advance_clock(Duration::from_millis(130));
    user.cx.run_until_parked();
    assert_eq!(user.backstage.search_memory_calls.get(), 1);

    for _ in 0..2 {
        user.cx.executor().advance_clock(Duration::from_millis(25));
        user.cx.run_until_parked();
        user.show(Ok(workbench.clone()));
    }
    assert_eq!(
        user.backstage.search_memory_calls.get(),
        1,
        "in-flight search_memory must not be canceled or restarted on passive Desk notify"
    );

    user.cx.executor().advance_clock(Duration::from_millis(50));
    user.cx.run_until_parked();
    assert!(
        user.everything()
            .contains("Prices are stored in integer cents.")
    );

    // Passive Desk notify after search completion does not re-fire search_memory.
    user.show(Ok(workbench));
    assert_eq!(user.backstage.search_memory_calls.get(), 1);

    // Explicit mutation (Pin) refreshes the active search results cleanly.
    user.click_in("memory-search-results", "Pin");
    user.cx.executor().advance_clock(Duration::from_millis(100));
    user.cx.run_until_parked();
    assert_eq!(user.backstage.search_memory_calls.get(), 2);
    assert!(user.sees("Unpin"));
}
