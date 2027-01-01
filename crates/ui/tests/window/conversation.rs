//! A session as a conversation.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{
    Role, TestAppContext, point, px,
    test::{TestQueryExt as _, TestWindowExt as _},
};
use jiff::{SignedDuration, Timestamp};
use mia_domain::*;
use mia_ui::*;
use serde_json::json;

use crate::{
    recorded,
    sample::{self, Backstage, Script, Talk, call, done, id, says, thinks, tool, user},
    user::User,
};

/// The session on the stage.
pub const SESSION: u128 = 20;

/// Someone who looks at a session in this state, in which this has been said.
pub async fn looking_at(state: SessionState, talk: Talk, cx: &mut TestAppContext) -> User<'_> {
    looking_into(Backstage::with([(id(SESSION), talk)]), state, cx).await
}

/// Someone who looks at a session of this mia.
pub async fn looking_into(
    backstage: Backstage,
    state: SessionState,
    cx: &mut TestAppContext,
) -> User<'_> {
    let mut workbench = sample::workbench(Language::EN);
    workbench.items.clear();
    workbench.sessions.retain(|it| it.id == id(SESSION));
    let session = &mut workbench.sessions[0];
    session.mode = Mode::Chat;
    session.state = state;
    session.since = sample::ago(3);
    session.native_id = Some("1".into());
    let memory = json!({ "language": "English", "panes": sample::panes(&[&[SESSION]]) });
    workbench.settings.insert("window".into(), memory);
    User::with(Ok(Arc::new(workbench)), backstage, cx).await
}

pub fn idle() -> SessionState {
    SessionState::Idle(Some(Outcome::Completed))
}

pub fn over(events: Vec<Event>) -> Talk {
    Talk {
        events,
        ..Talk::default()
    }
}

impl User<'_> {
    pub fn tell(&mut self, events: Vec<Event>, live: Live) {
        let backstage = self.backstage.clone();
        (self.cx).update(|cx| backstage.tell(id(SESSION), events, live, cx));
        self.cx.run_until_parked();
    }

    /// How far down something is on the screen.
    fn height_of(&mut self, name: &str) -> f32 {
        self.find(name).bounds().top().into()
    }

    /// Turns the wheel over the conversation. More than zero goes back.
    fn scroll(&mut self, by: f32) {
        let place = self.find("Conversation").bounds().center();
        self.turn_wheel(place, by);
    }
}

#[gpui_kit::test]
async fn a_recorded_session_of_claude_reads_as_a_conversation(cx: &mut TestAppContext) {
    let mut user = looking_at(idle(), over(recorded::claude()), cx).await;
    assert!(user.sees("You: Mark this as approved"));
    assert!(!user.sees("Ran touch /work/approved.txt, not allowed"));
    user.click("Took 2 s · ran 1 command");
    assert!(user.sees("Ran touch /work/approved.txt, not allowed"));
    user.click("Took 5 s");
    assert!(user.sees("Which colour?"));
    assert!(user.sees("Blue"));
    // What the user did not allow is told once.
    assert!(!user.sees("You were asked about touch /work/approved.txt"));

    user.click("Ran touch /work/approved.txt, not allowed");
    assert!(user.sees("Output: The user said no."));
}

#[gpui_kit::test]
async fn a_recorded_session_of_codex_shows_what_changed_and_what_went_wrong(
    cx: &mut TestAppContext,
) {
    let events = recorded::codex();
    let failed = match &events.last().unwrap().entry {
        Entry::Ended { outcome, .. } => SessionState::Idle(Some(outcome.clone())),
        other => panic!("{other:?}"),
    };
    let mut user = looking_at(failed, over(events), cx).await;
    user.click("Took 3 s · changed 1 file");
    // Changes are seen without another question.
    assert!(user.sees("+ written by the agent"));
    user.click("Created /work/hello.txt, 1 added, 0 removed");
    assert!(!user.sees("+ written by the agent"));
    assert!(user.sees("Failed"));
    assert!(
        user.sees("We’re currently experiencing high demand, which may cause temporary errors.")
    );
    // In the list and where it happened.
    user.click("Go on");
    let go_on = SessionCommand::Say {
        session: id(SESSION),
        words: "Go on".into(),
        steer: false,
    };
    assert_eq!(user.asked(), [go_on.into()]);
}

#[gpui_kit::test]
async fn a_recorded_session_of_pi_keeps_its_thoughts_folded(cx: &mut TestAppContext) {
    let mut user = looking_at(idle(), over(recorded::pi()), cx).await;
    user.click("Took 2 s · ran 1 command");
    assert!(user.sees("Thought: I should use a tool."));
    user.click("Ran rm -rf /workspace/victim && echo removed");
    assert!(user.sees("Output: removed"));
    assert!(!user.sees("Input: command: rm -rf /workspace/victim && echo removed"));
}

#[gpui_kit::test]
async fn a_recorded_session_of_antigravity_says_how_it_ended_and_goes_on(cx: &mut TestAppContext) {
    let stopped = SessionState::Stopped { interrupted: true };
    let mut user = looking_at(stopped, over(recorded::antigravity()), cx).await;
    user.click("Took 1 s · ran 1 command");
    assert!(user.sees("Ran sleep 60, cut off"));
    assert!(user.sees("Interrupted"));
    assert!(user.sees("The agent's program ended unexpectedly, with code 7"));
    assert!(user.sees("panic: runtime error: index out of range"));
    user.click("Let it go on");
    assert_eq!(user.asked(), [SessionCommand::Resume(id(SESSION)).into()]);
}

#[gpui_kit::test]
async fn every_open_session_is_told_in_the_language_of_the_user(cx: &mut TestAppContext) {
    let panes = sample::panes(&[&[12, 13], &[17, 101]]);
    for (l, seen) in [
        (
            Language::EN,
            [
                "Took 1 min 12 s · read 3 files, changed 1 file, ran 2 commands, 1 failed",
                "Running cargo test --test emoji",
                "Read 2 files, changed 1 file, ran 1 command",
                "Review pull request 214 reports: done",
            ],
        ),
        (
            Language::ZH_HANS,
            [
                "用时 1 分 12 秒 · 读取了 3 个文件，修改了 1 个文件，运行了 2 条命令，1 次失败",
                "正在运行 cargo test --test emoji",
                "读取了 2 个文件，修改了 1 个文件，运行了 1 条命令",
                "检查 PR 214 报告：已完成",
            ],
        ),
    ] {
        let mut workbench = sample::workbench(l);
        let memory = json!({ "language": l, "panes": panes });
        workbench.settings.insert("window".into(), memory);
        let backstage = Backstage::with(sample::talks(l));
        let mut user = User::with(Ok(Arc::new(workbench)), backstage, cx).await;
        user.resize(1700., 1700.);
        for words in seen {
            assert!(user.sees(words), "{words}");
        }
    }
}

