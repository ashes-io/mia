//! The parts of the window, and how they play together.

use std::time::Duration;

use gpui_kit::{
    MouseButton, Role, TestAppContext,
    component::ThemeMode,
    point, px, size,
    test::{TestQueryExt as _, TestWindowExt as _},
};
use jiff::{SignedDuration, Timestamp};
use mia_domain::{
    BotCommand, ChainCommand, Command, DataError, ItemCommand, ItemState, MessageCommand,
    MessageId, Mode, Obstacle, Outcome, PageId, ProjectCommand, Refused, SessionCommand,
    SessionState, Trouble, Wish, Workbench,
};
use mia_ui::*;
use serde_json::json;

use crate::{
    sample::{self, Backstage, CELIA, OTTO, id},
    user::User,
};

fn english() -> Workbench {
    sample::workbench(Language::English)
}

/// The names of the tabs in this list of tabs.
fn tabs(user: &mut User, list: &'static str) -> Vec<String> {
    user.see(|window| {
        let tabs = window.within(list).find_all_by_role(Role::Tab);
        let names = tabs.iter().filter_map(|it| it.label());
        names.map(str::to_owned).collect()
    })
}

/// The name of the tab in this list that is chosen.
fn chosen(user: &mut User, list: &'static str) -> Option<String> {
    user.see(|window| {
        let tabs = window.within(list).find_all_by_role(Role::Tab);
        let chosen = tabs.iter().find(|it| it.selected() == Some(true))?;
        chosen.label().map(str::to_owned)
    })
}

#[gpui_kit::test]
async fn a_decision_is_made_on_the_spot_and_makes_room_for_the_next(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    assert!(user.sees("All tests pass. Merge into main now?"));
    assert!(user.sees("Inbox, Two things need you"));
    user.click("Merge");
    user.click("Merge");
    let answer = ItemCommand::Answer {
        item: id(12),
        text: "Merge".into(),
    };
    assert_eq!(user.asked(), [answer.into()]);

    let mut later = english();
    let item = later.items.iter_mut().find(|item| item.id == id(12));
    item.unwrap().proceed(sample::ago(0)).unwrap();
    user.show(Ok(later));
    assert!(!user.sees("All tests pass. Merge into main now?"));
    assert!(user.sees("Inbox, One thing needs you"));
}

#[gpui_kit::test]
async fn an_agent_that_cannot_start_says_why(cx: &mut TestAppContext) {
    let mut workbench = english();
    let docs = (workbench.sessions.iter_mut()).find(|session| session.id == id(17));
    let obstacle = Obstacle::NotInstalled("pi".into());
    docs.unwrap().state = SessionState::CannotStart(obstacle);
    let mut user = User::of(workbench, cx).await;
    assert!(user.sees("Inbox, Two things need you"));
    assert!(user.sees("The agent cannot start"));
    assert!(user.sees("pi is not installed"));
}

#[gpui_kit::test]
async fn an_agent_that_does_not_respond_leads_the_user_to_it(cx: &mut TestAppContext) {
    let mut workbench = english();
    let docs = (workbench.sessions.iter_mut()).find(|session| session.id == id(17));
    docs.unwrap().state = SessionState::Unresponsive;
    let mut user = User::of(workbench, cx).await;
    assert!(user.sees("Inbox, Two things need you"));
    assert!(user.sees("The agent does not respond"));
    assert!(user.sees("It may be asking you something in its own interface"));
    user.click("Have a look");
    assert_eq!(
        chosen(&mut user, "sessions"),
        Some("Update the API docs".into())
    );
}

