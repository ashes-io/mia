//! A team at work on one goal, as the user sees it.

use std::sync::Arc;

use gpui_kit::{Modifiers, Role, TestAppContext, test::TestWindowExt as _};
use mia_domain::{
    Act, AgentChoice, AgentId, CallState, Command, Dialog, Duty, Entry, Formation, Gate, Hurdle,
    MissionCommand, Named, NoReport, Outcome, Party, PermissionMode, Selection, SessionId,
    SessionState, Team, TeamRow, TemplateSettings, Verdict, Who, Workbench,
};
use mia_ui::Language;
use serde_json::json;

use crate::{
    sample::{self, Backstage, CELIAS_HOME, COUPONS, FIELD, PRICES, Script, at_it, id},
    user::User,
};

const GOAL: &str = "Coupons at the checkout";

fn swarm() -> Workbench {
    sample::mission(Language::EN, Formation::Swarm)
}

/// Someone who has the pane of the mission in front of them.
async fn at_the_mission(mut workbench: Workbench, cx: &mut TestAppContext) -> User<'_> {
    let memory = json!({ "language": "English", "panes": sample::mission_pane(COUPONS) });
    workbench.settings.insert("window".into(), memory);
    let backstage = Backstage::with(at_it(Language::EN));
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

/// Those in the side panel that begin like this.
fn side_beginning(user: &mut User, begin: &str) -> Vec<String> {
    user.see(|window| {
        window
            .within("side")
            .find_all_by_role(Role::Button)
            .iter()
            .filter_map(|it| it.label())
            .filter(|it| it.starts_with(begin))
            .map(str::to_owned)
            .collect()
    })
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
    assert!(user.sees("640k of 2M tokens"));
    assert!(user.sees("38 min"));
    assert!(user.sees("4 at once"));
}

#[gpui_kit::test]
async fn eight_members_with_dozens_of_items_are_all_there(cx: &mut TestAppContext) {
    let workbench = sample::crowded_mission(Language::EN, Formation::Orchestrator);
    let mut user = at_the_mission(workbench, cx).await;
    assert!(user.sees("7 at work"));
    assert!(user.sees("16 of 29 done"));
    let rows = names(&mut user, Role::Button);
    let members = rows
        .iter()
        .filter(|it| it.contains(", Build, ") || it.contains(", Audit, "));
    let items = rows.iter().filter(|it| it.starts_with('#'));
    assert_eq!((members.count(), items.count()), (7, 29));
    for number in ["#64 ", "#65 ", "#66 "] {
        let row = beginning(&mut user, number).remove(0);
        assert_eq!(row.split(", ").count(), 3, "{row}");
    }
}

#[gpui_kit::test]
async fn items_say_what_they_come_after_and_who_works_on_them(cx: &mut TestAppContext) {
    let mut user = at_the_mission(swarm(), cx).await;
    user.resize(1400., 900.);
    for item in [
        // The judge has it before them too, but does not do the work.
        "#42 Calculation of prices, Prices, 9 min",
        "#45 Test from end to end, After #42 and #43, End to end, now",
        "#41 Table of the coupons, 25 min",
    ] {
        let number = item.split_once(' ').unwrap().0;
        let found = side_beginning(&mut user, &format!("{number} "));
        let until_time = |it: &str| it.rsplit_once(", ").unwrap().0.to_owned();
        let found: Vec<_> = found.iter().map(|it| until_time(it)).collect();
        assert_eq!(found, [until_time(item)]);
    }
}