#[gpui_kit::test]
async fn whatever_else_happens_is_told_in_a_line(cx: &mut TestAppContext) {
    let mut user = looking_at(idle(), sample::notices(Language::EN), cx).await;
    user.click("Took 24 s · read 1 file, ran 2 commands");
    user.click("What was done");
    for words in [
        "The conversation went on in the agent's own interface. The agent remembers what was said \
         there, but it is not shown here.",
        "The agent summed up what came before, to make room",
        "Where should this be released?",
        "0.8",
        "Ran ssh backup tail -n 50 reader.log, not allowed",
        "Ran cargo test --workspace, cut off",
        "Interrupted",
        "Mia asked the agent for the report that is still missing",
        "You have not allowed the agent to open pages of printer.local",
        "The agent has a page back from you",
    ] {
        assert!(user.sees(words), "{words}");
    }
}

fn reads(n: usize) -> Entry {
    let path = format!("src/file{n}.rs");
    tool(
        call(&n.to_string(), ToolKind::Read, &path, ""),
        ToolEnd::Succeeded,
        "",
    )
}

#[gpui_kit::test]
async fn much_work_is_one_line_until_the_user_wants_to_know(cx: &mut TestAppContext) {
    let mut script = Script::since(9).after(0, user("Look around"));
    for n in 0..6 {
        script = script.after(1, reads(n));
    }
    let test = call("test", ToolKind::Run, "cargo test", "");
    let script = script
        .after(1, tool(test, ToolEnd::Failed, "error"))
        .after(1, says("I have looked around."));
    let mut user = looking_at(idle(), script.over(), cx).await;
    let summary = "Read 6 files, ran 1 command, 1 failed";
    assert!(user.sees(summary));
    assert!(!user.sees("Read src/file0.rs"));
    user.click(summary);
    assert!(user.sees("Read src/file0.rs"));
    assert!(user.sees("Ran cargo test, failed"));
    user.click(summary);
    assert!(!user.sees("Read src/file0.rs"));
}

/// What an agent did with mia's own tools, seen in the Home of Celia.
async fn after_acts(acts: Vec<Act>, cx: &mut TestAppContext) -> User<'_> {
    let home = id(100 + sample::CELIA);
    let script = Script::since(9).after(0, user("Look around"));
    let script = acts
        .into_iter()
        .map(Entry::Act)
        .fold(script, |script, act| {
            script.after(1, act).after(1, says("And then?"))
        });
    let mut workbench = sample::workbench(Language::EN);
    let panes = sample::panes(&[&[100 + sample::CELIA]]);
    let memory = json!({ "language": "English", "panes": panes });
    workbench.settings.insert("window".into(), memory);
    let backstage = Backstage::with([(home, script.over())]);
    let mut user = User::with(Ok(Arc::new(workbench)), backstage, cx).await;
    user.resize(1400., 2000.);
    user
}

#[gpui_kit::test]
async fn what_was_done_in_mia_is_told_by_name(cx: &mut TestAppContext) {
    let which = sample::decision("Which name?", &[]);
    let acts = vec![
        Act::LookedAround,
        Act::Created(id(18)),
        Act::Moved(id(16), ItemState::Waiting { on: "CI".into() }),
        Act::Moved(id(15), ItemState::NeedsYou(which)),
        Act::Read(Party::Worker(id(14))),
        Act::Settled(id(14), Fate::Merged),
        Act::Settled(id(14), Fate::Discarded),
        Act::Sent(MessageId(3)),
        Act::Unplanned("Morning".into()),
        Act::Noted(BotFile::ProjectMemory),
        // Of what is gone, no name is known.
        Act::Created(id(999)),
        Act::Stopped(id(999)),
        Act::Sent(MessageId(999)),
    ];
    let mut user = after_acts(acts, cx).await;
    for told in [
        "Looked at what there is",
        "Created #18 Split up the settings page",
        "#16 Release 0.9 waits for CI",
        "Asked you about #15 Sort out the error types: Which name?",
        "Looked at the work of Review pull request 214",
        "Merged the changes of Review pull request 214",
        "Discarded the changes of Review pull request 214",
        "Reported to Celia",
        "Deleted the automation Morning",
        "Updated Project memory",
        "Created an item that is gone",
        "Stopped Someone who is gone",
        "Sent a message",
    ] {
        assert!(user.sees(told), "{told}");
    }
}

#[gpui_kit::test]
async fn what_was_done_in_mia_leads_to_what_it_was_about(cx: &mut TestAppContext) {
    let acts = vec![
        Act::Read(Party::Worker(id(14))),
        Act::Created(id(18)),
        Act::Sent(MessageId(3)),
    ];
    let mut user = after_acts(acts, cx).await;
    user.click("#18 Split up the settings page");
    assert!(user.sees("Items"));
    user.click("Review pull request 214");
    let open = user.names(Role::Group);
    assert!(open.contains(&"Review pull request 214".into()));
}

#[gpui_kit::test]
async fn what_was_done_in_the_browser_is_told_in_few_lines(cx: &mut TestAppContext) {
    let acts = [
        PageAct::Opened("http://localhost:3000".into()),
        PageAct::Read,
        PageAct::Used,
        PageAct::Used,
        PageAct::Uploaded(vec!["cart.png".into(), "plan.pdf".into()]),
    ];
    let script = Script::since(9).after(0, user("Try the shop"));
    let script = acts.into_iter().fold(script, |script, act| {
        script.after(1, Entry::Act(Act::Page(act)))
    });
    let mut user = looking_at(idle(), script.over(), cx).await;
    user.click("Used the browser");
    for told in [
        "Opened http://localhost:3000",
        "Read the page",
        "Used the page",
        "Uploaded cart.png, plan.pdf",
    ] {
        let count = user.see(|window| window.find_all_by_label(told).len());
        assert_eq!(count, 1, "{told}");
    }
}

#[gpui_kit::test]
async fn work_that_goes_on_shows_its_last_steps_and_what_a_tool_says(cx: &mut TestAppContext) {
    let running = |output: &str| Live {
        running: vec![Running {
            call: call("test", ToolKind::Run, "cargo test", "command: cargo test"),
            output: output.into(),
        }],
        ..Live::default()
    };
    let mut script = Script::since(9).after(0, user("Look around"));
    for n in 0..6 {
        script = script.after(1, reads(n));
    }
    let talk = script.now(running("Compiling"));
    let mut user = looking_at(SessionState::Working, talk, cx).await;
    assert!(user.sees("Read 4 files"));
    assert!(!user.sees("Read src/file3.rs"));
    assert!(user.sees("Read src/file4.rs"));
    assert!(user.sees("Output: Compiling"));
    user.tell(Vec::new(), running("Compiling\nrunning 3 tests"));
    assert!(user.sees("Output: Compiling\nrunning 3 tests"));

    // It stays in sight until something else is done.
    let test = call("test", ToolKind::Run, "cargo test", "command: cargo test");
    let end = Script::since(0).after(0, tool(test, ToolEnd::Succeeded, "3 passed"));
    user.tell(end.over().events, Live::default());
    assert!(user.sees("Ran cargo test"));
    assert!(user.sees("Output: 3 passed"));
}