#[gpui_kit::test]
async fn what_cannot_go_on_by_itself_goes_on_as_the_user_says(cx: &mut TestAppContext) {
    let mut user = User::of(sample::stuck(Language::English), cx).await;
    user.resize(1240., 1600.);
    assert!(user.sees("Inbox, Five things need you"));
    assert!(user.sees("This has gone on for long without you. Go on?"));
    assert!(user.sees("Did Rowan get this message?"));
    assert!(user.sees("mia ended while 2 workers were at work"));
    for answer in [
        "Continue",
        "Stop",
        "Send again",
        "Do not send",
        "Let them go on",
    ] {
        user.click(answer);
    }
    let mail = || vec![MessageId(11)];
    let commands: [Command; 6] = [
        ChainCommand::Continue(id(2)).into(),
        ChainCommand::Stop(id(2)).into(),
        MessageCommand::SendAgain(mail()).into(),
        MessageCommand::TakeBack(mail()).into(),
        SessionCommand::Resume(id(13)).into(),
        SessionCommand::Resume(id(14)).into(),
    ];
    assert_eq!(user.asked(), commands);
}

#[gpui_kit::test]
async fn the_user_allows_what_agents_may_do_in_the_browser(cx: &mut TestAppContext) {
    let mut workbench = sample::browsing(Language::English);
    let mut user = User::of(workbench.clone(), cx).await;
    assert!(user.sees("Inbox, Five things need you"));
    let list = user.find("Merge").bounds().center();
    user.turn_wheel(list, -600.);
    assert!(user.sees("Please sign in to the shop's test account."));
    user.click("Give it back");
    let login = SessionCommand::HandBack {
        session: id(13),
        page: PageId(3),
    };
    assert_eq!(user.asked(), [login.into()]);

    let (session, sessions) = (id(14), &mut workbench.sessions);
    let asker = sessions.iter_mut().find(|it| it.id == session);
    let requests = &mut asker.unwrap().page_requests;
    let permits: Vec<_> = (requests.open().iter())
        .map(|request| match &request.wish {
            Wish::Permit(permit) => permit.clone(),
            other => panic!("{other:?}"),
        })
        .collect();
    let command = |nth: usize, allowed| {
        let permit = permits[nth].clone();
        Command::from(SessionCommand::Permit {
            session,
            permit,
            allowed,
        })
    };
    requests.decide(&permits[1], true);
    let only_printer = workbench.clone();
    user.show(Ok(only_printer));
    assert!(user.sees("Open pages of printer.local?"));
    user.click("Do not allow");
    assert_eq!(user.asked().last(), Some(&command(0, false)));

    let mut only_photo = sample::browsing(Language::English);
    let mut sessions = only_photo.sessions.iter_mut();
    let asker = sessions.find(|it| it.id == session).unwrap();
    asker.page_requests.decide(&permits[0], false);
    user.show(Ok(only_photo));
    assert!(user.sees("Upload cart.png to forms.example.com?"));
    user.click("Allow");
    assert_eq!(user.asked().last(), Some(&command(1, true)));
}

#[gpui_kit::test]
async fn the_rail_names_every_place_in_both_languages(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    user.press("ctrl-1");
    assert_eq!(
        tabs(&mut user, "rail"),
        [
            "Inbox, Two things need you",
            "Celia, Needs you",
            "Rowan, Working",
            "Iris, Idle",
            "Docs, Needs you",
            "Otto, Paused",
            "New bot",
            "Messages",
            "Automations",
            "Projects",
        ]
    );

    user.click("Theme and language");
    user.click("简体中文");
    assert_eq!(tabs(&mut user, "rail")[0], "收件箱，2 件事等你决定");
    assert_eq!(
        tabs(&mut user, "rail")[6..],
        ["新建 bot", "消息", "自动化", "项目"]
    );
}

#[gpui_kit::test]
async fn a_bot_shows_what_it_does_and_can_be_paused(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    user.click("Celia, Needs you");
    assert!(user.sees("Talk with Celia, shop-web  ·  Finished its turn, 30 min"));
    assert!(user.sees("Merge"));
    assert!(!user.sees("Look at it"), "that is for another bot");
    user.click("Pause");
    let pause = BotCommand::Pause {
        bot: id(CELIA),
        paused: true,
    };

    user.press("ctrl-6");
    user.click("Let it go on");
    let go_on = BotCommand::Pause {
        bot: id(OTTO),
        paused: false,
    };
    assert_eq!(user.asked(), [pause.into(), go_on.into()]);
}

