//! What wakes the bots, set up by the user.

use std::collections::HashMap;

use gpui_kit::{MouseButton, Role, TestAppContext, test::TestQueryExt as _};
use jiff::Timestamp;
use mia_domain::*;
use mia_ui::Language;

use crate::{
    sample::{self, MORNING, NIGHTLY, REVIEWS, ROWAN, at, automations, cron, id, strictly},
    user::User,
};

/// The page of the automations, with one of every kind.
async fn at_the_page(cx: &mut TestAppContext) -> User<'_> {
    let l = Language::EN;
    let (automations, runs) = automations(l);
    let workbench = Workbench {
        automations,
        ..sample::workbench(l)
    };
    let mut user = User::of(workbench, cx).await;
    user.backstage.runs.replace(runs);
    user.resize(1400., 2400.);
    user.click("Automations");
    user
}

/// Presses the button whose name begins like this. The end of it depends on the time of the day.
fn click_on(user: &mut User, begin: &str) {
    let names = user.names(Role::Button);
    let name = names.iter().find(|name| name.starts_with(begin));
    let name = name.unwrap_or_else(|| panic!("{begin} is among {names:#?}"));
    user.click(name);
}

/// mia with Celia, a project and nothing that wakes her.
fn alone() -> Workbench {
    let mut workbench = sample::workbench(Language::EN);
    workbench.bots.truncate(1);
    workbench.projects.truncate(1);
    workbench.items.clear();
    workbench.sessions.clear();
    workbench.messages = Default::default();
    workbench
}

/// The plan of the only automation that the user has created, for whoever leads in the project.
fn created(user: &User) -> Plan {
    match &user.asked()[..] {
        [Command::Automation(AutomationCommand::CreateIn { project, plan, .. })] => {
            assert_eq!(*project, id(1));
            plan.clone()
        }
        other => panic!("one automation is created, and not {other:#?}"),
    }
}

/// Opens a new automation with everything filled in but when it runs.
async fn about_to_create(cx: &mut TestAppContext) -> User<'_> {
    let mut user = User::of(alone(), cx).await;
    user.resize(1400., 2400.);
    user.click("Automations");
    user.click("New automation");
    user.type_in("Look at the open pull requests.");
    user
}

#[gpui_kit::test]
async fn a_task_is_enough_for_an_automation(cx: &mut TestAppContext) {
    let mut user = about_to_create(cx).await;
    // What saves it is the only thing to press.
    let buttons = user.names(Role::Button);
    assert!(!buttons.contains(&"New automation".into()), "{buttons:#?}");
    user.click("Create it");
    let plan = created(&user);
    let expected = Plan {
        name: "Look at the open pull requests.".into(),
        wake: at(cron("0 9 * * 1-5")),
        instructions: "Look at the open pull requests.".into(),
        run_in: RunIn::Home,
        precheck: None,
    };
    assert_eq!(plan, expected);
}

#[gpui_kit::test]
async fn an_automation_needs_no_bot_but_can_be_for_a_certain_one(cx: &mut TestAppContext) {
    let mut workbench = alone();
    workbench.bots.clear();
    let mut user = User::of(workbench, cx).await;
    user.resize(1400., 2400.);
    user.click("Automations");
    user.click("New automation");
    user.type_in("Look at the open pull requests.");
    user.fill("Name", "Morning look");
    user.click("Create it");
    assert_eq!(created(&user).name, "Morning look");

    let mut user = about_to_create(cx).await;
    user.click("Project or bot");
    // The bots come after the projects.
    user.press("down");
    user.press("enter");
    user.click("Create it");
    let asked = user.asked();
    let [Command::Automation(AutomationCommand::Create { space, .. })] = &asked[..] else {
        panic!("{asked:#?}");
    };
    assert_eq!(*space, sample::space(sample::CELIA));
}

#[gpui_kit::test]
async fn a_schedule_can_be_described_without_cron(cx: &mut TestAppContext) {
    let mut user = about_to_create(cx).await;
    for day in ["Tuesday", "Wednesday", "Thursday", "Friday"] {
        user.click(day);
    }
    user.click("Leave it out");
    user.click("In a new session");
    user.click("Create it");
    let plan = created(&user);
    assert_eq!(plan.wake, strictly(cron("0 9 * * 1")));
    assert_eq!(plan.run_in, RunIn::NewSession);
}