#[gpui_kit::test]
async fn what_a_command_of_the_user_printed_stays_in_sight(cx: &mut TestAppContext) {
    let commanded = Words {
        for_shell: true,
        ..Words::from("!git status")
    };
    let status = || call("status", ToolKind::Run, "git status", "");
    let running = Live {
        running: vec![Running {
            call: status(),
            output: "On branch main".into(),
        }],
        ..Live::default()
    };
    let script = Script::since(9).after(0, Entry::User(commanded));
    let mut user = looking_at(SessionState::Working, script.now(running), cx).await;
    assert!(user.sees("Output: On branch main"));

    let clean = "On branch main\nnothing to commit";
    let end = Script::since(0)
        .after(0, tool(status(), ToolEnd::Succeeded, clean))
        .after(1, reads(1))
        .after(1, says("All is committed."))
        .after(0, done(900, 60));
    user.tell(end.over().events, Live::default());
    assert!(user.sees("Ran git status"));
    assert!(user.sees(&format!("Output: {clean}")));
    // What the agent does by itself folds as ever.
    assert!(!user.sees("Read src/file1.rs"));
    user.click("Ran git status");
    assert!(!user.sees(&format!("Output: {clean}")));
}

#[gpui_kit::test]
async fn a_long_output_is_cut_until_the_user_asks_for_the_rest(cx: &mut TestAppContext) {
    let lines: Vec<_> = (1..=40).map(|n| format!("line {n}")).collect();
    let test = call("test", ToolKind::Run, "cargo test", "");
    let script = Script::since(9)
        .after(0, user("Test it"))
        .after(1, tool(test, ToolEnd::Failed, &lines.join("\n")));
    let mut user = looking_at(idle(), script.over(), cx).await;
    user.click("Ran cargo test, failed");
    assert!(user.sees(&format!("Output: {}", lines[28..].join("\n"))));
    user.click("Show all");
    user.see(|window| window.find_by_label(&format!("Output: {}", lines.join("\n"))));
}

pub fn writing(text: &str) -> Live {
    Live {
        writing: Some(Passage::Text(text.into())),
        ..Live::default()
    }
}

/// So much talk that it does not fit on the screen.
pub fn long_talk(turns: usize) -> Script {
    (0..turns).fold(Script::since(5 * turns as i64), |script, n| {
        script
            .after(60, user(&format!("Question {n}")))
            .after(5, reads(n))
            .after(
                5,
                says(&format!(
                    "Answer {n}\n\nIt takes **several** paragraphs, and `code`.\n\n- one\n- two"
                )),
            )
            .after(1, done(1000, 100))
    })
}

#[gpui_kit::test]
async fn the_newest_stays_in_sight_unless_the_user_reads_something_else(cx: &mut TestAppContext) {
    let mut user = looking_at(SessionState::Working, long_talk(30).over(), cx).await;
    let mut text = String::new();
    for n in 0..60 {
        text.push_str(&format!("Paragraph {n} of what the agent is writing.\n\n"));
        user.tell(Vec::new(), writing(&text));
    }
    assert!(user.sees("Writing"));
    assert!(!user.sees("To the end"));

    user.scroll(3000.);
    assert!(user.sees("To the end"));
    let mut questions = (0..30).map(|n| format!("You: Question {n}"));
    let question = questions.find(|it| user.sees(it)).expect("one is in sight");
    let place = user.height_of(&question);
    for n in 0..60 {
        text.push_str(&format!("Paragraph {n} of what the agent is writing.\n\n"));
        user.tell(Vec::new(), writing(&text));
    }
    let entry = Script::since(0).after(0, says(&text)).over().events;
    user.tell(entry, Live::default());
    assert_eq!(user.height_of(&question), place);

    user.click("To the end");
    assert!(user.sees("Working"));
}

#[gpui_kit::test]
async fn the_wheel_passes_over_code_and_tables(cx: &mut TestAppContext) {
    let mut user = looking_at(idle(), sample::decoder(Language::EN), cx).await;
    user.resize(480., 560.);
    for _ in 0..60 {
        user.scroll(60.);
    }
    let turn = "Took 1 min 12 s · read 3 files, changed 1 file, ran 2 commands, 1 failed";
    assert!(user.sees(turn));
}

#[gpui_kit::test]
async fn what_the_user_has_selected_stays_where_it_is(cx: &mut TestAppContext) {
    let mut user = looking_at(SessionState::Working, long_talk(30).over(), cx).await;
    let words = user.find("You: Question 29").bounds();
    let letter = |back: f32| point(words.right() - px(back), words.center().y);
    user.act(|window, cx| window.drag(letter(70.), letter(30.), cx));
    let place = user.height_of("You: Question 29");
    for n in 1..20 {
        user.tell(Vec::new(), writing(&"A line.\n\n".repeat(n)));
    }
    assert_eq!(user.height_of("You: Question 29"), place);
}

#[gpui_kit::test]
async fn a_long_transcript_opens_at_its_end_and_is_read_backwards_without_a_jump(
    cx: &mut TestAppContext,
) {
    let mut user = looking_at(idle(), long_talk(2000).over(), cx).await;
    assert!(user.sees("You: Question 1999"));

    let begin = Instant::now();
    let mut last = 1999;
    for _ in 0..400 {
        let before = format!("You: Question {last}");
        let height = user.sees(&before).then(|| user.height_of(&before));
        user.scroll(120.);
        if let Some(height) = height
            && user.sees(&before)
        {
            let moved = user.height_of(&before) - height;
            assert!((moved - 120.).abs() < 1., "{before} moved by {moved}");
        }
        while last > 0 && user.sees(&format!("You: Question {}", last - 1)) {
            last -= 1;
        }
    }
    // Every step looks for things many times, which takes most of the time.
    let took = begin.elapsed();
    assert!(last < 1840, "still at {last}");
    assert!(took < Duration::from_secs(120), "{took:?}");
}

#[gpui_kit::test]
async fn what_cannot_be_loaded_can_be_tried_again(cx: &mut TestAppContext) {
    let mut user = looking_at(idle(), long_talk(60).over(), cx).await;
    let reason = Refused::Unreadable("disk error".into());
    user.backstage.refuses.replace(Some(reason));
    for _ in 0..80 {
        user.scroll(400.);
    }
    let sorry = "What came before cannot be loaded: disk error";
    assert!(user.sees(sorry));
    assert!(!user.sees("You: Question 0"));
    user.backstage.refuses.replace(None);
    user.click("Try again");
    for _ in 0..80 {
        user.scroll(400.);
    }
    assert!(!user.sees(sorry));
    assert!(user.sees("You: Question 0"));
}