#[gpui_kit::test]
async fn a_session_at_its_limit_says_when_it_can_go_on_and_needs_the_user_then(
    cx: &mut TestAppContext,
) {
    let limited = |left: SignedDuration| {
        let mut workbench = english();
        workbench.items.clear();
        let failed = Outcome::Failed {
            reason: "Usage limit reached".into(),
            retry_at: Some(Timestamp::now() + left),
        };
        let state = SessionState::Idle(Some(failed));
        workbench.sessions = vec![sample::session(
            1,
            mia_domain::Role::Direct,
            "Parser",
            state,
            5,
        )];
        workbench
    };
    let mut user = User::of(limited(SignedDuration::from_mins(39)), cx).await;
    assert!(user.sees("Nothing needs you"));
    assert!(user.sees("Parser, shop-web  ·  Can go on in 39 min, 5 min"));

    user.show(Ok(limited(SignedDuration::from_millis(50))));
    std::thread::sleep(Duration::from_millis(60));
    user.cx.executor().advance_clock(Duration::from_secs(20));
    assert!(user.sees("One thing needs you"));
    assert!(user.sees("The last turn failed"));
}

#[gpui_kit::test]
async fn sessions_open_in_tabs_and_close_again(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    assert!(user.sees("No session open"));
    user.click("Review pull request 214, #14  ·  Rowan, 6 min");
    user.click("Look at it");
    user.click("Celia  ·  Fix the stream decoder");
    let all = [
        "Review pull request 214",
        "Update the API docs",
        "Fix the stream decoder",
    ];
    assert_eq!(tabs(&mut user, "sessions"), all);
    assert_eq!(chosen(&mut user, "sessions").as_deref(), Some(all[2]));

    user.click("Close Fix the stream decoder");
    assert_eq!(tabs(&mut user, "sessions"), all[..2]);
    assert_eq!(chosen(&mut user, "sessions").as_deref(), Some(all[1]));
    user.click_with(MouseButton::Middle, all[0]);
    user.press("ctrl-shift-w");
    assert!(user.sees("No session open"));
    assert_eq!(user.asked(), [], "looking at a session changes nothing");
}

#[gpui_kit::test]
async fn the_mode_changes_once_mia_has_changed_it(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    user.click("Review pull request 214, #14  ·  Rowan, 6 min");
    assert_eq!(chosen(&mut user, "mode").unwrap(), "Chat");
    user.click("Chat");
    user.click("Terminal");
    let switch = SessionCommand::SwitchMode {
        session: id(14),
        mode: Mode::Terminal,
    };
    assert_eq!(user.asked(), [switch.into()]);
    assert_eq!(chosen(&mut user, "mode").unwrap(), "Chat");

    let mut later = english();
    let session = later.sessions.iter_mut().find(|it| it.id == id(14));
    session.unwrap().mode = Mode::Terminal;
    user.show(Ok(later));
    assert_eq!(chosen(&mut user, "mode").unwrap(), "Terminal");
}

#[gpui_kit::test]
async fn up_to_four_sessions_can_be_watched_at_once(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    user.click("Review pull request 214, #14  ·  Rowan, 6 min");
    user.click("Test four-byte emoji, #13  ·  Celia, 4 min");
    user.click("Watch up to four at once");
    let watched = |user: &mut User| {
        user.see(|window| window.within("stage").find_all_by_role(Role::Group).len())
    };
    assert_eq!(watched(&mut user), 2);
    user.press("ctrl-tab");
    assert_eq!(
        chosen(&mut user, "sessions").unwrap(),
        "Review pull request 214"
    );
    user.click("Watch up to four at once");
    assert_eq!(watched(&mut user), 0);
}

