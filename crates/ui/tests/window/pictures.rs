//! Pictures that the user shows an agent.

use std::fs;

use gpui_kit::{
    ClipboardEntry, ClipboardItem, ExternalPaths, Image, ImageFormat, Role, TestAppContext,
    test::{TestQueryExt as _, TestWindowExt as _},
};
use mia_domain::*;

use crate::{
    conversation::{SESSION, idle, looking_at, looking_into, over},
    modes::{in_terminal, shows},
    sample::{self, Talk, ago, chart, id},
    user::User,
};

fn image(content: &[u8]) -> ClipboardEntry {
    ClipboardEntry::Image(Image::from_bytes(ImageFormat::Png, content.into()))
}

impl User<'_> {
    fn copies(&mut self, entry: ClipboardEntry) {
        let entries = vec![entry];
        (self.cx).update(|cx| cx.write_to_clipboard(ClipboardItem { entries }));
    }

    fn pastes(&mut self, entry: ClipboardEntry) {
        self.copies(entry);
        self.press("ctrl-v");
    }

    /// The pictures that mia keeps, in the order in which they came.
    fn kept_pictures(&self) -> Vec<(PictureId, Picture)> {
        self.backstage.pictures.borrow().clone()
    }
}

fn say(text: &str, pictures: Vec<PictureId>) -> Command {
    SessionCommand::Say {
        session: id(SESSION),
        words: Words {
            text: text.into(),
            pictures,
            ..Words::default()
        },
        steer: false,
    }
    .into()
}

#[gpui_kit::test]
async fn pasted_pictures_go_with_the_words_unless_they_are_taken_back(cx: &mut TestAppContext) {
    let mut user = looking_at(idle(), Talk::default(), cx).await;
    user.click("Message");
    let charts = [1, 2, 3].map(|number| chart(number, 300, 200));
    for chart in &charts {
        user.pastes(image(chart.content()));
    }
    user.click("Take back picture 2");
    assert!(user.sees("Picture 2") && !user.sees("Picture 3"));
    user.type_in("What went wrong?");
    user.press("enter");

    let (ids, kept): (Vec<_>, Vec<_>) = user.kept_pictures().into_iter().unzip();
    assert_eq!(kept, charts);
    let first = say("What went wrong?", vec![ids[0], ids[2]]);
    assert_eq!(user.asked(), std::slice::from_ref(&first));
    assert!(!user.sees("Picture 1"));

    // A picture alone says enough, even if it is not there yet.
    user.act(|window, cx| {
        window.press("ctrl-v", cx);
        window.press("enter", cx);
    });
    let last = user.kept_pictures()[3].0;
    assert_eq!(user.asked(), [first, say("", vec![last])]);
}

#[gpui_kit::test]
async fn picture_files_are_shown_and_other_files_named(cx: &mut TestAppContext) {
    let mut user = looking_at(idle(), Talk::default(), cx).await;
    let folder = tempfile::tempdir().unwrap();
    let files = ["chart.png", "my notes.md", "gone.png"].map(|name| folder.path().join(name));
    fs::write(&files[0], chart(1, 300, 200).content()).unwrap();
    fs::write(&files[1], "Look at the chart").unwrap();
    user.click("Message");
    user.type_in("Look at");
    let [_, notes, gone] = files.clone();
    user.pastes(ClipboardEntry::ExternalPaths(ExternalPaths(
        files.into_iter().collect(),
    )));
    assert!(user.sees("Picture 1") && !user.sees("Picture 2"));
    let draft = user.find("Message").value().unwrap().to_owned();
    let expected = format!(
        "Look at \"{}\" {} ",
        notes.to_str().unwrap(),
        gone.to_str().unwrap()
    );
    assert_eq!(draft, expected);
}

#[gpui_kit::test]
async fn what_is_no_picture_is_refused_with_a_reason(cx: &mut TestAppContext) {
    let mut user = looking_at(idle(), Talk::default(), cx).await;
    user.click("Message");
    user.pastes(image(b"\x89PNG\r\n\x1a\n and then nothing"));
    let why = "This is no picture that mia knows. Take a PNG, JPEG or WebP.";
    assert!(user.sees(&format!("That was not done: {why}")));
    assert!(!user.sees("Picture 1"));
    user.press("enter");
    assert_eq!(user.asked(), []);
}

#[gpui_kit::test]
async fn pictures_that_were_not_sent_come_back(cx: &mut TestAppContext) {
    let mut user = looking_at(SessionState::Working, Talk::default(), cx).await;
    user.click("Message");
    user.pastes(image(chart(1, 300, 200).content()));
    user.backstage.refuses.replace(Some(Refused::BotPaused));
    user.press("enter");
    assert!(user.sees("Picture 1"));

    user.backstage.refuses.replace(None);
    let kept = user.kept_pictures()[0].0;
    user.press("enter");
    assert!(!user.sees("Picture 1"));
    user.turn(|session| {
        let words = Words {
            text: "What is this?".into(),
            pictures: vec![kept],
            ..Words::default()
        };
        session.queue.add(id(1), words, None);
        session.queue.add(id(2), chart_alone(kept), None);
    });
    assert!(user.sees("1 picture, waits"));
    user.click("Change: What is this? (1 picture)");
    assert!(user.sees("Picture 1"));

    // Also when the window is opened again. By now the picture is gone.
    user.pause();
    let memory = user.kept("window").expect("something was kept");
    let workbench = user.workbench();
    let mut user = User::who_remembers(memory, workbench, user.cx).await;
    assert_eq!(user.find("Message").value(), Some("What is this?"));
    assert!(user.sees("Picture 1: a picture that belongs to it is gone"));
}

fn chart_alone(picture: PictureId) -> Words {
    Words {
        pictures: vec![picture],
        ..Words::default()
    }
}

#[gpui_kit::test]
async fn a_picture_in_the_conversation_opens_at_its_full_size(cx: &mut TestAppContext) {
    let said = Entry::User(chart_alone(id(1)));
    let talk = over(vec![Event::new(ago(1), said)]);
    let backstage = sample::Backstage::with([(id(SESSION), talk)]);
    let picture = (id(1), chart(1, 300, 200));
    backstage.pictures.borrow_mut().push(picture);
    let mut user = looking_into(backstage, SessionState::Working, cx).await;
    assert!(user.sees("You: 1 picture"));
    assert_eq!(user.names(Role::Image), Vec::<String>::new());
    user.click("Picture 1");
    assert_eq!(user.names(Role::Image), ["Picture 1"]);
    let whole = user.see(|window| window.find_all_by_role(Role::Image)[0].bounds().size);
    assert_eq!(whole.width / whole.height, 1.5);
    user.press("escape");
    assert_eq!(user.names(Role::Image), Vec::<String>::new());
    assert_eq!(user.asked(), [], "the agent goes on");
}

#[gpui_kit::test]
async fn an_agents_own_interface_is_told_where_a_picture_is(cx: &mut TestAppContext) {
    let terminal = sample::interface("printf 'Agent> '");
    let mut user = in_terminal(idle(), Some(terminal.clone()), cx).await;
    user.click_terminal();
    user.copies(image(chart(1, 300, 200).content()));
    user.press("ctrl-shift-v");
    user.wait(|_| shows(&terminal, "/pictures/1.png"));
    assert_eq!(user.kept_pictures().len(), 1);
}