#[gpui_kit::test]
async fn text_is_written_a_hundred_times_a_second(cx: &mut TestAppContext) {
    let mut user = looking_at(SessionState::Working, long_talk(100).over(), cx).await;
    let mut text = String::new();
    user.drawn();
    for n in 0..1000 {
        text.push_str(["Every ", "word ", "is ", "**new**. ", "字 "][n % 5]);
        if n % 100 == 99 {
            text.push_str("\n\n```rust\nlet more = code;\n```\n\n");
        }
        user.tell(Vec::new(), writing(&text));
        if n % 2 == 0 {
            user.see(|_| {});
        }
    }
    let drawn = user.drawn();
    assert!(drawn.views_reused >= 20_000, "{drawn:?}");
    assert!(drawn.views_built <= 50_000, "{drawn:?}");
    assert!(drawn.style_compares <= 1_600_000, "{drawn:?}");
    assert!(drawn.lines_shaped <= 3_000, "{drawn:?}");
}

#[gpui_kit::test]
async fn a_word_is_drawn_without_the_rest_of_the_window(cx: &mut TestAppContext) {
    let mut user = looking_at(SessionState::Working, long_talk(100).over(), cx).await;
    user.press("ctrl-shift-b");
    assert!(user.sees("About the session"));
    let mut text = String::from("Every");
    for _ in 0..3 {
        user.tell(Vec::new(), writing(&text));
        user.drawn();
        for _ in 0..100 {
            text.push_str(" word");
            user.tell(Vec::new(), writing(&text));
        }
        let drawn = user.drawn();
        assert!(drawn.views_reused >= 600, "{drawn:?}");
        assert!(drawn.views_built <= 1_800, "{drawn:?}");
        assert!(drawn.style_compares <= 60_000, "{drawn:?}");
        assert!(drawn.lines_shaped <= 200, "{drawn:?}");
    }
}

#[gpui_kit::test]
async fn an_agent_gets_the_answer_from_either_place_once(cx: &mut TestAppContext) {
    let talk = sample::publish(Language::EN);
    let mut user = looking_at(SessionState::Asking(Dialog::Approval), talk, cx).await;
    let question = "May Claude Code run this command?";
    assert!(user.sees(question));
    assert!(user.sees("npm publish --access public ./docs/api"));
    let allow = "Allow from now on, in this session, npm publish *";
    user.click_in("conversation", allow);
    user.click("Waits for you, One thing needs you");
    user.click_in("inbox", allow);
    let answer = SessionCommand::Answer {
        session: id(SESSION),
        inquiry: InquiryId("publish".into()),
        response: Response::Approval("session".into()),
    };
    assert_eq!(user.asked(), [answer.into()]);

    user.tell(Vec::new(), Live::default());
    assert!(!user.sees(question));
}

#[gpui_kit::test]
async fn several_questions_are_answered_where_the_work_stopped(cx: &mut TestAppContext) {
    let live = Live {
        inquiries: vec![sample::questions(Language::EN)],
        ..Live::default()
    };
    let talk = Script::since(9).after(0, user("Fix it")).now(live);
    let mut user = looking_at(SessionState::Asking(Dialog::Question), talk, cx).await;
    user.click("Waits for you, One thing needs you");
    assert!(user.sees("Where should this be released?"));
    user.click("An error of its own");
    user.click("0.9");
    user.click("0.7");
    user.click("Answer");
    let answers = vec![
        vec!["An error of its own".into()],
        vec!["0.9".into(), "0.7".into()],
    ];
    let answer = SessionCommand::Answer {
        session: id(SESSION),
        inquiry: InquiryId("questions".into()),
        response: Response::Answers(answers),
    };
    assert_eq!(user.asked(), [answer.into()]);
}

#[gpui_kit::test]
async fn questions_shown_in_the_side_panel_and_above_the_field_share_one_reply(
    cx: &mut TestAppContext,
) {
    let home = 100 + sample::CELIA;
    let mut workbench = sample::workbench(Language::EN);
    workbench.items.clear();
    let session = workbench
        .sessions
        .iter_mut()
        .find(|it| it.id == id(home))
        .unwrap();
    session.state = SessionState::Asking(Dialog::Question);
    // Split worker #12 (active) beside Home so both the side panel's BotItems card and Home's
    // Composer card are visible simultaneously and share one Reply.
    let memory = json!({
        "language": "English",
        "panes": sample::panes(&[&[12, home]]),
        "panel": "Items",
        "side_open": true,
    });
    workbench.settings.insert("window".into(), memory);
    let live = Live {
        inquiries: vec![sample::questions(Language::EN)],
        ..Live::default()
    };
    let talk = Script::since(9).after(0, user("Fix it")).now(live);
    let backstage = Backstage::with([(id(home), talk)]);
    let mut user = User::with(Ok(Arc::new(workbench)), backstage, cx).await;
    user.resize(1500., 900.);

    user.click_in("side", "An error of its own");

    // Once Home itself becomes the focused pane, BotItems collapses the duplicate card in "side"
    // to a compact linked row while Home's Composer keeps the shared draft reply.
    let home_field = user.see(|window| window.find_all_by_label("Message")[1].bounds().center());
    user.click_at(gpui_kit::MouseButton::Left, home_field);
    assert!(
        !user.see(|window| {
            !window
                .within("side")
                .find_all_by_label("An error of its own")
                .is_empty()
        }),
        "focused session's duplicate inquiry card in BotItems should collapse to a compact row"
    );

    user.type_in("0.9");
    user.press("enter");

    let answers = vec![vec!["An error of its own".into()], vec!["0.9".into()]];
    let answer = SessionCommand::Answer {
        session: id(home),
        inquiry: InquiryId("questions".into()),
        response: Response::Answers(answers),
    };
    assert_eq!(user.asked(), [answer.into()]);
}

#[gpui_kit::test]
async fn a_number_gives_an_answer(cx: &mut TestAppContext) {
    let talk = sample::publish(Language::EN);
    let mut user = looking_at(SessionState::Asking(Dialog::Approval), talk, cx).await;
    // The keyboard is in the field, and there is no ninth answer.
    user.press("alt-9");
    assert_eq!(user.asked(), []);
    user.press("alt-2");
    user.press("alt-1");
    let answer = SessionCommand::Answer {
        session: id(SESSION),
        inquiry: InquiryId("publish".into()),
        response: Response::Approval("session".into()),
    };
    assert_eq!(user.asked(), [answer.into()]);
}

#[gpui_kit::test]
async fn a_number_answers_wherever_the_keyboard_is_in_the_window(cx: &mut TestAppContext) {
    let talk = sample::publish(Language::EN);
    let mut user = looking_at(SessionState::Asking(Dialog::Approval), talk, cx).await;
    user.resize(1400., 900.);
    user.press("ctrl-shift-b");
    user.click("Files");
    user.press("alt-2");
    let answer = SessionCommand::Answer {
        session: id(SESSION),
        inquiry: InquiryId("publish".into()),
        response: Response::Approval("session".into()),
    };
    assert_eq!(user.asked(), [answer.into()]);
}

