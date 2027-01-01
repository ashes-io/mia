//! What the field to write in offers for the word at the cursor.

use std::sync::Arc;

use gpui_kit::{Role, TestAppContext};
use mia_domain::{AgentCommand, BuiltIn, Live, Mode, Prefix, SessionCommand, SessionState, Words};
use mia_ui::Language;
use serde_json::json;

use crate::{
    conversation::{SESSION, idle, looking_at, looking_into},
    sample::{self, Backstage, Talk, id},
    user::User,
};

/// An agent that has these commands.
fn offers() -> Talk {
    let command = |name: &str, description: &str, hint: Option<&str>| {
        known(Prefix::Slash, name, description, hint)
    };
    talk(vec![
        command("tidy", "Tidies up the code", None),
        command("release", "Releases a version", Some("<version>")),
        command("compact", "Makes room", None),
    ])
}

fn known(prefix: Prefix, name: &str, description: &str, hint: Option<&str>) -> AgentCommand {
    AgentCommand {
        prefix,
        name: name.into(),
        description: description.into(),
        hint: hint.map(str::to_owned),
        built_in: None,
    }
}

fn talk(commands: Vec<AgentCommand>) -> Talk {
    Talk {
        live: Live {
            commands,
            ..Live::default()
        },
        ..Talk::default()
    }
}

fn offered(user: &mut User) -> Vec<String> {
    user.names(Role::ListBoxOption)
}

fn written(user: &mut User, field: &str) -> String {
    user.find(field).value().unwrap_or_default().to_owned()
}

#[gpui_kit::test]
async fn a_slash_at_the_beginning_offers_the_commands_of_the_agent(cx: &mut TestAppContext) {
    let mut user = looking_at(idle(), offers(), cx).await;
    user.click("Message");
    user.type_in("/");
    let all = [
        "/tidy (Tidies up the code)",
        "/release <version> (Releases a version)",
        "/compact (Makes room)",
    ];
    assert_eq!(offered(&mut user), all);

    user.type_in("re");
    assert_eq!(offered(&mut user), all[1..2]);
    user.press("enter");
    assert_eq!(written(&mut user, "Message"), "/release ");
    assert_eq!(offered(&mut user), [""; 0]);
    assert_eq!(user.asked(), []);

    user.type_in("1.2");
    user.press("enter");
    let said = SessionCommand::Say {
        session: id(SESSION),
        words: "/release 1.2".into(),
        steer: false,
    };
    assert_eq!(user.asked(), [said.into()]);
}

#[gpui_kit::test]
async fn a_word_that_is_complete_goes_with_the_first_enter(cx: &mut TestAppContext) {
    let mut user = looking_at(idle(), offers(), cx).await;
    user.click("Message");
    user.type_in("/tidy");
    assert_eq!(offered(&mut user).len(), 1);
    user.press("enter");
    let said = SessionCommand::Say {
        session: id(SESSION),
        words: "/tidy".into(),
        steer: false,
    };
    assert_eq!(user.asked(), [said.into()]);
}

#[gpui_kit::test]
async fn a_slash_elsewhere_is_a_part_of_the_text(cx: &mut TestAppContext) {
    let mut user = looking_at(idle(), offers(), cx).await;
    user.click("Message");
    user.type_in("Read /t");
    assert_eq!(offered(&mut user), [""; 0]);
}

#[gpui_kit::test]
async fn what_is_offered_can_be_closed(cx: &mut TestAppContext) {
    let mut user = looking_at(idle(), offers(), cx).await;
    user.click("Message");
    user.type_in("/ti");
    assert_eq!(offered(&mut user).len(), 1);
    user.press("escape");
    assert_eq!(offered(&mut user), [""; 0]);
    user.type_in("d");
    assert_eq!(offered(&mut user), [""; 0]);

    // Another word is another matter.
    user.press("ctrl-a");
    user.type_in("/");
    assert_eq!(offered(&mut user).len(), 3);
}

