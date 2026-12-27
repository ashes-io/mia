//! Creating bots, and changing them.

use std::{fs, path::PathBuf, sync::Arc};

use gpui_kit::{TestAppContext, test::TestWindowExt as _};
use mia_domain::*;
use mia_ui::Language;

use crate::{
    sample::{self, Backstage, id},
    user::User,
};

/// The one bot that the user has created, and its identity.
fn created(user: &User) -> (Bot, String) {
    match &user.asked()[..] {
        [Command::Bot(BotCommand::Create { bot, identity })] => (bot.clone(), identity.clone()),
        other => panic!("one bot is created, and not {other:#?}"),
    }
}

/// mia with this bot, which has not been told anything yet.
fn with(bot: Bot) -> Result<Workbench, Trouble> {
    let role = Role::Home(Space::without_project(bot.id));
    let home = Session::new(id(9), role, bot.agent.clone(), sample::ago(0));
    Ok(Workbench {
        bots: vec![bot],
        sessions: vec![home],
        ..Workbench::default()
    })
}

#[gpui_kit::test]
async fn a_name_is_enough_for_a_new_bot(cx: &mut TestAppContext) {
    let mut user = User::of(Workbench::default(), cx).await;
    user.click("New bot");
    user.type_in("Celia");
    user.click("Create Celia");

    let (bot, identity) = created(&user);
    assert_eq!((&*bot.name, &*bot.position), ("Celia", "Engineer"));
    assert_eq!(bot.agent.agent, AgentId("claude".into()));
    assert_eq!(bot.agent.selection, Selection::default());
    assert_eq!((bot.mode, bot.permission), (None, PermissionMode::Ask));
    assert!(!bot.paused && !bot.job.is_empty());
    assert!(identity.starts_with("You turn a wish into finished code"));

    // It is there, and the user is with it.
    user.show(with(bot));
    assert!(user.sees("Celia (Engineer)"));
    assert!(user.sees("No project, Waits for your first word, now"));
}

#[gpui_kit::test]
async fn a_bot_can_be_told_something_before_it_is_ready(cx: &mut TestAppContext) {
    let mut user = User::of(Workbench::default(), cx).await;
    user.click("New bot");
    user.type_in("Celia");
    user.press("enter ctrl-k");
    user.type_in("Celia, prepare the release");
    user.press("enter");
    let (create, tell) = (user.asked()[0].clone(), user.asked()[1..].to_vec());
    let Command::Bot(BotCommand::Create { bot, .. }) = create else {
        panic!("a bot is created first, and not {create:#?}");
    };
    let (space, words) = (Space::without_project(bot.id), "prepare the release".into());
    assert_eq!(tell, [BotCommand::Tell { space, words }.into()]);
}

#[gpui_kit::test]
async fn words_said_to_a_new_bot_whose_name_is_taken_still_reach_it_after_renaming(
    cx: &mut TestAppContext,
) {
    let mut user = User::of(Workbench::default(), cx).await;
    user.click("New bot");
    user.type_in("Celia");
    user.backstage.refuses.replace(Some(Refused::NameTaken));
    user.act(|window, cx| {
        window.press("enter", cx);
        window.press("ctrl-k", cx);
    });
    user.type_in("Celia, prepare the release");
    user.press("enter");
    assert!(user.sees("Another bot has this name"));

    user.backstage.refuses.replace(None);
    user.backstage.sent.borrow_mut().clear();
    user.click("Name");
    user.press("ctrl-a");
    user.type_in("Iris");
    user.press("enter");

    let asked = user.asked();
    let [
        Command::Bot(BotCommand::Create { bot, .. }),
        Command::Bot(BotCommand::Tell { space, words }),
    ] = &asked[..]
    else {
        panic!("expected Create followed by preserved Tell, got {asked:#?}");
    };
    assert_eq!(bot.name, "Iris");
    assert_eq!(*space, Space::without_project(bot.id));
    assert_eq!(*words, Words::from("prepare the release"));
}