#[gpui_kit::test]
async fn an_item_says_how_its_work_stands_at_the_gate(cx: &mut TestAppContext) {
    let mut user = at_the_mission(swarm(), cx).await;
    user.resize(1400., 900.);
    let gates = side_beginning(&mut user, "Review ");
    let twice = "Review round 1 sent back, Review round 2 is being judged";
    let passed = "Review passed";
    assert_eq!(gates, [twice, "Review still to be judged", passed, passed]);

    let fault = "With two coupons the discount comes off before the fixed amount.";
    assert!(!user.sees(fault));
    user.click(twice);
    assert!(user.sees(fault));
    assert!(user.sees("src/price/sum.ts:48"));
    assert!(user.sees("npm test, two coupons in one cart"));
    user.click(twice);
    assert!(!user.sees(fault));

    let orchestrator = sample::mission(Language::EN, Formation::Orchestrator);
    let mut user = at_the_mission(orchestrator, cx).await;
    assert!(beginning(&mut user, "Review ").is_empty());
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
        user.sees("The reason: the disk is full, so make some room. Mia tries again every minute.")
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
        let workbench = sample::mission(Language::EN, formation);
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
        rows.take(4).collect::<Vec<_>>()
    };
    let members = [
        "Field, Working",
        "Prices, Working",
        "Judge, Working",
        "End to end, Waiting",
    ];
    assert_eq!(of_mission(&mut user), members);

    user.click_in("column", "Field, Working");
    assert!(panes(&mut user).contains(&"Field".into()));
    assert_eq!(of_mission(&mut user), members);

    // Active missions and their members stay listed under their project even when the project Room
    // is opened.
    let shop = user.place_in("column", "shop-web");
    user.click_at_holding(Modifiers::control(), shop);
    assert!(panes(&mut user).contains(&"shop-web".into()));
    assert_eq!(of_mission(&mut user), members);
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
async fn whom_the_user_chooses_to_judge_does_even_on_the_agent_that_builds(
    cx: &mut TestAppContext,
) {
    let mut workbench = swarm();
    // Whoever comes first is passed over, and there is still another one after the second.
    let runs = |agent: &str, selection| {
        let agent = AgentId(agent.into());
        Who::Agent(AgentChoice { agent, selection })
    };
    let of = |agent, model| sample::agent(agent, model, "high").selection;
    let entries = [
        runs("claude", of("claude", "opus")),
        runs("codex", Selection::default()),
        runs("codex", of("codex", "gpt")),
    ];
    workbench.missions[0].terms.team = Some(Team {
        id: id(77),
        name: String::new(),
        rows: vec![TeamRow {
            duty: Duty::Review,
            entries: entries.map(Into::into).into(),
            elsewhere: true,
        }],
    });
    let mut user = at_the_mission(workbench.clone(), cx).await;
    user.resize(1400., 1200.);
    let same = "Runs on the same agent as whoever builds";
    assert!(user.sees("On another agent than whoever builds") && !user.sees(same));
    user.click_in("Review", "Codex");
    user.click_in("who", "Claude Code");
    let asked = user.asked();
    let [Command::Mission(MissionCommand::SetTeam(_, team))] = &asked[..] else {
        panic!("{asked:#?}");
    };

    workbench.missions[0].terms.team = Some(team.clone());
    user.show(Ok(workbench));
    assert!(user.sees("Good for"), "the model can be chosen next");
    user.press("escape");
    assert!(user.see(|window| {
        let entries = window.within("Review").find_all_by_role(Role::Button);
        entries[0]
            .label()
            .is_some_and(|it| it.starts_with("Claude Code"))
    }));
    assert!(user.sees(same));
}

#[gpui_kit::test]
async fn the_team_has_everybody_who_is_to_judge_something(cx: &mut TestAppContext) {
    let mut user = at_the_mission(swarm(), cx).await;
    user.resize(1400., 1400.);
    let has = |user: &mut User, duty: &str| user.names(Role::Group).contains(&duty.into());
    assert!(has(&mut user, "Review") && !has(&mut user, "Audit"));

    let mut workbench = swarm();
    let mut parts = workbench.items.iter_mut().filter_map(|it| it.part.as_mut());
    parts.next().unwrap().gate = Gate::new([Duty::Review, Duty::Audit]);
    user.show(Ok(workbench));
    assert!(has(&mut user, "Audit"));
}

#[gpui_kit::test]
async fn an_agent_that_keeps_failing_is_passed_over(cx: &mut TestAppContext) {
    let mut workbench = swarm();
    let mut sessions = workbench.sessions.iter_mut();
    let field = sessions.find(|it| it.id == id(FIELD)).unwrap();
    field.agent.agent = AgentId("codex".into());
    field.verdict = Some(Verdict::Missing(NoReport::KeepsFailing));
    field.finished = Some(sample::ago(1));
    let runs = |agent: &str| {
        Who::Agent(AgentChoice {
            agent: AgentId(agent.into()),
            selection: Selection::default(),
        })
    };
    workbench.missions[0].terms.team = Some(Team {
        id: id(77),
        name: String::new(),
        rows: vec![TeamRow {
            duty: Duty::Build,
            entries: vec![runs("codex").into(), runs("claude").into()],
            elsewhere: true,
        }],
    });
    let mut user = at_the_mission(workbench, cx).await;
    user.resize(1400., 1200.);
    assert!(user.sees("Instead of Codex: Keeps failing in this mission"));
}

#[gpui_kit::test]
async fn it_needs_the_user_as_soon_as_somebody_in_it_does(cx: &mut TestAppContext) {
    let failed = |retry_at| {
        SessionState::Idle(Some(Outcome::Failed {
            reason: "The model does not exist".into(),
            retry_at,
        }))
    };
    for (state, stands) in [
        (SessionState::Asking(Dialog::Approval), "Needs you"),
        (failed(None), "Needs you"),
        // It tries again by itself.
        (failed(Some(sample::ago(-5))), "2 at work"),
    ] {
        let mut workbench = swarm();
        let mut sessions = workbench.sessions.iter_mut();
        let field = sessions.find(|it| it.id == id(FIELD)).unwrap();
        field.state = state;
        let mut user = at_the_mission(workbench, cx).await;
        let row = format!("Coupons at the checkout, {stands}, 38 min");
        let rows = column(&mut user);
        assert!(rows.contains(&row), "{row}: {rows:#?}");
    }
}