#[gpui_kit::test]
async fn words_from_another_day_are_not_completed_before_the_user_goes_on(cx: &mut TestAppContext) {
    let mut workbench = sample::workbench(Language::EN);
    let session = &mut workbench.sessions;
    let session = session.iter_mut().find(|it| it.id == id(SESSION)).unwrap();
    session.mode = Mode::Chat;
    let words: Words = "/ti".into();
    let memory = json!({
        "language": "English",
        "panes": sample::panes(&[&[SESSION]]),
        "drafts": {session.id.to_string(): words},
    });
    workbench.settings.insert("window".into(), memory);
    let backstage = Backstage::with([(id(SESSION), offers())]);
    let mut user = User::with(Ok(Arc::new(workbench)), backstage, cx).await;
    user.click("Message");
    assert_eq!(written(&mut user, "Message"), "/ti");
    assert_eq!(offered(&mut user), [""; 0]);
    user.press("backspace");
    assert_eq!(offered(&mut user).len(), 2);
}

#[gpui_kit::test]
async fn the_commands_of_an_agent_are_known_before_its_next_session_begins(
    cx: &mut TestAppContext,
) {
    let mut user = looking_at(idle(), offers(), cx).await;
    user.press("ctrl-n");
    user.click("What is to be done");
    user.type_in("/ti");
    assert_eq!(offered(&mut user), ["/tidy (Tidies up the code)"]);
}

#[gpui_kit::test]
async fn what_mia_has_a_place_for_goes_to_no_agent(cx: &mut TestAppContext) {
    let built_in = [
        ("compact", BuiltIn::Compact),
        ("model", BuiltIn::Model),
        ("diff", BuiltIn::Changes),
        ("new", BuiltIn::NewSession),
    ];
    let knows = built_in.map(|(name, built_in)| AgentCommand::built_in(name, built_in));
    let mut user = looking_at(idle(), talk(knows.into()), cx).await;
    user.click("Message");
    user.type_in("/mod");
    let model = "/model (Choose the model and its options)";
    assert_eq!(offered(&mut user), [model]);
    user.press("enter");
    assert_eq!(written(&mut user, "Message"), "");
    assert!(user.sees("Fast mode"));
    user.press("escape");
    assert!(!user.sees("Fast mode"));

    user.click("Message");
    user.type_in("/diff");
    user.press("enter");
    assert!(user.sees("About the session"));
    user.click("Message");
    user.type_in("/new");
    user.press("enter");
    user.click("What is to be done");

    // Only what the agent does can be the beginning of a task.
    user.type_in("/");
    let compact = "/compact (Sum up the conversation, to make room)";
    assert_eq!(offered(&mut user), [compact]);
    assert_eq!(user.asked(), []);
}

#[gpui_kit::test]
async fn an_exclamation_mark_makes_a_command_for_the_shell(cx: &mut TestAppContext) {
    let mut user = looking_at(idle(), offers(), cx).await;
    user.click("Message");
    user.type_in("It runs!");
    assert!(!user.sees("Runs in the shell"));
    user.press("ctrl-a");
    user.type_in("!cat @");
    // That is the shell's business now.
    assert_eq!(offered(&mut user), [""; 0]);
    assert!(user.sees("Runs in the shell"));
    user.type_in("home");
    user.press("enter");
    let said = SessionCommand::Say {
        session: id(SESSION),
        words: Words {
            for_shell: true,
            ..Words::from("!cat @home")
        },
        steer: false,
    };
    assert_eq!(user.asked(), [said.into()]);
}

#[gpui_kit::test]
async fn a_command_cannot_go_in_the_middle_of_a_turn(cx: &mut TestAppContext) {
    let mut user = looking_at(SessionState::Working, offers(), cx).await;
    user.click("Message");
    user.type_in("Only the parser");
    assert!(user.sees("Say it now"));
    for command in ["/compact", "!make test"] {
        user.press("ctrl-a");
        user.type_in(command);
        assert!(!user.sees("Say it now"), "{command}");
    }
    assert!(user.sees("Runs in the shell after this turn"));
}

