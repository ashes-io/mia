//! Pictures that the user shows an agent.

use std::fs;

use gpui_kit::{
    ClipboardEntry, ClipboardItem, ExternalPaths, Image, ImageFormat, Role, TestAppContext,
    test::{TestQueryExt as _, TestWindowExt as _},
};
use mia_domain::*;
use mia_ui::Language;

use crate::{
    conversation::{SESSION, idle, looking_at, looking_into, over},
    messages::at_the_page,
    modes::{in_terminal, shows},
    sample::{self, IRIS, RELEASE, Talk, ago, chart, id},
    start::fresh,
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
    let why = "This is no picture that Mia knows. Take a PNG, JPEG or WebP.";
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
async fn a_picture_goes_with_the_words_that_begin_a_session(cx: &mut TestAppContext) {
    let mut user = User::of(fresh(), cx).await;
    user.pastes(image(chart(1, 300, 200).content()));
    user.type_in("What is wrong here?");
    // They stay as long as nothing has begun.
    user.backstage.refuses.replace(Some(Refused::Gone));
    user.press("enter");
    assert!(user.sees("Picture 1"));
    user.backstage.refuses.take();
    user.backstage.sent.borrow_mut().clear();
    user.click("Begin");
    assert!(!user.sees("Picture 1"));

    let words = Words {
        text: "What is wrong here?".into(),
        pictures: vec![user.kept_pictures()[0].0],
        ..Words::default()
    };
    let asked = user.asked();
    assert_eq!(asked.len(), 1);
    assert!(matches!(
        &asked[0],
        Command::Project(ProjectCommand::StartSession { project, words: got, .. })
            if *project == id(1) && *got == words
    ));
}

#[gpui_kit::test]
async fn a_picture_can_be_said_into_a_conversation_among_bots(cx: &mut TestAppContext) {
    let mut user = at_the_page(cx).await;
    user.click("Tell Iris something…");
    user.pastes(image(chart(1, 300, 200).content()));
    user.click("Send");
    let to = Party::Bot(sample::space(IRIS));
    let words = chart_alone(user.kept_pictures()[0].0);
    let say = ChainCommand::Say {
        chain: id(RELEASE),
        to,
        words: words.clone(),
    };
    assert_eq!(user.asked(), [say.into()]);
    assert!(!user.sees("Picture 1"));

    let mut workbench = user.workbench();
    let chain = workbench.chains.edit(|chain| chain.id == id(RELEASE));
    let at = ago(0);
    chain.unwrap().user_spoke(Word { to, words, at });
    user.show(Ok(workbench));
    assert!(user.sees("You to Iris: 1 picture"));
    assert!(user.sees("Picture 1"));
}

#[gpui_kit::test]
async fn an_answer_can_be_a_picture(cx: &mut TestAppContext) {
    let mut user = User::of(sample::workbench(Language::EN), cx).await;
    user.press("ctrl-k");
    user.type_in("Waits for you");
    user.press("enter");
    user.click("In your own words");
    user.pastes(image(chart(1, 300, 200).content()));
    assert!(user.sees("Picture 1"));
    user.click("Answer");
    let answer = ItemCommand::Answer {
        item: id(12),
        words: chart_alone(user.kept_pictures()[0].0),
    };
    assert_eq!(user.asked(), [answer.into()]);
}

#[gpui_kit::test]
async fn an_agent_that_waits_for_text_is_told_where_the_picture_is(cx: &mut TestAppContext) {
    let layout = Decision {
        question: "Which layout?".into(),
        ..Decision::default()
    };
    let inquiry = Inquiry {
        id: InquiryId("layout".into()),
        subject: Subject::Decisions(vec![layout]),
    };
    let live = Live {
        inquiries: vec![inquiry],
        ..Live::default()
    };
    let talk = Talk {
        live,
        ..Talk::default()
    };
    let mut user = looking_at(SessionState::Asking(Dialog::Question), talk, cx).await;
    user.click("Message");
    user.type_in("Like this:");
    user.pastes(image(chart(1, 300, 200).content()));
    user.press("enter");
    let answers = vec![vec!["Like this:\n/pictures/2.png".into()]];
    let answer = SessionCommand::Answer {
        session: id(SESSION),
        inquiry: InquiryId("layout".into()),
        response: Response::Answers(answers),
    };
    assert_eq!(user.asked(), [answer.into()]);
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

#[gpui_kit::test]
async fn a_file_pasted_from_another_computer_waits_for_upload_before_going(
    cx: &mut TestAppContext,
) {
    let local = tempfile::tempdir().unwrap();
    let notes = local.path().join("notes.txt");
    fs::write(&notes, "check line 42\n").unwrap();

    let mut user = looking_at(idle(), Talk::default(), cx).await;
    user.backstage.remote_line.replace(Some(RemoteLine {
        device_id: id(77),
        service_name: "studio.example".into(),
        address: "198.51.100.12:7443".into(),
    }));

    let release = user.backstage.hold_next();
    user.click("Message");
    user.copies(ClipboardEntry::ExternalPaths(ExternalPaths(
        [notes].into_iter().collect(),
    )));
    user.act(|window, cx| {
        window.press("ctrl-v", cx);
        window.press("enter", cx);
    });
    assert_eq!(user.asked(), []);

    release.send_blocking(Ok(())).unwrap();
    user.cx.run_until_parked();
    assert_eq!(
        &*user.backstage.uploaded_files.borrow(),
        &[(
            Some(id(SESSION)),
            "notes.txt".into(),
            b"check line 42\n".to_vec(),
        )]
    );
    assert_eq!(user.asked(), [say("/srv/uploads/notes.txt ", Vec::new())]);

    // If an upload fails after Enter, the refusal is shown and no empty message goes out.
    user.backstage.sent.borrow_mut().clear();
    let release = user.backstage.hold_next();
    user.act(|window, cx| {
        window.press("ctrl-v", cx);
        window.press("enter", cx);
    });
    release.send_blocking(Err(Refused::OutOfReach)).unwrap();
    user.cx.run_until_parked();
    assert_eq!(user.asked(), []);
}