#[gpui_kit::test]
async fn a_member_that_needs_the_user_has_a_card_and_asks_in_its_own_name(cx: &mut TestAppContext) {
    let mut workbench = swarm();
    let mut sessions = workbench.sessions.iter_mut();
    let field = sessions.find(|it| it.id == id(FIELD)).unwrap();
    field.state = SessionState::Asking(Dialog::Approval);
    let backstage = Backstage::with([(id(FIELD), sample::publish(Language::EN))]);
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

    // So that nobody in it asks any more, without a way to each of them.
    user.click("Permission: Edits files freely");
    user.click("Full access");
    let everything = MissionCommand::SetPermission(sample::id(COUPONS), PermissionMode::FullAccess);
    assert_eq!(user.asked(), [everything.into()]);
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
    assert!(user.sees("What is to be done"));
}

#[gpui_kit::test]
async fn teamwork_shows_the_lead_each_milestone_and_how_the_brief_stands(cx: &mut TestAppContext) {
    let mut user = at_the_mission(sample::teamwork_mission(Language::EN), cx).await;
    user.resize(1400., 900.);
    assert!(user.sees("Opus  ·  high  ·  Took over from Lead 1"));
    assert!(user.sees("The refund path lacks a contract test; Challenge checks it next."));
    assert!(user.sees("1  Map existing routes"));
    assert!(user.sees("2  Run new and old routes side by side"));
    assert!(user.sees("3  Switch traffic"));
    assert!(user.sees("4  Remove old routes"));
    let items = beginning(&mut user, "#87 ");
    assert!(
        items
            .iter()
            .any(|it| it.starts_with("#87 Orders and payment routes, ")),
        "{items:?}"
    );
    let orders = beginning(&mut user, "Orders, ").remove(0);
    assert!(orders.contains("Instead of Codex:"), "{orders}");

    // The Brief side panel opens automatically with per-requirement audit findings and off-limits.
    assert!(user.sees("Contract test suite audited independently"));
    assert!(user.sees("Relax or skip existing tests"));
}

#[gpui_kit::test]
async fn whoever_leads_first_stands_among_the_members_alone(cx: &mut TestAppContext) {
    let mut workbench = sample::teamwork_mission(Language::EN);
    for member in &mut workbench.missions[0].members {
        member.takes_over = None;
    }
    let mut user = at_the_mission(workbench, cx).await;
    user.resize(1400., 900.);
    assert_eq!(beginning(&mut user, "Lead 2").len(), 1);
}

#[gpui_kit::test]
async fn a_workflow_shows_its_phases_its_running_script_lines_and_its_log(cx: &mut TestAppContext) {
    let mut user = at_the_mission(sample::workflow_mission(Language::EN), cx).await;
    user.resize(1400., 900.);
    assert!(user.sees("6 of 9 done"));
    assert!(user.sees("Find files"));
    assert!(user.sees("Review each file"));
    assert!(user.sees("Fix issues"));
    assert!(user.sees("Recheck"));
    assert!(user.sees("2 issues: expired coupon unhandled"));

    // The Script side panel shows the running lines, the team and the script's log.
    assert!(user.sees("Running lines 8–9"));
    assert!(user.sees("8 files to review"));

    let active_call = beginning(&mut user, "Checkout.tsx, Review").remove(0);
    user.click_in("stage", &active_call);
    assert!(panes(&mut user).contains(&"Checkout.tsx".into()));
}

#[gpui_kit::test]
async fn what_a_script_asks_for_goes_by_its_name_and_its_result_reads_as_words(
    cx: &mut TestAppContext,
) {
    let mut workbench = sample::workflow_mission(Language::EN);
    let workflow = workbench.missions[0].workflow.as_mut().unwrap();
    let said = json!({"module": "cart", "files": ["cart.py", "test_cart.py"], "left": 0});
    for call in &mut workflow.calls {
        call.state = CallState::Over(Ok(said.clone()));
    }
    let job = &mut workflow.calls[1].job;
    job.name = Some("cart".into());
    job.prompt = "You work on a small library.\n\nMend the cart.".into();
    let mut user = at_the_mission(workbench, cx).await;
    user.resize(1400., 900.);
    assert!(user.sees("cart") && user.sees("You work on a small library."));
    assert!(user.sees("module: cart, files: cart.py, test_cart.py, left: 0"));
    // Of a phase that is still ahead, nobody knows whether it asks for anybody.
    assert!(user.sees("Recheck") && !user.sees("Waits for a place"));
}