#[gpui_kit::test]
async fn an_interval_is_a_number_and_a_unit(cx: &mut TestAppContext) {
    let mut user = about_to_create(cx).await;
    user.click("Interval");
    user.fill("Every", "0");
    user.click("Create it");
    assert!(user.sees("This has to be a number above zero"));
    user.fill("Every", "3");
    user.click("hours");
    user.click("Create it");
    let plan = created(&user);
    assert_eq!(plan.wake, at(Schedule::Every { minutes: 180 }));
}

#[gpui_kit::test]
async fn whoever_knows_cron_can_write_it(cx: &mut TestAppContext) {
    let mut user = about_to_create(cx).await;
    user.click("Cron");
    user.fill("Cron expression", "0 9 32 * *");
    user.click("Create it");
    assert!(user.sees("“32” makes no sense here"));
    user.fill("Cron expression", "0 9 1 * *");
    user.click("Create it");
    let plan = created(&user);
    assert_eq!(plan.wake, at(cron("0 9 1 * *")));
}

#[gpui_kit::test]
async fn a_bot_can_wait_for_something_on_github(cx: &mut TestAppContext) {
    let mut user = about_to_create(cx).await;
    user.click("GitHub");
    user.click("Create it");
    assert!(user.sees("Choose what it waits for"));
    user.click("Pull request: Reviewed");
    user.click("Issue: Labelled");
    user.fill("Only with the label", "bug");
    user.fill("Only the number", "#214");
    user.click("Create it");
    let plan = created(&user);
    let watch = Watch {
        project: id(1),
        events: [EventKind::PullRequestReviewed, EventKind::IssueLabeled].into(),
        label: Some("bug".into()),
        number: Some(214),
    };
    assert_eq!(plan.wake, Wake::On(watch));
}

#[gpui_kit::test]
async fn a_precheck_decides_whether_the_bot_is_woken(cx: &mut TestAppContext) {
    let mut user = about_to_create(cx).await;
    let row = user.find("Only if it is worth it").bounds();
    let off = user.find("Precheck").bounds();
    assert!(
        row.right() - off.left() < gpui_kit::px(64.),
        "off switch should stand at the right edge: row={row:?}, switch={off:?}"
    );
    user.click("Precheck");
    let row = user.find("Only if it is worth it").bounds();
    let on = user.find("Precheck").bounds();
    assert!(
        row.right() - on.left() < gpui_kit::px(64.),
        "on switch should stay at the right edge: row={row:?}, switch={on:?}"
    );
    user.click("Create it");
    assert!(user.sees("The command is missing"));
    user.fill("Command", "test -e todo.md");
    user.click("Create it");
    let plan = created(&user);
    let precheck = Precheck {
        command: "test -e todo.md".into(),
        project: id(1),
    };
    assert_eq!(plan.precheck, Some(precheck));
}

#[gpui_kit::test]
async fn what_is_missing_is_said_when_the_user_wants_to_save(cx: &mut TestAppContext) {
    let mut user = User::of(alone(), cx).await;
    user.resize(1400., 2400.);
    user.click("Automations");
    user.click("New automation");
    assert!(!user.sees("Say what the bot is to do"));
    user.click("Create it");
    assert!(user.sees("Say what the bot is to do"));
    assert_eq!(user.asked(), []);
    user.fill("What it is to do", "Look at the open pull requests.");
    assert!(!user.sees("Say what the bot is to do"));
}

#[gpui_kit::test]
async fn the_list_begins_with_what_fails_and_ends_with_what_is_paused(cx: &mut TestAppContext) {
    let mut user = at_the_page(cx).await;
    let names = user.names(Role::Button);
    let place = |name: &str| {
        let found = names.iter().position(|it| it.starts_with(name));
        found.unwrap_or_else(|| panic!("{name} is among {names:#?}"))
    };
    let order = [
        "Watch the release branch, The precheck took too long",
        "Go through the pages, Every Mon at 09:00",
        "Reviews, Reviewed, checks finished",
        "Every fifth minute, Cron */5 9-17 * * *",
    ];
    assert!(order.map(place).is_sorted());
    place("Morning look, Weekdays at 08:30");
    // The first one is on screen, and says what is wrong.
    assert!(user.sees("Watch the release branch"));
    assert!(user.sees("The precheck took too long"));
}

