//! What a user sets, and what comes of it.

extern crate gpui_kit as gpui;

#[allow(
    dead_code,
    unused_imports,
    reason = "each test program uses a part of this"
)]
mod sample;
mod user;

use std::fs;

use gpui_kit::{
    Role, TestAppContext,
    component::{ActiveTheme as _, ThemeMode},
    px,
};
use jiff::SignedDuration;
use mia_browser::{DownloadError, Fetched, NoBrowser, Program};
use mia_domain::*;
use mia_ui::Language;
use serde_json::json;
use user::User;

/// Any few letters of it are enough to recognise it.
const KEY: &str = "sk-QZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZ";

fn reveals_the_key(text: &str) -> bool {
    text.contains("QZQZ")
}

/// Someone who has come to this part of the settings, in a window so tall that nobody scrolls.
async fn in_settings<'a>(part: &str, cx: &'a mut TestAppContext) -> User<'a> {
    cx.executor().allow_parking();
    let workbench = Workbench::default();
    let mut user = User::of(workbench, cx).await;
    user.resize(1400., 4000.);
    user.press("ctrl-,");
    user.click(part);
    user
}

#[gpui_kit::test]
async fn the_part_that_is_open_can_be_seen_in_a_narrow_window(cx: &mut TestAppContext) {
    let mut user = in_settings("Bot templates", cx).await;
    user.resize(480., 700.);
    let place = user.place_in("settings", "Bot templates");
    assert!(place.x > px(0.) && place.x < px(480.), "{place:?}");
}