#[gpui_kit::test]
async fn the_panel_of_a_bot_shows_its_mission_as_one_item_and_leads_there(cx: &mut TestAppContext) {
    let memory = json!({
        "language": "English",
        "panes": sample::panes(&[&[CELIAS_HOME]]),
        "side_open": true,
    });
    let mut workbench = swarm();
    let mut sessions = workbench.sessions.iter_mut();
    let field = sessions.find(|it| it.id == id(FIELD)).unwrap();
    // Its work is done, and so is whoever did it.
    field.state = SessionState::Idle(Some(Outcome::Completed));
    if let mia_domain::Role::Worker { item, .. } = &mut field.role {
        *item = None;
    }
    let mut user = User::who_remembers(memory, workbench, cx).await;
    user.resize(1400., 900.);
    let side_rows = user.see(|window| {
        window
            .within("side")
            .find_all_by_role(Role::Button)
            .iter()
            .filter_map(|it| it.label().map(str::to_owned))
            .collect::<Vec<_>>()
    });
    assert!(
        side_rows
            .iter()
            .any(|it| it.starts_with("Coupons at the checkout, ") && it.contains("2 of 5 done")),
        "{side_rows:?}"
    );
    assert!(
        !side_rows
            .iter()
            .any(|it| it.contains("Table of the coupons")),
        "sub-items belong to the mission, not to the bot's list: {side_rows:?}"
    );
    let others = side_rows.iter().find(|it| it.starts_with("Other sessions"));
    assert_eq!(others, None, "members belong to the mission as well");
    let goal_row = side_rows
        .into_iter()
        .find(|it| it.starts_with("Coupons at the checkout, "))
        .unwrap();
    user.click_in("side", &goal_row);
    assert!(panes(&mut user).contains(&GOAL.into()));
}

#[gpui_kit::test]
async fn the_user_steers_a_mission_its_limits_and_its_members(cx: &mut TestAppContext) {
    let mut user = at_the_mission(swarm(), cx).await;
    user.resize(1400., 900.);
    let limits_button = user
        .see(|window| {
            window
                .within("side")
                .find_all_by_role(Role::Button)
                .iter()
                .filter_map(|it| it.label().map(str::to_owned))
                .find(|it| it.starts_with("Limits: "))
        })
        .expect("limits button in mission panel");
    user.click_in("side", &limits_button);
    user.click("Members at once");
    user.press("ctrl-a");
    user.type_in("6");
    let asked = user.asked();
    assert!(
        asked.iter().any(|it| matches!(
            it,
            mia_domain::Command::Mission(MissionCommand::SetLimits(id, limits))
                if *id == sample::id(COUPONS) && limits.members == Some(6)
        )),
        "{asked:?}"
    );

    user.press("escape");
    user.click_in("side", "Permission: Edits files freely");
    assert!(user.sees("All who work on this mission"));
    user.click("Full access");
    let everything = MissionCommand::SetPermission(sample::id(COUPONS), PermissionMode::FullAccess);
    assert_eq!(user.asked().last(), Some(&everything.into()));

    // Open a running member beside the mission, stop it, and hand its work over to another agent.
    let field = beginning(&mut user, "Field, ").remove(0);
    user.click_in("stage", &field);
    user.click("Stop the member");
    assert!(
        user.asked()
            .contains(&mia_domain::SessionCommand::Stop(id(FIELD)).into()),
        "{:?}",
        user.asked()
    );
    user.click("Model: Codex  ·  GPT  ·  medium");
    user.click("Hand over to Claude Code");
    assert!(
        user.asked().iter().any(|it| matches!(
            it,
            mia_domain::Command::Mission(MissionCommand::Reassign { member, runs })
                if *member == id(FIELD) && runs.agent.0 == "claude"
        )),
        "{:?}",
        user.asked()
    );
}

#[gpui_kit::test]
async fn work_that_an_agent_fails_at_is_handed_over_where_that_is_said(cx: &mut TestAppContext) {
    let mut workbench = swarm();
    let mut sessions = workbench.sessions.iter_mut();
    let field = sessions.find(|it| it.id == id(FIELD)).unwrap();
    field.state = SessionState::Idle(Some(Outcome::Failed {
        reason: "The model does not exist".into(),
        retry_at: None,
    }));
    let mut user = at_the_mission(workbench, cx).await;
    user.click_in("column", "Field, Failed");
    assert!(user.sees("The last turn failed"));
    user.click("Hand over to another agent");
    user.choose("Claude Code");
    let runs = AgentChoice {
        agent: AgentId("claude".into()),
        selection: Selection::default(),
    };
    let member = id(FIELD);
    let expected = MissionCommand::Reassign { member, runs };
    assert_eq!(user.asked(), [expected.into()]);
}