#[gpui_kit::test]
async fn the_next_three_times_are_shown_of_what_has_a_plan(cx: &mut TestAppContext) {
    let mut user = at_the_page(cx).await;
    let times = |user: &mut User| -> Vec<_> {
        let labels = user.names(Role::Label).into_iter();
        let is_time = |it: &String| {
            let names = ["Next: ", "After that: ", "Then: "];
            names.iter().any(|name| it.starts_with(name))
        };
        labels.filter(is_time).collect()
    };
    click_on(&mut user, "Morning look, Weekdays at 08:30");
    let planned = times(&mut user);
    assert_eq!(planned.len(), 3, "{planned:?}");
    assert!(
        planned.iter().all(|time| time.ends_with("08:30")),
        "{planned:?}"
    );
    // Another plan says what would come of it.
    user.click("Interval");
    assert_eq!(times(&mut user).len(), 4);
    user.click("Discard");

    // Nobody knows when something will happen on GitHub.
    user.click("Reviews, Reviewed, checks finished");
    assert_eq!(times(&mut user), Vec::<String>::new());
}

#[gpui_kit::test]
async fn an_automation_can_be_run_paused_and_deleted(cx: &mut TestAppContext) {
    let mut user = at_the_page(cx).await;
    user.click("Reviews, Reviewed, checks finished");
    user.click("Run it now");
    user.click("Pause");
    user.click("Delete…");
    user.click("Delete it");
    let automation = id(REVIEWS);
    assert_eq!(
        user.asked(),
        [
            AutomationCommand::RunNow(automation).into(),
            AutomationCommand::Pause {
                automation,
                paused: true
            }
            .into(),
            AutomationCommand::Delete(automation).into(),
        ]
    );
}

#[gpui_kit::test]
async fn a_changed_plan_waits_until_it_is_saved(cx: &mut TestAppContext) {
    let mut user = at_the_page(cx).await;
    click_on(&mut user, "Morning look, Weekdays at 08:30");
    assert!(!user.sees("Save"));
    user.click("Saturday");
    // The user looks at something else, and comes back.
    user.open("Overview");
    user.click("Automations");
    user.click("Save");
    match &user.asked()[..] {
        [Command::Automation(AutomationCommand::Edit { automation, plan })] => {
            assert_eq!(*automation, id(MORNING));
            assert_eq!(plan.wake, at(cron("30 8 * * 1,2,3,4,5,6")));
        }
        other => panic!("one automation is changed, and not {other:#?}"),
    }
    assert!(!user.sees("Save"));
}

#[gpui_kit::test]
async fn the_history_leads_to_the_sessions(cx: &mut TestAppContext) {
    let mut user = at_the_page(cx).await;
    click_on(&mut user, "Morning look, Weekdays at 08:30");
    assert!(user.sees("Started by you"));
    assert!(user.sees("Three pull requests wait for you.") && user.sees("48 s"));
    assert!(user.sees("Missed, because Mia was not running"));
    assert!(user.sees("Failed: the model is overloaded"));
    let first = user.see(|window| window.find_all_by_label("Open the session")[0].clone());
    user.click_at(MouseButton::Left, first.bounds().center());
    user.pause();
    let kept = user.kept("window").expect("the window remembers its panes");
    assert_eq!(
        kept["panes"]["root"],
        sample::panes(&[&[100 + ROWAN]])["root"]
    );
}

#[gpui_kit::test]
async fn the_history_shows_what_was_said_as_it_is_meant(cx: &mut TestAppContext) {
    let mut user = at_the_page(cx).await;
    let said = "All **105** tests pass, says `cargo test`.\n\nNone is slow.";
    let run = Run {
        said: Some(said.into()),
        result: RunResult::Ended {
            session: id(100 + ROWAN),
            outcome: Outcome::Completed,
        },
        ..Run::new(id(MORNING), Timestamp::now())
    };
    (user.backstage.runs).replace(HashMap::from([(id(MORNING), vec![run])]));
    click_on(&mut user, "Morning look");
    assert!(user.sees("All 105 tests pass, says cargo test."));
    user.click("Show more");
    assert!(user.sees("All 105 tests pass, says cargo test.\nNone is slow."));
}