#[gpui_kit::test]
async fn the_side_panel_opens_for_a_decision_and_closes(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    user.click("Review pull request 214, #14  ·  Rowan, 6 min");
    assert!(!user.sees("Close the side panel"));
    user.click("Celia  ·  Fix the stream decoder");
    assert_eq!(chosen(&mut user, "panels").unwrap(), "Items");
    assert!(user.sees("Characters split between two chunks arrive whole, and a test shows it."));

    user.click("Changes");
    assert!(user.sees("Nothing to look through"));
    user.click("Close the side panel");
    assert!(!user.sees("Changes"));
    user.press("ctrl-shift-b");
    assert_eq!(chosen(&mut user, "panels").unwrap(), "Changes");
}

#[gpui_kit::test]
async fn in_a_narrow_side_panel_no_tab_lies_below_a_button(cx: &mut TestAppContext) {
    let session = english().sessions[0].id;
    for (language, side, buttons) in [
        (
            "English",
            "About the session",
            ["Enlarge", "Close the side panel"],
        ),
        ("Chinese", "关于这个会话", ["放大", "关闭侧栏"]),
    ] {
        let memory = json!({
            "language": language, "tabs": [session], "recent": [session],
            "panel": "Changes", "side_open": true, "side_width": 300.,
        });
        let mut user = User::who_remembers(memory, english(), cx).await;
        user.resize(1400., 900.);
        let side = user.find(side).bounds();
        assert_eq!(side.size.width, px(300.), "{language}");
        let first = user.find(buttons[0]).bounds().left();
        assert!(first < user.find(buttons[1]).bounds().left());
        let tabs = user.see(|window| window.within("panels").find_all_by_role(Role::Tab));
        assert_eq!(tabs.len(), 4);
        for tab in tabs {
            let name = tab.label().unwrap_or_default();
            let tab = tab.bounds();
            assert!(
                tab.right() <= first,
                "{name} in {language}: {tab:?}, {first:?}"
            );
        }
    }
}

#[gpui_kit::test]
async fn a_narrow_window_puts_the_side_panel_and_the_column_over_the_session(
    cx: &mut TestAppContext,
) {
    let mut user = User::of(english(), cx).await;
    user.click("Celia  ·  Fix the stream decoder");
    let stage = |user: &mut User| user.see(|window| window.find("stage")).bounds();
    user.resize(1000., 760.);
    assert!(
        !user.sees("Close the side panel"),
        "nothing covers the session unasked"
    );
    let before = stage(&mut user);
    user.click("Side panel");
    assert!(user.sees("Close the side panel"));
    assert_eq!(stage(&mut user), before);
    user.click("Close the side panel");

    user.press("ctrl-1");
    user.resize(800., 700.);
    assert!(!user.sees("Merge"));
    let before = stage(&mut user);
    user.click("Inbox, Two things need you");
    assert!(user.sees("Merge"));
    assert_eq!(stage(&mut user), before);
    user.press("escape");
    assert!(!user.sees("Merge"));
    user.click("Rowan, Working");
    user.click("Review pull request 214, #14, 6 min");
    assert_eq!(
        chosen(&mut user, "sessions").unwrap(),
        "Review pull request 214"
    );
    assert!(user.see(|window| window.try_find("column")).is_none());
}

#[gpui_kit::test]
async fn whatever_is_over_is_folded_until_it_is_asked_for(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    user.click("Celia, Needs you");
    let closed = "Speed up the start, #9, 1 h";
    assert!(!user.sees(closed));
    assert_eq!(user.find("Closed, 1").expanded(), Some(false));
    user.click("Closed, 1");
    assert_eq!(user.find("Closed, 1").expanded(), Some(true));
    user.press("down");
    assert_eq!(user.find(closed).focused(), Some(true));
    user.press("up space");
    assert!(!user.sees(closed));
}