#[gpui_kit::test]
async fn a_mission_fits_into_a_narrow_pane(cx: &mut TestAppContext) {
    let mut user = at_the_mission(sample::teamwork_mission(Language::EN), cx).await;
    user.resize(360., 1100.);
    assert!(user.sees("2  Run new and old routes side by side"));
    user.click("Side panel");
    assert!(user.sees("Contract test suite audited independently"));
    user.click("Close the side panel");
}

#[gpui_kit::test]
async fn the_board_of_a_swarm_holds_hundreds_of_posts_and_lets_the_user_speak(
    cx: &mut TestAppContext,
) {
    let mut user = at_the_mission(sample::swarm_with_board(Language::EN, 320), cx).await;
    user.resize(1400., 900.);

    // Even with hundreds of posts above, the newest exchange at the bottom is on screen at once.
    assert!(user.sees("Sent back"));
    assert!(user.sees("With two coupons the discount comes off before the fixed amount."));
    assert!(user.sees("src/price/sum.ts:48"));
    assert!(user.sees("#42 Calculation of prices"));
    assert!(user.sees("round 1"));
    assert!(user.sees("You to everybody: Percentage coupons are once per customer a day."));

    // Clicking an @-mention opens that member's session beside the mission.
    let reply = user
        .find("@Prices Yes — I will show “Expired” right below the input.")
        .bounds();
    user.click_at(
        gpui_kit::MouseButton::Left,
        gpui_kit::point(reply.origin.x + gpui_kit::px(12.), reply.center().y),
    );
    assert!(
        panes(&mut user).contains(&GOAL.into()) && panes(&mut user).contains(&"Prices".into()),
        "{:?}",
        panes(&mut user)
    );

    // Writing without @ addresses everybody; writing @Prices wakes that member alone.
    user.click("Write to everybody, or mention someone with @…");
    user.type_in("Keep expired codes readable");
    assert!(user.sees("To everybody"));
    user.press("enter");
    assert!(
        user.asked().iter().any(|it| matches!(
            it,
            Command::Post { mission, words, names, answers: None }
                if *mission == id(COUPONS)
                    && words.text == "Keep expired codes readable"
                    && names == &[Named::Everybody]
        )),
        "{:?}",
        user.asked()
    );

    user.click("Write to everybody, or mention someone with @…");
    user.type_in("@Prices check rounding too");
    assert!(user.sees("To Prices"));
    user.press("enter");
    assert!(
        user.asked().iter().any(|it| matches!(
            it,
            Command::Post { mission, words, names, answers: None }
                if *mission == id(COUPONS)
                    && words.text == "@Prices check rounding too"
                    && names == &[Named::One(Party::Worker(id(PRICES)))]
        )),
        "{:?}",
        user.asked()
    );

    // In a narrow pane the board and its field remain reachable below the members.
    user.resize(360., 1100.);
    assert!(user.sees("Write to everybody, or mention someone with @…"));
}

#[gpui_kit::test]
async fn a_mention_on_the_board_leads_to_whoever_joins_or_takes_over_later(
    cx: &mut TestAppContext,
) {
    let mut workbench = sample::swarm_with_board(Language::EN, 0);
    workbench.posts.push(mia_domain::Post {
        id: mia_domain::MessageId(9_000),
        mission: id(COUPONS),
        from: mia_domain::Speaker::Party(Party::Worker(id(FIELD))),
        words: "@Auditor please verify the rounding.".into(),
        wakes: Vec::new(),
        item: None,
        answers: None,
        at: sample::ago(0),
        hop: 0,
    });
    let mut user = at_the_mission(workbench.clone(), cx).await;
    user.resize(1400., 900.);

    let post = user.find("@Auditor please verify the rounding.").bounds();
    let at_mention = gpui_kit::point(post.origin.x + gpui_kit::px(14.), post.center().y);
    user.click_at(gpui_kit::MouseButton::Left, at_mention);
    assert!(!panes(&mut user).contains(&"Auditor".into()));

    let mission = workbench
        .missions
        .iter_mut()
        .find(|it| it.id == id(COUPONS))
        .unwrap();
    let space = mission.space;
    let portrait = mission.members[0].portrait;
    mission.members.push(mia_domain::Member {
        session: id(999),
        duty: mia_domain::Duty::Review,
        portrait,
        takes_over: None,
        appointment: mia_domain::Appointment::default(),
    });
    workbench.sessions.push(sample::session(
        999,
        mia_domain::Role::Worker {
            space,
            item: Some(mission.terms.goal),
            parent: None,
        },
        "Auditor",
        SessionState::Working,
        0,
    ));
    user.show(Ok(workbench));

    let post = user.find("@Auditor please verify the rounding.").bounds();
    let at_mention = gpui_kit::point(post.origin.x + gpui_kit::px(14.), post.center().y);
    user.click_at(gpui_kit::MouseButton::Left, at_mention);
    assert!(
        panes(&mut user).contains(&GOAL.into()) && panes(&mut user).contains(&"Auditor".into()),
        "{:?}",
        panes(&mut user)
    );
}

