//! What the field to write in offers for the word at the cursor.

use std::sync::Arc;

use gpui_kit::{Role, TestAppContext};
use mia_domain::{Live, Mode, SessionCommand, SlashCommand, Words};
use mia_ui::Language;
use serde_json::json;

use crate::{
    conversation::{SESSION, idle, looking_at, looking_into},
    sample::{self, Backstage, Talk, id},
    user::User,
};

/// An agent that has these commands.
fn offers() -> Talk {
    let command = |name: &str, description: &str, hint: Option<&str>| SlashCommand {
        name: name.into(),
        description: description.into(),
        hint: hint.map(str::to_owned),
    };
    let commands = vec![
        command("tidy", "Tidies up the code", None),
        command("release", "Releases a version", Some("<version>")),
        command("compact", "Makes room", None),
    ];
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
    assert_eq!(written(&mut user, "Message"), "Look at apps/shop/cart.rs ");

    user.type_in("and @the");
    user.press("enter");
    let both = "Look at apps/shop/cart.rs and \"docs/the cart.md\" ";
    assert_eq!(written(&mut user, "Message"), both);
}