#[gpui_kit::test]
async fn skills_are_offered_behind_the_sign_that_the_agent_has_for_them(cx: &mut TestAppContext) {
    let knows = talk(vec![
        known(Prefix::Slash, "compact", "Makes room", None),
        known(Prefix::Dollar, "release", "Releases a version", None),
        known(Prefix::Dollar, "tidy", "Tidies up the code", None),
    ]);
    let mut user = looking_at(idle(), knows, cx).await;
    user.click("Message");
    user.type_in("/");
    assert_eq!(offered(&mut user), ["/compact (Makes room)"]);
    user.press("backspace");

    user.type_in("It costs 5$");
    assert_eq!(offered(&mut user), [""; 0]);
    user.type_in(" so use $");
    assert_eq!(offered(&mut user).len(), 2);
    user.type_in("re");
    assert_eq!(offered(&mut user), ["$release (Releases a version)"]);
    user.press("tab");
    user.type_in("and @tid");
    user.press("enter");
    let written = written(&mut user, "Message");
    assert_eq!(written, "It costs 5$ so use $release and $tidy ");
}

#[gpui_kit::test]
async fn an_at_sign_offers_those_to_whom_the_agent_can_give_work(cx: &mut TestAppContext) {
    let searcher = known(Prefix::At, "Explore (agent)", "Looks for code", None);
    let mut user = looking_at(idle(), talk(vec![searcher]), cx).await;
    user.click("Message");
    user.type_in("Ask @expl");
    assert_eq!(offered(&mut user), ["@Explore (agent) (Looks for code)"]);
    user.press("enter");
    let asked = "Ask @\"Explore (agent)\" ";
    assert_eq!(written(&mut user, "Message"), asked);
}

#[gpui_kit::test]
async fn an_agent_that_wants_the_mere_path_of_a_file_gets_that(cx: &mut TestAppContext) {
    let mut workbench = sample::workbench(Language::EN);
    let mut sessions = workbench.sessions.iter_mut();
    let session = sessions.find(|it| it.id == id(SESSION)).unwrap();
    session.mode = Mode::Chat;
    session.agent = sample::agent("codex", "gpt", "high");
    let memory = json!({ "language": "English", "panes": sample::panes(&[&[SESSION]]) });
    workbench.settings.insert("window".into(), memory);
    let backstage = Backstage::with([(id(SESSION), Talk::default())]);
    let files = ["apps/shop/cart.rs", "docs/the cart.md"];
    backstage.tree.replace(files.map(String::from).into());
    let mut user = User::with(Ok(Arc::new(workbench)), backstage, cx).await;
    user.click("Message");
    user.type_in("Look at @cart");
    user.press("enter");
    user.type_in("and @the cart");
    user.press("enter");
    let both = "Look at apps/shop/cart.rs and \"docs/the cart.md\" ";
    assert_eq!(written(&mut user, "Message"), both);
}

#[gpui_kit::test]
async fn an_at_sign_offers_the_files_of_the_project_behind_the_bots(cx: &mut TestAppContext) {
    let backstage = Backstage::with([(id(SESSION), Talk::default())]);
    let files = ["apps/shop/cart.rs", "docs/the cart.md", "src/Cargo.toml"];
    backstage.tree.replace(files.map(String::from).into());
    let mut user = looking_into(backstage, idle(), cx).await;
    user.click("Message");
    user.type_in("Look at @");
    let all = offered(&mut user);
    let place = |name: &str| all.iter().position(|it| it.starts_with(name));
    let (bot, file) = (place("Celia"), place("cart.rs"));
    assert!(bot.is_some() && bot < file, "{all:#?}");

    // The names of files count before those of folders, and capital letters do not.
    user.type_in("CAR");
    assert_eq!(
        offered(&mut user),
        [
            "cart.rs (apps/shop)",
            "Cargo.toml (src)",
            "the cart.md (docs)"
        ]
    );
    user.press("tab");
    assert_eq!(written(&mut user, "Message"), "Look at @apps/shop/cart.rs ");

    user.type_in("and @the");
    user.press("enter");
    user.type_in("and @sho");
    assert_eq!(offered(&mut user)[0], "shop/ (apps)");
    user.press("enter");
    let all = "Look at @apps/shop/cart.rs and @\"docs/the cart.md\" and @apps/shop/ ";
    assert_eq!(written(&mut user, "Message"), all);
}