#[gpui_kit::test]
async fn a_number_answers_nothing_that_is_out_of_sight(cx: &mut TestAppContext) {
    let talk = sample::publish(Language::EN);
    let mut user = looking_at(SessionState::Asking(Dialog::Approval), talk, cx).await;
    // The search lies over the session, the inbox takes its place, and in the terminal the agent
    // asks for itself.
    user.press("ctrl-k");
    user.press("alt-1");
    user.press("escape");
    user.press("ctrl-1");
    user.press("alt-1");
    user.press("escape");
    user.turn(|session| session.mode = Mode::Terminal);
    user.press("ctrl-f6");
    user.press("alt-1");
    assert_eq!(user.asked(), []);
}

#[gpui_kit::test]
async fn the_numbers_go_on_from_one_question_to_the_next(cx: &mut TestAppContext) {
    let live = Live {
        inquiries: vec![sample::questions(Language::EN)],
        ..Live::default()
    };
    let talk = Script::since(9).after(0, user("Fix it")).now(live);
    let mut user = looking_at(SessionState::Asking(Dialog::Question), talk, cx).await;
    for key in ["alt-2", "alt-3", "alt-4", "alt-4"] {
        user.press(key);
    }
    user.click_in("conversation", "Answer");
    let answers = vec![vec!["The replacement character".into()], vec!["0.9".into()]];
    let answer = SessionCommand::Answer {
        session: id(SESSION),
        inquiry: InquiryId("questions".into()),
        response: Response::Answers(answers),
    };
    assert_eq!(user.asked(), [answer.into()]);
}

#[gpui_kit::test]
async fn what_a_bot_asks_about_an_item_stands_at_its_field_once_it_has_stopped(
    cx: &mut TestAppContext,
) {
    let home = id(100 + sample::CELIA);
    let mut workbench = sample::workbench(Language::EN);
    let mut items = workbench.items.iter_mut();
    items.find(|item| item.id == id(12)).unwrap().asker = Some(home);
    let panes = sample::panes(&[&[100 + sample::CELIA]]);
    let memory = json!({ "language": "English", "panes": panes });
    workbench.settings.insert("window".into(), memory);
    let talk = Script::since(9).after(0, user("Fix it")).over();
    let backstage = Backstage::with([(home, talk)]);
    let mut user = User::with(Ok(Arc::new(workbench)), backstage, cx).await;
    assert!(user.see(|window| {
        let conversation = window.within("conversation");
        let question = "All tests pass. Merge into main now?";
        !conversation.find_all_by_label(question).is_empty()
    }));
    user.press("alt-3");
    let item = id(12);
    let words = "Not yet".into();
    assert_eq!(user.asked(), [ItemCommand::Answer { item, words }.into()]);
}

#[gpui_kit::test]
async fn an_item_decision_in_flight_stays_guarded_across_unrelated_updates(
    cx: &mut TestAppContext,
) {
    let home = id(100 + sample::CELIA);
    let mut workbench = sample::workbench(Language::EN);
    workbench
        .items
        .iter_mut()
        .find(|item| item.id == id(12))
        .unwrap()
        .asker = Some(home);
    let panes = sample::panes(&[&[100 + sample::CELIA]]);
    let memory = json!({ "language": "English", "panes": panes });
    workbench.settings.insert("window".into(), memory);
    let talk = Script::since(9).after(0, user("Fix it")).over();
    let backstage = Backstage::with([(home, talk)]);
    let mut user = User::with(Ok(Arc::new(workbench.clone())), backstage, cx).await;

    let release = user.backstage.hold_next();
    user.press("alt-3");
    let first: Command = ItemCommand::Answer {
        item: id(12),
        words: "Not yet".into(),
    }
    .into();
    assert_eq!(user.asked(), std::slice::from_ref(&first));

    // Another workbench update while the answer is still on its way must not re-enable it.
    user.show(Ok(workbench.clone()));
    user.press("alt-1");
    assert_eq!(user.asked(), std::slice::from_ref(&first));

    // Once the command has arrived and mia still asks on the item, a fresh answer is allowed.
    release.send_blocking(Ok(())).unwrap();
    user.cx.run_until_parked();
    user.show(Ok(workbench));
    user.press("alt-1");
    let second: Command = ItemCommand::Answer {
        item: id(12),
        words: "Merge".into(),
    }
    .into();
    assert_eq!(user.asked(), [first, second]);
}

#[gpui_kit::test]
async fn words_in_the_field_answer_what_is_asked(cx: &mut TestAppContext) {
    let live = Live {
        inquiries: vec![sample::questions(Language::EN)],
        ..Live::default()
    };
    let talk = Script::since(9).after(0, user("Fix it")).now(live);
    let mut user = looking_at(SessionState::Asking(Dialog::Question), talk, cx).await;
    assert!(!user.see(|window| {
        !window
            .within("conversation")
            .find_all_by_label("In your own words")
            .is_empty()
    }));

    user.click("Message");
    user.type_in("Keep the bytes");
    assert!(user.sees("Answers the question") && !user.sees("Say it now"));
    user.press("enter");
    assert_eq!(user.asked(), []);
    assert!(user.sees("Keep the bytes"));

    user.click_in("question", "Take back");
    assert!(!user.sees("Keep the bytes"));

    user.click("Message");
    user.type_in("Drop invalid bytes");
    user.press("enter");
    assert_eq!(user.asked(), []);

    // When sending the final answer is refused, the words come back into the field.
    user.backstage.refuses.replace(Some(Refused::Gone));
    user.type_in("0.9");
    user.press("enter");
    assert_eq!(user.find("Message").value(), Some("0.9"));

    user.backstage.refuses.replace(None);
    user.backstage.sent.borrow_mut().clear();
    user.press("enter");
    let answers = vec![vec!["Drop invalid bytes".into()], vec!["0.9".into()]];
    let answer = SessionCommand::Answer {
        session: id(SESSION),
        inquiry: InquiryId("questions".into()),
        response: Response::Answers(answers),
    };
    assert_eq!(user.asked(), [answer.into()]);

    // A tool approval still queues words for the end of the turn.
    user.backstage.sent.borrow_mut().clear();
    user.turn(|session| session.state = SessionState::Asking(Dialog::Approval));
    user.tell(Vec::new(), sample::publish(Language::EN).live);
    user.click("Message");
    user.type_in("Check the tag afterwards");
    assert!(user.sees("Waits for the end of this turn") && user.sees("Say it now"));
    user.press("enter");
    let say = SessionCommand::Say {
        session: id(SESSION),
        words: "Check the tag afterwards".into(),
        steer: false,
    };
    assert_eq!(user.asked(), [say.into()]);
}

