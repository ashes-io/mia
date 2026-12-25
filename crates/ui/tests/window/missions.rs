//! A team at work on one goal, as the user sees it.

use std::sync::Arc;

use gpui_kit::{Modifiers, Role, TestAppContext, test::TestWindowExt as _};
use mia_domain::{
    Act, Dialog, Entry, Formation, Hurdle, MissionCommand, SessionId, SessionState, Workbench,
};
use mia_ui::Language;
use serde_json::json;

use crate::{
    sample::{self, Backstage, CELIAS_HOME, COUPONS, FIELD, Script, at_it, id},
    user::User,
};

const GOAL: &str = "Coupons at the checkout";

fn swarm() -> Workbench {
    sample::mission(Language::English, Formation::Swarm)
}

/// Someone who has the pane of the mission in front of them.
async fn at_the_mission(mut workbench: Workbench, cx: &mut TestAppContext) -> User<'_> {
    let memory = json!({ "language": "English", "panes": sample::mission_pane(COUPONS) });
    workbench.settings.insert("window".into(), memory);
    let backstage = Backstage::with(at_it(Language::English));
    User::with(Ok(Arc::new(workbench)), backstage, cx).await
}

/// The names of everything of a kind in the pane of the mission.
fn names(user: &mut User, role: Role) -> Vec<String> {
    user.see(|window| {
        let found = window.within("stage").find_all_by_role(role);
        let names = found.iter().filter_map(|it| it.label());
        names.map(str::to_owned).collect()
    })
}

/// The rows of the side column.
fn column(user: &mut User) -> Vec<String> {
    user.see(|window| {
        let rows = window.within("column").find_all_by_role(Role::Button);
        let names = rows.iter().filter_map(|it| it.label());
        names.map(str::to_owned).collect()
    })
}

/// Those that begin like this.
fn beginning(user: &mut User, begin: &str) -> Vec<String> {
    let rows = names(user, Role::Button);
    rows.into_iter()
        .filter(|it| it.starts_with(begin))
        .collect()
}

fn panes(user: &mut User) -> Vec<String> {
    names(user, Role::Group)
}

#[gpui_kit::test]
async fn everybody_is_shown_with_their_duty_what_they_run_on_and_what_they_are_at(
    cx: &mut TestAppContext,
) {
    let mut user = at_the_mission(swarm(), cx).await;
    assert!(panes(&mut user).contains(&GOAL.into()));
    assert!(user.sees("At work"));
    let members = [
        (
            "Field",
            "Field, Build, GPT, Changing CouponField.tsx, 1 min",
        ),
        ("Prices", "Prices, Build, Sonnet  ·  high, Writing, now"),
        // Until both are done, there is nothing to test from end to end.
        (
            "End to end",
            "End to end, Build, qwen-coder, Waits for #42 and #43, 6 min",
        ),
        ("Celia", "Celia, Lead, Opus  ·  high, On standby, 4 min"),
    ];
    for (name, all) in members {
        assert_eq!(beginning(&mut user, &format!("{name}, ")), [all]);
    }
}

#[gpui_kit::test]
async fn its_header_says_what_it_is_and_how_far_it_has_come(cx: &mut TestAppContext) {
    let mut user = at_the_mission(swarm(), cx).await;
    assert!(user.sees("2 of 5 done"));
    assert!(user.sees("640k of 2.0M tokens"));
    assert!(user.sees("38 min"));
    assert!(user.sees("4 at once"));
}

#[gpui_kit::test]
async fn eight_members_with_dozens_of_items_are_all_there(cx: &mut TestAppContext) {
    let workbench = sample::crowded_mission(Language::English, Formation::Orchestrator);
    let mut user = at_the_mission(workbench, cx).await;
    assert!(user.sees("7 at work"));
    assert!(user.sees("16 of 29 done"));
    let rows = names(&mut user, Role::Button);
    let members = rows
        .iter()
        .filter(|it| it.contains(", Build, ") || it.contains(", Audit, "));
    let items = rows.iter().filter(|it| it.starts_with('#'));
    assert_eq!((members.count(), items.count()), (7, 29));
}

#[gpui_kit::test]
async fn items_say_what_they_come_after_and_who_works_on_them(cx: &mut TestAppContext) {
    let mut user = at_the_mission(swarm(), cx).await;
    for item in [
        // The judge has it before them too, but does not do the work.
        "#42 Calculation of prices, Prices, 9 min",
        "#45 Test from end to end, After #42 and #43, End to end, now",
        "#41 Table of the coupons, 25 min",
    ] {
        let number = item.split_once(' ').unwrap().0;
        let found = beginning(&mut user, &format!("{number} "));
        let until_time = |it: &str| it.rsplit_once(", ").unwrap().0.to_owned();
        let found: Vec<_> = found.iter().map(|it| until_time(it)).collect();
        assert_eq!(found, [until_time(item)]);
    }
}

