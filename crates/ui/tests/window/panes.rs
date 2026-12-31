//! Several sessions at once, and how the user arranges them.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{
    Bounds, Modifiers, MouseButton, Pixels, Point, Role, TestAppContext, point, px,
    test::TestWindowExt as _,
};
use mia_domain::{SessionState, Workbench};
use mia_ui::Language;
use serde_json::json;

use crate::{
    conversation::{long_talk, writing},
    sample::{self, Backstage, id, session},
    user::User,
};

/// Active sessions of the sample by the names under which the side column lists them beneath
/// their project.
const EMOJI: &str = "Test four-byte emoji, Working, 4 min";
const REVIEW_214: &str = "Review pull request 214, Working, 6 min";

fn english() -> Workbench {
    sample::workbench(Language::EN)
}

/// Someone who has these panes in front of them.
async fn with_panes<'a>(columns: &[&[u128]], cx: &'a mut TestAppContext) -> User<'a> {
    let memory = json!({ "language": "English", "panes": sample::panes(columns) });
    let mut workbench = english();
    workbench.settings.insert("window".into(), memory);
    let backstage = Backstage::with(sample::talks(Language::EN));
    User::with(Ok(Arc::new(workbench)), backstage, cx).await
}

/// The names and places of all panes that are on screen.
fn places(user: &mut User) -> Vec<(String, Bounds<Pixels>)> {
    user.see(|window| {
        let groups = window.within("stage").find_all_by_role(Role::Group);
        let is_pane = |path: &[gpui_kit::ElementId]| {
            path.last()
                .is_some_and(|id| id.to_string().starts_with("pane"))
        };
        let panes = groups.iter().filter(|it| is_pane(it.path()));
        let panes = panes.map(|it| (it.label().unwrap_or_default().to_owned(), it.bounds()));
        panes.collect()
    })
}

fn panes(user: &mut User) -> Vec<String> {
    places(user).into_iter().map(|(name, _)| name).collect()
}

fn place(user: &mut User, name: &str) -> Bounds<Pixels> {
    let places = places(user);
    let place = places.iter().find(|(it, _)| it.starts_with(name));
    place
        .unwrap_or_else(|| panic!("{name} is not among {places:?}"))
        .1
}

/// A point in the header of a pane where its title is.
fn grip(user: &mut User, name: &str) -> Point<Pixels> {
    place(user, name).origin + point(px(90.), px(22.))
}

#[gpui_kit::test]
async fn a_click_replaces_what_is_there_and_ctrl_puts_it_beside(cx: &mut TestAppContext) {
    let mut user = User::of(english(), cx).await;
    let shop = user.place_in("column", "shop-web");
    user.click_at_holding(Modifiers::control(), shop);
    assert_eq!(panes(&mut user), ["shop-web"]);
    user.click(REVIEW_214);
    assert_eq!(panes(&mut user), ["Review pull request 214"]);
    user.click(EMOJI);
    assert_eq!(panes(&mut user), ["Test four-byte emoji"]);
    user.click_holding(Modifiers::control(), REVIEW_214);
    let both = ["Test four-byte emoji", "Review pull request 214"];
    assert_eq!(panes(&mut user), both);
    // What has a pane already is not opened twice.
    user.click(EMOJI);
    assert_eq!(panes(&mut user), both);
    user.press("ctrl-shift-w");
    assert_eq!(panes(&mut user), both[1..]);
    user.press("ctrl-shift-w");
    assert!(user.sees("What is to be done"));
    assert_eq!(user.asked(), [], "looking at a session changes nothing");
}

#[gpui_kit::test]
async fn a_divided_pane_asks_what_to_show(cx: &mut TestAppContext) {
    let mut user = with_panes(&[&[13]], cx).await;
    user.press("ctrl-\\");
    assert_eq!(panes(&mut user), ["Test four-byte emoji", "New pane"]);
    assert!(user.sees("What should be here?"));
    // The keyboard is there already.
    user.press("ctrl-shift-w");
    assert_eq!(panes(&mut user), ["Test four-byte emoji"]);
    user.press("ctrl-\\");
    user.press("enter");
    assert!(
        user.sees("What is to be done"),
        "a new one is offered first"
    );
    user.press("escape");
    user.press("tab enter");
    assert_eq!(panes(&mut user).len(), 2);
    assert!(!user.sees("What should be here?"));
    user.type_in("Go on");
    user.pause();
    let kept = user.kept("window").expect("the draft is kept");
    let drafts = kept["drafts"].as_object().expect("drafts by session");
    let words: Vec<_> = drafts.values().map(|words| &words["text"]).collect();
    assert_eq!(words, ["Go on"], "the keyboard is in the field at once");
    user.press("ctrl-shift-w");

    user.click("Divide. With Shift: downwards");
    let stage = user.see(|window| window.find("stage")).bounds();
    let new = place(&mut user, "New pane");
    assert_eq!(new.size.height, stage.size.height);
    let offered = user.see(|window| {
        let rows = window.within("chooser").find_all_by_role(Role::Button);
        let is_review = |name: &str| name.starts_with("Review pull request 214");
        let review = rows.iter().find(|it| it.label().is_some_and(is_review));
        review.expect("it is offered").bounds().center()
    });
    user.click_at(MouseButton::Left, offered);
    assert_eq!(
        panes(&mut user),
        ["Test four-byte emoji", "Review pull request 214"]
    );
    assert!(!user.sees("What should be here?"));
}