#[gpui_kit::test]
async fn a_bot_that_cannot_be_created_leaves_the_keyboard_to_the_palette(cx: &mut TestAppContext) {
    let mut user = User::of(Workbench::default(), cx).await;
    user.click("New bot");
    user.type_in("Celia");
    user.backstage.refuses.replace(Some(Refused::NameTaken));
    // The answer comes when the palette is open already.
    user.act(|window, cx| {
        window.press("enter", cx);
        window.press("ctrl-k", cx);
    });
    assert!(!user.names(gpui_kit::Role::ListBoxOption).is_empty());
    user.type_in("zzz");
    assert!(user.names(gpui_kit::Role::ListBoxOption).is_empty());
}

#[gpui_kit::test]
async fn a_bot_that_is_ready_late_does_not_take_the_keyboard_from_the_palette(
    cx: &mut TestAppContext,
) {
    let mut user = User::of(Workbench::default(), cx).await;
    user.click("New bot");
    user.type_in("Celia");
    user.press("enter ctrl-k");
    user.type_in("Celia, prepare");
    let (celia, _) = created(&user);
    let id = celia.id;
    user.show(with(celia));
    user.type_in(" the release");
    user.press("enter");
    let (space, words) = (Space::without_project(id), "prepare the release".into());
    assert_eq!(
        user.asked()[1..],
        [BotCommand::Tell { space, words }.into()]
    );

    // Then it is the turn of the conversation.
    user.type_in("And tell everybody");
    assert_eq!(user.find("Message").value(), Some("And tell everybody"));
}

#[gpui_kit::test]
async fn a_bot_that_is_not_ready_waits_while_the_user_looks_elsewhere(cx: &mut TestAppContext) {
    let mut user = User::of(sample::workbench(Language::EN), cx).await;
    user.click("New bot");
    user.type_in("Willow");
    user.open("Overview");
    assert!(!user.sees("Create Willow"));
    user.click("New bot");
    user.click("Create Willow");

    // Once it is there, the next one begins with an empty page.
    let (willow, _) = created(&user);
    user.show(with(willow));
    user.click("New bot");
    assert!(user.sees("Create the bot"));
}

#[gpui_kit::test]
async fn a_new_bot_can_have_the_habit_of_its_template(cx: &mut TestAppContext) {
    let mut user = User::of(Workbench::default(), cx).await;
    user.resize(1400., 2400.);
    user.click("New bot");
    user.type_in("Paige");
    let keeper = "Docs keeper, Keeps the documentation true, whatever changes in the code., \
                  Every Mon at 09:00";
    user.click(keeper);
    user.click("Check the documentation");
    user.click("Create Paige");
    let asked = user.asked();
    let [
        Command::Bot(BotCommand::Create { bot, .. }),
        Command::Automation(AutomationCommand::Create { space, plan, .. }),
    ] = &asked[..]
    else {
        panic!("a bot is created with its automation, and not {asked:#?}");
    };
    assert_eq!(*space, Space::without_project(bot.id));
    assert_eq!(plan.wake, sample::at(sample::cron("0 9 * * 1")));
}

#[gpui_kit::test]
async fn built_in_templates_localize_chrome_while_keeping_english_prompts(cx: &mut TestAppContext) {
    let mut user = User::of(Workbench::default(), cx).await;
    user.resize(1400., 2400.);
    user.act(|_, cx| mia_ui::choose_language(Some(Language::ZH_HANS), cx));
    user.click_in("of-bots", "新建 bot");
    user.type_in("阿青");
    let keeper = user
        .names(gpui_kit::Role::RadioButton)
        .into_iter()
        .find(|name| name.starts_with("文档管理员,"))
        .expect("the docs keeper template is shown in Simplified Chinese");
    user.click(&keeper);
    user.click("核对文档");
    user.click("创建阿青");

    let asked = user.asked();
    let [
        Command::Bot(BotCommand::Create { bot, identity }),
        Command::Automation(AutomationCommand::Create { plan, .. }),
    ] = &asked[..]
    else {
        panic!("a bot is created with its automation, and not {asked:#?}");
    };
    assert_eq!(&*bot.position, "文档管理员");
    assert_eq!(&*bot.job, "随代码更新文档，保持一致。");
    assert_eq!(&*plan.name, "核对文档");
    assert!(
        identity.starts_with("You see to it that what is written is true."),
        "{identity}"
    );
    assert!(
        identity.contains("always the same word for the same thing: the one the interface uses"),
        "{identity}"
    );
    assert_eq!(
        plan.instructions,
        "Compare the documentation with everything that has been merged since your last visit. \
         Put right what is clear, and ask me about the rest all at once."
    );
}