#[gpui_kit::test]
async fn the_palette_finds_a_session_by_a_part_of_its_chinese_name(cx: &mut TestAppContext) {
    let memory = json!({ "language": "Chinese" });
    let workbench = sample::workbench(Language::Chinese);
    let mut user = User::who_remembers(memory, workbench, cx).await;
    user.press("ctrl-k");
    user.type_in("字节");
    user.press("enter");
    assert_eq!(tabs(&mut user, "sessions"), ["补四字节表情的测试"]);
    assert!(!user.sees("搜索，或让某个 bot 做点什么, 补四"));
}

#[gpui_kit::test]
async fn the_palette_goes_everywhere_and_does_what_the_window_can(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    user.press("ctrl-k");
    user.type_in("rowan");
    user.press("enter");
    assert_eq!(chosen(&mut user, "rail").unwrap(), "Rowan, Working");

    user.press("ctrl-k");
    user.type_in("214");
    user.press("enter");
    assert_eq!(tabs(&mut user, "sessions"), ["Review pull request 214"]);

    user.press("ctrl-k");
    user.type_in("close tab");
    user.press("enter");
    assert!(user.sees("No session open"));

    user.press("ctrl-k");
    user.type_in("stream-kit");
    user.press("enter");
    assert_eq!(chosen(&mut user, "rail").unwrap(), "Projects");

    user.press("ctrl-k");
    user.type_in("收件箱");
    user.press("enter");
    assert_eq!(
        chosen(&mut user, "rail").unwrap(),
        "Inbox, Two things need you"
    );

    // The third entry that fits.
    user.press("ctrl-k");
    user.type_in("theme");
    user.press("down down enter");
    let dark = user
        .cx
        .update(|cx| cx.palette().ink == Palette::of(ThemeMode::Dark).ink);
    assert!(dark);
    assert_eq!(user.asked(), []);
}

/// The place in the list of the entry that Enter would take, and the name of the topmost entry
/// in sight.
fn picked(user: &mut User) -> (Option<usize>, String) {
    user.see(|window| {
        let entries = window.find_all_by_role(Role::ListBoxOption);
        let picked = entries.iter().position(|it| it.selected() == Some(true));
        let top = entries.iter().find(|it| it.visible()).expect("an entry");
        (picked, top.label().unwrap_or_default().to_owned())
    })
}

#[gpui_kit::test]
async fn only_a_mouse_that_moves_picks_an_entry_of_the_palette(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    let place = point(px(700.), px(300.));
    user.point_at(place);
    user.press("ctrl-k");
    let (first, top) = picked(&mut user);
    assert_eq!(first, Some(0));

    user.turn_wheel(place, -200.);
    // Rows notice what is under the mouse only once the wheel has stood still in real time.
    std::thread::sleep(Duration::from_millis(120));
    user.act(|window, _| window.refresh());
    assert_ne!(picked(&mut user).1, top, "the wheel moves the list");

    user.press("escape");
    user.press("ctrl-k");
    user.point_at(place + point(px(1.), px(0.)));
    assert!(picked(&mut user).0 > Some(0));
}

#[gpui_kit::test]
async fn the_palette_passes_a_word_on_to_a_bot(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    user.press("ctrl-k");
    user.type_in("celia, look at the failing build");
    user.press("enter");
    let tell = BotCommand::Tell {
        space: sample::space(CELIA),
        text: "look at the failing build".into(),
    };
    assert_eq!(user.asked(), [tell.into()]);
}

#[gpui_kit::test]
async fn enter_means_what_is_typed_also_before_the_palette_shows_it(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    user.press("ctrl-k");
    // All of this comes before the window is drawn again.
    user.act(|window, cx| {
        for key in "celia, look at it".chars() {
            window.input(&key.to_string(), cx);
        }
        window.press("enter", cx);
    });
    let tell = BotCommand::Tell {
        space: sample::space(CELIA),
        text: "look at it".into(),
    };
    assert_eq!(user.asked(), [tell.into()]);
}

