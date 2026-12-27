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
async fn a_bot_can_be_paused_in_one_project(cx: &mut TestAppContext) {
    let mut user = at_the_profile(cx).await;
    let mut workbench = sample::workbench(Language::EN);
    sample::joins(&mut workbench, sample::CELIA, 1, SessionState::Working);
    user.show(Ok(workbench.clone()));
    let space = Space::in_project(id(sample::CELIA), id(1));
    let pause = |paused| Command::Bot(BotCommand::PauseIn { space, paused });
    user.click("Pause in shop-web");
    assert_eq!(user.asked(), [pause(true)]);

    let mut bots = workbench.bots.iter_mut();
    let celia = bots.find(|bot| bot.id == space.bot).unwrap();
    celia.paused_in.insert(space.project);
    user.show(Ok(workbench));
    assert!(user.sees("shop-web, Paused, 3 min"));
    user.click("Go on in shop-web");
    assert_eq!(user.asked(), [pause(true), pause(false)]);
}

#[gpui_kit::test]
async fn what_goes_with_a_project_is_said_before_a_bot_leaves_it(cx: &mut TestAppContext) {
    let mut user = at_the_profile(cx).await;
    let mut workbench = sample::workbench(Language::EN);
    sample::joins(&mut workbench, sample::CELIA, 1, SessionState::Working);
    user.show(Ok(workbench));
    user.click("Take out of shop-web");
    let goes = "This goes with it: 1 session with everything said there. What it has noted there \
        stays, and so does work of its workers that has not been merged.";
    let question = "Take Celia out of shop-web?";
    assert_eq!(user.hears_about(question).as_deref(), Some(goes));
    user.click("Keep it");
    assert_eq!(user.asked(), []);
    user.click("Take out of shop-web");
    user.click("Take out");
    let (bot, project) = (id(sample::CELIA), id(1));
    assert_eq!(user.asked(), [BotCommand::Leave { bot, project }.into()]);
}

#[gpui_kit::test]
async fn a_bot_remembers_for_each_project_apart(cx: &mut TestAppContext) {
    let mut user = at_the_profile(cx).await;
    assert!(!user.sees("No project"), "there is nothing to choose");
    let mut workbench = sample::workbench(Language::EN);
    sample::joins(&mut workbench, sample::CELIA, 1, SessionState::Working);
    let there = Space::in_project(id(sample::CELIA), id(1));
    let noted = [(BotFile::Memory, "- Prices are in cents.\n".to_owned())];
    (user.backstage.files.borrow_mut()).insert(there, noted.into());
    user.show(Ok(workbench.clone()));
    let page = user.everything();
    assert!(page.contains("The user likes short names."), "{page}");

    user.click("No project");
    user.choose("shop-web");
    let page = user.everything();
    assert!(page.contains("Prices are in cents."), "{page}");
    assert!(!page.contains("The user likes short names."), "{page}");

    // What it has noted there is of no use once it has left.
    user.show(Ok(sample::workbench(Language::EN)));
    let page = user.everything();
    assert!(page.contains("The user likes short names."), "{page}");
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