#[gpui_kit::test]
async fn board_supports_mention_completion_reply_threading_and_judgement_filtering(
    cx: &mut TestAppContext,
) {
    let workbench = sample::swarm_with_board(Language::EN, 12);
    let target_post_id = workbench
        .posts
        .iter()
        .rfind(|post| matches!(post.from, mia_domain::Speaker::Party(_)))
        .expect("a member post exists")
        .id;
    let mut user = at_the_mission(workbench, cx).await;
    user.resize(1400., 900.);

    // Replying to a specific post shows a dismissible Replying to #N chip and sends answers: Some(id).
    user.click(&format!("Reply to #{}", target_post_id.0));
    assert!(user.sees(&format!("Replying to #{}", target_post_id.0)));

    // @-mention completion prevents typos from falling back to Everybody.
    user.type_in("@Pr");
    assert!(
        user.names(Role::ListBoxOption)
            .iter()
            .any(|it| it.contains("Prices"))
    );
    user.press("enter");
    user.type_in("double-check fixed coupons");
    user.press("enter");

    assert!(
        user.asked().iter().any(|it| matches!(
            it,
            Command::Post {
                mission,
                words,
                names,
                answers: Some(answered),
            } if *mission == id(COUPONS)
                && *answered == target_post_id
                && words.text == "@Prices double-check fixed coupons"
                && names == &[Named::One(Party::Worker(id(PRICES)))]
        )),
        "expected threaded post to Prices, got {:?}",
        user.asked()
    );
    assert!(!user.sees(&format!("Replying to #{}", target_post_id.0)));

    // Filtering by Judgements shows judgement verdicts while hiding general chat remarks.
    user.click("Judgements");
    assert!(user.sees("Sent back"));
    assert!(!user.sees("You to everybody: Percentage coupons are once per customer a day."));
    user.click("All");
    assert!(user.sees("You to everybody: Percentage coupons are once per customer a day."));
}

#[gpui_kit::test]
async fn gate_judge_and_fault_navigation_and_member_menu_handover_and_instructions(
    cx: &mut TestAppContext,
) {
    use mia_domain::{SessionInstructions, TeamEntry};

    let mut workbench = swarm();
    let opus_high = sample::agent("claude", "opus", "high");
    workbench.missions[0].terms.team = Some(Team {
        id: id(77),
        name: "Checkout team".into(),
        rows: vec![TeamRow {
            duty: Duty::Build,
            entries: vec![TeamEntry::from(Who::Agent(opus_high.clone()))],
            elsewhere: true,
        }],
    });
    if let Some(prices) = workbench.sessions.iter_mut().find(|it| it.id == id(PRICES)) {
        sample::changes::leave(prices, mia_domain::Extent::default());
    }
    let mut user = at_the_mission(workbench, cx).await;
    user.resize(1400., 900.);
    user.backstage.instructions.borrow_mut().insert(
        id(FIELD),
        SessionInstructions {
            text: "<identity>\nYou build checkout coupon fields.\n</identity>".into(),
            tools: vec!["mcp__mia__send_message".into()],
        },
    );

    // Open Gate rounds in the mission panel and click the judge header to open Judge's session.
    user.click("Review round 1 sent back, Review round 2 is being judged");
    user.click_in("side", "Judge");
    assert!(
        panes(&mut user).contains(&GOAL.into()) && panes(&mut user).contains(&"Judge".into()),
        "clicking Gate judge should open Judge beside the mission: {:?}",
        panes(&mut user)
    );

    // Clicking file:line copies the place and opens the builder worker's Changes side panel.
    user.click_in("column", "Coupons at the checkout, 3 at work, 38 min");
    user.click("Side panel");
    user.click_in("side", "src/price/sum.ts:48");
    let copied = user
        .cx
        .read_from_clipboard()
        .and_then(|item| item.text())
        .unwrap_or_default();
    assert_eq!(copied, "src/price/sum.ts:48");
    assert!(panes(&mut user).contains(&"Prices".into()));

    // Return to the mission pane and right-click Field to inspect configured TeamEntry handover & raw Instructions.
    user.click_in("column", "Coupons at the checkout, 3 at work, 38 min");
    let field_row = beginning(&mut user, "Field, ").remove(0);
    let field_center = user.see(|window| {
        window
            .within("stage")
            .find_by_label(&field_row)
            .bounds()
            .center()
    });
    user.click_at(gpui_kit::MouseButton::Right, field_center);
    user.choose("Hand over to Opus  ·  high");
    assert!(
        user.asked().iter().any(|cmd| matches!(
            cmd,
            Command::Mission(MissionCommand::Reassign { member, runs })
                if *member == id(FIELD) && *runs == opus_high
        )),
        "expected configured TeamEntry handover with model+effort preserved, got {:?}",
        user.asked()
    );

    user.click_at(gpui_kit::MouseButton::Right, field_center);
    user.choose("View instructions");
    assert!(user.everything().contains("<identity>"));
}