#[gpui_kit::test]
async fn enter_does_nothing_to_words_that_lead_nowhere(cx: &mut TestAppContext) {
    let mut user = User::of(Workbench::default(), cx).await;
    user.press("ctrl-k");
    user.type_in("zzz");
    assert!(user.names(Role::ListBoxOption).is_empty());
    user.press("enter");
    assert_eq!(user.asked(), []);
    // The words are still there, and the user can go on with them.
    assert!(user.names(Role::ListBoxOption).is_empty());
    user.press("backspace backspace backspace");
    assert!(!user.names(Role::ListBoxOption).is_empty());
}

#[gpui_kit::test]
async fn escape_empties_the_palette_and_then_leaves_it(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    user.click("Review pull request 214, #14  ·  Rowan, 6 min");
    user.press("ctrl-k");
    user.type_in("zzz");
    assert!(
        user.sees("Tell Celia: zzz"),
        "a bot may still know what is meant"
    );
    user.press("escape");
    assert!(user.sees("Inbox, Go to"));
    user.press("escape");
    assert!(!user.sees("Inbox, Go to"));
    user.press("ctrl-shift-w");
    assert!(user.sees("No session open"));
}

#[gpui_kit::test]
async fn projects_are_added_trusted_and_removed(cx: &mut TestAppContext) {
    let folder = std::env::temp_dir();
    let mut user = User::of(english(), cx).await;
    user.click("Projects");
    user.click("Path of the folder");
    user.type_in("/no/such/folder");
    user.press("enter");
    let problem = "There is no such folder. Give its full path, such as /home/you/project.";
    assert_eq!(user.find(problem).role(), Some(Role::Alert));

    user.press("ctrl-a");
    user.type_in(folder.to_str().unwrap());
    assert!(!user.sees(problem));
    user.click("Add project");
    assert_eq!(user.asked(), [ProjectCommand::Add(folder).into()]);

    user.click("Trust it");
    user.click("Remove stream-kit");
    user.click("Keep it");
    assert_eq!(user.asked().len(), 2);
    user.act(|window, cx| {
        let project = gpui_kit::ElementId::Uuid(uuid::Uuid::from_u128(2));
        window
            .within("projects")
            .within(project)
            .click("remove", cx);
    });
    // The keyboard begins at the answer that changes nothing.
    user.press("tab enter");
    let trust = ProjectCommand::Trust {
        project: id(2),
        trusted: true,
    };
    assert_eq!(
        user.asked()[1..],
        [trust.into(), ProjectCommand::Remove(id(2)).into()]
    );
}

#[gpui_kit::test]
async fn a_first_start_leads_to_a_project_and_then_to_a_bot(cx: &mut TestAppContext) {
    let mut user = User::of(Workbench::default(), cx).await;
    assert!(user.sees("Put your coding agents to work"));
    user.click("Add a project");
    assert_eq!(chosen(&mut user, "rail").unwrap(), "Projects");

    let projects = english().projects;
    user.show(Ok(Workbench {
        projects,
        ..Default::default()
    }));
    user.click("Inbox");
    user.click("Create a bot");
    assert_eq!(chosen(&mut user, "rail").unwrap(), "New bot");
}

#[gpui_kit::test]
async fn data_that_cannot_be_used_is_explained_until_it_can(cx: &mut TestAppContext) {
    let trouble = |cause| Trouble {
        cause,
        folder: "/data".into(),
    };
    let mut user = User::with(Err(trouble(DataError::InUse)), Backstage::default(), cx).await;
    assert_eq!(
        user.find("mia is already running").role(),
        Some(Role::Alert)
    );
    user.click("Try again");
    assert_eq!(user.asked(), [Command::Retry]);

    for (cause, what) in [
        (DataError::Newer, "This mia is too old for its data"),
        (DataError::Damaged("broken".into()), "mia's data is damaged"),
        (
            DataError::Unreachable("no space".into()),
            "mia cannot reach its data",
        ),
    ] {
        user.show(Err(trouble(cause)));
        assert!(user.sees(what));
    }
    user.show(Ok(english()));
    assert!(user.sees("Merge"));
    user.show(Err(trouble(DataError::Unreachable("gone".into()))));
    assert!(!user.sees("Merge"));
}