#[gpui_kit::test]
async fn one_click_is_enough_where_the_side_panel_makes_way(cx: &mut TestAppContext) {
    let mut user = with_panes(&[&[13]], cx).await;
    user.resize(1400., 700.);
    user.press("ctrl-\\");
    // Only the session has something in the side panel.
    user.press("ctrl-tab");
    user.press("ctrl-shift-b");
    assert!(user.sees("About the session"));
    user.click("New session");
    assert!(user.sees("What is to be done"));
}

#[gpui_kit::test]
async fn a_pane_too_narrow_to_be_divided_that_way_is_divided_the_other(cx: &mut TestAppContext) {
    let mut user = with_panes(&[&[13]], cx).await;
    user.resize(560., 700.);
    user.press("ctrl-\\");
    let [above, below] = [place(&mut user, "Test"), place(&mut user, "New pane")];
    assert_eq!(above.left(), below.left());
    assert!(above.bottom() < below.top());
}

#[gpui_kit::test]
async fn arrow_keys_choose_what_a_new_pane_shows(cx: &mut TestAppContext) {
    let mut user = with_panes(&[&[13]], cx).await;
    user.press("ctrl-\\");
    user.press("down");
    user.type_in("Review pull");
    user.press("down enter");
    assert_eq!(
        panes(&mut user),
        ["Test four-byte emoji", "Review pull request 214"]
    );
}

#[gpui_kit::test]
async fn arrow_keys_move_within_the_side_column(cx: &mut TestAppContext) {
    let mut user = with_panes(&[&[13]], cx).await;
    user.press("f6");
    let mut walk = |keys: &str| {
        user.press(keys);
        user.see(|window| {
            let all = window.within("column").find_all_by_role(Role::Button);
            let here = all.iter().find(|it| it.focused() == Some(true));
            here.and_then(|it| it.label()).map(str::to_owned)
        })
    };
    assert_eq!(
        walk("down down down down down").as_deref(),
        Some("Overview")
    );
    assert_eq!(walk("down").as_deref(), Some("Messages"));
    assert_eq!(walk("up").as_deref(), Some("Overview"));
    user.press("down enter");
    assert!(user.sees("What your bots say to each other, and to you"));
}

#[gpui_kit::test]
async fn keys_go_from_pane_to_pane_and_move_them(cx: &mut TestAppContext) {
    let mut user = with_panes(&[&[13], &[14, 12]], cx).await;
    let active = |user: &mut User| {
        user.press("ctrl-shift-enter");
        let filled = panes(user);
        user.press("ctrl-shift-enter");
        assert_eq!(panes(user).len(), 3);
        filled.concat()
    };
    assert_eq!(active(&mut user), "Test four-byte emoji");
    user.press("alt-right");
    assert_eq!(active(&mut user), "Review pull request 214");
    user.press("alt-down");
    assert_eq!(active(&mut user), "Fix the stream decoder");
    user.press("ctrl-tab");
    assert_eq!(active(&mut user), "Review pull request 214");
    user.press("ctrl-shift-tab");
    assert_eq!(active(&mut user), "Test four-byte emoji");

    let before = place(&mut user, "Test four-byte emoji");
    user.press("alt-shift-right");
    assert_eq!(place(&mut user, "Review pull request 214"), before);
    // At the edge there is nobody to change places with, so it takes the whole side.
    user.press("alt-shift-right");
    let stage = user.see(|window| window.find("stage")).bounds();
    let moved = place(&mut user, "Test four-byte emoji");
    assert_eq!((moved.top(), moved.right()), (stage.top(), stage.right()));
    assert_eq!(moved.size.height, stage.size.height);
}

#[gpui_kit::test]
async fn a_pane_is_dragged_to_a_side_of_another_one(cx: &mut TestAppContext) {
    let mut user = with_panes(&[&[13], &[14]], cx).await;
    let other = place(&mut user, "Review");
    let below = point(other.center().x, other.bottom() - px(40.));
    let from = grip(&mut user, "Test four-byte emoji");
    user.hold(from, below);
    assert!(user.sees("Put it here"));
    let there = user.find("Put it here").bounds().center();
    assert!(
        there.y > other.center().y,
        "it is shown where it will stand"
    );
    user.drop_at(below);
    assert!(!user.sees("Put it here"));
    let (review, emoji) = (place(&mut user, "Review"), place(&mut user, "Test"));
    assert_eq!(
        (review.left(), review.right()),
        (emoji.left(), emoji.right())
    );
    assert!(review.bottom() < emoji.top());
}