#[gpui_kit::test]
async fn messages_stand_under_the_name_of_their_sender(cx: &mut TestAppContext) {
    let talk = Script::since(9)
        .after(0, Entry::Messages(vec![MessageId(2)]))
        .after(1, says("I will."));
    let mut user = looking_at(idle(), talk.over(), cx).await;
    assert!(user.sees("Celia hands this over"));
}

#[gpui_kit::test]
async fn an_automation_says_what_it_wakes_the_bot_for(cx: &mut TestAppContext) {
    let review = GitHubEvent {
        id: "PRR_1".into(),
        at: Timestamp::now(),
        kind: EventKind::PullRequestReviewed,
        number: 12,
        title: "Cut only between characters".into(),
        url: "https://github.com/ashes/decoder/pull/12".into(),
        labels: Vec::new(),
        by: Some("linus".into()),
        standing: Some("MEMBER".into()),
        by_user: false,
        detail: Some(Detail::Approved),
        text: "Looks good.".into(),
    };
    let woken = Entry::Woken {
        automation: "Reviews".into(),
        instructions: "Look at the **new** reviews.".into(),
        events: vec![review],
    };
    let talk = Script::since(9)
        .after(0, woken)
        .after(1, says("It can be merged."));
    let mut user = looking_at(idle(), talk.over(), cx).await;
    assert!(user.sees("Reviews wakes the bot"));
    let review = "#12 Cut only between characters, reviewed  ·  approved  ·  linus";
    assert!(user.sees(review));
}

#[gpui_kit::test]
async fn an_automation_named_after_its_task_does_not_say_it_twice(cx: &mut TestAppContext) {
    let task = "Look at the new reviews.";
    let woken = Entry::Woken {
        automation: task.into(),
        instructions: task.into(),
        events: Vec::new(),
    };
    let talk = Script::since(9).after(0, woken);
    let mut user = looking_at(idle(), talk.over(), cx).await;
    assert!(user.sees("An automation wakes the bot"));
    assert!(user.sees(task));
}

#[gpui_kit::test]
async fn another_attempt_is_counted_down(cx: &mut TestAppContext) {
    let live = Live {
        retrying: Some(sample::retry()),
        ..Live::default()
    };
    let talk = Script::since(9).after(0, user("Fix it")).now(live);
    let mut user = looking_at(SessionState::Working, talk, cx).await;
    // Each look takes a moment.
    assert!(user.sees("in 8 s"));
    assert!(user.sees("The model could not be reached: Overloaded  ·  Attempt 3 of 10"));
    user.cx.executor().advance_clock(Duration::from_secs(3));
    user.cx.run_until_parked();
    assert!(user.sees("in 4 s"));
}

#[gpui_kit::test]
async fn a_usage_limit_says_when_it_ends_and_needs_nobody(cx: &mut TestAppContext) {
    let limited = SessionState::Idle(Some(Outcome::Failed {
        reason: "Usage limit reached".into(),
        retry_at: Some(Timestamp::now() + SignedDuration::from_mins(39)),
    }));
    let talk = Script::since(9).after(0, user("Fix it"));
    let mut user = looking_at(limited, talk.over(), cx).await;
    let labels = user.see(|window| {
        let found = window.find_all_by_role(Role::Status);
        let names = found.iter().filter_map(|it| it.label());
        names.map(str::to_owned).collect::<Vec<_>>()
    });
    let says = |it: &String| {
        it.starts_with("The limit lasts until ") && it.ends_with("The agent can go on in 39 min")
    };
    assert!(labels.iter().any(says), "{labels:?}");
    assert!(!user.sees("The last turn failed"));
}

#[gpui_kit::test]
async fn an_agent_that_tries_again_by_itself_says_so_and_needs_nobody(cx: &mut TestAppContext) {
    let failed = SessionState::Idle(Some(Outcome::Failed {
        reason: "Overloaded".into(),
        retry_at: None,
    }));
    let talk = Script::since(9).after(0, user("Fix it"));
    let mut user = looking_at(failed, talk.over(), cx).await;
    user.turn(|session| session.try_again(Timestamp::now()));
    assert!(user.sees("The last turn failed. It soon tries again by itself"));
    assert!(!user.sees("Waits for you, One thing needs you"));
    user.click("Go on");
    let [Command::Session(SessionCommand::Say { words, .. })] = &user.asked()[..] else {
        panic!("the user can have it go on at once");
    };
    assert_eq!(words.text, "Go on");
}

#[gpui_kit::test]
async fn an_agent_that_takes_long_to_start_can_be_stopped(cx: &mut TestAppContext) {
    let talk = Script::since(9).after(0, user("Fix it"));
    let mut user = looking_at(SessionState::Starting, talk.over(), cx).await;
    assert!(user.sees("Starting"));
    user.click("Stop");
    assert_eq!(user.asked(), [SessionCommand::Stop(id(SESSION)).into()]);
}

#[gpui_kit::test]
async fn an_agent_that_cannot_start_has_a_way_out(cx: &mut TestAppContext) {
    let session = id(SESSION);
    let trust = ProjectCommand::Trust {
        project: id(1),
        trusted: true,
    };
    for (obstacle, way_out, command) in [
        (
            Obstacle::NotInstalled("pi".into()),
            "Try again",
            Command::from(SessionCommand::Resume(session)),
        ),
        (Obstacle::NotTrusted, "Trust the project", trust.into()),
        (
            Obstacle::ConversationLost,
            "Begin a new conversation",
            SessionCommand::BeginAnew(session).into(),
        ),
        (
            Obstacle::Crashed(Crash::default()),
            "Begin a new conversation",
            SessionCommand::BeginAnew(session).into(),
        ),
    ] {
        let state = SessionState::CannotStart(obstacle);
        let mut user = looking_at(state, Talk::default(), cx).await;
        user.click(way_out);
        assert_eq!(user.asked(), [command]);
    }
}

#[gpui_kit::test]
async fn a_session_goes_on_once_its_agent_is_unblocked(cx: &mut TestAppContext) {
    let state = SessionState::CannotStart(Obstacle::Blocked);
    let mut user = looking_at(state, Talk::default(), cx).await;
    assert!(user.sees("You have blocked this agent"));
    assert!(!user.sees("Try again"));
    user.click("Unblock");
    assert_eq!(user.asked(), [SessionCommand::Resume(id(SESSION)).into()]);
}

#[gpui_kit::test]
async fn what_was_said_is_found_from_the_end_on(cx: &mut TestAppContext) {
    let mut user = looking_at(idle(), long_talk(300).over(), cx).await;
    user.press("ctrl-f");
    user.type_in("QUESTION 1");
    // Everything earlier is loaded to know how often it is there: 1, 10 to 19 and 100 to 199.
    user.cx.executor().advance_clock(Duration::from_secs(2));
    assert!(user.sees("111 of 111"));
    assert!(user.sees("You: Question 199"));
    user.press("enter enter");
    assert!(user.sees("109 of 111"));
    assert!(user.sees("You: Question 197"));
    user.click("Later");
    assert!(user.sees("110 of 111"));
    user.press("shift-enter shift-enter");
    assert!(user.sees("1 of 111"));
    assert!(user.sees("You: Question 1"));

    user.press("escape");
    assert!(!user.sees("Later"));
    assert!(user.sees("You: Question 1"));
    user.press("ctrl-f");
    user.type_in("nowhere to be found");
    assert!(user.sees("Not found"));
}