#[gpui_kit::test]
async fn no_part_looks_chosen_while_the_user_searches_the_settings(cx: &mut TestAppContext) {
    let mut user = in_settings("Look and language", cx).await;
    let selected_tabs = |user: &mut User, scope: &'static str| {
        user.see(|window| {
            use gpui_kit::test::TestWindowExt as _;
            window
                .within(scope)
                .find_all_by_role(Role::Tab)
                .into_iter()
                .filter(|tab| tab.selected() == Some(true))
                .filter_map(|tab| tab.label().map(str::to_owned))
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(selected_tabs(&mut user, "parts"), ["Look and language"]);

    user.fill("Search the settings", "browser");
    assert_eq!(selected_tabs(&mut user, "parts"), Vec::<String>::new());

    // In a narrow window where the parts stand in a row above the page, none looks chosen either.
    user.resize(480., 700.);
    assert_eq!(selected_tabs(&mut user, "settings"), Vec::<String>::new());

    // Clicking the same part again leaves the search and marks it once more.
    user.resize(1400., 4000.);
    user.click("Look and language");
    assert_eq!(selected_tabs(&mut user, "parts"), ["Look and language"]);

    // Mia's own LLM settings (Providers, Models, Helpers) are no longer exposed in Settings.
    let all_tabs = user.names(Role::Tab);
    for removed in ["Providers", "Models", "Helpers", "Teams"] {
        assert!(!all_tabs.contains(&removed.to_owned()), "{all_tabs:?}");
    }
}

#[gpui_kit::test]
async fn theme_and_language_change_at_once(cx: &mut TestAppContext) {
    let mut user = in_settings("Look and language", cx).await;
    user.click("Dark");
    assert_eq!(user.cx.read(|cx| cx.theme().mode), ThemeMode::Dark);
    user.click("简体中文");
    assert!(user.sees("外观和语言"));
}

#[gpui_kit::test]
async fn the_whole_of_mia_becomes_larger(cx: &mut TestAppContext) {
    let mut user = in_settings("Look and language", cx).await;
    user.click("100 %");
    user.click("125 %");
    assert!(user.sees("125 %"));
    user.press("ctrl-0");
    assert!(user.sees("100 %"));
}

#[gpui_kit::test]
async fn a_terminal_has_letters_and_shortcuts_to_the_users_liking(cx: &mut TestAppContext) {
    let mut user = in_settings("Look and language", cx).await;
    user.fill("Size of letters in a terminal", "99");
    user.press("enter");
    let problem = "This must be a whole number from 8 to 32";
    assert_eq!(user.names(Role::Alert), [problem]);
    user.fill("Size of letters in a terminal", "16");
    user.click("Keys");
    user.click("Go to Mia");
    user.pause();
    let kept = user.kept("window").unwrap();
    assert_eq!(
        (&kept["terminal_font"], &kept["takes_keys"]),
        (&json!(16), &json!(true))
    );
}

#[gpui_kit::test]
async fn mia_starts_at_login_if_the_user_wants_it(cx: &mut TestAppContext) {
    let mut user = in_settings("Start and version", cx).await;
    user.click("Start when you log in");
    assert!(user.backstage.starts_at_login.get());
    user.click("Start when you log in");
    assert!(!user.backstage.starts_at_login.get());
}

// Search

#[gpui_kit::test]
async fn any_setting_is_found_by_a_few_letters_in_either_language(cx: &mut TestAppContext) {
    let mut user = in_settings("Look and language", cx).await;
    for (words, found, there) in [
        ("colour", "Theme", "How Mia looks"),
        ("template", "Bot templates", "New template"),
        ("mirror", "Mirror", "Installed on this machine"),
    ] {
        user.fill("Search the settings", words);
        let first = user.see(|window| {
            use gpui_kit::test::TestQueryExt as _;
            let rows = window.find_all_by_role(Role::Button);
            let mut names = rows.iter().filter_map(|it| it.label().map(str::to_owned));
            names.find(|name| name.contains("Settings  ·  ") || name.ends_with(", Settings"))
        });
        let first = first.expect("something was found");
        assert!(first.starts_with(found), "{words}: {first}");
        user.press("enter");
        assert!(user.sees(there), "{words}");
    }
    user.fill("Search the settings", "zzz");
    assert!(user.sees("No setting goes by that name"));
    user.press("escape");
    assert!(user.sees("Installed on this machine"));

    // Whoever goes elsewhere no longer searches.
    user.fill("Search the settings", "zzz");
    user.click("Limits");
    assert!(user.sees("Among bots"));

    // In another language, both its own words and the English ones find the setting.
    user.cx
        .update(|cx| mia_ui::choose_language(Some(mia_ui::Language::ZH_HANS), cx));
    for (words, found) in [("深色", "主题"), ("template", "角色模板")] {
        user.fill("搜索设置", words);
        let first = user.see(|window| {
            use gpui_kit::test::TestQueryExt as _;
            let rows = window.find_all_by_role(Role::Button);
            let mut names = rows.iter().filter_map(|it| it.label().map(str::to_owned));
            names.find(|name| {
                name.contains("设置  ·  ") || name.ends_with("，设置") || name.ends_with("、设置")
            })
        });
        let first = first.expect("something was found");
        assert!(first.starts_with(found), "{words}: {first}");
    }
}

#[gpui_kit::test]
async fn the_palette_leads_to_any_setting(cx: &mut TestAppContext) {
    let mut user = in_settings("Look and language", cx).await;
    user.press("ctrl-1 ctrl-k");
    user.type_in("Bot templates");
    user.press("enter");
    assert!(user.sees("New template"));
}

// Limits

#[gpui_kit::test]
async fn limits_support_high_numbers_unlimited_toggles_and_reset_to_defaults(
    cx: &mut TestAppContext,
) {
    let mut user = in_settings("Limits", cx).await;
    let limits = |user: &User| {
        let kept = user.kept(Limits::NAME).expect("limits were kept");
        serde_json::from_value::<Limits>(kept).unwrap()
    };
    let missions = |user: &User| {
        let kept = user
            .kept(MissionSettings::NAME)
            .expect("mission settings were kept");
        serde_json::from_value::<MissionSettings>(kept).unwrap()
    };

    user.fill("Sessions at once", "64");
    user.fill("Turns without you", "50000");
    user.fill("Minutes", "10");
    user.fill("The same words again", "0");
    user.fill("Runs of an automation", "5000");
    user.fill("What a bot uses in a day", "2B");
    user.fill("Waiting for a reply", "240");

    let expected = Limits {
        sessions: Some(64),
        turns: Some(50_000),
        runs_a_day: Some(5_000),
        pair_window: SignedDuration::from_mins(10),
        repeat_window: SignedDuration::ZERO,
        tokens_per_day: Some(2_000_000_000),
        reply_within: Some(SignedDuration::from_hours(240)),
        ..Limits::default()
    };
    assert_eq!(limits(&user), expected);

    user.fill("Messages in a row", "0");
    user.press("enter");
    let problem = "This must be a whole number from 1 to 1,000,000,000";
    assert_eq!(user.names(Role::Alert), [problem]);
    assert_eq!(limits(&user), expected, "a wrong value has no effect");

    // Per-row Unlimited switch renders a visible "Unlimited" label, sets that cap to None, and
    // restores a high cap when turned back off.
    assert!(user.sees("Unlimited"));
    user.click("Unlimited: Sessions at once");
    assert_eq!(limits(&user).sessions, None);
    user.click("Unlimited: Sessions at once");
    assert_eq!(limits(&user).sessions, Limits::default().sessions);

    // Header "Unlimited all" clears every cap across both Limits and MissionLimits; "Reset defaults"
    // restores the sky-high defaults.
    user.click("Unlimited all");
    assert_eq!(limits(&user), Limits::unlimited());
    assert_eq!(missions(&user).limits, MissionLimits::unlimited());

    user.click("Reset defaults");
    assert_eq!(limits(&user), Limits::default());
    assert_eq!(missions(&user).limits, MissionLimits::default());
}

#[gpui_kit::test]
async fn a_mission_goes_as_far_as_the_user_lets_it(cx: &mut TestAppContext) {
    let mut user = in_settings("Limits", cx).await;
    let missions = |user: &User| {
        let kept = user.kept(MissionSettings::NAME);
        serde_json::from_value::<MissionSettings>(kept.expect("something was kept")).unwrap()
    };
    user.fill("Members at once", "32");
    user.fill("Turns of all members", "25000");
    user.fill("What a mission uses", "500M");
    user.fill("How long it goes on", "336");
    let limits = MissionLimits {
        members: Some(32),
        turns: Some(25_000),
        tokens: Some(500_000_000),
        time: Some(SignedDuration::from_hours(336)),
    };
    assert_eq!(missions(&user).limits, limits);

    user.fill("Members at once", "0");
    user.press("enter");
    let problem = "This must be a whole number from 1 to 1,000,000,000";
    assert_eq!(user.names(Role::Alert), [problem]);
    assert_eq!(missions(&user).limits, limits, "nonsense changes nothing");

    user.click("Unlimited: What a mission uses");
    assert_eq!(missions(&user).limits.tokens, None);
    user.click("Unlimited: What a mission uses");
    assert_eq!(
        missions(&user).limits.tokens,
        MissionLimits::default().tokens
    );
}

// Agents

fn agent_settings(user: &User) -> AgentSettings {
    let kept = user.kept(AgentSettings::NAME).expect("something was kept");
    serde_json::from_value(kept).unwrap()
}

const CLAUDE: &str = "Claude Code, 2.1.357  ·  /usr/bin/claude, Ready";

#[gpui_kit::test]
async fn an_agent_that_is_missing_leads_to_its_own_guide(cx: &mut TestAppContext) {
    let mut user = in_settings("Agents", cx).await;
    assert!(user.sees(CLAUDE));
    user.click("Pi, pi, Not installed");
    user.click("How to install it");
    let guide = user.cx.opened_url();
    assert_eq!(guide.as_deref(), Some("https://example.com/pi"));

    let installed = Installation {
        program: "/usr/bin/pi".into(),
        version: Some(Version(1, 11, 0)),
    };
    user.backstage.agents.borrow_mut()[2].found = Ok(installed);
    user.click("Look again");
    assert!(user.sees("1.11.0  ·  /usr/bin/pi"));
}

#[gpui_kit::test]
async fn a_blocked_agent_is_offered_only_where_it_can_be_unblocked(cx: &mut TestAppContext) {
    let mut user = in_settings("Agents", cx).await;
    user.click("Use Claude Code");
    let blocked = |user: &User| {
        let agents = agent_settings(user).agents;
        let blocked = agents.into_iter().filter(|(_, it)| it.blocked);
        blocked.map(|(id, _)| id.0).collect::<Vec<_>>()
    };
    assert_eq!(blocked(&user), ["claude"]);
    user.click("First installed");
    assert!(user.sees("Codex") && !user.sees("Claude Code"));
    user.press("escape");
    user.click("Claude Code, claude, Blocked");
    assert!(
        user.sees("You have blocked Claude Code. Mia starts it for nothing and offers it nowhere.")
    );
    user.click("Unblock");
    assert_eq!(blocked(&user), [""; 0]);
    user.pause();
    assert!(user.sees("2.1.357  ·  /usr/bin/claude"));

    user.click("Agents");
    user.click("Use Claude Code");
    user.click("Use Claude Code");
    assert_eq!(blocked(&user), [""; 0]);
    user.pause();
    assert!(user.sees(CLAUDE));
}

#[gpui_kit::test]
async fn what_is_usual_for_an_agent_is_kept_at_once(cx: &mut TestAppContext) {
    let mut user = in_settings("Agents", cx).await;
    user.click("First installed");
    user.click("Codex");
    user.click_in("Shown as", "Terminal");
    let claude = AgentId("claude".into());
    let mut expected = AgentSettings {
        mode: Mode::Terminal,
        default: Some(AgentId("codex".into())),
        ..AgentSettings::default()
    };
    assert_eq!(agent_settings(&user), expected);

    user.click(CLAUDE);
    assert!(!user.sees("Default (Terminal)"));
    user.click_in("Shown as", "Chat");
    user.click("Model");
    user.click("Sonnet");
    user.click("Edits files freely, Asks only before it runs a command");
    let mut preferences = AgentPreferences {
        mode: Some(Mode::Chat),
        permission: PermissionMode::AcceptEdits,
        selection: Selection {
            model: Some("sonnet".into()),
            ..Selection::default()
        },
        ..AgentPreferences::default()
    };
    expected.agents.insert(claude.clone(), preferences.clone());
    assert_eq!(agent_settings(&user), expected);

    // As it is usual again, it goes along when that changes.
    user.click_in("Shown as", "Terminal");
    preferences.mode = None;
    expected.agents.insert(claude, preferences);
    assert_eq!(agent_settings(&user), expected);
}

#[gpui_kit::test]
async fn a_program_is_named_by_its_whole_path(cx: &mut TestAppContext) {
    let mut user = in_settings("Agents", cx).await;
    user.click(CLAUDE);
    user.fill("Path", "bin/claude");
    user.press("enter");
    let problem = "Write the whole path, beginning with /";
    assert_eq!(user.names(Role::Alert), [problem]);
    assert_eq!(user.kept(AgentSettings::NAME), None);

    let missing = Obstacle::NotInstalled("/opt/claude".into());
    user.backstage.agents.borrow_mut()[0].found = Err(missing);
    user.fill("Path", "/opt/claude");
    let claude = AgentId("claude".into());
    let program = |user: &User| {
        let agents = agent_settings(user).agents;
        agents.get(&claude).and_then(|it| it.program.clone())
    };
    assert_eq!(program(&user), Some("/opt/claude".into()));
    // The user may still be typing.
    assert!(user.sees("Looking for it…"));
    user.pause();
    assert!(user.sees("There is no program at this path"));
    user.fill("Path", "");
    assert_eq!(program(&user), None);
}

#[gpui_kit::test]
async fn any_program_can_be_added_as_an_agent(cx: &mut TestAppContext) {
    let mut user = in_settings("Agents", cx).await;
    user.click("Add an agent");
    user.click("Add");
    assert_eq!(user.names(Role::Alert), ["Fill this in"; 2]);
    user.fill("Name", "Claude Code");
    user.fill("Program", "bin/mine");
    user.click("Add");
    let problems = [
        "Something else has this name",
        "Write the whole path, beginning with /",
    ];
    assert_eq!(user.names(Role::Alert), problems);
    assert_eq!(user.kept(AgentSettings::NAME), None);

    user.fill("Name", "Mine");
    user.fill("Program", "mine");
    user.fill("Arguments", "acp\n--model=small one\n");
    user.click("Add");
    let custom = |user: &User| agent_settings(user).custom;
    let mut mine = CustomAgent {
        id: custom(&user)[0].id.clone(),
        name: "Mine".into(),
        program: "mine".into(),
        arguments: vec!["acp".into(), "--model=small one".into()],
        mode: Mode::Chat,
    };
    assert_eq!(custom(&user), [mine.clone()]);
    assert!(user.sees("Looking for it…"));
    user.pause();
    assert!(user.sees("It answers  ·  /usr/bin/mine"));
    assert!(user.sees("Asks first, Before it changes a file or runs a command"));

    user.click_in("Shown as", "Terminal");
    user.fill("Arguments", "");
    mine.mode = Mode::Terminal;
    mine.arguments.clear();
    assert_eq!(custom(&user), [mine]);
    user.pause();
    assert!(user.sees("/usr/bin/mine"));
    assert!(user.sees("Only the agent itself decides that"));

    user.click("Agents");
    assert!(user.sees("Mine, /usr/bin/mine, Ready"));
}

#[gpui_kit::test]
async fn an_added_agent_that_does_not_answer_says_so_and_can_be_removed(cx: &mut TestAppContext) {
    let mut user = in_settings("Agents", cx).await;
    let refused = Refused::Agent(Obstacle::Refused("mine: unknown option".into()));
    user.backstage.added.borrow_mut().1 = Err(refused);
    user.click("Add an agent");
    user.fill("Name", "Mine");
    user.fill("Program", "mine");
    user.click("Add");
    user.pause();
    let [said] = &user.names(Role::Alert)[..] else {
        panic!("{}", user.everything());
    };
    assert!(said.contains("mine: unknown option"), "{said}");

    user.click("Agents");
    user.click("First installed");
    user.click("Mine");
    user.click("Mine, /usr/bin/mine, Ready");
    user.click("Remove Mine…");
    user.click("Remove Mine");
    user.wait_to_see("Add an agent");
    assert_eq!(agent_settings(&user), AgentSettings::default());
    assert!(!user.sees("Mine, /usr/bin/mine, Ready"));
}

#[gpui_kit::test]
async fn a_secret_variable_goes_to_the_keyring_and_a_plain_one_to_the_settings(
    cx: &mut TestAppContext,
) {
    let mut user = in_settings("Agents", cx).await;
    user.click(CLAUDE);
    user.fill("Variable", "2 fast");
    user.click("Add the variable");
    let problem = "Use letters, digits and _, and no digit first";
    assert_eq!(user.names(Role::Alert), [problem]);

    let claude = AgentId("claude".into());
    let environment = |user: &User| agent_settings(user).agents[&claude].environment.clone();
    user.fill("Variable", "TOKEN");
    user.fill("Value", KEY);
    assert!(!reveals_the_key(&user.everything()));
    user.click("Add the variable");
    user.wait_to_see("In the system keyring");
    assert!(!reveals_the_key(&user.everything()));
    assert_eq!(environment(&user)["TOKEN"], Variable::Secret);
    let stored = |user: &User| {
        user.backstage
            .secrets
            .borrow()
            .variables
            .get(&(claude.clone(), "TOKEN".into()))
            .cloned()
    };
    assert_eq!(stored(&user).as_deref(), Some(KEY));

    user.click("Keep the value secret");
    user.fill("Variable", "PLACE");
    user.fill("Value", "over there");
    user.press("enter");
    assert!(user.sees("over there"));
    let place = Variable::Text("over there".into());
    assert_eq!(environment(&user)["PLACE"], place);

    user.click("Remove TOKEN");
    assert!(!environment(&user).contains_key("TOKEN"));
    user.wait(|user| stored(user).is_none());
}

#[gpui_kit::test]
async fn entering_a_secret_variable_again_under_the_same_name_makes_the_agent_ready_at_once(
    cx: &mut TestAppContext,
) {
    let claude = AgentId("claude".into());
    let mut agents = AgentSettings::default();
    let mut preferences = AgentPreferences::default();
    preferences
        .environment
        .insert("TOKEN".into(), Variable::Secret);
    agents.agents.insert(claude.clone(), preferences);
    let mut workbench = Workbench::default();
    workbench
        .settings
        .insert("window".into(), json!({ "language": "English" }));
    workbench.settings.insert(
        AgentSettings::NAME.into(),
        serde_json::to_value(agents).unwrap(),
    );

    let backstage = sample::Backstage::default();
    backstage
        .secrets
        .borrow_mut()
        .needed_variables
        .insert(claude, vec!["TOKEN".into()]);
    let mut user = User::with(Ok(std::sync::Arc::new(workbench)), backstage, cx).await;
    user.resize(1400., 4000.);
    user.press("ctrl-,");
    user.click("Agents");
    user.click("Claude Code, The value of TOKEN is no longer in the keyring, Cannot be used");
    assert!(user.sees("The value of TOKEN is no longer in the keyring"));

    // Entering TOKEN again under the same name refreshes the agent without pressing "Look again".
    user.fill("Variable", "TOKEN");
    user.fill("Value", KEY);
    user.click("Add the variable");
    user.wait_to_see("2.1.357  ·  /usr/bin/claude");
    assert!(!user.sees("The value of TOKEN is no longer in the keyring"));
    assert!(!reveals_the_key(&user.everything()));
}

// The browser

/// mia looks for a browser again when anything about it is set.
fn now_finds(found: Result<Program, NoBrowser>, user: &mut User) {
    user.backstage.browser.finds(found);
    let mut workbench = user.workbench();
    let settings = json!(BrowserSettings::default());
    (workbench.settings).insert(BrowserSettings::NAME.into(), settings);
    user.show(Ok(workbench));
}

fn browser_settings(user: &User) -> BrowserSettings {
    let kept = user.kept(BrowserSettings::NAME);
    serde_json::from_value(kept.expect("something was kept")).unwrap()
}

#[gpui_kit::test]
async fn logins_last_in_the_projects_that_the_user_chooses(cx: &mut TestAppContext) {
    let mut user = User::of(sample::workbench(Language::EN), cx).await;
    user.resize(1400., 4000.);
    user.press("ctrl-,");
    user.click("Browser");
    user.click("Keep logins in stream-kit");
    let expected = ProjectCommand::KeepLogins {
        project: sample::id(2),
        keep: true,
    };
    assert_eq!(user.asked(), [expected.into()]);
}

#[gpui_kit::test]
async fn the_page_of_the_browser_says_which_one_it_is(cx: &mut TestAppContext) {
    let mut user = in_settings("Browser", cx).await;
    assert!(user.sees("Installed on this machine"));
    assert!(user.sees("/usr/bin/google-chrome-stable"));
    assert!(!user.sees("Look for one"), "the system keeps it up to date");

    user.click("Choose a browser…");
    (user.cx).simulate_path_prompt_response(|_| Some(vec!["/opt/chrome".into()]));
    user.cx.run_until_parked();
    let chosen = browser_settings(&user).program;
    assert_eq!(chosen, Some("/opt/chrome".into()));

    let gone = NoBrowser::ChosenMissing("/opt/chrome".into());
    now_finds(Err(gone), &mut user);
    assert!(user.sees("The browser you have chosen is gone"));
    user.click("Let Mia find one");
    assert_eq!(browser_settings(&user).program, None);
}

#[gpui_kit::test]
async fn a_browser_is_downloaded_when_there_is_none(cx: &mut TestAppContext) {
    let mut user = in_settings("Browser", cx).await;
    assert!(!user.sees("Download Chrome for Testing"), "there is one");
    let missing = NoBrowser::NotFound {
        looked_for: vec!["google-chrome".into(), "chromium".into()],
    };
    now_finds(Err(missing), &mut user);
    assert!(user.sees("No browser found") && user.sees("chromium"));

    let browser = user.backstage.browser.clone();
    user.click("Download Chrome for Testing");
    let part = Fetched::Part {
        bytes: 52_000_000,
        total: 208_000_000,
    };
    assert!(browser.fetches(part.clone()));
    user.cx.run_until_parked();
    assert!(user.sees("52 of 208 MB"));
    user.click("Cancel");
    assert!(!browser.fetches(part), "nobody waits for it");

    user.click("Download Chrome for Testing");
    let full = DownloadError::Storage("no space left".into());
    browser.fetches(Fetched::Done(Err(full)));
    user.cx.run_until_parked();
    assert_eq!(
        user.names(Role::Alert),
        ["The download could not be stored: no space left"]
    );

    user.click("Download Chrome for Testing");
    let program = sample::downloaded("150.0");
    browser.finds(Ok(program.clone()));
    browser.fetches(Fetched::Done(Ok(program)));
    user.cx.run_until_parked();
    assert!(user.sees("Chrome for Testing 150.0, downloaded by Mia"));
    assert_eq!(user.names(Role::Alert), [""; 0]);
}

#[gpui_kit::test]
async fn a_newer_version_of_the_browser_is_downloaded(cx: &mut TestAppContext) {
    let mut user = in_settings("Look and language", cx).await;
    let browser = user.backstage.browser.clone();
    now_finds(Ok(sample::downloaded("150.0")), &mut user);
    user.click("Browser");
    user.click("Look for one");
    assert!(user.sees("This is the newest"));

    let reason = "no route to host";
    browser.offers(Err(DownloadError::Unreachable(reason.into())));
    user.click("Look for one");
    assert_eq!(user.names(Role::Alert).len(), 1);
    assert!(user.names(Role::Alert)[0].contains(reason));
    assert!(!user.sees("This is the newest"));

    browser.offers(Ok(Some("151.0".into())));
    user.click("Look for one");
    user.click("Download 151.0");
    let part = Fetched::Part {
        bytes: 52_000_000,
        total: 208_000_000,
    };
    assert!(browser.fetches(part));
    user.cx.run_until_parked();
    assert!(user.sees("52 of 208 MB"));
    assert!(!user.sees("Download 151.0"));
    browser.finds(Ok(sample::downloaded("151.0")));
    browser.fetches(Fetched::Done(Ok(sample::downloaded("151.0"))));
    user.cx.run_until_parked();
    assert!(user.sees("/home/you/.mia/browser/151.0/chrome"));
    assert!(user.sees("Look for one"));
}

#[gpui_kit::test]
async fn a_browser_can_come_from_a_mirror_that_nobody_can_listen_in_on(cx: &mut TestAppContext) {
    let mut user = in_settings("Browser", cx).await;
    for wrong in ["http://mirror.example/versions.json", "https://", "mirror"] {
        user.fill("Mirror", wrong);
        user.press("enter");
        let [problem] = &user.names(Role::Alert)[..] else {
            panic!("{wrong} is taken");
        };
        assert!(problem.starts_with("Write an address that begins with https://."));
        assert_eq!(user.kept(BrowserSettings::NAME), None);
    }
    user.fill("Mirror", "https://mirror.example/versions.json");
    assert_eq!(user.names(Role::Alert), [""; 0]);
    assert_eq!(
        browser_settings(&user).mirror.as_deref(),
        Some("https://mirror.example/versions.json")
    );
    user.fill("Mirror", "");
    assert_eq!(browser_settings(&user), BrowserSettings::default());
}

// The user

fn user_settings(user: &User) -> UserSettings {
    let kept = user.kept(UserSettings::NAME);
    serde_json::from_value(kept.expect("something was kept")).unwrap()
}

#[gpui_kit::test]
async fn the_user_has_a_name_and_a_picture(cx: &mut TestAppContext) {
    let mut user = in_settings("Name and picture", cx).await;
    assert!(user.sees("/home/you/.mia"));
    user.fill("Name", "Lin");
    assert_eq!(user_settings(&user).name.as_deref(), Some("Lin"));

    let folder = tempfile::tempdir().unwrap();
    let letter = folder.path().join("letter.txt");
    fs::write(&letter, "Dear Lin").unwrap();
    user.click("Choose a picture…");
    (user.cx).simulate_path_prompt_response(|_| Some(vec![letter]));
    let problem = "This is no picture that Mia knows. Take a PNG, JPEG or WebP.";
    user.wait(|user| user.names(Role::Alert) == [problem]);
    assert_eq!(user_settings(&user).picture, None);

    let photograph = folder.path().join("me.png");
    let grey = image::Rgb([90, 90, 90]);
    let image = image::RgbImage::from_pixel(400, 300, grey);
    image.save(&photograph).unwrap();
    user.click("Choose a picture…");
    (user.cx).simulate_path_prompt_response(|_| Some(vec![photograph]));
    user.wait_to_see("Remove the picture");
    let id = user_settings(&user).picture.unwrap();
    let kept = user.kept_pictures();
    let (_, kept) = kept.iter().find(|(kept, _)| *kept == id).unwrap();
    let kept = image::load_from_memory(kept.content()).unwrap();
    assert_eq!((kept.width(), kept.height()), (300, 300));
    assert_eq!(user.names(Role::Alert), [""; 0]);
    assert_eq!(user_settings(&user).name.as_deref(), Some("Lin"));

    user.click("Remove the picture");
    assert_eq!(user_settings(&user).picture, None);
    user.fill("Name", "");
    assert_eq!(user_settings(&user), UserSettings::default());
}

// Notifications

#[gpui_kit::test]
async fn the_user_says_what_the_desktop_calls_them_for(cx: &mut TestAppContext) {
    let mut user = in_settings("Notifications", cx).await;
    let kept = |user: &User| {
        let kept = user.kept(NoticeSettings::NAME).expect("it was kept");
        serde_json::from_value::<NoticeSettings>(kept).unwrap()
    };
    user.click("Finished work");
    let without_changes = NoticeSettings {
        changes: false,
        ..NoticeSettings::default()
    };
    assert_eq!(kept(&user), without_changes);
    user.click("Finished work");
    assert_eq!(kept(&user), NoticeSettings::default());
}

// Keys

#[gpui_kit::test]
async fn a_shortcut_gets_the_keys_that_the_user_presses(cx: &mut TestAppContext) {
    let mut user = in_settings("Keys", cx).await;
    let searches_with = |keys: &str, user: &mut User| {
        user.press(keys);
        let is_open = user.sees("Waits for you, Go to");
        if is_open {
            user.press("escape");
        }
        is_open
    };
    assert!(searches_with("ctrl-k", &mut user));

    user.click("Search and commands, Keys: Ctrl K");
    assert!(user.sees("Search and commands, Keys: Press the keys…"));
    user.press("ctrl-u");
    assert!(user.sees("Search and commands, Keys: Ctrl U"));
    assert!(!searches_with("ctrl-k", &mut user), "nobody has them now");
    assert!(searches_with("ctrl-u", &mut user));

    // Keys that mean something already stay what they are.
    for (keys, problem) in [
        ("ctrl-q", "These keys belong to “Quit Mia” already"),
        (
            "j",
            "These keys would write something. Hold Ctrl, Alt or Super with them.",
        ),
        ("ctrl-2", "Ctrl with a number leads to a project"),
        (
            "ctrl-c",
            "These keys do something in texts, lists, pages or terminals already",
        ),
    ] {
        user.click("Search and commands, Keys: Ctrl U");
        user.press(keys);
        assert_eq!(user.names(Role::Alert), [problem]);
        assert!(user.sees("Search and commands, Keys: Ctrl U"));
    }

    user.click("Search and commands, Keys: Ctrl U");
    user.press("escape");
    assert!(user.sees("Search and commands, Keys: Ctrl U"));
    assert_eq!(user.names(Role::Alert), [""; 0]);

    user.pause();
    let kept = &user.kept("window").unwrap()["keys"];
    let expected = json!({"Search": {"short": "ctrl-u", "anywhere": "ctrl-shift-k"}});
    assert_eq!(*kept, expected);

    user.click("Usual keys for Search and commands");
    assert!(searches_with("ctrl-k", &mut user));
}

#[gpui_kit::test]
async fn a_shortcut_can_do_without_keys(cx: &mut TestAppContext) {
    let mut user = in_settings("Keys", cx).await;
    user.click("Side panel, Also in a terminal: Ctrl Shift B");
    user.press("backspace");
    assert!(user.sees("Side panel, Also in a terminal: None"));
}

#[gpui_kit::test]
async fn chosen_keys_are_there_when_the_window_opens_again(cx: &mut TestAppContext) {
    let keys = json!({"Settings": {"short": "f9", "anywhere": null}});
    let memory = json!({"language": "English", "keys": keys});
    let mut user = User::who_remembers(memory, Workbench::default(), cx).await;
    user.press("ctrl-,");
    assert!(!user.sees("Look and language"));
    user.press("f9");
    assert!(user.sees("Look and language"));
}

// Bot templates

fn kept_templates(user: &User) -> TemplateSettings {
    let kept = user
        .kept(TemplateSettings::NAME)
        .expect("template settings were kept");
    serde_json::from_value(kept).unwrap()
}

#[gpui_kit::test]
async fn builtin_templates_group_by_duty_localize_positions_and_preview_english_instructions(
    cx: &mut TestAppContext,
) {
    let mut user = in_settings("Bot templates", cx).await;
    let everything = user.everything();
    for position in [
        "Tech lead",
        "Architect",
        "Researcher",
        "Spec analyst",
        "Issue sorter",
        "Engineer",
        "Frontend engineer",
        "Backend engineer",
        "Systems engineer",
        "DevOps engineer",
        "Docs keeper",
        "Release manager",
        "Reviewer",
        "Design critic",
        "QA engineer",
        "Bug hunter",
        "Acceptance auditor",
        "Security auditor",
    ] {
        assert!(everything.contains(position), "missing built-in {position}");
    }

    // Expand verbatim English instructions preview (with localized duty manner cue), then switch UI
    // language to Simplified Chinese.
    user.click("Show instructions: Frontend engineer");
    assert!(user.sees("Hide instructions: Frontend engineer"));
    assert!(
        user.everything()
            .contains(Language::EN.what_changing_means()),
        "expanded template must explain its duty manner"
    );

    user.cx
        .update(|cx| mia_ui::choose_language(Some(Language::ZH_HANS), cx));
    let zh = user.everything();
    for zh_position in [
        "技术领队",
        "架构师",
        "需求分析师",
        "后端工程师",
        "运维工程师",
        "验收审计员",
        "前端工程师",
        "安全审计员",
    ] {
        assert!(zh.contains(zh_position), "missing localized {zh_position}");
    }
    assert!(
        zh.contains(Language::ZH_HANS.what_changing_means()),
        "expanded duty manner cue must localize with UI language"
    );
    let frontend_identity = builtin_template("frontend-engineer")
        .expect("frontend-engineer exists")
        .identity;
    let first_line = frontend_identity.lines().next().unwrap().trim();
    assert!(
        zh.contains(first_line),
        "expanded Identity preview must stay verbatim English across language switches"
    );
}

#[gpui_kit::test]
async fn per_template_agent_and_model_overrides_support_individual_and_one_click_reset(
    cx: &mut TestAppContext,
) {
    let mut user = in_settings("Bot templates", cx).await;

    // Override Frontend engineer to Claude Code + Sonnet.
    user.click_in(
        "template-frontend-engineer",
        "Preferred agent and model: Default (auto-assigned)",
    );
    user.click("Claude Code");
    user.click("Model");
    user.click("Sonnet");
    user.press("escape");

    let kept = kept_templates(&user);
    assert_eq!(
        kept.language, None,
        "template edits must not freeze language"
    );
    assert_eq!(
        kept.agent_for("frontend-engineer"),
        Some(&AgentChoice {
            agent: AgentId("claude".into()),
            selection: Selection {
                model: Some("sonnet".into()),
                ..Selection::default()
            },
        })
    );

    // Override Reviewer to Codex as well.
    user.click_in(
        "template-reviewer",
        "Preferred agent and model: Default (auto-assigned)",
    );
    user.click("Codex");
    user.press("escape");
    assert!(
        kept_templates(&user)
            .agent_for("frontend-engineer")
            .is_some()
    );
    assert!(kept_templates(&user).agent_for("reviewer").is_some());

    // Per-template "Reset to default" resets only Frontend engineer.
    user.click("Reset to default: Frontend engineer");
    let after_one = kept_templates(&user);
    assert!(after_one.agent_for("frontend-engineer").is_none());
    assert!(after_one.agent_for("reviewer").is_some());

    // Header "Reset all to default" clears all remaining agent/model overrides in one click.
    user.click("Reset all to default");
    assert!(!kept_templates(&user).has_overrides());
}

#[gpui_kit::test]
async fn custom_templates_and_custom_duties_are_created_edited_and_removed(
    cx: &mut TestAppContext,
) {
    let mut user = in_settings("Bot templates", cx).await;

    // Add a custom duty first.
    user.click("Add a duty");
    user.click("Add");
    assert_eq!(user.names(Role::Alert), ["Fill this in"; 2]);
    user.fill("Name", "Review");
    user.fill("Instructions", "Translate every new text.");
    user.click("Add");
    assert_eq!(user.names(Role::Alert), ["Something else has this name"]);
    user.fill("Name", "Translate");
    user.click("Judges, Says whether the work of others is good");
    user.click("Add");

    let mission_settings: MissionSettings =
        serde_json::from_value(user.kept(MissionSettings::NAME).unwrap()).unwrap();
    assert_eq!(mission_settings.duties.len(), 1);
    let custom_duty_id = mission_settings.duties[0].id;

    // Create a custom role template using that custom duty and a preferred agent.
    user.click("New template");
    user.click("Create template");
    assert_eq!(user.names(Role::Alert), ["Fill this in"; 3]);

    user.fill("Position", "Tech lead");
    user.fill("When to bring it in", "Translates UI catalogues cleanly.");
    user.fill("Instructions", "You keep all four Fluent locales complete.");
    user.click("Create template");
    assert_eq!(user.names(Role::Alert), ["Something else has this name"]);

    user.fill("Position", "Localization Specialist");
    user.click("Build");
    user.choose("Translate");
    user.click("Preferred agent and model: Default (auto-assigned)");
    user.click("Codex");
    user.press("escape");
    user.click("Create template");

    let created = kept_templates(&user);
    assert_eq!(created.custom().len(), 1);
    let tpl = &created.custom()[0];
    assert_eq!(tpl.position, "Localization Specialist");
    assert_eq!(tpl.duty, Duty::Custom(custom_duty_id));
    assert_eq!(
        tpl.agent.as_ref().map(|a| a.agent.0.as_str()),
        Some("codex")
    );

    // Edit and remove the custom template.
    user.click("Edit: Localization Specialist");
    user.fill(
        "When to bring it in",
        "Translates every Fluent catalogue and checks keys.",
    );
    assert_eq!(
        kept_templates(&user).custom()[0].job,
        "Translates every Fluent catalogue and checks keys."
    );
    user.click("Remove Localization Specialist…");
    user.click("Remove Localization Specialist");
    assert!(kept_templates(&user).custom().is_empty());

    // Remove the custom duty too.
    user.click("Edit Translate, Translate every new text.");
    user.click("Remove Translate…");
    user.click("Remove Translate");
    let after_duty: MissionSettings =
        serde_json::from_value(user.kept(MissionSettings::NAME).unwrap()).unwrap();
    assert!(after_duty.duties.is_empty());
}

#[gpui_kit::test]
async fn other_devices_shows_warning_turns_on_pairs_and_turns_away_a_device(
    cx: &mut TestAppContext,
) {
    let mut user = User::of(sample::workbench(Language::EN), cx).await;
    user.backstage
        .remote
        .borrow_mut()
        .devices
        .push(PairedDevice {
            id: uuid::Uuid::from_u128(42).into(),
            name: "Laptop".into(),
            paired_at: jiff::Timestamp::now(),
            last_seen: Some(jiff::Timestamp::now()),
            connected: true,
        });
    user.click("Settings");
    user.click("Other devices");

    let text = user.everything();
    assert!(
        text.contains("Whoever has a paired device can do with this machine whatever you can"),
        "{text}"
    );
    assert!(text.contains("Turn on access above before pairing a device."));

    user.click("Allow paired devices");
    assert!(user.backstage.remote.borrow().enabled);
    assert!(user.everything().contains("198.51.100.12:7443"));

    user.click("Your own proxy on this machine");
    assert_eq!(user.backstage.remote.borrow().tls, RemoteTls::Proxy);
    assert!(user.everything().contains("127.0.0.1:7443"));

    user.click("Mia’s own certificate");
    assert_eq!(user.backstage.remote.borrow().tls, RemoteTls::Own);

    user.click("Pair a device");
    assert!(user.everything().contains("mia1-test-one-time-code"));
    assert!(user.sees("Scan it with Mia on your phone"));
    let scannable = user.find("Pairing code to scan").bounds().size;
    assert!(scannable.width >= px(180.) && scannable.width == scannable.height);
    user.click("Cancel");
    assert!(!user.sees("Pairing code to scan"));

    assert!(user.everything().contains("Laptop"));
    user.click("Turn away");
    assert!(user.backstage.remote.borrow().devices.is_empty());
    assert!(user.everything().contains("No device is paired yet."));
}

#[gpui_kit::test]
async fn settings_you_manages_global_memory_and_templates_manage_universal_role_memory(
    cx: &mut TestAppContext,
) {
    let mut user = in_settings("Name and picture", cx).await;
    assert!(user.sees("Global memory"));

    user.fill("Add a memory note…", "Prefer concise Rust diffs.");
    user.press("enter");
    assert!(user.asked().iter().any(|cmd| matches!(
        cmd,
        Command::Memory(MemoryCommand::Upsert {
            scope: MemoryScope::Global,
            tier: MemoryTier::LongTerm,
            content,
            ..
        }) if content == "Prefer concise Rust diffs."
    )));
    assert!(user.everything().contains("Prefer concise Rust diffs."));

    user.click("Bot templates");
    user.click("Show instructions: Frontend engineer");
    assert!(user.sees("Role memory"));
    user.fill(
        "Add a memory note…",
        "Keep CSS tokens aligned with theme palette.",
    );
    user.press("enter");
    assert!(user.asked().iter().any(|cmd| matches!(
        cmd,
        Command::Memory(MemoryCommand::Upsert {
            scope: MemoryScope::Role {
                template_id,
                project: None,
            },
            tier: MemoryTier::LongTerm,
            content,
            ..
        }) if template_id == "frontend-engineer"
            && content == "Keep CSS tokens aligned with theme palette."
    )));
    assert!(
        user.everything()
            .contains("Keep CSS tokens aligned with theme palette.")
    );
}

#[gpui_kit::test]
async fn builtin_templates_can_be_disabled_re_enabled_and_duplicated_as_custom(
    cx: &mut TestAppContext,
) {
    let mut user = in_settings("Bot templates", cx).await;

    // Tech lead stays always enabled and never offers a disable switch.
    assert!(!user.sees("Enabled: Tech lead"));
    assert!(user.sees("Enabled: Frontend engineer"));

    // Disable Frontend engineer, verify persisted settings and UI badge, then reset it back.
    user.click("Enabled: Frontend engineer");
    assert!(kept_templates(&user).is_disabled("frontend-engineer"));
    assert!(user.everything().contains("Disabled"));

    user.click("Reset to default: Frontend engineer");
    assert!(!kept_templates(&user).is_disabled("frontend-engineer"));

    // Disable Docs keeper and clear via header "Reset all to default".
    user.click("Enabled: Docs keeper");
    assert!(kept_templates(&user).is_disabled("docs-keeper"));
    user.click("Reset all to default");
    assert!(!kept_templates(&user).has_overrides());

    // Duplicate Backend engineer into an editable custom template.
    user.click("Duplicate: Backend engineer");
    assert!(user.sees("Create template"));
    user.click("Create template");

    let created = kept_templates(&user);
    assert_eq!(created.custom().len(), 1);
    let copy = &created.custom()[0];
    assert_eq!(copy.position, "Backend engineer copy");
    assert_eq!(copy.duty, Duty::Build);
    assert!(!copy.builtin);
    assert_eq!(
        copy.identity,
        builtin_template("backend-engineer").unwrap().identity
    );
}

#[gpui_kit::test]
async fn settings_templates_manage_both_universal_and_project_scoped_role_memory(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let mut user = User::of(sample::workbench(Language::EN), cx).await;
    user.resize(1400., 4000.);
    user.press("ctrl-,");
    user.click("Bot templates");

    user.click("Show instructions: Backend engineer");
    assert!(user.sees("Memory scope: All projects"));

    user.fill("Add a memory note…", "Use parameterized SQL queries.");
    user.press("enter");
    assert!(user.asked().iter().any(|cmd| matches!(
        cmd,
        Command::Memory(MemoryCommand::Upsert {
            scope: MemoryScope::Role {
                template_id,
                project: None,
            },
            content,
            ..
        }) if template_id == "backend-engineer" && content == "Use parameterized SQL queries."
    )));

    // Switch role memory scope to trusted project `shop-web` and record a project-specific note.
    user.click("Memory scope: All projects");
    user.click("shop-web");
    assert!(user.sees("Memory scope: shop-web"));

    user.fill("Add a memory note…", "Run migrations via sqlx before boot.");
    user.press("enter");
    let shop_id = sample::workbench(Language::EN).projects[0].id;
    assert!(user.asked().iter().any(|cmd| matches!(
        cmd,
        Command::Memory(MemoryCommand::Upsert {
            scope: MemoryScope::Role {
                template_id,
                project: Some(project),
            },
            content,
            ..
        }) if template_id == "backend-engineer"
            && *project == shop_id
            && content == "Run migrations via sqlx before boot."
    )));
}