#[gpui_kit::test]
async fn members_open_beside_the_mission_one_in_the_place_of_the_other(cx: &mut TestAppContext) {
    let mut user = at_the_mission(swarm(), cx).await;
    let click = |user: &mut User, name: &str| {
        let row = beginning(user, &format!("{name}, ")).remove(0);
        user.click_in("stage", &row);
    };
    let has_panes = |user: &mut User, names: &[&str]| {
        let panes = panes(user);
        [GOAL, "Field", "Prices", "Judge"]
            .into_iter()
            .filter(|name| panes.contains(&(*name).to_owned()))
            .eq(names.iter().copied())
    };
    click(&mut user, "Field");
    assert!(has_panes(&mut user, &[GOAL, "Field"]));
    click(&mut user, "Prices");
    assert!(has_panes(&mut user, &[GOAL, "Prices"]));

    let judge = beginning(&mut user, "Judge, ").remove(0);
    user.click_holding(Modifiers::control(), &judge);
    assert!(has_panes(&mut user, &[GOAL, "Prices", "Judge"]));
}

#[gpui_kit::test]
async fn where_there_is_no_room_for_both_a_member_leads_back_to_the_mission(
    cx: &mut TestAppContext,
) {
    let mut user = at_the_mission(swarm(), cx).await;
    user.resize(480., 300.);
    let field = beginning(&mut user, "Field, ").remove(0);
    user.click_in("stage", &field);
    assert!(!panes(&mut user).contains(&GOAL.into()));
    user.click("Show the mission");
    assert!(panes(&mut user).contains(&GOAL.into()));
}

#[gpui_kit::test]
async fn what_it_has_used_is_added_up_by_agent_or_by_duty(cx: &mut TestAppContext) {
    let mut user = at_the_mission(swarm(), cx).await;
    assert!(user.sees("Claude Code, 310k"));
    assert!(user.sees("Codex, 180k"));
    user.click("By duty");
    assert!(user.sees("Build, 384k"));
    assert!(user.sees("Lead, 160k"));
    assert!(!user.sees("Codex, 180k"));
}

#[gpui_kit::test]
async fn a_mission_that_has_stopped_says_why_and_can_go_on(cx: &mut TestAppContext) {
    let mut workbench = swarm();
    let mission = &mut workbench.missions[0];
    mission.terms.limits.tokens = Some(600_000);
    mission.begin_turn(sample::ago(2));
    let mut user = at_the_mission(workbench, cx).await;
    assert!(user.sees("Its agents have used as many tokens as you allow a mission."));
    user.click("Go on");
    let go_on = MissionCommand::Continue(id(COUPONS));
    assert_eq!(user.asked(), [go_on.into()]);
}

#[gpui_kit::test]
async fn a_mission_whose_work_cannot_be_joined_asks_the_user_while_going_on(
    cx: &mut TestAppContext,
) {
    let mut workbench = swarm();
    workbench.missions[0].meet(Hurdle::DiskFull, sample::ago(2));
    let mut user = at_the_mission(workbench, cx).await;
    assert!(
        column(&mut user).contains(&"Coupons at the checkout, Needs you, 38 min".into()),
        "{:?}",
        column(&mut user)
    );
    assert!(
        user.sees("The reason: the disk is full, so make some room. mia tries again every minute.")
    );
    assert!(
        !beginning(&mut user, "Field, ").is_empty(),
        "those who can go on stay at work"
    );
    user.click("Try again");
    assert_eq!(user.asked(), [MissionCommand::Continue(id(COUPONS)).into()]);

    user.click_in("column", "Overview");
    assert!(user.sees("Waits for you 3"));
}

#[gpui_kit::test]
async fn the_user_pauses_a_mission_and_lets_it_go_on(cx: &mut TestAppContext) {
    let mut user = at_the_mission(swarm(), cx).await;
    user.click("Pause the mission. Nobody goes on until you say so.");
    assert_eq!(user.asked(), [MissionCommand::Stop(id(COUPONS)).into()]);

    let mut workbench = user.workbench();
    workbench.missions[0].stop(sample::ago(0));
    user.show(Ok(workbench));
    assert!(user.sees("Paused"));
    user.click("Go on");
    let go_on = MissionCommand::Continue(id(COUPONS));
    assert_eq!(user.asked().last(), Some(&go_on.into()));
    assert!(user.sees("End the mission"));
}

#[gpui_kit::test]
async fn how_they_work_together_follows_from_the_formation(cx: &mut TestAppContext) {
    for (formation, how, lead) in [
        (
            Formation::Orchestrator,
            "Celia hands out the work and gets the reports",
            &["Celia, Lead, "][..],
        ),
        (
            Formation::Teamwork,
            "From milestone to milestone, each one judged",
            // The one before has handed over to a fresh one.
            &["Lead 2, Lead, ", "Lead 1, Lead, "],
        ),
        (
            Formation::Workflow,
            "By a script, with results in a fixed form",
            &[],
        ),
    ] {
        let workbench = sample::mission(Language::English, formation);
        let mut user = at_the_mission(workbench, cx).await;
        assert!(user.sees(how), "{formation:?}");
        let rows = names(&mut user, Role::Button);
        let leads = rows.iter().filter(|it| it.contains(", Lead, "));
        let leads: Vec<_> = leads.collect();
        assert_eq!(leads.len(), lead.len(), "{formation:?}: {leads:?}");
        assert!(
            leads
                .iter()
                .zip(lead)
                .all(|(it, begin)| it.starts_with(begin))
        );
    }
}