#[gpui_kit::test]
async fn two_panes_change_places_in_the_middle_and_escape_puts_all_back(cx: &mut TestAppContext) {
    let mut user = with_panes(&[&[13], &[14]], cx).await;
    let before = places(&mut user);
    let middle = before[1].1.center();
    let from = grip(&mut user, "Test four-byte emoji");
    user.hold(from, middle);
    user.press("escape");
    user.drop_at(middle);
    assert_eq!(places(&mut user), before);

    user.hold(from, middle);
    user.drop_at(middle);
    assert_eq!(place(&mut user, "Test four-byte emoji"), before[1].1);
    assert_eq!(place(&mut user, "Review"), before[0].1);
}

#[gpui_kit::test]
async fn a_session_is_dragged_from_the_column(cx: &mut TestAppContext) {
    let mut user = with_panes(&[&[13]], cx).await;
    let pane = place(&mut user, "Test four-byte emoji");
    let left = point(pane.left() + px(60.), pane.center().y);
    let from = user.find(REVIEW_214).bounds().center();
    user.hold(from, left);
    assert!(user.sees("Put it here"));
    user.drop_at(left);
    let names = ["Review pull request 214", "Test four-byte emoji"];
    assert_eq!(panes(&mut user), names);

    // Outside of the content area it goes nowhere.
    let from = user.place_in("column", "shop-web");
    user.hold(from, from + point(px(0.), px(60.)));
    user.drop_at(from + point(px(0.), px(60.)));
    assert_eq!(panes(&mut user), names);
    // A trusted project stands for its unified Project Room.
    let pane = place(&mut user, "Test four-byte emoji");
    let right = point(pane.right() - px(40.), pane.center().y);
    user.hold(from, right);
    user.drop_at(right);
    assert_eq!(panes(&mut user), [&names[..], &["shop-web"]].concat());
}

#[gpui_kit::test]
async fn a_border_follows_the_mouse_and_the_arrow_keys(cx: &mut TestAppContext) {
    let mut user = with_panes(&[&[13], &[14]], cx).await;
    let width = |user: &mut User| f32::from(place(user, "Test four-byte emoji").size.width);
    let even = width(&mut user);
    let border = user.find("Border between two panes").bounds().center();
    user.act(|window, cx| window.drag(border, border + point(px(60.), px(0.)), cx));
    assert_eq!(width(&mut user), even + 60.);
    user.act(|window, cx| {
        window.drag(
            border + point(px(60.), px(0.)),
            point(px(5000.), px(0.)),
            cx,
        )
    });
    let least = place(&mut user, "Review").size.width;
    assert_eq!(least, px(280.), "a pane keeps what it needs");
    let border = ("border", 0usize);
    user.act(|window, cx| window.double_click(border, cx));
    assert_eq!(width(&mut user), even);
}

#[gpui_kit::test]
async fn the_arrangement_is_kept_and_waits_for_room(cx: &mut TestAppContext) {
    let mut user = with_panes(&[&[13], &[14, 12]], cx).await;
    let before = places(&mut user);
    // Without the room for all of them, the one where the user is stays.
    user.resize(520., 700.);
    assert_eq!(panes(&mut user), ["Test four-byte emoji"]);
    user.resize(1400., 860.);
    let wide = panes(&mut user);
    assert_eq!(wide.len(), 3);
    user.press("alt-right");
    user.pause();
    let kept = user.kept("window").expect("the window remembers its panes");
    let mut user = User::who_remembers(kept, english(), user.cx).await;
    assert_eq!(places(&mut user), before);
    user.press("ctrl-shift-enter");
    assert_eq!(panes(&mut user), ["Review pull request 214"]);
}

#[gpui_kit::test]
async fn a_session_that_is_gone_takes_its_pane_with_it(cx: &mut TestAppContext) {
    let mut user = with_panes(&[&[13], &[14]], cx).await;
    let mut later = english();
    later.sessions.retain(|session| session.id != id(14));
    user.show(Ok(later));
    assert_eq!(panes(&mut user), ["Test four-byte emoji"]);
}

#[gpui_kit::test]
async fn what_the_user_writes_goes_to_the_active_pane(cx: &mut TestAppContext) {
    let mut user = with_panes(&[&[13], &[14]], cx).await;
    user.press("alt-right");
    user.type_in("Look at the tests too");
    user.pause();
    let kept = user.kept("window").expect("the draft is kept");
    let drafts = kept["drafts"].as_object().expect("drafts by session");
    let sessions: Vec<_> = drafts.keys().cloned().collect();
    assert_eq!(sessions, [uuid::Uuid::from_u128(14).to_string()]);
}