#[gpui_kit::test]
async fn what_is_folded_away_is_found_too(cx: &mut TestAppContext) {
    let lines: Vec<_> = (0..80).map(|n| format!("test number {n} passed")).collect();
    let test = call("t", ToolKind::Run, "cargo test", "command: cargo test");
    let script = (0..5)
        .fold(Script::since(9).after(0, user("Fix it")), |script, n| {
            script.after(1, reads(n))
        })
        .after(1, tool(test, ToolEnd::Succeeded, &lines.join("\n")))
        .after(1, thinks("Hm.\n\nThe **odd** thing is the border."))
        .after(1, says("Done"))
        .after(1, done(1000, 100));
    let mut user = looking_at(idle(), script.over(), cx).await;
    assert!(!user.sees("Read 5 files, ran 1 command"));
    user.press("ctrl-f");
    user.type_in("number 3 ");
    assert!(user.sees("1 of 1"));
    user.see(|window| window.find_by_label(&format!("Output: {}", lines.join("\n"))));

    user.press("ctrl-a");
    user.type_in("odd thing");
    assert!(user.sees("1 of 1"));
    assert!(user.sees("Thought: Hm."));
}

#[gpui_kit::test]
async fn an_image_is_a_link_and_nothing_is_fetched_for_it(cx: &mut TestAppContext) {
    let text =
        "Look: ![the graph](https://example.com/graph.png) and\n\n![](data:image/png;base64,AA)";
    let talk = Script::since(9).after(0, says(text));
    let mut user = looking_at(idle(), talk.over(), cx).await;
    let link = user.find("the graph");
    assert_eq!(link.role(), Some(Role::Link));
    user.click("the graph");
    let opened = user.cx.opened_url();
    assert_eq!(opened.as_deref(), Some("https://example.com/graph.png"));
}

#[gpui_kit::test]
async fn a_name_in_code_keeps_its_underscores(cx: &mut TestAppContext) {
    let text = "Add tests/__init__.py. It is **bold** and __quite bold__.";
    let talk = Script::since(9).after(0, says(text));
    let mut user = looking_at(idle(), talk.over(), cx).await;
    assert!(user.sees("Add tests/__init__.py. It is bold and quite bold."));
}

#[gpui_kit::test]
async fn a_thought_shows_what_it_is_about_while_it_goes_on(cx: &mut TestAppContext) {
    let thinking = |text: &str| Live {
        writing: Some(Passage::Reasoning(text.into())),
        ..Live::default()
    };
    let talk = Script::since(9)
        .after(0, user("Fix it"))
        .now(thinking("**Reading the decoder**\n\nIt drops"));
    let mut user = looking_at(SessionState::Working, talk, cx).await;
    assert!(user.sees("Thinking: It drops"));
    user.tell(
        Vec::new(),
        thinking("**Reading the decoder**\n\nIt drops bytes.\n\nWhy"),
    );
    assert!(user.sees("Thinking: Why"));
    let thought = thinks("**Reading the decoder**\n\nIt drops bytes.\n\nWhy?");
    user.tell(
        Script::since(0).after(0, thought).over().events,
        Live::default(),
    );
    assert!(user.sees("Thought: Reading the decoder"));
}

#[gpui_kit::test]
async fn a_tool_says_how_long_it_takes(cx: &mut TestAppContext) {
    let build = || call("1", ToolKind::Run, "cargo build", "");
    let mut user = looking_at(SessionState::Working, Talk::default(), cx).await;
    let running = Running {
        call: build(),
        output: String::new(),
    };
    let live = Live {
        running: vec![running],
        ..Live::default()
    };
    user.tell(Vec::new(), live);
    user.cx.executor().advance_clock(Duration::from_secs(12));
    assert!(user.sees("12 s"));

    let done = tool(build(), ToolEnd::Succeeded, "");
    let done = Event {
        took: Some(SignedDuration::from_secs(15)),
        ..Event::new(Timestamp::now(), done)
    };
    user.tell(vec![done], Live::default());
    assert!(user.sees("Ran cargo build, 15 s"));
}

#[gpui_kit::test]
async fn an_answer_can_begin_with_what_was_said(cx: &mut TestAppContext) {
    let talk = Script::since(9)
        .after(0, user("Why?"))
        .after(1, says("It drops bytes.\nI can mend it."));
    let mut user = looking_at(idle(), talk.over(), cx).await;
    user.type_in("Yes, but");
    let said = user.see(|window| {
        let quotes = window.find_all_by_label("Quote");
        quotes
            .last()
            .expect("what was said can be quoted")
            .bounds()
            .center()
    });
    user.click_at(gpui_kit::MouseButton::Left, said);
    user.type_in("how?");
    user.press("enter");
    let say = SessionCommand::Say {
        session: id(SESSION),
        words: "Yes, but\n\n> It drops bytes.\n> I can mend it.\n\nhow?".into(),
        steer: false,
    };
    assert_eq!(user.asked(), [say.into()]);
}

#[gpui_kit::test]
async fn what_can_be_done_with_words_is_seen_only_where_the_user_is(cx: &mut TestAppContext) {
    let talk = Script::since(9)
        .after(0, user("Why?"))
        .after(1, says("It drops bytes."));
    let mut user = looking_at(idle(), talk.over(), cx).await;
    let bars = |user: &mut User| -> Vec<bool> {
        let bars = user.see(|window| window.find_all("bar"));
        bars.iter().map(|bar| bar.visible()).collect()
    };
    let beside_the_words = user.find("Conversation").bounds().center();
    user.click_at(gpui_kit::MouseButton::Left, beside_the_words);
    assert_eq!(bars(&mut user), [false, false]);

    let reached = |user: &mut User| {
        user.press("tab");
        bars(user) == [false, true]
    };
    assert!((0..30).any(|_| reached(&mut user)), "by the keyboard");

    user.click_at(gpui_kit::MouseButton::Left, beside_the_words);
    let answer = user.see(|window| window.find_all("bar")[1].bounds().center());
    user.point_at(answer);
    assert_eq!(bars(&mut user), [false, true]);
}

#[gpui_kit::test]
async fn words_that_have_arrived_are_read_until_the_agent_does_something(cx: &mut TestAppContext) {
    let talk = Script::since(9).after(0, user("Fix it")).over();
    let mut user = looking_at(SessionState::Working, talk, cx).await;
    assert!(user.sees("Read"));
    user.tell(
        Script::since(0).after(0, says("I will.")).over().events,
        Live::default(),
    );
    assert!(!user.sees("Read"));
}