#[gpui_kit::test]
async fn halted_mission_auto_opens_side_panel_and_standstill_card_offers_direct_recovery(
    cx: &mut TestAppContext,
) {
    let mut workbench = swarm();
    workbench.missions[0].terms.limits.tokens = Some(600_000);
    workbench.missions[0].begin_turn(sample::ago(2));
    let memory = json!({
        "language": "English",
        "panes": sample::mission_pane(COUPONS),
        "side_open": false,
    });
    let mut user = User::who_remembers(memory, workbench, cx).await;
    user.resize(1400., 900.);

    // Side panel auto-opens for a halted mission, and the Standstill card offers "Change limits".
    assert!(user.sees("Change limits"));
    assert!(
        user.see(|window| {
            window
                .within("side")
                .find_all_by_role(Role::Button)
                .iter()
                .any(|it| it.label().is_some_and(|l| l.starts_with("Limits: ")))
        }),
        "halted mission should auto-open Side panel with Limits control"
    );

    // On a NoJudge standstill whose mission started with `terms.team == None`, clicking
    // "Change team" reveals the Team section in MissionPanel and lets the user override duties.
    let mut no_judge = swarm();
    no_judge.missions[0].terms.team = None;
    no_judge.missions[0].lack_judge(sample::ago(1));
    let mut templates = TemplateSettings::default();
    templates.set_agent(
        "builder",
        Some(AgentChoice {
            agent: AgentId("codex".into()),
            selection: Selection::default(),
        }),
    );
    no_judge.settings.insert(
        TemplateSettings::NAME.into(),
        serde_json::to_value(templates).unwrap(),
    );
    user.show(Ok(no_judge));
    user.click("Side panel");
    assert!(user.see(|window| window.try_find("side")).is_none());

    user.click("Change team");
    assert!(
        user.see(|window| {
            window
                .within("side")
                .find_all_by_role(Role::Heading)
                .iter()
                .any(|it| it.label() == Some("Team"))
        }),
        "clicking Change team on Standstill must open MissionPanel with Team section"
    );
    assert!(
        user.see(|window| {
            window
                .within("Build")
                .find_all_by_role(Role::Button)
                .iter()
                .any(|it| {
                    it.label()
                        .is_some_and(|l| l.contains("Codex") || l.contains("GPT"))
                })
        }),
        "MissionPanel Team section should preview template-configured Build agent"
    );
    user.click_in("Review", "Opus, high");
    user.click_in("who", "Codex");
    user.press("escape");
    assert!(
        user.asked().iter().any(|cmd| matches!(
            cmd,
            Command::Mission(MissionCommand::SetTeam(mission_id, team))
                if *mission_id == id(COUPONS) && team.row(&Duty::Review).is_some()
        )),
        "expected per-mission SetTeam override from MissionPanel, got {:?}",
        user.asked()
    );
}

#[gpui_kit::test]
async fn swarm_workspace_switches_between_board_and_inline_tasks_with_active_task_pills(
    cx: &mut TestAppContext,
) {
    let mut user = at_the_mission(sample::swarm_with_board(Language::EN, 1), cx).await;
    user.resize(1400., 900.);

    // Even when `terms.team` starts as `None`, MissionPanel renders the Team section so the user
    // can inspect template-backed defaults and override per-mission duty assignments.
    assert!(
        user.see(|window| {
            window
                .within("side")
                .find_all_by_role(Role::Heading)
                .iter()
                .any(|it| it.label() == Some("Team"))
        }),
        "MissionPanel should display Team section even when terms.team starts as None"
    );

    // Close the side panel so only the Swarm workspace itself is on screen.
    user.click("Side panel");
    assert!(user.see(|window| window.try_find("side")).is_none());

    // Lead stands above workers in the left column.
    let stage_buttons = names(&mut user, Role::Button);
    let celia_pos = stage_buttons
        .iter()
        .position(|it| it.starts_with("Celia, Lead, "))
        .expect("Lead Celia in stage");
    let field_pos = stage_buttons
        .iter()
        .position(|it| it.starts_with("Field, Build, "))
        .expect("Builder Field in stage");
    assert!(
        celia_pos < field_pos,
        "Lead should stand above workers: celia={celia_pos}, field={field_pos}"
    );

    // Board filter and active task pills are visible right away even with <= 8 posts.
    assert!(user.sees("Judgements"));
    assert!(
        user.see(|window| {
            window
                .within("active-tasks")
                .find_all_by_role(Role::Button)
                .iter()
                .any(|it| {
                    it.label()
                        .is_some_and(|l| l.contains("#42 Calculation of prices"))
                })
        }),
        "active task pills should stand above the board"
    );

    // Switching to Tasks 2/5 shows items and expandable Review gates inline without the side panel.
    user.click("Tasks 2/5");
    let gate = "Review round 1 sent back, Review round 2 is being judged";
    assert!(user.sees(gate));
    let fault = "With two coupons the discount comes off before the fixed amount.";
    assert!(!user.sees(fault));
    user.click_in("stage", gate);
    assert!(user.sees(fault));
    user.click("Board");
    assert!(user.sees("Write to everybody, or mention someone with @…"));

    // While the Lead is still dividing work (0 parts), the progress header says so quietly.
    let mut planning = swarm();
    planning
        .items
        .retain(|item| item.id == planning.missions[0].terms.goal);
    user.show(Ok(planning));
    assert!(user.sees("Dividing the work…"));
}