#[gpui_kit::test]
async fn keys_go_on_working_when_what_had_the_keyboard_is_gone(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    user.press("f6 tab");
    user.show(Ok(Workbench::default()));
    user.press("ctrl-k");
    assert!(user.sees("New bot, Go to"));
}

/// The part of the window that has the keyboard.
fn part(user: &mut User) -> Option<&'static str> {
    user.see(|window| {
        let focused = [Role::Tab, Role::Button, Role::MultilineTextInput]
            .into_iter()
            .flat_map(|role| window.find_all_by_role(role))
            .find(|it| it.focused() == Some(true))?;
        let around: Vec<_> = focused.path().iter().map(|id| id.to_string()).collect();
        let parts = ["rail", "column", "stage", "side"];
        parts
            .into_iter()
            .find(|part| around.iter().any(|id| id == part))
    })
}

#[gpui_kit::test]
async fn what_covers_the_session_has_the_keyboard_until_it_is_put_away(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    user.click("Celia  ·  Fix the stream decoder");
    user.resize(800., 700.);
    user.press("ctrl-2");
    for _ in 0..12 {
        assert_eq!(part(&mut user), Some("column"));
        user.press("tab");
    }
    user.press("escape");
    assert!(!user.sees("Merge"));

    user.press("ctrl-shift-b");
    for _ in 0..12 {
        assert_eq!(part(&mut user), Some("side"));
        user.press("tab");
    }
    user.press("escape");
    assert!(!user.sees("Close the side panel"));
    user.press("ctrl-shift-b");
    assert_eq!(part(&mut user), Some("side"));
    user.press("shift-f6");
    assert_eq!(part(&mut user), Some("stage"));
    assert!(!user.sees("Close the side panel"));
}

#[gpui_kit::test]
async fn f6_goes_from_part_to_part(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    user.click("Celia  ·  Fix the stream decoder");
    let mut walk = |key: &str| {
        user.press(key);
        part(&mut user)
    };
    // The keyboard has followed the click to the session. Its tabs are a stop of their own.
    let parts = ["side", "rail", "column", "stage", "stage"].map(Some);
    assert_eq!([(); 5].map(|_| walk("f6")), parts);
    let back = ["stage", "column", "rail"].map(Some);
    assert_eq!([(); 3].map(|_| walk("shift-f6")), back);
}

#[gpui_kit::test]
async fn the_column_is_as_wide_as_the_user_makes_it(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    let edge = "Width of the column";
    let width =
        |user: &mut User| f32::from(user.see(|window| window.find("column")).bounds().size.width);
    assert_eq!(width(&mut user), 256.);

    let from = user.find(edge).bounds().center();
    user.act(|window, cx| window.drag(from, from + gpui_kit::point(px(60.), px(0.)), cx));
    assert_eq!(width(&mut user), 316.);
    user.click(edge);
    user.press("left left");
    assert_eq!(width(&mut user), 284.);
    let from = user.find(edge).bounds().center();
    user.act(|window, cx| window.drag(from, from + gpui_kit::point(px(900.), px(0.)), cx));
    assert_eq!(user.find(edge).numeric_value(), Some(400.));
    user.act(|window, cx| window.double_click("column-edge", cx));
    assert_eq!(width(&mut user), 256.);
}