#[gpui_kit::test]
async fn an_agent_says_how_far_it_is(cx: &mut TestAppContext) {
    use mia_domain::{Step, StepState};
    let steps = [
        ("Read the decoder", StepState::Done),
        ("Mend it", StepState::Now),
        ("Test it", StepState::Ahead),
    ];
    let steps = steps.map(|(text, state)| Step {
        text: text.into(),
        state,
    });
    let live = Live {
        steps: steps.into(),
        ..Live::default()
    };
    let talk = Script::since(9).after(0, user("Fix it")).now(live.clone());
    let mut user = looking_at(SessionState::Working, talk, cx).await;
    assert!(user.sees("Mend it, step 2 of 3"));

    // Nobody is at it any more.
    user.turn(|session| session.state = idle());
    assert!(!user.sees("Mend it, step 2 of 3"));
}

#[gpui_kit::test]
async fn an_address_in_the_words_of_the_user_can_be_opened(cx: &mut TestAppContext) {
    let talk = Script::since(9).after(0, user("https://example.com/decoder"));
    let mut user = looking_at(idle(), talk.over(), cx).await;
    let bubble = user.see(|window| window.find("links").bounds().center());
    user.click_at(gpui_kit::MouseButton::Left, bubble);
    let opened = user.cx.opened_url();
    assert_eq!(opened.as_deref(), Some("https://example.com/decoder"));
}

#[gpui_kit::test]
async fn a_name_after_at_opens_whoever_is_meant(cx: &mut TestAppContext) {
    let home = id(100 + sample::CELIA);
    let talk = Script::since(9)
        .after(
            0,
            user("请@Review pull request 214 看看 https://example.com/@Rowan/spec"),
        )
        .after(1, says("请@Rowan看一下"));
    let mut workbench = sample::workbench(Language::EN);
    let panes = sample::panes(&[&[100 + sample::CELIA]]);
    let memory = json!({ "language": "English", "panes": panes });
    workbench.settings.insert("window".into(), memory);
    let backstage = Backstage::with([(home, talk.over())]);
    let mut user = User::with(Ok(Arc::new(workbench)), backstage, cx).await;
    user.resize(1400., 1200.);

    let bubble = user.see(|window| {
        let bounds = window.find("links").bounds();
        point(bounds.left() + px(40.), bounds.top() + px(12.))
    });
    user.click_at_holding(gpui_kit::Modifiers::control(), bubble);
    assert!(
        user.names(Role::Group)
            .contains(&"Review pull request 214".into())
    );

    let mention = user.see(|window| {
        let bounds = window.find("prose").bounds();
        point(bounds.left() + px(32.), bounds.center().y)
    });
    user.click_at(gpui_kit::MouseButton::Left, mention);
    assert!(user.names(Role::Group).contains(&"Rowan (Reviewer)".into()));
}

#[gpui_kit::test]
async fn long_instructions_of_an_automation_are_cut_until_the_user_asks_for_the_rest(
    cx: &mut TestAppContext,
) {
    let lines: Vec<_> = (1..=20).map(|n| format!("Instruction {n}")).collect();
    let woken = Entry::Woken {
        automation: "Morning".into(),
        instructions: lines.join("\n\n"),
        events: Vec::new(),
    };
    let talk = Script::since(9).after(0, woken).after(1, says("On it."));
    let mut user = looking_at(idle(), talk.over(), cx).await;
    let prose_has = |user: &mut User, needle: &str| {
        user.see(|window| {
            window
                .find_all("prose")
                .iter()
                .any(|it| it.label().is_some_and(|label| label.contains(needle)))
        })
    };
    assert!(prose_has(&mut user, "Instruction 1") && !prose_has(&mut user, "Instruction 10"));
    user.click("Show all");
    assert!(prose_has(&mut user, "Instruction 20"));
    user.click("Show less");
    assert!(!prose_has(&mut user, "Instruction 10"));

    user.press("ctrl-f");
    user.type_in("Instruction 18");
    assert!(user.sees("1 of 1") && prose_has(&mut user, "Instruction 18"));
}

#[gpui_kit::test]
async fn a_tilde_alone_strikes_nothing_out(cx: &mut TestAppContext) {
    let said = "From HEAD~1 to HEAD~2, ~~not~~ yet in ~/notes";
    let talk = Script::since(9).after(0, says(said));
    let mut user = looking_at(idle(), talk.over(), cx).await;
    assert!(user.sees("From HEAD~1 to HEAD~2, not yet in ~/notes"));
}

#[gpui_kit::test]
async fn a_table_in_markdown_gives_its_cells_breathing_room(cx: &mut TestAppContext) {
    let table = "| Phase | Time |\n| --- | --- |\n| Parse | 4 ms |\n| Check | 9 ms |";
    let talk = Script::since(9).after(0, says(table));
    let mut user = looking_at(idle(), talk.over(), cx).await;
    let prose = user.see(|window| window.find("prose").bounds());
    // Four padded rows (`pt(6)` top + `pt(6)` bottom + `17pt` line height + `1pt` hairline = ~30pt
    // per row -> >= 84pt for 3 rows, vs ~51pt unpadded).
    assert!(
        prose.size.height >= px(84.),
        "table cells should have vertical padding and row borders: {prose:?}"
    );
}

#[gpui_kit::test]
async fn closing_search_with_escape_returns_the_keyboard_to_the_field(cx: &mut TestAppContext) {
    let talk = Script::since(9).after(0, says("Hello there"));
    let mut user = looking_at(idle(), talk.over(), cx).await;
    user.press("ctrl-f");
    user.type_in("Hello");
    assert!(user.sees("1 of 1"));
    user.press("escape");
    user.type_in("Follow up");
    assert_eq!(user.find("Message").value(), Some("Follow up"));
}

#[gpui_kit::test]
async fn chinese_step_titles_leave_no_ascii_space_between_chinese_words(cx: &mut TestAppContext) {
    let page = call("p", ToolKind::Fetch, "网页标题", "");
    let cmd = call("c", ToolKind::Run, "cargo test", "");
    let talk = Script::since(9)
        .after(0, user("检查"))
        .after(1, tool(page, ToolEnd::Succeeded, ""))
        .after(1, tool(cmd, ToolEnd::Succeeded, ""))
        .after(1, says("完成"));
    let mut workbench = sample::workbench(Language::ZH_HANS);
    workbench.items.clear();
    workbench.sessions.retain(|it| it.id == id(SESSION));
    workbench.sessions[0].mode = Mode::Chat;
    workbench.sessions[0].state = idle();
    let memory = json!({ "language": "zh-Hans", "panes": sample::panes(&[&[SESSION]]) });
    workbench.settings.insert("window".into(), memory);
    let backstage = Backstage::with([(id(SESSION), talk.over())]);
    let mut user = User::with(Ok(Arc::new(workbench)), backstage, cx).await;
    assert!(user.sees("打开网页标题"));
    assert!(user.sees("运行 cargo test"));
}