#[gpui_kit::test]
async fn eight_agents_write_at_the_same_time(cx: &mut TestAppContext) {
    let all: [u128; 8] = std::array::from_fn(|n| 300 + n as u128);
    let mut workbench = english();
    workbench.items.clear();
    let working = |n: &u128| {
        let name = format!("Job {n}");
        session(
            *n,
            mia_domain::Role::Direct,
            &name,
            SessionState::Working,
            3,
        )
    };
    workbench.sessions = all.iter().map(working).collect();
    let [one, eight] = [&[&all[..1]][..], &all.chunks(2).collect::<Vec<_>>()].map(|columns| {
        let memory = json!({ "language": "English", "panes": sample::panes(columns) });
        workbench.settings.insert("window".into(), memory);
        (columns.concat(), workbench.clone())
    });
    let mut took = Vec::new();
    for (writers, workbench) in [one, eight] {
        let talks = writers.iter().map(|n| (id(*n), long_talk(100).over()));
        let backstage = Backstage::with(talks);
        let mut user = User::with(Ok(Arc::new(workbench)), backstage, cx).await;
        user.resize(2400., 1300.);
        assert_eq!(panes(&mut user).len(), writers.len());
        let mut text = String::new();
        let mut times: Vec<Duration> = (0..100)
            .map(|n| {
                text.push_str(["Every ", "word ", "is ", "**new**. ", "字 "][n % 5]);
                let begin = Instant::now();
                let backstage = user.backstage.clone();
                user.cx.update(|cx| {
                    for writer in &writers {
                        backstage.tell(id(*writer), Vec::new(), writing(&text), cx);
                    }
                });
                user.cx.run_until_parked();
                user.act(|_, _| {});
                begin.elapsed()
            })
            .collect();
        times.sort();
        took.push(times[times.len() / 2]);
    }
    println!("from the news to the frame: {took:?} with one and with eight at work");
    // Far more than it takes, because other programs may be at work on this machine as well.
    assert!(took[1] < Duration::from_millis(500), "{took:?}");
}

#[gpui_kit::test]
async fn a_new_pane_filters_many_sessions_names_a_home_without_project_and_closes_on_escape(
    cx: &mut TestAppContext,
) {
    let mut workbench = english();
    let projectless = mia_domain::Space::without_project(id(sample::CELIA));
    workbench.sessions.push(session(
        301,
        mia_domain::Role::Home(projectless),
        "",
        SessionState::Idle(None),
        2,
    ));
    for extra in 0..3 {
        workbench.sessions.push(session(
            310 + extra,
            mia_domain::Role::Direct,
            &format!("Investigate cache shard {extra}"),
            SessionState::Idle(None),
            5 + extra as i64,
        ));
    }
    let memory = json!({ "language": "English", "panes": sample::panes(&[&[13]]) });
    workbench.settings.insert("window".into(), memory);
    let mut user = User::with(Ok(Arc::new(workbench)), Backstage::default(), cx).await;

    user.press("ctrl-\\");
    let field = user.find("Filter sessions");
    assert_eq!(field.placeholder(), Some("Filter sessions"));
    assert!(
        user.see(|window| {
            window
                .within("chooser")
                .find_all_by_role(Role::Button)
                .into_iter()
                .any(|it| it.label().is_some_and(|l| l.contains("No project")))
        }),
        "projectless Home row in chooser names 'No project'"
    );

    user.fill("Filter sessions", "shard 2");
    let rows: Vec<_> = user.see(|window| {
        window
            .within("chooser")
            .find_all_by_role(Role::Button)
            .into_iter()
            .filter_map(|it| it.label().map(str::to_owned))
            .filter(|l| l != "New session")
            .collect()
    });
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert!(rows[0].starts_with("Investigate cache shard 2"));

    user.press("escape");
    assert_eq!(
        user.find("Filter sessions").value().unwrap_or_default(),
        "",
        "first Escape clears the chooser filter"
    );
    assert_eq!(panes(&mut user), ["Test four-byte emoji", "New pane"]);

    user.press("escape");
    assert_eq!(
        panes(&mut user),
        ["Test four-byte emoji"],
        "Escape in an empty New pane cancels the split"
    );

    let mut narrow = with_panes(&[&[14], &[13]], cx).await;
    narrow.resize(680., 600.);
    narrow.click("Switch to Terminal");
    assert_eq!(
        narrow.asked(),
        [mia_domain::SessionCommand::SwitchMode {
            session: id(14),
            mode: mia_domain::Mode::Terminal,
        }
        .into()],
        "narrow panes below 380 pt still offer a compact mode switch button"
    );
}