#[gpui_kit::test]
async fn built_in_templates_localize_japanese_chrome_while_keeping_english_prompts(
    cx: &mut TestAppContext,
) {
    let mut user = User::of(Workbench::default(), cx).await;
    user.resize(1400., 2400.);
    user.act(|_, cx| mia_ui::choose_language(Some(Language::JA), cx));
    user.click_in("of-bots", "ボットを作成");
    user.type_in("葵");
    let reviewer = user
        .names(gpui_kit::Role::RadioButton)
        .into_iter()
        .find(|name| name.starts_with("レビュアー,"))
        .expect("the reviewer template is shown in Japanese");
    user.click(&reviewer);
    user.click("未完了のプルリクエスト");
    user.click("葵を作成");

    let asked = user.asked();
    let [
        Command::Bot(BotCommand::Create {
            bot: ja_bot,
            identity: ja_identity,
        }),
        Command::Automation(AutomationCommand::Create { plan: ja_plan, .. }),
    ] = &asked[..]
    else {
        panic!("a bot is created with its automation, and not {asked:#?}");
    };
    assert_eq!(&*ja_bot.position, "レビュアー");
    assert_eq!(
        &*ja_bot.job,
        "取り込む前にすべての変更を読み、何を直すべきかを伝えます。"
    );
    assert_eq!(&*ja_plan.name, "未完了のプルリクエスト");
    assert!(
        ja_identity
            .contains("Leave to the linter what the linter can say. Taste is not a finding."),
        "{ja_identity}"
    );
    assert_eq!(
        ja_plan.instructions,
        "Look at the pull requests that are open, in every project you know. Review those that \
         have changed since you last looked, and tell me which of them wait for me."
    );
}

#[gpui_kit::test]
async fn a_bot_without_a_name_is_not_created(cx: &mut TestAppContext) {
    let mut user = User::of(Workbench::default(), cx).await;
    user.click("New bot");
    user.click("Create the bot");
    assert!(user.sees("It needs a name to be called by"));
    assert_eq!(user.asked(), []);
    // The field for it has the keyboard.
    user.type_in("Celia");
    assert!(!user.sees("It needs a name to be called by"));

    let taken = Some(Refused::NameTaken);
    user.backstage.refuses.replace(taken);
    user.press("enter");
    assert!(user.sees("Another bot has this name"));
    assert!(user.sees("New bot"));
}

#[gpui_kit::test]
async fn everything_about_a_new_bot_can_be_chosen(cx: &mut TestAppContext) {
    let mut user = User::of(Workbench::default(), cx).await;
    user.resize(1400., 2400.);
    user.click("New bot");
    user.type_in("Rowan");
    let reviewer = "Reviewer, Reads every change before it goes in, and says what has to be \
                    different., Weekdays at 09:00";
    user.click(reviewer);
    user.click("Change its looks");
    user.click("Fox");
    user.click("Close");
    user.click("Codex, 0.180.0");
    user.click("Terminal");
    user.click("Edits files freely, Asks only before it runs a command");
    user.click("Create Rowan");

    let (bot, identity) = created(&user);
    let fox = Portrait::Drawn(Character::Animal(Animal::Fox));
    assert_eq!(bot.portrait, fox);
    assert_eq!(bot.agent.agent, AgentId("codex".into()));
    assert_eq!(bot.mode, Some(Mode::Terminal));
    assert_eq!(bot.permission, PermissionMode::AcceptEdits);
    assert!(bot.job.starts_with("Reads every change"));
    assert!(identity.contains("Change the code you review"));
}

