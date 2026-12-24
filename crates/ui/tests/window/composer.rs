//! What the user writes to an agent, and what waits to be read by it.

use std::path::PathBuf;

use gpui_kit::{ClipboardEntry, ClipboardItem, ExternalPaths, Image, ImageFormat, TestAppContext};
use mia_domain::*;

use crate::{
    conversation::{SESSION, idle, looking_at, over},
    sample::{Talk, ago, done, id, says, session, user},
    user::User,
};

const FIELD: &str = "Message";

impl User<'_> {
    /// What stands in the field.
    pub fn draft(&mut self) -> String {
        self.find(FIELD).value().unwrap_or_default().to_owned()
    }

    fn write(&mut self, text: &str) {
        self.click(FIELD);
        self.type_in(text);
    }

    /// The session on the stage has changed.
    pub fn turn(&mut self, change: impl FnOnce(&mut Session)) {
        let mut workbench = self.workbench();
        change(&mut workbench.sessions[0]);
        self.show(Ok(workbench));
    }
}

fn say(text: &str, steer: bool) -> Command {
    SessionCommand::Say {
        session: id(SESSION),
        words: text.into(),
        steer,
    }
    .into()
}

fn failed() -> Outcome {
    Outcome::Failed {
        reason: "Overloaded".into(),
        retry_at: None,
    }
}

/// A queue of these prompts after a turn that ended like this.
fn queue(prompts: &[&str], outcome: Option<&Outcome>) -> Queue {
    let mut queue = Queue::default();
    for (n, text) in (1..).zip(prompts) {
        queue.add(id(n), (*text).into(), None);
    }
    if let Some(outcome) = outcome {
        queue.turn_ended(outcome);
    }
    queue
}

#[gpui_kit::test]
async fn enter_sends_what_was_written(cx: &mut TestAppContext) {
    let mut user = looking_at(idle(), Talk::default(), cx).await;
    user.write("修好解码器");
    user.press("shift-enter");
    user.type_in("and test it");
    assert_eq!(user.draft(), "修好解码器\nand test it");
    user.press("enter");
    assert_eq!(user.asked(), [say("修好解码器\nand test it", false)]);
    assert_eq!(user.draft(), "");

    // There is nothing to say now.
    user.press("enter");
    assert_eq!(user.asked().len(), 1);
}

#[gpui_kit::test]
async fn what_could_not_be_sent_is_not_lost(cx: &mut TestAppContext) {
    let mut user = looking_at(idle(), Talk::default(), cx).await;
    user.backstage.refuses.replace(Some(Refused::BotPaused));
    user.write("Fix it");
    user.press("enter");
    assert_eq!(user.draft(), "Fix it");
}

#[gpui_kit::test]
async fn words_wait_for_the_end_of_the_turn_unless_they_are_urgent(cx: &mut TestAppContext) {
    let mut user = looking_at(SessionState::Working, Talk::default(), cx).await;
    user.write("Then commit");
    user.press("enter");
    user.type_in("Not that file");
    user.press("ctrl-enter");
    user.type_in("Stop that");
    user.click("Say it now");
    let expected = [
        say("Then commit", false),
        say("Not that file", true),
        say("Stop that", true),
    ];
    assert_eq!(user.asked(), expected);
}

#[gpui_kit::test]
async fn escape_stops_an_agent_at_work(cx: &mut TestAppContext) {
    let mut user = looking_at(SessionState::Working, Talk::default(), cx).await;
    user.write("Never mind");
    user.press("escape");
    let stop = Command::from(SessionCommand::Interrupt(id(SESSION)));
    assert_eq!(user.asked(), std::slice::from_ref(&stop));
    assert_eq!(user.draft(), "Never mind");
    user.click("Stop");
    assert_eq!(user.asked(), [stop.clone(), stop]);

    user.turn(|session| session.state = idle());
    assert!(!user.sees("Stop"));
    user.click(FIELD);
    user.press("escape");
    assert_eq!(user.asked().len(), 2);
}

#[gpui_kit::test]
async fn an_agent_that_starts_has_no_turn_to_wait_for_or_to_stop(cx: &mut TestAppContext) {
    let mut user = looking_at(SessionState::Starting, Talk::default(), cx).await;
    user.turn(|session| session.since = ago(0));
    user.write("Fix it");
    for control in ["Stop", "Say it now", "Waits for the end of this turn"] {
        assert!(!user.sees(control), "{control}");
    }
    user.click("Send");
    assert_eq!(user.asked(), [say("Fix it", false)]);
}

#[gpui_kit::test]
async fn escape_closes_the_search_before_it_stops_the_agent(cx: &mut TestAppContext) {
    let mut user = looking_at(SessionState::Working, Talk::default(), cx).await;
    user.press("ctrl-f");
    user.press("escape");
    assert!(!user.sees("Find"));
    assert_eq!(user.asked(), []);
}