#[gpui_kit::test]
async fn it_stands_below_its_bot_with_everybody_while_the_user_is_at_it(cx: &mut TestAppContext) {
    let mut user = at_the_mission(swarm(), cx).await;
    let row = "Coupons at the checkout, 3 at work, 38 min";
    let of_mission = |user: &mut User| {
        let rows = column(user).into_iter();
        let mut rows = rows.skip_while(|it| it != row);
        assert_eq!(rows.next().as_deref(), Some(row));
        rows.take(3).collect::<Vec<_>>()
    };
    let members = ["Field, Working", "Prices, Working", "Judge, Working"];
    assert_eq!(of_mission(&mut user), members);

    user.click_in("column", "Field, Working");
    assert!(panes(&mut user).contains(&"Field".into()));
    assert_eq!(of_mission(&mut user), members);

    user.click_in("column", "Celia (Engineer), Needs you");
    assert_ne!(of_mission(&mut user), members);
    user.click_in("column", row);
    assert!(panes(&mut user).contains(&GOAL.into()));
}

#[gpui_kit::test]
async fn a_mission_has_one_card_for_everybody_who_takes_part(cx: &mut TestAppContext) {
    let mut user = User::of(swarm(), cx).await;
    user.press("ctrl-k");
    user.type_in("Overview");
    user.press("enter");
    let cards = user.names(Role::Article);
    assert!(cards.contains(&GOAL.into()));
    assert!(!cards.contains(&"Field".into()));
    user.click(GOAL);
    assert!(panes(&mut user).contains(&GOAL.into()));
}

#[gpui_kit::test]
async fn a_member_that_needs_the_user_has_a_card_and_asks_in_its_own_name(cx: &mut TestAppContext) {
    let mut workbench = swarm();
    let mut sessions = workbench.sessions.iter_mut();
    let field = sessions.find(|it| it.id == id(FIELD)).unwrap();
    field.state = SessionState::Asking(Dialog::Approval);
    let backstage = Backstage::with([(id(FIELD), sample::publish(Language::English))]);
    let mut user = User::with(Ok(Arc::new(workbench)), backstage, cx).await;
    user.press("ctrl-k");
    user.type_in("Overview");
    user.press("enter");
    let cards = user.names(Role::Article);
    assert!(
        cards.contains(&"Field".into()) && cards.contains(&GOAL.into()),
        "{cards:?}"
    );
    assert!(user.sees("May Field run this command?"));
}

#[gpui_kit::test]
async fn the_search_leads_to_a_mission(cx: &mut TestAppContext) {
    let mut user = User::of(swarm(), cx).await;
    user.press("ctrl-k");
    user.type_in("mission coupons");
    user.press("enter");
    assert!(panes(&mut user).contains(&GOAL.into()));
}

#[gpui_kit::test]
async fn what_a_bot_says_about_a_mission_leads_to_it(cx: &mut TestAppContext) {
    let home: SessionId = id(CELIAS_HOME);
    let began = Script::since(9).after(1, Entry::Act(Act::Began(id(COUPONS))));
    let mut workbench = swarm();
    let memory = json!({ "language": "English", "panes": sample::panes(&[&[CELIAS_HOME]]) });
    workbench.settings.insert("window".into(), memory);
    let backstage = Backstage::with([(home, began.over())]);
    let mut user = User::with(Ok(Arc::new(workbench)), backstage, cx).await;
    user.click_in("conversation", GOAL);
    assert!(panes(&mut user).contains(&GOAL.into()));
}

#[gpui_kit::test]
async fn a_new_pane_offers_the_missions_first(cx: &mut TestAppContext) {
    let mut user = User::of(swarm(), cx).await;
    user.press("ctrl-k");
    user.type_in("review pull");
    user.press("enter");
    user.click("Divide. With Shift: downwards");
    let first = names(&mut user, Role::Button);
    let first = first.iter().find(|it| it.starts_with(GOAL)).cloned();
    user.click(&first.expect("it is among what can be shown"));
    assert!(panes(&mut user).contains(&GOAL.into()));
}

#[gpui_kit::test]
async fn a_mission_that_is_gone_leaves_its_pane(cx: &mut TestAppContext) {
    let mut user = at_the_mission(swarm(), cx).await;
    let mut workbench = user.workbench();
    workbench.missions.clear();
    user.show(Ok(workbench));
    assert!(user.sees("No session open"));
}