#[gpui_kit::test]
async fn what_was_written_for_one_template_is_still_there_after_trying_another(
    cx: &mut TestAppContext,
) {
    let mut user = User::of(Workbench::default(), cx).await;
    user.resize(1400., 2400.);
    user.click("New bot");
    user.type_in("Celia");
    user.click("Someone else, Begins with an empty page.");
    user.click("What it is for");
    user.type_in("Waters the plants.");
    user.click("Write");
    user.type_in("You are gentle.");
    let sorter = "Issue sorter, Goes through new issues, finds out what is behind them and says \
                  what matters., Weekdays at 09:00";
    user.click(sorter);
    user.click("Someone else, Begins with an empty page.");
    user.click("Create Celia");
    let (bot, identity) = created(&user);
    assert_eq!(
        (&*bot.job, &*identity),
        ("Waters the plants.", "You are gentle.")
    );
}

#[gpui_kit::test]
async fn an_agent_that_is_missing_is_shown_with_what_to_do(cx: &mut TestAppContext) {
    let mut user = User::of(Workbench::default(), cx).await;
    user.resize(1400., 2000.);
    user.click("New bot");
    user.click("Pi, Not installed");
    let help = "Pi is not installed. Install it and sign in there once; until then nothing can \
                start with it.";
    assert!(user.sees(help));
    user.click("How to install it");
    assert_eq!(
        user.cx.opened_url().as_deref(),
        Some("https://example.com/pi")
    );

    let there = Installation {
        program: "/usr/bin/pi".into(),
        version: Some(Version(1, 11, 0)),
    };
    user.backstage.agents.borrow_mut()[2].found = Ok(there);
    user.click("Look again");
    assert!(user.sees("Pi, 1.11.0"));
    assert!(!user.sees(help));
}