#[gpui_kit::test]
async fn what_waits_can_be_sent_changed_and_taken_back(cx: &mut TestAppContext) {
    let mut user = looking_at(SessionState::Working, Talk::default(), cx).await;
    user.turn(|session| session.queue = queue(&["Test it", "Commit it", "Push it"], None));
    assert!(user.sees("Commit it, waits"));

    user.click("Say it now: Commit it");
    user.click("Take back: Push it");
    user.write("with care");
    user.click("Change: Test it");
    let [first, second, third] = [1, 2, 3].map(id::<InputId>);
    let session = id(SESSION);
    let expected = [
        SessionCommand::SendNow {
            session,
            prompt: second,
        },
        SessionCommand::TakeBack {
            session,
            prompt: third,
        },
        SessionCommand::TakeBack {
            session,
            prompt: first,
        },
    ];
    assert_eq!(user.asked(), expected.map(Command::from));
    // What the user was writing is still there.
    assert_eq!(user.draft(), "Test it\nwith care");
}

#[gpui_kit::test]
async fn a_failed_turn_holds_the_queue_and_says_so(cx: &mut TestAppContext) {
    let state = SessionState::Idle(Some(failed()));
    let mut user = looking_at(state, Talk::default(), cx).await;
    user.turn(|session| session.queue = queue(&["Test it", "Commit it"], Some(&failed())));
    assert!(user.sees("Held back, because the last turn failed"));
    user.click("Send the first one");
    let go_on = SessionCommand::SendNow {
        session: id(SESSION),
        prompt: id(1),
    };
    assert_eq!(user.asked(), [go_on.into()]);
}

#[gpui_kit::test]
async fn nobody_can_take_back_what_is_on_its_way(cx: &mut TestAppContext) {
    let mut user = looking_at(idle(), Talk::default(), cx).await;
    user.turn(|session| {
        session.queue = queue(&["Test it"], None);
        session.queue.send(id(1));
    });
    assert!(user.sees("Test it, on its way"));
    assert!(!user.sees("Take back: Test it"));

    user.turn(|session| session.queue.program_ended());
    assert!(user.sees("Test it, may not have arrived"));
    assert!(user.sees("Take back: Test it"));
}

#[gpui_kit::test]
async fn a_draft_stays_with_its_session(cx: &mut TestAppContext) {
    let mut user = looking_at(idle(), Talk::default(), cx).await;
    user.write("Half a tho");
    let mut workbench = user.workbench();
    let other = session(21, Role::Direct, "Another", idle(), 1);
    workbench.sessions.push(other);
    user.show(Ok(workbench));
    let first = user.workbench().sessions[0].title.clone();
    for (title, draft) in [("Another", ""), (&first, "Half a tho")] {
        user.press("ctrl-k");
        user.type_in(title);
        user.press("enter");
        assert_eq!(user.draft(), draft);
    }

    // Also when the window is opened again.
    user.pause();
    let memory = user.kept("window").expect("something was kept");
    let workbench = user.workbench();
    let mut user = User::who_remembers(memory, workbench, user.cx).await;
    user.type_in("ught");
    assert_eq!(user.draft(), "Half a thought");
}

#[gpui_kit::test]
async fn arrow_up_brings_back_what_was_said(cx: &mut TestAppContext) {
    let said = [user("Fix it"), says("Done."), done(1, 1), user("Test it")];
    let events = said.map(|entry| Event::new(ago(1), entry));
    let mut user = looking_at(idle(), over(events.into()), cx).await;
    user.click(FIELD);
    user.press("up");
    assert_eq!(user.draft(), "Test it");
    user.press("up");
    assert_eq!(user.draft(), "Fix it");
    user.press("up");
    assert_eq!(user.draft(), "Fix it");
    user.press("down");
    assert_eq!(user.draft(), "Test it");
    user.press("down");
    assert_eq!(user.draft(), "");

    // Something that was begun is not replaced.
    user.type_in("New");
    user.press("up");
    assert_eq!(user.draft(), "New");
}

#[gpui_kit::test]
async fn files_are_named_and_pictures_are_not_swallowed(cx: &mut TestAppContext) {
    let mut user = looking_at(idle(), Talk::default(), cx).await;
    user.write("Look at");
    let paste = |user: &mut User, entry| {
        let entries = vec![entry];
        (user.cx).update(|cx| cx.write_to_clipboard(ClipboardItem { entries }));
        user.press("ctrl-v");
    };
    let files = ["/work/a.png", "/work/my notes.md"].map(PathBuf::from);
    let files = ExternalPaths(files.into_iter().collect());
    paste(&mut user, ClipboardEntry::ExternalPaths(files));
    assert_eq!(user.draft(), "Look at /work/a.png \"/work/my notes.md\" ");

    let picture = Image::from_bytes(ImageFormat::Png, vec![0]);
    paste(&mut user, ClipboardEntry::Image(picture));
    assert_eq!(user.draft(), "Look at /work/a.png \"/work/my notes.md\" ");
    assert!(user.sees("A picture can only be passed on as a file. Save it and drop it here."));
}

#[gpui_kit::test]
async fn whoever_opens_a_session_can_write_at_once(cx: &mut TestAppContext) {
    let mut user = looking_at(idle(), Talk::default(), cx).await;
    user.type_in("Fix it");
    assert_eq!(user.draft(), "Fix it");
}