#[gpui_kit::test]
async fn an_automation_that_asks_the_user_says_so_and_leads_there(cx: &mut TestAppContext) {
    let l = Language::EN;
    let (mut automations, _) = automations(l);
    let mut workbench = sample::workbench(l);
    let home = workbench.sessions.iter_mut();
    let mut home = home.filter(|it| it.id == id(100 + ROWAN));
    let home = home.next().expect("Rowan has a home session");
    home.state = SessionState::Asking(Dialog::Approval);
    let asks = Run {
        result: RunResult::Started(home.id),
        ..Run::new(id(MORNING), Timestamp::now())
    };
    let morning = automations.iter_mut().find(|it| it.id == id(MORNING));
    morning.expect("it is there").run = Some(asks.clone());
    workbench.automations = automations;
    let mut user = User::of(workbench, cx).await;
    (user.backstage.runs).replace(HashMap::from([(id(MORNING), vec![asks])]));
    user.resize(1400., 2400.);
    user.click("Automations");
    // It comes before all others, so it is the one that is shown.
    let waits = "Morning look, Waits for your approval";
    let names = user.names(Role::Button);
    let at = |begin: &str| names.iter().position(|name| name.starts_with(begin));
    assert!(at(waits).is_some() && at(waits) < at("Watch the release branch"));
    assert!(!user.sees("At work now") && !user.sees("at work"));
    let first = user.see(|window| window.find_all_by_label("Open the session")[0].clone());
    user.click_at(MouseButton::Left, first.bounds().center());
    user.pause();
    let kept = user.kept("window").expect("the window remembers its panes");
    let shown = sample::panes(&[&[100 + ROWAN]]);
    assert_eq!(kept["panes"]["root"], shown["root"]);
}

#[gpui_kit::test]
async fn the_user_decides_whether_what_fails_goes_on(cx: &mut TestAppContext) {
    let failing = |is_running: bool| {
        let l = Language::EN;
        let (mut automations, _) = automations(l);
        let failing = automations.iter_mut().find(|it| it.id == id(NIGHTLY));
        if is_running {
            failing.unwrap().run = Some(Run::new(id(NIGHTLY), sample::ago(0)));
        }
        Workbench {
            automations,
            ..sample::workbench(l)
        }
    };
    let mut user = User::of(failing(false), cx).await;
    assert!(user.sees("The precheck took too long"));
    user.click("Run it now");
    user.click("Pause");
    let expected: [Command; 2] = [
        AutomationCommand::RunNow(id(NIGHTLY)).into(),
        AutomationCommand::Pause {
            automation: id(NIGHTLY),
            paused: true,
        }
        .into(),
    ];
    assert_eq!(user.asked(), expected);

    user.show(Ok(failing(true)));
    user.click("Run it now");
    assert_eq!(user.asked().len(), 2, "it tries again already");
    user.click("Iris (Release manager)  ·  Watch the release branch");
    assert!(user.sees("Delete…"));
}

#[gpui_kit::test]
async fn manual_runs_explain_the_precheck_and_long_notes_unfold_in_the_history(
    cx: &mut TestAppContext,
) {
    let l = Language::EN;
    let (automations, mut runs) = automations(l);
    runs.get_mut(&id(MORNING)).unwrap()[0].said = Some(
        "Three pull requests wait for you.\n- #214 needs a benchmark check\n- #219 is ready".into(),
    );
    let workbench = Workbench {
        automations,
        ..sample::workbench(l)
    };
    let mut user = User::of(workbench, cx).await;
    user.backstage.runs.replace(runs);
    user.resize(1400., 2400.);
    user.click("Automations");
    click_on(&mut user, "Morning look, Weekdays at 08:30");

    let about_run = user.hears_about("Run it now").unwrap_or_default();
    assert!(
        about_run.to_lowercase().contains("precheck"),
        "Run it now tooltip explains that manual runs skip the precheck: {about_run:?}"
    );

    assert!(
        user.sees("Show more"),
        "multi-line run summary offers an unfold button"
    );
    user.click("Show more");
    assert!(user.sees("Show less"));
}
