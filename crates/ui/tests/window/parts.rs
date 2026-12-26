//! The parts of the window, and how they play together.

use std::time::Duration;

use gpui_kit::{
    Modifiers, Role, TestAppContext,
    component::ThemeMode,
    point, px, size,
    test::{TestQueryExt as _, TestWindowExt as _},
};
use jiff::{SignedDuration, Timestamp};
use mia_domain::{
    BotCommand, ChainCommand, Command, DataError, Dialog, ItemCommand, ItemState, MessageCommand,
    MessageId, MissionCommand, Mode, Obstacle, Outcome, PageId, ProjectCommand, ProposalCommand,
    Refused, SessionCommand, SessionState, Space, Trouble, Wish, Words, Workbench,
};
use mia_ui::*;
use serde_json::json;

use crate::{
    sample::{self, Backstage, CELIA, OTTO, id},
    user::User,
};

fn english() -> Workbench {
    sample::workbench(Language::EN)
}

/// The names of the open sessions.
fn open(user: &mut User) -> Vec<String> {
    let panes = |window: &mut gpui_kit::Window| {
        let groups = window.within("stage").find_all_by_role(Role::Group);
        let names = groups.iter().filter(|it| is_pane(it.path()));
        names
            .filter_map(|it| it.label().map(str::to_owned))
            .collect()
    };
    user.see(panes)
}

fn is_pane(path: &[gpui_kit::ElementId]) -> bool {
    path.last()
        .is_some_and(|id| id.to_string().starts_with("pane"))
}

/// The names of the buttons in the side column, from top to bottom.
fn column(user: &mut User) -> Vec<String> {
    user.see(|window| {
        let buttons = window.within("column").find_all_by_role(Role::Button);
        let names = buttons.iter().filter_map(|it| it.label());
        names.map(str::to_owned).collect()
    })
}