#[gpui_kit::test]
async fn the_agent_of_the_newest_bot_is_tried_first_and_missing_ones_last(cx: &mut TestAppContext) {
    let backstage = Backstage::default();
    backstage.agents.borrow_mut()[0].found = Err(Obstacle::NotInstalled("claude".into()));
    let mut user = User::with(Ok(Arc::default()), backstage, cx).await;
    user.click("New bot");
    user.type_in("Celia");
    user.press("enter");
    let (mut first, _) = created(&user);
    assert_eq!(first.agent.agent, AgentId("codex".into()));

    first.agent.agent = AgentId("pi".into());
    user.show(with(first));
    user.backstage.sent.borrow_mut().clear();
    user.click("New bot");
    user.type_in("Rowan");
    user.press("enter");
    let (second, _) = created(&user);
    assert_eq!(second.agent.agent, AgentId("pi".into()));
}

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
    user.click("Celia (Engineer), Needs you");
    user.click("Profile");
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
async fn a_profile_says_which_team_the_missions_of_its_bot_begin_with(cx: &mut TestAppContext) {
    let mut user = at_the_profile(cx).await;
    assert!(!user.sees("Team"), "the user has set up none");
    let team = |n, name: &str| Team {
        id: id(n),
        name: name.into(),
        rows: Vec::new(),
    };
    let mut teams = TeamSettings::default();
    teams.add(team(1, "Every day"));
    teams.add(team(2, "Careful"));
    let mut workbench = sample::workbench(Language::EN);
    let value = serde_json::to_value(&teams).unwrap();
    workbench.settings.insert(TeamSettings::NAME.into(), value);
    user.show(Ok(workbench));
    user.click_in("Team", "Default (Every day)");
    user.click("Careful");
    let kept: TeamSettings =
        serde_json::from_value(user.kept(TeamSettings::NAME).unwrap()).unwrap();
    assert_eq!(kept.bots, [(id(sample::CELIA), id(2))].into());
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
    user.click("Rowan (Reviewer), Working");
    user.click("Profile");
    user.click("Celia (Engineer), Needs you");
    user.click("Profile");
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
async fn a_bot_goes_into_a_project_from_its_profile(cx: &mut TestAppContext) {
    let mut user = at_the_profile(cx).await;
    // It works in none yet, so there is nothing to tell apart.
    assert!(!user.sees("Pause in shop-web"));
    user.click_in("details", "Add to a project");
    user.choose("stream-kit");
    let (bot, project) = (id(sample::CELIA), id(2));
    assert_eq!(user.asked(), [BotCommand::Join { bot, project }.into()]);

    let mut workbench = sample::workbench(Language::EN);
    sample::joins(&mut workbench, sample::CELIA, 1, SessionState::Working);
    sample::joins(&mut workbench, sample::CELIA, 2, SessionState::Idle(None));
    user.show(Ok(workbench));
    // There is no other project.
    assert!(!user.sees("Add to a project"));
    user.click("stream-kit, Idle, 3 min");
    assert!(user.sees("Celia (Engineer)"));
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
    let mut user = User::of(Workbench::default(), cx).await;
    user.click("New bot");
    user.type_in("Cecilia");
    user.press("shift-enter");
    user.type_in("  van   der Berg");
    user.click("Position");
    user.press("ctrl-a");
    user.type_in("Chief");
    user.press("shift-enter");
    user.type_in("  Review   Architect");
    user.press("enter");

    let (bot, _) = created(&user);
    assert_eq!(bot.name, "Cecilia van der Berg");
    assert_eq!(bot.position, "Chief Review Architect");

    user.show(with(bot));
    user.backstage.sent.borrow_mut().clear();
    user.click("Profile");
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

    user.click("Celia (Engineer), Needs you");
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
async fn randomizing_a_new_bot_fills_a_gender_matched_name_portrait_and_template(
    cx: &mut TestAppContext,
) {
    use std::collections::HashSet;

    let mut user = User::of(Workbench::default(), cx).await;
    user.resize(1400., 2200.);
    user.click("New bot");
    user.click("Randomize");
    let first_name = user.find("Name").value().unwrap().to_owned();
    assert!(!first_name.is_empty());
    user.click("Randomize");
    let second_name = user.find("Name").value().unwrap().to_owned();
    assert!(!second_name.is_empty());
    assert_ne!(first_name, second_name);

    user.click(&format!("Create {second_name}"));
    let (bot, identity) = created(&user);
    assert_eq!(bot.name, second_name);
    assert!(!bot.position.is_empty() && !bot.job.is_empty());
    assert!(identity.is_ascii() && !identity.trim().is_empty());
    let Portrait::Drawn(Character::Person(person)) = bot.portrait else {
        panic!("expected Person portrait, got {:?}", bot.portrait);
    };
    let male_names: HashSet<_> = Language::EN.given_names(Gender::Male).collect();
    let female_names: HashSet<_> = Language::EN.given_names(Gender::Female).collect();
    match person.gender() {
        Gender::Male => assert!(male_names.contains(bot.name.as_str())),
        Gender::Female => assert!(female_names.contains(bot.name.as_str())),
    }

    // In Simplified Chinese, Randomize ("随机") fills a Chinese gender-matched name while keeping
    // the verbatim English identity prompt.
    user.show(with(bot));
    user.act(|_, cx| mia_ui::choose_language(Some(Language::ZH_HANS), cx));
    user.click("新建 bot");
    user.click("随机");
    let zh_name = user.find("名字").value().unwrap().to_owned();
    assert!(!zh_name.is_empty());
    user.backstage.sent.borrow_mut().clear();
    user.click(&Language::ZH_HANS.create_named(&zh_name));
    let (zh_bot, zh_identity) = created(&user);
    assert_eq!(zh_bot.name, zh_name);
    assert!(zh_identity.is_ascii() && !zh_identity.trim().is_empty());
    let Portrait::Drawn(Character::Person(zh_person)) = zh_bot.portrait else {
        panic!("expected Person portrait");
    };
    let zh_males: HashSet<_> = Language::ZH_HANS.given_names(Gender::Male).collect();
    let zh_females: HashSet<_> = Language::ZH_HANS.given_names(Gender::Female).collect();
    match zh_person.gender() {
        Gender::Male => assert!(zh_males.contains(zh_bot.name.as_str())),
        Gender::Female => assert!(zh_females.contains(zh_bot.name.as_str())),
    }

    // The NewBot header also offers one-click default team creation.
    user.click("新建 bot");
    user.backstage.sent.borrow_mut().clear();
    user.click_in("new-bot", "一键创建默认团队");
    user.cx.run_until_parked();
    assert_eq!(user.asked().len(), 6);
    assert!(user.kept(TeamSettings::NAME).is_some());
}