#[gpui_kit::test]
async fn the_window_opens_as_it_was_left(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    user.click("Review pull request 214, #14  ·  Rowan, 6 min");
    user.click("Celia, Needs you");
    user.resize(1240., 780.);
    user.cx.executor().advance_clock(Duration::from_secs(1));
    user.cx.run_until_parked();
    let sent = user.backstage.sent.borrow().clone();
    let Some(Command::Set { name, value }) = sent.last() else {
        panic!("{sent:?}");
    };
    assert_eq!(name, "window");

    let mut user = User::who_remembers(value.clone(), english(), cx).await;
    assert_eq!(tabs(&mut user, "sessions"), ["Review pull request 214"]);
    assert_eq!(chosen(&mut user, "rail").unwrap(), "Celia, Needs you");
    let viewport = user.see(|window| window.viewport_size());
    assert_eq!(viewport, size(px(1240.), px(780.)));
}

#[gpui_kit::test]
async fn the_bell_tells_what_has_finished_since_the_user_last_looked(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    user.click("Recently finished, with news");
    assert!(user.sees("Release 0.8, #10  ·  Iris, 1 d"));
    user.press("escape");
    assert!(user.sees("Recently finished"));
    assert!(!user.sees("Release 0.8, #10  ·  Iris, 1 d"));

    let mut later = english();
    let item = later.items.iter_mut().find(|item| item.id == id(13));
    item.unwrap().finish(0, sample::ago(0)).unwrap();
    assert!(matches!(
        later.item(id(13)).unwrap().state(),
        ItemState::Done
    ));
    user.show(Ok(later));
    assert!(user.sees("Recently finished, with news"));
}

#[gpui_kit::test]
async fn of_very_many_items_only_those_in_sight_are_drawn(cx: &mut TestAppContext) {
    let mut workbench = english();
    for n in 0..1000 {
        let mut item = sample::item(1000 + n, "Another item", CELIA);
        item.proceed(sample::ago(5)).unwrap();
        workbench.items.push(item);
    }
    let mut user = User::of(workbench, cx).await;
    let rows = user.see(|window| window.within("column").find_all_by_role(Role::Button).len());
    assert!((10..80).contains(&rows), "{rows} rows");
    assert!(user.names(Role::Button).len() < 100);
}

#[gpui_kit::test]
async fn what_there_is_to_know_about_mia_is_said_one_after_the_other(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    user.warn(Warning::Crashed("/data/last-crash.txt".into()));
    user.warn(Warning::SilentShell("/bin/zsh".into()));
    let crash = "mia came upon a mistake of its own when it last ran. \
                 The report about it contains nothing of your work.";
    assert!(user.sees(crash));
    assert!(user.sees("Open the report"));
    user.click("Close");
    assert!(!user.sees(crash));
    assert!(
        user.everything()
            .contains("/bin/zsh did not get through its profile")
    );
    user.click("Close");
    assert!(!user.sees("Close"));
}

#[gpui_kit::test]
async fn what_mia_does_not_do_is_said_with_the_reason(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    user.backstage.refuses.replace(Some(Refused::Gone));
    user.click("Merge");
    assert!(user.sees("That was not done: it no longer exists"));
    // The decision is still to be made.
    user.backstage.refuses.replace(None);
    user.click("Not yet");
    assert_eq!(user.asked().len(), 2);
    user.click("Close");
    assert!(!user.sees("That was not done: it no longer exists"));
}

#[gpui_kit::test]
async fn the_whole_window_is_made_larger_and_smaller_with_keys(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    let height = |user: &mut User| f32::from(user.find("Settings").bounds().size.height);
    let usual = height(&mut user);
    let mut grows = |keys: &str| {
        user.press(keys);
        (height(&mut user) / usual * 100.).round()
    };
    assert_eq!(grows("ctrl-="), 110.);
    assert_eq!(grows("ctrl-= ctrl-= ctrl-= ctrl-= ctrl-= ctrl-="), 200.);
    assert_eq!(grows("ctrl-0"), 100.);
    assert_eq!(grows("ctrl--"), 90.);

    // It stays so when the window is opened again.
    user.pause();
    let memory = user.kept("window").expect("something was kept");
    let mut user = User::who_remembers(memory, english(), user.cx).await;
    assert_eq!((height(&mut user) / usual * 100.).round(), 90.);
}
