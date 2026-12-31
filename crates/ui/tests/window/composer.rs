//! What the user writes to an agent, and what waits to be read by it.

use gpui_kit::{TestAppContext, test::TestWindowExt as _};
use mia_domain::*;

use crate::{
    conversation::{SESSION, idle, looking_at, over},
    sample::{CELIA, Talk, ago, done, id, says, session, space, user},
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
async fn whoever_opens_a_session_can_write_at_once(cx: &mut TestAppContext) {
    let mut user = looking_at(idle(), Talk::default(), cx).await;
    user.type_in("Fix it");
    assert_eq!(user.draft(), "Fix it");
}

#[gpui_kit::test]
async fn typing_at_completes_a_name_and_escape_closes_the_list_without_stopping_the_turn(
    cx: &mut TestAppContext,
) {
    let mut user = looking_at(SessionState::Working, Talk::default(), cx).await;
    user.write("Ask @Ro");
    let options = user.names(gpui_kit::Role::ListBoxOption);
    assert!(
        options.iter().any(|name| name.contains("Rowan")),
        "{options:?}"
    );

    // Escape closes the completion list without stopping the active turn.
    user.press("escape");
    assert!(user.names(gpui_kit::Role::ListBoxOption).is_empty());
    assert_eq!(user.asked(), []);

    // Typing another @ opens the list again; ArrowDown and Tab/Enter insert @<Name> with a space.
    user.press("ctrl-a");
    user.press("backspace");
    user.type_in("@");
    let options = user.names(gpui_kit::Role::ListBoxOption);
    assert!(options.len() >= 2, "{options:?}");
    user.press("down");
    user.press("tab");
    let first_completed = user.draft();
    assert!(first_completed.starts_with('@') && first_completed.ends_with(' '));
    assert_eq!(user.asked(), []);

    user.type_in("and @Ro");
    assert!(!user.names(gpui_kit::Role::ListBoxOption).is_empty());
    user.press("enter");
    assert!(
        user.draft().ends_with("@Rowan "),
        "draft was {:?}",
        user.draft()
    );
    assert_eq!(user.asked(), []);
}

#[gpui_kit::test]
async fn queued_prompts_can_be_reordered_and_changing_one_keeps_its_formation(
    cx: &mut TestAppContext,
) {
    let mut user = looking_at(SessionState::Working, Talk::default(), cx).await;
    let wish = WishedMission {
        formation: Formation::Swarm,
        team: None,
    };
    let first_words = Words {
        text: "First step".into(),
        wish: Some(wish),
        ..Words::default()
    };
    user.turn(|session| {
        session.role = Role::Home(Space::in_project(id(crate::sample::CELIA), id(1)));
        session.project = Some(id(1));
        session.queue.add(id(1), first_words.clone(), None);
        session.queue.add(id(2), "Second step".into(), None);
    });

    let say_now = user.find("Say it now: First step").bounds();
    let move_down = user.find("Move down: First step").bounds();
    assert!(
        say_now.size.width >= gpui_kit::px(24.) && say_now.size.height >= gpui_kit::px(24.),
        "{say_now:?}"
    );
    assert!(
        (say_now.left() - move_down.right()).abs() >= gpui_kit::px(4.)
            || (move_down.left() - say_now.right()).abs() >= gpui_kit::px(4.),
        "queue actions need >= 4pt spacing: {say_now:?} vs {move_down:?}"
    );

    user.click("Move down: First step");
    assert_eq!(
        user.asked(),
        [
            SessionCommand::TakeBack {
                session: id(SESSION),
                prompt: id(1),
            }
            .into(),
            SessionCommand::Say {
                session: id(SESSION),
                words: first_words.clone(),
                steer: false,
            }
            .into(),
        ]
    );

    user.backstage.sent.borrow_mut().clear();
    user.click("Change: First step");
    assert_eq!(user.draft(), "First step");
    user.press("enter");
    assert_eq!(
        user.asked(),
        [
            SessionCommand::TakeBack {
                session: id(SESSION),
                prompt: id(1),
            }
            .into(),
            SessionCommand::Say {
                session: id(SESSION),
                words: first_words,
                steer: false,
            }
            .into(),
        ]
    );
}

#[gpui_kit::test]
async fn clearing_recalled_words_clears_their_picture_too(cx: &mut TestAppContext) {
    let earlier = Words {
        text: "Check this".into(),
        pictures: vec![id(1)],
        ..Words::default()
    };
    let talk = over(vec![Event::new(ago(1), Entry::User(earlier))]);
    let backstage = crate::sample::Backstage::with([(id(SESSION), talk)]);
    backstage
        .pictures
        .borrow_mut()
        .push((id(1), crate::sample::chart(1, 300, 200)));
    let mut user = crate::conversation::looking_into(backstage, idle(), cx).await;

    user.click(FIELD);
    user.press("up");
    assert_eq!(user.draft(), "Check this");
    assert!(user.sees("Take back picture 1"));

    user.press("ctrl-a");
    user.press("backspace");
    assert_eq!(user.draft(), "");
    assert!(!user.sees("Take back picture 1"));
}

#[gpui_kit::test]
async fn narrow_pane_keeps_model_pill_readable_and_home_shows_git_branch(cx: &mut TestAppContext) {
    let repo = tempfile::tempdir().unwrap();
    let git_dir = repo.path().join(".git");
    std::fs::create_dir(&git_dir).unwrap();
    std::fs::write(git_dir.join("HEAD"), "ref: refs/heads/feat/decoder\n").unwrap();

    let mut user = looking_at(SessionState::Working, Talk::default(), cx).await;
    let mut workbench = user.workbench();
    let project_id = workbench.projects[0].id;
    workbench.projects[0].path = repo.path().to_path_buf();
    workbench.sessions[0].role =
        Role::Home(Space::in_project(id(crate::sample::CELIA), project_id));
    workbench.sessions[0].project = Some(project_id);
    workbench.sessions[0].worktree = None;
    user.show(Ok(workbench));

    assert!(user.sees("feat/decoder"));

    user.write("Queue me");
    let model_bounds = user.see(|window| window.find("agent").bounds());
    let hint_bounds = user.find("Waits for the end of this turn").bounds();
    assert!(
        hint_bounds.left() >= model_bounds.right() - gpui_kit::px(2.),
        "busy hint should sit beside send controls, right of model ({model_bounds:?} vs {hint_bounds:?})"
    );

    // Narrow 320pt window (<360pt pane): model pill stays readable and clickable (>0px).
    user.resize(420., 600.);
    let narrow_model = user.see(|window| window.find("agent").bounds());
    assert!(
        narrow_model.size.width >= gpui_kit::px(50.)
            && narrow_model.size.height >= gpui_kit::px(22.),
        "model pill was crushed in narrow pane: {narrow_model:?}"
    );
}

#[gpui_kit::test]
async fn narrow_pane_decision_card_scrolls_long_command_and_pins_approval_buttons(
    cx: &mut TestAppContext,
) {
    let long_command = (1..=25)
        .map(|line| format!("echo 'step {line:02}: verifying schema migration and indexes'"))
        .collect::<Vec<_>>()
        .join(" \\\n  && ");
    let approval = |id: &str, effect, scope: Option<&str>| Approval {
        id: id.into(),
        effect,
        scope: scope.map(Into::into),
    };
    let inquiry = Inquiry {
        id: InquiryId("long-bash".into()),
        subject: Subject::Tool {
            call: ToolCall {
                id: "call-1".into(),
                kind: ToolKind::Run,
                title: long_command.clone(),
                input: format!("command: {long_command}"),
                changes: Vec::new(),
            },
            reason: Some("Runs the 25-step verification script before tagging.".into()),
            approvals: vec![
                approval("once", Effect::AllowOnce, None),
                approval("session", Effect::AllowForSession, Some("echo *")),
                approval("deny", Effect::Deny, None),
            ],
        },
    };
    let live = Live {
        inquiries: vec![inquiry],
        ..Live::default()
    };
    let talk = crate::sample::Script::since(8)
        .after(0, user("Run the release verification"))
        .now(live);
    let mut user = looking_at(SessionState::Asking(Dialog::Approval), talk, cx).await;
    user.turn(|session| session.queue = queue(&["Tag v0.9 once checks pass"], None));
    user.resize(360., 560.);

    let allow = user.find("Allow this once").bounds();
    let deny = user.find("Do not allow").bounds();
    assert!(
        allow.size.width > gpui_kit::px(0.)
            && allow.size.height > gpui_kit::px(0.)
            && allow.bottom() <= gpui_kit::px(560.)
            && allow.right() <= gpui_kit::px(360.),
        "Allow this once clipped in 360x560 narrow pane: {allow:?}"
    );
    assert!(
        deny.size.width > gpui_kit::px(0.)
            && deny.size.height > gpui_kit::px(0.)
            && deny.bottom() <= gpui_kit::px(560.)
            && deny.right() <= gpui_kit::px(360.),
        "Do not allow clipped in 360x560 narrow pane: {deny:?}"
    );
    let badge_one = if cfg!(target_os = "macos") {
        "⌥1"
    } else {
        "Alt 1"
    };
    let badge_two = if cfg!(target_os = "macos") {
        "⌥2"
    } else {
        "Alt 2"
    };
    let everything = user.everything();
    assert!(everything.contains(badge_one), "missing {badge_one}");
    assert!(everything.contains(badge_two), "missing {badge_two}");
}

#[gpui_kit::test]
async fn individual_session_composer_omits_task_work_mode_and_join_project_chips(
    cx: &mut TestAppContext,
) {
    let mut user = looking_at(idle(), Talk::default(), cx).await;
    let mut workbench = user.workbench();
    let bot_id = id(crate::sample::CELIA);
    workbench.sessions[0].role = Role::Home(Space::without_project(bot_id));
    workbench.sessions[0].project = None;
    user.show(Ok(workbench));

    assert!(!user.sees("Add to project…"));
    assert!(!user.sees("How it works: Auto"));
    assert!(!user.sees("How it works: The bot decides"));
}

#[gpui_kit::test]
async fn trusted_home_session_composer_offers_work_mode_and_renders_formation_pill_on_user_bubble(
    cx: &mut TestAppContext,
) {
    let wished = Words {
        text: "Split this migration".into(),
        wish: Some(WishedMission {
            formation: Formation::Swarm,
            team: None,
        }),
        ..Words::default()
    };
    let talk = over(vec![Event::new(ago(2), Entry::User(wished.clone()))]);
    let mut user = looking_at(idle(), talk, cx).await;

    // Role::Direct omits the work-mode chip even inside a trusted project.
    let mut workbench = user.workbench();
    workbench.sessions[0].project = Some(id(1));
    user.show(Ok(workbench.clone()));
    assert!(!user.sees("How it works: Auto"));

    // User bubble shows the quiet formation pill for wished turns.
    assert!(user.everything().contains("Swarm"));

    // Trusted Home session without an active mission shows the work-mode chip and sends wish.
    let space = Space::in_project(id(crate::sample::CELIA), id(1));
    workbench.sessions[0].role = Role::Home(space);
    user.show(Ok(workbench.clone()));
    assert!(user.sees("How it works: Auto"));

    user.click("How it works: Auto");
    user.click("Teamwork");
    user.write("Build the checkout");
    user.press("enter");
    assert_eq!(
        user.asked(),
        [SessionCommand::Say {
            session: id(SESSION),
            words: Words {
                text: "Build the checkout".into(),
                wish: Some(WishedMission {
                    formation: Formation::Teamwork,
                    team: None,
                }),
                ..Words::default()
            },
            steer: false,
        }
        .into()]
    );

    // Worker sessions omit the work-mode chip.
    workbench.sessions[0].role = Role::Worker {
        space,
        item: None,
        parent: None,
    };
    user.show(Ok(workbench.clone()));
    assert!(!user.sees("How it works: Auto"));

    // A Home session already hosting an active mission also omits the work-mode chip.
    workbench.sessions[0].role = Role::Home(space);
    let mut mission = crate::sample::mission(mia_ui::Language::EN, Formation::Swarm)
        .missions
        .pop()
        .unwrap();
    mission.space = space;
    mission.session = Some(id(SESSION));
    workbench.missions.push(mission);
    user.show(Ok(workbench));
    assert!(!user.sees("How it works: Auto"));
}

#[gpui_kit::test]
async fn refusal_notice_does_not_overlap_composer_footer_controls(cx: &mut TestAppContext) {
    let mut user = looking_at(idle(), Talk::default(), cx).await;
    let mut workbench = user.workbench();
    let project_id = workbench.projects[0].id;
    let space = Space::in_project(id(crate::sample::CELIA), project_id);
    workbench.sessions[0].role = Role::Home(space);
    workbench.sessions[0].project = Some(project_id);
    user.show(Ok(workbench));

    // Open the side panel so the stage matches a workspace beside Changes/Items.
    user.resize(1400., 860.);
    if user.see(|window| window.try_find("side")).is_none() {
        user.click("Side panel");
    }
    assert!(user.see(|window| window.try_find("side")).is_some());

    let conflict = Refused::Landing(Hurdle::Conflicts(vec!["models.py".into()]));
    user.backstage.refuses.replace(Some(conflict));
    let notice_text = "That was not done: both sides have changed models.py";
    user.write("Check models");
    user.press("enter");
    assert!(user.sees(notice_text));

    // The notice must not steal keyboard focus from the field.
    user.type_in(" again");
    assert_eq!(user.draft(), "Check models again");

    let check = |user: &mut User, width: f32, height: f32, label: &str| {
        user.resize(width, height);
        let (refusal, close, controls) = user.see(|window| {
            let refusal = window.find("refusal").bounds();
            let close = window.within("refusal").find("close").bounds();
            let controls = [
                ("permission", window.find("permission").bounds()),
                ("wish", window.find("wish").bounds()),
                ("model", window.find("agent").bounds()),
                ("send", window.find("send").bounds()),
            ];
            (refusal, close, controls)
        });
        assert!(
            refusal.size.width > gpui_kit::px(0.)
                && refusal.size.height > gpui_kit::px(0.)
                && refusal.left() >= gpui_kit::px(0.)
                && refusal.top() >= gpui_kit::px(0.)
                && refusal.right() <= gpui_kit::px(width)
                && refusal.bottom() <= gpui_kit::px(height),
            "refusal notice clipped ({label} {width}x{height}): {refusal:?}"
        );
        assert!(
            close.size.width > gpui_kit::px(0.)
                && close.right() <= gpui_kit::px(width)
                && close.bottom() <= gpui_kit::px(height),
            "refusal close button clipped ({label} {width}x{height}): {close:?}"
        );
        for (name, control) in controls {
            assert!(
                !refusal.intersects(&control),
                "refusal notice overlaps composer {name} ({label} {width}x{height}): refusal={refusal:?}, {name}={control:?}"
            );
        }
    };

    check(&mut user, 1400., 860., "with side panel");

    // Close the side panel so narrow widths show the active pane unobstructed.
    user.click("Side panel");
    assert!(user.see(|window| window.try_find("side")).is_none());
    for (width, height) in [(1400., 860.), (860., 700.), (420., 600.)] {
        check(&mut user, width, height, "stage only");
    }

    user.click_in("refusal", "Close");
    assert!(!user.sees(notice_text));
}

#[gpui_kit::test]
async fn the_field_names_a_worker_that_has_a_name_of_its_own(cx: &mut TestAppContext) {
    let mut user = looking_at(idle(), Talk::default(), cx).await;
    user.turn(|session| {
        session.role = Role::Worker {
            space: space(CELIA),
            item: None,
            parent: None,
        };
        session.title = "Clara".into();
        (session.portrait, session.position) = (None, None);
    });
    let invites = |user: &mut User| user.find(FIELD).placeholder().map(str::to_owned);
    let of_its_bot = "Write to Celia's worker";
    assert_eq!(invites(&mut user).as_deref(), Some(of_its_bot));
    user.turn(|session| session.position = Some("Engineer".into()));
    let own = "Write to Clara (Engineer)";
    assert_eq!(invites(&mut user).as_deref(), Some(own));
}