/// The place in the side column that is open.
fn place(user: &mut User) -> Option<String> {
    user.see(|window| {
        let places = window.within("places").find_all_by_role(Role::Button);
        let open = places.iter().find(|it| it.selected() == Some(true))?;
        open.label().map(str::to_owned)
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
    assert!(user.sees("Waits for you, Two things need you"));
    user.click("Merge");
    user.click("Merge");
    let answer = ItemCommand::Answer {
        item: id(12),
        words: "Merge".into(),
    };
    assert_eq!(user.asked(), [answer.into()]);

    let mut later = english();
    let item = later.items.iter_mut().find(|item| item.id == id(12));
    item.unwrap().proceed(sample::ago(0)).unwrap();
    user.show(Ok(later));
    assert!(!user.sees("All tests pass. Merge into main now?"));
    assert!(user.sees("Waits for you, One thing needs you"));
}

#[gpui_kit::test]
async fn an_agent_that_cannot_start_says_why(cx: &mut TestAppContext) {
    let mut workbench = english();
    let docs = (workbench.sessions.iter_mut()).find(|session| session.id == id(17));
    let obstacle = Obstacle::NotInstalled("pi".into());
    docs.unwrap().state = SessionState::CannotStart(obstacle);
    let mut user = User::of(workbench, cx).await;
    assert!(user.sees("Waits for you, Two things need you"));
    assert!(user.sees("The agent cannot start"));
    assert!(user.sees("pi is not installed"));
}

#[gpui_kit::test]
async fn an_agent_that_does_not_respond_leads_the_user_to_it(cx: &mut TestAppContext) {
    let mut workbench = english();
    let docs = (workbench.sessions.iter_mut()).find(|session| session.id == id(17));
    docs.unwrap().state = SessionState::Unresponsive;
    let mut user = User::of(workbench, cx).await;
    assert!(user.sees("Waits for you, Two things need you"));
    assert!(user.sees("The agent does not respond"));
    assert!(user.sees("It may be asking you something in its own interface"));
    user.click("Have a look");
    assert_eq!(open(&mut user), ["Update the API docs"]);
}

#[gpui_kit::test]
async fn what_cannot_go_on_by_itself_goes_on_as_the_user_says(cx: &mut TestAppContext) {
    let mut user = User::of(sample::stuck(Language::EN), cx).await;
    user.resize(1240., 1600.);
    assert!(user.sees("Waits for you, Five things need you"));
    assert!(user.sees("This has gone on for long without you. Go on?"));
    assert!(user.sees("Did Rowan get this message?"));
    assert!(user.sees("Mia ended while 2 workers were at work"));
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
async fn a_mission_that_has_stopped_goes_on_or_ends_as_the_user_says(cx: &mut TestAppContext) {
    let mut workbench = sample::halted(Language::EN);
    workbench.missions.truncate(1);
    let mut user = User::of(workbench, cx).await;
    user.resize(1240., 1600.);
    assert!(user.sees("The mission “Sort out the error types” has stopped. Go on?"));
    assert!(user.sees("Its agents have worked as many turns as you allow a mission."));
    user.click("Go on");
    user.click("End the mission");
    let commands = [
        MissionCommand::Continue(id(15)).into(),
        MissionCommand::Cancel(id(15)).into(),
    ];
    assert_eq!(user.asked(), commands);
}

#[gpui_kit::test]
async fn the_user_hears_what_to_do_when_the_work_in_a_mission_cannot_be_joined(
    cx: &mut TestAppContext,
) {
    let mut workbench = sample::halted(Language::EN);
    let mission = workbench.missions.pop().unwrap();
    let again = MissionCommand::Continue(mission.id);
    workbench.missions = vec![mission];
    let mut user = User::of(workbench, cx).await;
    user.resize(1240., 1600.);
    assert!(user.sees(
        "The reason: git does not know your name and email address, so set user.name and \
         user.email with git config. Mia tries again every minute."
    ));
    user.click("Try again");
    assert_eq!(user.asked(), [again.into()]);
}

#[gpui_kit::test]
async fn a_mission_begins_or_not_as_the_user_says(cx: &mut TestAppContext) {
    let workbench = sample::proposed(Language::EN);
    let terms = workbench.proposals[0].terms.clone();
    let mut user = User::of(workbench, cx).await;
    user.resize(1240., 1600.);
    assert!(user.sees("Begin a mission for “Sort out the error types”?"));
    assert!(user.sees(
        "Before it can begin: git does not know your name and email address, so set user.name and \
         user.email with git config."
    ));
    user.click("Begin");
    user.click("Not like this");
    let proposal = id(15);
    let [begun, dismissed] = &user.asked()[..] else {
        panic!("{:?}", user.asked());
    };
    let Command::Proposal(ProposalCommand::Begin {
        title, terms: with, ..
    }) = begun
    else {
        panic!("{begun:?}");
    };
    assert_eq!(
        (title.as_str(), &**with),
        ("Sort out the error types", &terms)
    );
    let words = Words::default();
    assert_eq!(
        *dismissed,
        ProposalCommand::Dismiss { proposal, words }.into()
    );
}

#[gpui_kit::test]
async fn the_user_allows_what_agents_may_do_in_the_browser(cx: &mut TestAppContext) {
    let mut workbench = sample::browsing(Language::EN);
    let mut user = User::of(workbench.clone(), cx).await;
    assert!(user.sees("Waits for you, Five things need you"));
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

    let mut only_photo = sample::browsing(Language::EN);
    let mut sessions = only_photo.sessions.iter_mut();
    let asker = sessions.find(|it| it.id == session).unwrap();
    asker.page_requests.decide(&permits[0], false);
    user.show(Ok(only_photo));
    assert!(user.sees("Upload cart.png to forms.example.com?"));
    user.click("Allow");
    assert_eq!(user.asked().last(), Some(&command(1, true)));
}

#[gpui_kit::test]
async fn the_side_column_names_every_place_in_both_languages(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    assert_eq!(
        column(&mut user),
        [
            "Fold the side column away",
            "Back to the sessions",
            "Search, or tell a bot",
            "Waits for you, Two things need you",
            "Overview",
            "Messages",
            "Automations",
            "New bot",
            "Celia (Engineer), Needs you",
            "Rowan (Reviewer), Working",
            "Iris (Release manager), Idle",
            "Docs, Needs you",
            "Otto (Engineer), Paused",
            "New session",
            "shop-web",
            "Try out the new parser, Finished its turn, 3 h",
            "stream-kit",
            "Let everybody pause",
            "Recently finished, with news",
            "Settings",
        ]
    );
    assert_eq!(
        place(&mut user).unwrap(),
        "Waits for you, Two things need you",
        "mia opens with what waits"
    );

    user.press("ctrl-,");
    user.click("简体中文");
    user.click("退出设置");
    let names = column(&mut user);
    assert_eq!(
        names[3..8],
        ["等你，2 件事等你决定", "总览", "消息", "自动化", "新建 bot"]
    );
    assert_eq!(names[8], "Celia（Engineer）, 等你");
}

#[gpui_kit::test]
async fn picking_a_bot_shows_its_sessions_and_leads_to_its_home(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    user.click("Celia (Engineer), Needs you");
    assert_eq!(open(&mut user), ["Celia (Engineer)"]);
    assert_eq!(place(&mut user), None);
    let sessions = |user: &mut User| {
        let names = column(user);
        let from = names
            .iter()
            .position(|it| it == "Celia (Engineer), Needs you")
            .unwrap();
        let to = names
            .iter()
            .position(|it| it == "Rowan (Reviewer), Working")
            .unwrap();
        names[from + 1..to].to_vec()
    };
    assert_eq!(
        sessions(&mut user),
        [
            "No project, Finished its turn, 30 min",
            "Fix the stream decoder, Finished its turn, 12 min",
            "Test four-byte emoji, Working, 4 min",
            "Name the errors of the reader, Working, 9 min",
            "Name the errors of the writer, The agent gives no signal, 2 min",
            "Add to a project",
        ]
    );
    user.click("Test four-byte emoji, Working, 4 min");
    assert_eq!(open(&mut user), ["Test four-byte emoji"]);
    user.click("Rowan (Reviewer), Working");
    assert_eq!(open(&mut user), ["Rowan (Reviewer)"]);
    assert_eq!(sessions(&mut user), [""; 0]);
    user.click_holding(Modifiers::control(), "Celia (Engineer), Needs you");
    assert_eq!(open(&mut user), ["Rowan (Reviewer)", "Celia (Engineer)"]);
}

#[gpui_kit::test]
async fn a_bot_is_shown_with_each_project_it_works_in(cx: &mut TestAppContext) {
    let mut workbench = english();
    workbench.items.clear();
    sample::joins(&mut workbench, CELIA, 1, SessionState::Working);
    sample::joins(
        &mut workbench,
        CELIA,
        2,
        SessionState::Asking(Dialog::Approval),
    );
    let mut user = User::of(workbench.clone(), cx).await;
    assert!(user.sees("Celia (Engineer)  ·  stream-kit"));

    // The user is needed there, whatever else goes on.
    user.click("Celia (Engineer), Needs you");
    assert_eq!(place(&mut user), None);
    let names = column(&mut user);
    let shown = |name: &str| names.iter().position(|it| it.starts_with(name));
    let (shop, kit) = (shown("shop-web, Working"), shown("stream-kit, "));
    let own = shown("No project, ");
    assert!(shop.is_some() && shop < kit && kit < own, "{names:?}");
    assert!(shown("Add to a project").is_none(), "there is no other");
    let open = |user: &mut User| {
        user.see(|window| {
            let rows = window.within("column").find_all_by_role(Role::Button);
            let row = rows.iter().find(|it| it.selected() == Some(true))?;
            row.label().map(str::to_owned)
        })
    };
    assert!(open(&mut user).unwrap().starts_with("stream-kit, "));

    user.click("shop-web, Working, 3 min");
    assert!(open(&mut user).unwrap().starts_with("shop-web, "));
    user.click_in("side", "New item");
    assert!(user.sees("New item for Celia in shop-web"));
    user.press("escape");
    user.click_in("side", "Pause in shop-web");
    let space = Space::in_project(id(CELIA), id(1));
    let paused = true;
    assert_eq!(user.asked(), [BotCommand::PauseIn { space, paused }.into()]);

    let mut bots = workbench.bots.iter_mut();
    let celia = bots.find(|it| it.id == space.bot).unwrap();
    celia.paused_in.insert(space.project);
    user.show(Ok(workbench));
    assert!(user.sees("shop-web, Paused, 3 min"));
    user.click_in("side", "Go on in shop-web");
}

#[gpui_kit::test]
async fn one_button_lets_every_bot_pause_and_go_on(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    user.click("Let everybody pause");
    let pause = |bot: &mia_domain::Bot, paused| {
        BotCommand::Pause {
            bot: bot.id,
            paused,
        }
        .into()
    };
    let all = |paused| -> Vec<Command> {
        let bots = english().bots;
        bots.iter().map(|bot| pause(bot, paused)).collect()
    };
    assert_eq!(user.asked(), all(true));

    let mut paused = english();
    paused.bots.iter_mut().for_each(|bot| bot.paused = true);
    user.show(Ok(paused));
    user.click("Let everybody go on");
    assert_eq!(user.asked()[5..], all(false));
}

#[gpui_kit::test]
async fn the_panel_of_a_bot_says_what_waits_and_lets_the_bot_pause(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    user.click("Celia (Engineer), Needs you");
    assert_eq!(chosen(&mut user, "panels").unwrap(), "Items");
    assert!(user.sees("Merge"));
    user.click_in("side", "Pause");
    let pause = BotCommand::Pause {
        bot: id(CELIA),
        paused: true,
    };

    user.click("Otto (Engineer), Paused");
    assert!(!user.sees("Merge"), "that is for another bot");
    user.click_in("side", "Let it go on");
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
    assert!(user.sees("Waits for you"));
    assert!(user.sees("Parser, Can go on in 39 min, 5 min"));

    user.show(Ok(limited(SignedDuration::from_millis(50))));
    std::thread::sleep(Duration::from_millis(60));
    user.cx.executor().advance_clock(Duration::from_secs(20));
    assert!(user.sees("Waits for you, One thing needs you"));
}

#[gpui_kit::test]
async fn the_service_clock_governs_limits_and_elapsed_time_across_the_window(
    cx: &mut TestAppContext,
) {
    let mut workbench = english();
    workbench.items.clear();
    let failed = Outcome::Failed {
        reason: "Usage limit reached".into(),
        retry_at: Some(Timestamp::now() + SignedDuration::from_mins(30)),
    };
    let state = SessionState::Idle(Some(failed));
    workbench.sessions = vec![sample::session(
        1,
        mia_domain::Role::Direct,
        "Parser",
        state,
        5,
    )];

    let backstage = Backstage::default();
    backstage.clock_offset.set(SignedDuration::from_hours(1));
    let mut user = User::with(Ok(std::sync::Arc::new(workbench)), backstage, cx).await;

    assert!(user.sees("Waits for you, One thing needs you"));
    assert!(user.sees("Parser, Failed: Usage limit reached, 1 h"));
    assert!(user.sees("Have a look"));

    user.click("Overview");
    assert!(user.sees("Have a look"));

    user.press("ctrl-k");
    user.press("enter");
    assert_eq!(open(&mut user), ["Parser"]);

    assert!(user.sees("Go on"));
    assert!(!user.sees("30 min"));
    user.click("Message");
    user.type_in("Continue");
    let limit_hint = Language::EN.waits_for_the_end_of_the_limit();
    assert!(!user.sees(limit_hint));
}

#[gpui_kit::test]
async fn the_mode_changes_once_mia_has_changed_it(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    user.open("214");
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
async fn the_side_panel_opens_for_a_decision_and_closes(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    let has_panel = |user: &mut User| user.see(|window| window.try_find("side")).is_some();
    user.open("214");
    assert!(!has_panel(&mut user));
    user.open("stream decoder");
    assert_eq!(chosen(&mut user, "panels").unwrap(), "Items");
    assert!(user.sees("Characters split between two chunks arrive whole, and a test shows it."));

    user.click("Changes");
    assert!(user.sees("Nothing to look through"));
    user.click("Side panel");
    assert!(!has_panel(&mut user));
    user.press("ctrl-shift-b");
    assert_eq!(chosen(&mut user, "panels").unwrap(), "Changes");
}

#[gpui_kit::test]
async fn in_a_narrow_side_panel_no_tab_lies_below_a_button(cx: &mut TestAppContext) {
    for (language, side) in [("English", "About the session"), ("Chinese", "关于此会话")] {
        let memory = json!({
            "language": language, "panes": sample::panes(&[&[13]]),
            "panel": "Changes", "side_open": true, "side_width": 300.,
        });
        let mut user = User::who_remembers(memory, english(), cx).await;
        user.resize(1400., 900.);
        let side = user.find(side).bounds();
        assert_eq!(side.size.width, px(300.), "{language}");
        // Those of the window, unless the desktop draws them elsewhere.
        let buttons = user.see(|window| window.try_find("minimize"));
        let first = buttons.map_or(side.right(), |it| it.bounds().left());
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
    user.open("stream decoder");
    let stage = |user: &mut User| user.see(|window| window.find("stage")).bounds();
    let has_column = |user: &mut User| user.see(|window| window.try_find("column")).is_some();
    user.resize(1000., 760.);
    assert!(has_column(&mut user));
    assert!(
        !user.sees("Close the side panel"),
        "nothing covers the session unasked"
    );
    let before = stage(&mut user);
    user.click("Side panel");
    assert!(user.sees("Close the side panel"));
    assert_eq!(stage(&mut user), before);
    user.click("Close the side panel");

    user.resize(800., 700.);
    assert!(!has_column(&mut user));
    let before = stage(&mut user);
    user.click("Side column");
    assert!(has_column(&mut user));
    assert_eq!(stage(&mut user), before);
    user.press("escape");
    assert!(!has_column(&mut user));
    user.click("Side column");
    user.click("Rowan (Reviewer), Working");
    assert_eq!(open(&mut user), ["Rowan (Reviewer)"]);
    assert!(!has_column(&mut user), "it goes once something is picked");
}

#[gpui_kit::test]
async fn the_side_column_folds_away_and_comes_back(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    let has_column = |user: &mut User| user.see(|window| window.try_find("column")).is_some();
    user.click("Fold the side column away");
    assert!(!has_column(&mut user));
    user.click("Side column");
    assert!(has_column(&mut user));
    user.press("ctrl-b");
    assert!(!has_column(&mut user));
    user.open("214");
    user.click("Side column");
    assert!(has_column(&mut user), "a pane has the way back, too");
}

#[gpui_kit::test]
async fn the_parts_of_the_settings_stand_in_the_side_column_while_it_is_there(
    cx: &mut TestAppContext,
) {
    let mut user = User::of(english(), cx).await;
    user.press("ctrl-,");
    assert_eq!(column(&mut user), ["Leave the settings"]);
    user.click("Agents");
    assert_eq!(chosen(&mut user, "column").as_deref(), Some("Agents"));

    user.press("ctrl-b");
    assert_eq!(chosen(&mut user, "settings").as_deref(), Some("Agents"));
    user.click("Browser");
    user.press("ctrl-b");
    assert_eq!(chosen(&mut user, "column").as_deref(), Some("Browser"));
    user.click("Leave the settings");
    assert_eq!(column(&mut user)[0], "Fold the side column away");
}

#[gpui_kit::test]
async fn the_name_of_mia_leads_back_to_the_panes(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    user.click("Overview");
    assert!(user.see(|window| window.try_find("stage")).is_none());
    user.click("Back to the sessions");
    assert_eq!(place(&mut user), None);
    assert!(user.see(|window| window.try_find("stage")).is_some());
}

#[gpui_kit::test]
async fn whatever_is_over_is_folded_until_it_is_asked_for(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    user.click("Celia (Engineer), Needs you");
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
    let workbench = sample::workbench(Language::ZH_HANS);
    let mut user = User::who_remembers(memory, workbench, cx).await;
    user.press("ctrl-k");
    user.type_in("字节");
    user.press("enter");
    assert_eq!(open(&mut user), ["补四字节表情的测试"]);
    assert!(!user.sees("搜索，或向 bot 分派工作, 补四"));
    user.open("总览");
    assert_eq!(place(&mut user).unwrap(), "总览");
    user.open("inbox");
    assert_eq!(place(&mut user).unwrap(), "等你，2 件事等你决定");
}

#[gpui_kit::test]
async fn the_palette_goes_everywhere_and_does_what_the_window_can(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    user.open("rowan");
    assert_eq!(open(&mut user), ["Rowan (Reviewer)"]);

    user.open("214");
    assert_eq!(open(&mut user), ["Review pull request 214"]);

    user.press("ctrl-k");
    user.type_in("divide");
    user.press("enter");
    assert_eq!(open(&mut user).len(), 2);
    user.press("ctrl-k");
    user.type_in("close pane");
    user.press("enter");
    assert_eq!(open(&mut user).len(), 1);

    user.press("ctrl-k");
    user.type_in("stream-kit");
    user.press("enter");
    assert!(user.sees("The folders your bots may work in"));

    user.open("everybody");
    assert_eq!(place(&mut user).unwrap(), "Overview");

    // One that is not the first that fits.
    user.press("ctrl-k");
    user.type_in("theme");
    let entries = user.names(Role::ListBoxOption);
    let dark = entries.iter().position(|it| it == "Dark theme, Commands");
    user.press(&["down"].repeat(dark.unwrap()).join(" "));
    user.press("enter");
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
    let keys = "↑↓ choose  ·  Enter open  ·  Escape close";
    assert!(user.sees(keys));
    let footer = user.find(keys).bounds();
    let (first, top) = picked(&mut user);
    let top_bounds = user.find(&top).bounds();
    assert!(
        top_bounds.bottom() < footer.top(),
        "palette footer stands below the list: top={top_bounds:?}, footer={footer:?}"
    );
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
        words: "look at the failing build".into(),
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
        words: "look at it".into(),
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
    user.open("214");
    user.press("ctrl-k");
    user.type_in("zzz");
    assert!(
        user.sees("Tell Celia: zzz, Commands"),
        "a bot may still know what is meant"
    );
    user.press("escape");
    assert!(user.sees("Waits for you, Go to"));
    user.press("escape");
    assert!(!user.sees("Waits for you, Go to"));
    user.press("ctrl-shift-w");
    assert!(user.sees("No session open"));
}

#[gpui_kit::test]
async fn projects_are_added_trusted_and_removed(cx: &mut TestAppContext) {
    let folder = std::env::temp_dir();
    let mut user = User::of(english(), cx).await;
    user.click("shop-web");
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
async fn what_bots_have_in_a_project_is_said_before_it_is_removed(cx: &mut TestAppContext) {
    let mut workbench = english();
    let space = Space::in_project(id(CELIA), id(1));
    let done = SessionState::Idle(None);
    let home = sample::session(300, mia_domain::Role::Home(space), "", done, 5);
    workbench.sessions.push(home);
    workbench.items[3].owner = space;
    let mut user = User::of(workbench, cx).await;
    user.click("shop-web");
    user.click("Remove shop-web");
    let goes = "What the bots have there goes with it: 1 session with everything said there, 1 open \
        item. The folder and everything in it stay as they are, and so do the notes of the bots.";
    let heard = user.hears_about("Remove shop-web from Mia?");
    assert_eq!(heard.as_deref(), Some(goes));
    user.click("Keep it");
    user.click("Remove stream-kit");
    let goes = "The folder and everything in it stay as they are.";
    let heard = user.hears_about("Remove stream-kit from Mia?");
    assert_eq!(heard.as_deref(), Some(goes));
}

#[gpui_kit::test]
async fn what_a_deleted_worker_has_left_goes_only_once_the_user_knows_what_is_lost(
    cx: &mut TestAppContext,
) {
    let leftovers = sample::leftovers();
    let mut workbench = english();
    workbench.projects[0].leftovers = leftovers.clone();
    let mut user = User::of(workbench, cx).await;
    user.click("shop-web");
    assert!(
        user.sees(
            "Left by a deleted worker. Changes to cart.ts and cart.test.ts are in no commit."
        )
    );
    let delete = |user: &mut User| {
        user.act(|window, cx| {
            let project = gpui_kit::ElementId::Uuid(uuid::Uuid::from_u128(1));
            window
                .within("projects")
                .within(project)
                .within("mia/try-a-faster-search-07c2b9")
                .click("delete", cx);
        });
        assert!(user.sees("Delete mia/try-a-faster-search-07c2b9 with its folder?"));
    };
    delete(&mut user);
    user.click("Keep it");
    assert_eq!(user.asked(), []);
    delete(&mut user);
    user.press("tab enter");
    let clear = ProjectCommand::Clear {
        project: id(1),
        leftover: leftovers[1].clone(),
    };
    assert_eq!(user.asked(), [clear.into()]);
}

#[gpui_kit::test]
async fn a_first_start_leads_to_a_project_and_then_to_a_bot(cx: &mut TestAppContext) {
    let mut user = User::of(Workbench::default(), cx).await;
    assert!(user.sees("What is there to do today?"));
    user.click("Add a project");
    assert!(user.sees("The folders your bots may work in"));

    let projects = english().projects;
    user.show(Ok(Workbench {
        projects,
        ..Default::default()
    }));
    user.click_in("column", "Create a bot");
    assert!(user.sees("A teammate that stays, with a job, a memory and a way of working"));
}

#[gpui_kit::test]
async fn data_that_cannot_be_used_is_explained_until_it_can(cx: &mut TestAppContext) {
    let trouble = |cause| Trouble {
        cause,
        folder: "/data".into(),
    };
    let mut user = User::with(Err(trouble(DataError::InUse)), Backstage::default(), cx).await;
    assert_eq!(
        user.find("Mia is already running").role(),
        Some(Role::Alert)
    );
    user.click("Try again");
    assert_eq!(user.asked(), [Command::Retry]);

    for (cause, what) in [
        (DataError::Newer, "This Mia is too old for its data"),
        (DataError::Damaged("broken".into()), "Mia's data is damaged"),
        (
            DataError::Unreachable("no space".into()),
            "Mia cannot reach its data",
        ),
    ] {
        user.show(Err(trouble(cause)));
        assert!(user.sees(what));
    }
    user.show(Ok(english()));
    assert!(user.sees("Merge"));
    user.show(Err(trouble(DataError::Unreachable("gone".into()))));
    assert!(!user.sees("Merge"));
    user.click("Quit");
    assert!(user.backstage.has_quit.get());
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
        let parts = ["column", "stage", "side"];
        parts
            .into_iter()
            .find(|part| around.iter().any(|id| id == part))
    })
}

#[gpui_kit::test]
async fn what_covers_the_session_has_the_keyboard_until_it_is_put_away(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    user.open("stream decoder");
    user.resize(800., 700.);
    user.press("ctrl-b");
    for _ in 0..12 {
        assert_eq!(part(&mut user), Some("column"));
        user.press("tab");
    }
    user.press("escape");
    assert!(!user.sees("Celia (Engineer), Needs you"));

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
    user.open("stream decoder");
    let mut walk = |key: &str| {
        user.press(key);
        part(&mut user)
    };
    // The keyboard is in the session that was opened.
    let parts = ["side", "column", "stage"].map(Some);
    assert_eq!([(); 3].map(|_| walk("f6")), parts);
    let back = ["column", "side", "stage"].map(Some);
    assert_eq!([(); 3].map(|_| walk("shift-f6")), back);
}

#[gpui_kit::test]
async fn the_column_is_as_wide_as_the_user_makes_it(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    let edge = "Width of the side column";
    let width =
        |user: &mut User| f32::from(user.see(|window| window.find("column")).bounds().size.width);
    assert_eq!(width(&mut user), 232.);

    let from = user.find(edge).bounds().center();
    user.act(|window, cx| window.drag(from, from + gpui_kit::point(px(60.), px(0.)), cx));
    assert_eq!(width(&mut user), 292.);
    user.click(edge);
    user.press("left left");
    assert_eq!(width(&mut user), 260.);
    let from = user.find(edge).bounds().center();
    user.act(|window, cx| window.drag(from, from + gpui_kit::point(px(900.), px(0.)), cx));
    assert_eq!(user.find(edge).numeric_value(), Some(400.));
    user.act(|window, cx| window.double_click("column-edge", cx));
    assert_eq!(width(&mut user), 232.);
}

#[gpui_kit::test]
async fn the_window_opens_as_it_was_left(cx: &mut TestAppContext) {
    let mut quiet = english();
    quiet.items.clear();
    quiet.sessions.retain(|session| session.id == id(14));
    let mut user = User::of(quiet.clone(), cx).await;
    user.open("214");
    user.press("ctrl-\\");
    user.press("ctrl-b");
    user.resize(1240., 780.);
    user.cx.executor().advance_clock(Duration::from_secs(1));
    user.cx.run_until_parked();
    let sent = user.backstage.sent.borrow().clone();
    let Some(Command::Set { name, value }) = sent.last() else {
        panic!("{sent:?}");
    };
    assert_eq!(name, "window");

    let mut user = User::who_remembers(value.clone(), quiet, cx).await;
    assert_eq!(open(&mut user), ["Review pull request 214", "New pane"]);
    assert!(user.see(|window| window.try_find("column")).is_none());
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
    user.click("Celia (Engineer), Needs you");
    let rows = user.see(|window| window.within("side").find_all_by_role(Role::Button).len());
    assert!((10..80).contains(&rows), "{rows} rows");
    assert!(user.names(Role::Button).len() < 140);
}

#[gpui_kit::test]
async fn what_there_is_to_know_about_mia_is_said_one_after_the_other(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    user.warn(Warning::Crashed("/data/last-crash.txt".into()));
    user.warn(Warning::SilentShell("/bin/zsh".into()));
    let crash = "Mia came upon a mistake of its own when it last ran. \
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
    let height = |user: &mut User| f32::from(user.find("Waits for you").bounds().size.height);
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
    user.open("Waits for you");
    assert_eq!((height(&mut user) / usual * 100.).round(), 90.);
}

#[gpui_kit::test]
async fn the_column_and_the_panel_follow_changes_while_kept_between_words(cx: &mut TestAppContext) {
    let mut workbench = english();
    let language = cx.update(|cx| {
        mia_ui::init(cx);
        cx.language()
    });
    let (review, lines) = sample::changes::review(language);
    let worker = (workbench.sessions.iter_mut())
        .find(|it| it.id == id(12))
        .unwrap();
    worker.state = SessionState::Working;
    worker.since = sample::ago(3);
    sample::changes::leave(worker, review.changes.extent());
    let memory = json!({
        "panes": sample::panes(&[&[12]]),
        "panel": "Items",
        "side_open": true,
    });
    workbench.settings.insert("window".into(), memory);
    let backstage = Backstage::default();
    let compared = lines.clone();
    backstage.compares(move |file| Ok(compared[&file.path].clone()));
    let mut user = User::with(Ok(std::sync::Arc::new(workbench.clone())), backstage, cx).await;
    user.resize(1400., 900.);

    // While words arrive, neither the column nor the side panel is built anew.
    let live = |text: &str| mia_domain::Live {
        writing: Some(mia_domain::Passage::Text(text.into())),
        ..Default::default()
    };
    user.cx
        .update(|cx| user.backstage.tell(id(12), Vec::new(), live("One"), cx));
    user.cx.run_until_parked();
    user.drawn();
    for word in ["One two", "One two three", "One two three four"] {
        user.cx
            .update(|cx| user.backstage.tell(id(12), Vec::new(), live(word), cx));
        user.cx.run_until_parked();
    }
    let streamed = user.drawn();
    assert!(streamed.views_reused >= 18, "{streamed:?}");

    // Hovering over controls in the cached column and panel redraws them without User::see.
    let (search_center, tabs_center) = user.as_drawn(|window| {
        let search = window.within("column").find("search").bounds().center();
        let tab = window
            .within("side")
            .find_all_by_role(Role::Tab)
            .into_iter()
            .next()
            .expect("panel tab")
            .bounds()
            .center();
        (search, tab)
    });
    user.drawn();
    user.point_at(search_center);
    user.cx.run_until_parked();
    assert!(user.drawn().views_built > 0, "hovering in column redraws");
    user.point_at(tabs_center);
    user.cx.run_until_parked();
    assert!(user.drawn().views_built > 0, "hovering in panel redraws");

    // Scrolling in the cached column and panel moves their rows without User::see.
    user.resize(1400., 500.);
    let (column_center, column_before, side_center, side_before) = user.as_drawn(|window| {
        let lists = window.find("column").bounds().center();
        let bot_top = window.within("of-projects").find_all_by_role(Role::Button)[0]
            .bounds()
            .top();
        let item = window.within("side").find("item").bounds().center();
        let side_top = window.within("side").find("history").bounds().top();
        (lists, bot_top, item, side_top)
    });
    user.turn_wheel(column_center, -120.);
    let column_after = user.as_drawn(|window| {
        window.within("of-projects").find_all_by_role(Role::Button)[0]
            .bounds()
            .top()
    });
    assert!(
        column_after < column_before,
        "{column_after:?} vs {column_before:?}"
    );

    user.turn_wheel(side_center, -120.);
    let side_after = user.as_drawn(|window| window.within("side").find("history").bounds().top());
    assert!(
        side_after < side_before,
        "{side_after:?} vs {side_before:?}"
    );
    user.resize(1400., 1600.);

    // Theme switching redraws the cached column and panel immediately.
    user.drawn();
    user.cx
        .update(|cx| choose_appearance(Some(ThemeMode::Dark), cx));
    user.cx.run_until_parked();
    assert!(
        user.drawn().views_built >= 3,
        "theme change redraws cached views"
    );
    assert!(user.cx.read(|cx| cx.palette().is_dark));

    // Live language switching updates labels in both cached subtrees without User::see.
    let current = user.cx.read(|cx| cx.language());
    let other = Language::all()
        .find(|&it| it != current)
        .expect("another language");
    let (column_before, side_before) = user.as_drawn(|window| {
        (
            window.find("column").label().map(str::to_owned),
            window.find("side").label().map(str::to_owned),
        )
    });
    user.cx.update(|cx| choose_language(Some(other), cx));
    let (column_after, side_after) = user.as_drawn(|window| {
        (
            window.find("column").label().map(str::to_owned),
            window.find("side").label().map(str::to_owned),
        )
    });
    assert_ne!(column_after, column_before);
    assert_ne!(side_after, side_before);
    user.cx.update(|cx| choose_language(Some(current), cx));

    // Advancing the clock refreshes elapsed times in the cached column on the periodic timer.
    let has_label_containing =
        |window: &mut gpui_kit::Window, scope: &'static str, needle: &str| {
            window
                .within(scope)
                .elements()
                .into_iter()
                .any(|it| it.label().is_some_and(|label| label.contains(needle)))
        };
    assert!(user.as_drawn(|w| has_label_containing(w, "column", "3 min")));
    user.backstage
        .clock_offset
        .set(SignedDuration::from_mins(5));
    user.cx.executor().advance_clock(Duration::from_secs(21));
    assert!(user.as_drawn(|w| has_label_containing(w, "column", "8 min")));

    // Status, item, live inquiry, and review changes refresh column and panel without User::see.
    let all_items = user.as_drawn(|window| window.within("side").find("all").bounds().center());
    user.click_at(gpui_kit::MouseButton::Left, all_items);
    let mut later = workbench.clone();
    later
        .items
        .push(sample::item(999, "Cache the side parts", CELIA));
    let asking = (later.sessions.iter_mut())
        .find(|it| it.id == id(12))
        .unwrap();
    asking.state = SessionState::Asking(Dialog::Approval);
    user.show(Ok(later));
    assert!(user.as_drawn(|w| has_label_containing(w, "column", "Three things need you")));
    let unfold_planned = user.as_drawn(|window| {
        window
            .within("side")
            .find_all_by_role(Role::Button)
            .into_iter()
            .find(|it| it.label().is_some_and(|l| l.starts_with("Planned")))
            .expect("planned group")
            .bounds()
            .center()
    });
    user.click_at(gpui_kit::MouseButton::Left, unfold_planned);
    assert!(user.as_drawn(|w| has_label_containing(w, "side", "Cache the side parts")));

    let inquiry = sample::publish(current)
        .live
        .inquiries
        .into_iter()
        .next()
        .unwrap();
    let asking_live = mia_domain::Live {
        inquiries: vec![inquiry],
        ..Default::default()
    };
    user.cx
        .update(|cx| user.backstage.tell(id(12), Vec::new(), asking_live, cx));
    assert!(user.as_drawn(|w| has_label_containing(w, "side", "npm publish")));

    let changes_tab = user.as_drawn(|window| {
        window
            .within("side")
            .find_all_by_role(Role::Tab)
            .into_iter()
            .find(|it| it.label() == Some("Changes"))
            .expect("Changes tab")
            .bounds()
            .center()
    });
    user.click_at(gpui_kit::MouseButton::Left, changes_tab);
    let expected_file = review.changes.files[0]
        .path
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let sent_review = review.clone();
    let backstage = user.backstage.clone();
    user.cx
        .update(|cx| backstage.changes(id(12), Ok(sent_review), cx));
    assert!(
        user.as_drawn(|w| has_label_containing(w, "side", &expected_file)),
        "expected {expected_file} in side panel without User::see"
    );

    // Remote queued-command counts refresh the badge in the kept column via note_waiting.
    user.backstage
        .remote_line
        .replace(Some(mia_domain::RemoteLine {
            device_id: id(1),
            service_name: "studio.example".into(),
            address: "studio.example:7443".into(),
        }));
    user.backstage.waiting.set(2);
    user.window
        .update(user.cx, |window, cx| window.note_waiting(cx));
    assert!(user.as_drawn(|w| has_label_containing(w, "column", "studio.example · 2")));
    user.backstage.waiting.set(0);
    user.window
        .update(user.cx, |window, cx| window.note_waiting(cx));
    assert!(!user.as_drawn(|w| has_label_containing(w, "column", "studio.example · 2")));
    assert!(user.as_drawn(|w| has_label_containing(w, "column", "studio.example")));
}

#[gpui_kit::test]
async fn the_palette_picks_the_meant_theme_and_language_in_every_language(cx: &mut TestAppContext) {
    for language in [
        Language::EN,
        Language::ZH_HANS,
        Language::ZH_HANT,
        Language::JA,
    ] {
        let tag = language.tag();
        let memory = json!({ "language": tag, "appearance": "light" });
        let mut user = User::who_remembers(memory, english(), cx).await;
        user.cx.update(|cx| choose_language(Some(language), cx));
        user.open("dark");
        assert!(
            user.cx.read(|cx| cx.palette().is_dark),
            "typing 'dark' in {tag} must choose the dark theme"
        );
        assert_eq!(
            user.asked(),
            [],
            "typing 'dark' in {tag} must not wake a bot"
        );

        user.open("light");
        assert!(
            !user.cx.read(|cx| cx.palette().is_dark),
            "typing 'light' in {tag} must choose the light theme"
        );
    }

    let mut user = User::of(english(), cx).await;
    user.open("traditional");
    assert_eq!(
        user.cx.read(|cx| cx.language()),
        Language::ZH_HANT,
        "typing 'traditional' must choose Traditional Chinese"
    );
    user.open("japanese");
    assert_eq!(
        user.cx.read(|cx| cx.language()),
        Language::JA,
        "typing 'japanese' must choose Japanese"
    );
}

#[gpui_kit::test]
async fn plain_words_without_a_match_do_not_wake_a_bot_by_accident(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    user.press("ctrl-k");
    user.type_in("frobnicate everything");
    user.press("enter");
    assert_eq!(
        user.asked(),
        [],
        "an unmatched plain query must not tell a bot on Enter"
    );
    assert!(
        user.sees("Tell Celia: frobnicate everything, Commands"),
        "the palette stays open so the user can choose to tell a bot"
    );

    user.press("down enter");
    let tell_plain = BotCommand::Tell {
        space: sample::space(CELIA),
        words: "frobnicate everything".into(),
    };
    assert_eq!(user.asked(), [tell_plain.clone().into()]);

    user.open("@celia check the logs");
    let tell_at = BotCommand::Tell {
        space: sample::space(CELIA),
        words: "check the logs".into(),
    };
    assert_eq!(user.asked(), [tell_plain.into(), tell_at.clone().into()]);

    user.open("> run smoke check");
    let tell_chevron = BotCommand::Tell {
        space: sample::space(CELIA),
        words: "run smoke check".into(),
    };
    assert_eq!(
        user.asked().last(),
        Some(&tell_chevron.into()),
        "a '>' prefix addresses the first bot directly when no command matches"
    );
}

#[gpui_kit::test]
async fn the_palette_does_every_window_command_and_opens_beside_with_control_enter(
    cx: &mut TestAppContext,
) {
    let mut user = User::of(english(), cx).await;
    let usual = f32::from(user.find("Waits for you").bounds().size.height);
    user.open("zoom in");
    let larger = f32::from(user.find("Waits for you").bounds().size.height);
    assert!(larger > usual, "zoom in enlarges Mia from the palette");
    user.open("usual size");
    let restored = f32::from(user.find("Waits for you").bounds().size.height);
    assert_eq!(restored.round(), usual.round());

    user.open("pause all");
    assert_eq!(
        user.asked().len(),
        english().bots.len(),
        "pause all pauses every bot from the palette"
    );

    user.open("Celia");
    assert_eq!(open(&mut user), ["Celia (Engineer)"]);

    user.open("memory");
    assert_eq!(chosen(&mut user, "panels").as_deref(), Some("Files"));

    user.open("side column");
    assert!(user.see(|window| window.try_find("column")).is_none());
    user.open("side column");
    assert!(user.see(|window| window.try_find("column")).is_some());

    user.press("ctrl-k");
    assert!(user.sees("Ctrl 2"), "palette rows name bot place keys");
    user.type_in("Waits for you");
    assert!(user.sees("Ctrl 1"), "palette row names Inbox place keys");
    user.press("escape escape");

    user.press("ctrl-k");
    user.type_in("Rowan");
    user.press("ctrl-enter");
    assert_eq!(
        open(&mut user),
        ["Celia (Engineer)", "Rowan (Reviewer)"],
        "Ctrl+Enter in the palette opens the chosen session beside the active pane"
    );

    user.open("divide down");
    assert_eq!(open(&mut user).len(), 3);
    drop(user);

    let memory = json!({ "language": "zh-Hans" });
    let mut zh_user = User::who_remembers(memory, sample::workbench(Language::ZH_HANS), cx).await;
    zh_user
        .cx
        .update(|cx| choose_language(Some(Language::ZH_HANS), cx));
    zh_user.open("全部暂停");
    assert_eq!(zh_user.asked().len(), english().bots.len());
}

#[gpui_kit::test]
async fn controls_name_their_active_keys_in_chat_and_in_terminals(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    assert_eq!(
        user.hears_about("Fold the side column away").as_deref(),
        Some("Fold the side column away (Ctrl B)")
    );
    assert_eq!(
        user.hears_about("Settings").as_deref(),
        Some("Settings (Ctrl ,)")
    );

    user.open("214");
    assert_eq!(
        user.hears_about("Side panel").as_deref(),
        Some("Side panel (Ctrl Shift B)")
    );
    assert_eq!(
        user.hears_about("Divide. With Shift: downwards").as_deref(),
        Some("Divide. With Shift: downwards (Ctrl \\)")
    );

    let mut terminal_world = english();
    let session = terminal_world
        .sessions
        .iter_mut()
        .find(|it| it.id == id(14))
        .unwrap();
    session.mode = Mode::Terminal;
    user.show(Ok(terminal_world));
    assert_eq!(
        user.hears_about("Fold the side column away").as_deref(),
        Some("Fold the side column away (Ctrl Shift E)")
    );
    user.press("ctrl-shift-e");
    assert!(
        user.see(|window| window.try_find("column")).is_none(),
        "Ctrl+Shift+E folds the side column even while a terminal session is open"
    );
}

#[gpui_kit::test]
async fn projects_offer_next_steps_and_show_every_commit_and_file_of_a_leftover(
    cx: &mut TestAppContext,
) {
    let leftovers = sample::leftovers();
    let mut workbench = english();
    workbench.projects[0].leftovers = leftovers;
    let mut user = User::of(workbench, cx).await;
    user.open("214");

    user.click_in("column", "shop-web");
    assert!(user.sees("The folders your bots may work in"));
    user.click_in("column", "shop-web");
    assert!(
        user.sees("Review pull request 214"),
        "clicking an open project row in the side column leaves Projects back to the sessions"
    );

    user.click_in("column", "shop-web");
    assert!(
        user.sees("src/cart.ts") && user.sees("src/cart.test.ts"),
        "leftover rows list full uncommitted file paths"
    );
    assert!(
        user.sees("Keep the index in memory") && user.sees("Index all names"),
        "leftover rows list every unmerged commit subject"
    );
    user.act(|window, cx| {
        let project = gpui_kit::ElementId::Uuid(uuid::Uuid::from_u128(1));
        window
            .within("projects")
            .within(project)
            .within("mia/try-a-faster-search-07c2b9")
            .click("copy", cx);
    });
    let copied = user
        .cx
        .read(|cx| cx.read_from_clipboard().and_then(|it| it.text()))
        .unwrap_or_default();
    assert!(
        copied.contains("mia/try-a-faster-search-07c2b9")
            && copied.contains("/data/worktrees/shop-web/try-a-faster-search-07c2b9"),
        "copied={copied:?}"
    );

    user.act(|window, cx| {
        let project = gpui_kit::ElementId::Uuid(uuid::Uuid::from_u128(1));
        window
            .within("projects")
            .within(project)
            .click("new-session", cx);
    });
    assert!(user.sees("Start the session"));
    user.press("escape");

    user.click_in("column", "shop-web");
    user.press("ctrl-shift-w");
    assert!(user.sees("No session open"));
    user.click_in("stage", "New bot");
    assert!(user.sees("A teammate that stays, with a job, a memory and a way of working"));
}

#[gpui_kit::test]
async fn the_palette_opens_the_verbatim_instructions_of_the_open_session(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    user.backstage.instructions.borrow_mut().insert(
        id(14),
        mia_domain::SessionInstructions {
            text: "<identity>\nReview every diff carefully.\n</identity>".into(),
            tools: vec!["mia_report".into()],
        },
    );
    user.open("214");
    user.open("instructions");
    assert!(user.sees("mia_report"));
    assert!(
        user.everything().contains("<identity>"),
        "Ctrl+K 'instructions' opens the verbatim English session instructions dialog"
    );
    user.press("escape");

    user.cx
        .update(|cx| choose_language(Some(Language::ZH_HANS), cx));
    user.open("系统提示词");
    assert!(user.sees("mia_report"));
}