#[gpui_kit::test]
async fn swarm_board_folds_long_posts_and_balances_code_fences(cx: &mut TestAppContext) {
    let mut workbench = sample::swarm_with_board(Language::EN, 0);
    let long_post = [
        "Line 1: summary of the checkout calculation audit",
        "Line 2: verified currency rounding across locales",
        "Line 3: checked discount order of operations",
        "Line 4: inspected tax interaction",
        "Line 5: reviewed negative subtotal guard",
        "Line 6: checked single-use coupon redemption",
        "Line 7: code snippet under test:",
        "```rust",
        "fn apply_coupon(subtotal: i64, off: i64) -> i64 {",
        "    (subtotal - off).max(0)",
        "}",
        "```",
        "Line 13: benchmarked 10k carts",
        "Line 14: zero allocations in hot path",
        "Line 15: ready for final gate",
        "",
        "Line 16: final tail marker",
    ]
    .join("\n");
    workbench.posts.push(mia_domain::Post {
        id: mia_domain::MessageId(9_500),
        mission: id(COUPONS),
        from: mia_domain::Speaker::Party(Party::Worker(id(FIELD))),
        words: long_post.into(),
        wakes: Vec::new(),
        item: None,
        answers: None,
        at: sample::ago(0),
        hop: 0,
    });

    let mut user = at_the_mission(workbench, cx).await;
    user.resize(1400., 900.);

    assert!(user.sees("Show all"));
    assert!(user.everything().contains("Line 1: summary"));
    assert!(!user.everything().contains("Line 16: final tail marker"));

    user.click("Show all");
    user.wait(|user| user.everything().contains("Line 16: final tail marker"));
    assert!(user.sees("Show less"));

    user.click("Show less");
    assert!(!user.everything().contains("Line 16: final tail marker"));
    assert!(user.sees("Show all"));
}

#[gpui_kit::test]
async fn narrow_split_pane_swarm_keeps_composer_reachable_and_expands_compact_team_bar(
    cx: &mut TestAppContext,
) {
    let mut user = at_the_mission(sample::swarm_with_board(Language::EN, 20), cx).await;
    user.resize(440., 760.);

    // Compact team summary bar keeps the full-height board composer anchored inside the viewport.
    let composer = user
        .find("Write to everybody, or mention someone with @…")
        .bounds();
    assert!(
        composer.bottom() <= gpui_kit::px(760.),
        "composer stays within narrow viewport without outer scroll trap: {composer:?}"
    );
    assert!(!user.sees("At work"));
    assert!(!user.sees("Claude Code, 310k"));

    // Expanding the compact team bar reveals member groups and scrollable usage without pushing
    // the composer off-screen.
    user.click("Team  ·  3 at work");
    assert!(user.sees("At work"));
    let drawer = user
        .see(|window| window.find("team-drawer"))
        .bounds()
        .center();
    user.turn_wheel(drawer, -300.);
    assert!(user.sees("Claude Code, 310k"));
    let composer_open = user
        .find("Write to everybody, or mention someone with @…")
        .bounds();
    assert!(
        composer_open.bottom() <= gpui_kit::px(760.),
        "composer stays anchored when team drawer is open: {composer_open:?}"
    );
}

#[gpui_kit::test]
async fn mission_header_offers_one_click_return_to_project_room(cx: &mut TestAppContext) {
    let mut user = at_the_mission(swarm(), cx).await;
    user.resize(1400., 900.);
    user.click("Show project room");
    assert!(panes(&mut user).contains(&"shop-web".into()));
}
