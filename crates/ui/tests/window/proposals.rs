//! A mission before it begins: what the user wishes, and the card with what the bot proposes.

use std::sync::Arc;

use gpui_kit::{Role, TestAppContext, test::TestWindowExt as _};
use jiff::SignedDuration;
use mia_domain::*;
use mia_ui::Language;
use serde_json::json;

use crate::{
    sample::{self, Backstage, CELIA, Script, id, says},
    user::User,
};

/// The mission that the bot proposes, and its goal.
const MISSION: u128 = 15;
const SWARM: &str =
    "Swarm, Everybody works together on one board\nFor much that can be done side by side";
/// Where the bot and the user talk.
const HOME: u128 = 100 + CELIA;

/// Someone who looks at the Home of a bot that has proposed a mission of this formation.
async fn proposed(formation: Formation, cx: &mut TestAppContext) -> User<'_> {
    let mut workbench = sample::proposed(Language::EN);
    let terms = &mut workbench.proposals[0].terms;
    terms.formation = formation;
    match formation {
        Formation::Orchestrator | Formation::Swarm => {}
        Formation::Teamwork => terms.brief = Some(brief()),
        Formation::Workflow => terms.script = Some("log(\"Five parts\")".into()),
    }
    at_home(workbench, cx).await
}

fn brief() -> Brief {
    let requirement = |text: &str, check: &str| Requirement {
        text: text.into(),
        check: check.into(),
    };
    Brief {
        requirements: vec![
            requirement("There is one error type.", "The old ones are gone."),
            requirement("No message is lost.", "The tests of all pages pass."),
        ],
        off_limits: vec!["The API".into()],
    }
}

/// Someone who looks at the conversation in which a mission was proposed, in a project.
async fn at_home(mut workbench: Workbench, cx: &mut TestAppContext) -> User<'_> {
    let space = Space::in_project(id(CELIA), workbench.projects[0].id);
    workbench.proposals[0].space = space;
    workbench.proposals[0].hurdle = None;
    let session = workbench.proposals[0].session;
    let home = workbench.sessions.iter_mut().find(|it| it.id == session);
    let home = home.unwrap();
    home.role = mia_domain::Role::Home(space);
    home.mode = Mode::Chat;
    home.native_id = Some("1".into());
    let panes = sample::panes(&[&[HOME]]);
    let memory = json!({ "language": "English", "panes": panes });
    workbench.settings.insert("window".into(), memory);
    let talk = Script::since(3)
        .after(0, says("This can be done in five parts."))
        .after(1, Entry::Act(Act::Proposed(id(MISSION), id(MISSION))))
        .over();
    let backstage = Backstage::with([(id(HOME), talk)]);
    let mut user = User::with(Ok(Arc::new(workbench)), backstage, cx).await;
    user.resize(1240., 2000.);
    user
}

/// What the user has begun last.
fn begun(user: &User) -> (String, String, Terms) {
    match user.asked().pop() {
        Some(Command::Proposal(ProposalCommand::Begin {
            proposal,
            title,
            done_means,
            terms,
        })) if proposal == id(MISSION) => (title, done_means, *terms),
        other => panic!("{other:?}"),
    }
}

#[gpui_kit::test]
async fn a_mission_begins_as_the_user_has_changed_it(cx: &mut TestAppContext) {
    let mut user = proposed(Formation::Orchestrator, cx).await;
    assert!(user.sees("New mission"));
    user.click("Change the goal");
    user.fill("Goal", "One error type");
    user.fill("Reached when", "Every crate uses it");
    user.click(SWARM);
    user.click_in("Explore", "Opus, high");
    user.click_in("who", "Codex");
    user.press("escape");
    let limits_btn = user
        .names(Role::Button)
        .into_iter()
        .find(|name| name.starts_with("Limits: "))
        .expect("limits button");
    user.click(&limits_btn);
    user.fill("Members at once", "2");
    user.press("escape");
    user.click("Permission: Edits files freely");
    user.click("Full access");
    assert_eq!(user.asked(), [], "nobody else knows of it yet");

    user.click_in("proposal", "Begin");
    let (title, done_means, terms) = begun(&user);
    assert_eq!(
        (&*title, &*done_means),
        ("One error type", "Every crate uses it")
    );
    assert_eq!(
        (terms.formation, terms.limits.members),
        (Formation::Swarm, Some(2))
    );
    assert_eq!(terms.permission, Some(PermissionMode::FullAccess));
    let team = terms.team.expect("an entry was changed for this mission");
    let row = team.row(&Duty::Explore).unwrap();
    let codex = Who::Agent(AgentChoice {
        agent: AgentId("codex".into()),
        selection: Selection::default(),
    });
    assert_eq!(row.entries, [codex.into()]);
}

#[gpui_kit::test]
async fn what_was_changed_is_still_there_when_the_user_comes_back(cx: &mut TestAppContext) {
    let mut user = proposed(Formation::Teamwork, cx).await;
    user.click("Change the goal");
    user.fill("Goal", "One error type");
    user.click_in("proposal", "Edit");
    user.fill("Off limits", "The API\nNew dependencies");
    user.open("Fix the stream decoder");
    assert!(!user.sees("New mission"));
    user.open("Waits for you");
    user.click("Read the brief");
    assert!(user.sees("One error type"));
    assert!(user.sees("New dependencies"));

    user.click_in("proposal", "Begin");
    let (title, _, terms) = begun(&user);
    assert_eq!(title, "One error type");
    let off_limits = vec!["The API".into(), "New dependencies".into()];
    let brief = Brief {
        off_limits,
        ..brief()
    };
    assert_eq!(terms.brief, Some(brief));
}

#[gpui_kit::test]
async fn a_goal_without_words_does_not_begin(cx: &mut TestAppContext) {
    let mut user = proposed(Formation::Orchestrator, cx).await;
    user.click("Change the goal");
    user.fill("Goal", "");
    user.click_in("proposal", "Begin");
    assert_eq!(user.names(Role::Alert), ["Fill this in"]);
    assert_eq!(user.asked(), []);
}

#[gpui_kit::test]
async fn the_user_agrees_to_the_brief_as_they_have_changed_it(cx: &mut TestAppContext) {
    let mut user = proposed(Formation::Teamwork, cx).await;
    assert!(user.sees("Checked by: The old ones are gone."));
    user.click_in("proposal", "Edit");
    user.click_in("proposal", "Remove Requirement 1");
    user.fill("How to tell", "The words are the same.");
    user.click("Add a requirement");
    user.type_in("It is fast.");
    user.click_in("proposal", "Begin");
    assert_eq!(
        user.names(Role::Alert),
        ["Fill this in"],
        "it cannot be checked"
    );
    assert_eq!(user.asked(), []);

    user.click_in("proposal", "Remove Requirement 2");
    user.click("Done");
    user.click_in("proposal", "Begin");
    let (.., terms) = begun(&user);
    let requirement = Requirement {
        text: "No message is lost.".into(),
        check: "The words are the same.".into(),
    };
    let expected = Brief {
        requirements: vec![requirement],
        ..brief()
    };
    assert_eq!(terms.brief, Some(expected));
}

#[gpui_kit::test]
async fn what_was_written_for_another_formation_is_left_out(cx: &mut TestAppContext) {
    let mut user = proposed(Formation::Workflow, cx).await;
    user.click_in("proposal", "Edit");
    user.fill("Script", "log(\"Three parts\")");
    user.click_in("proposal", "Begin");
    let (.., terms) = begun(&user);
    assert_eq!(terms.script.as_deref(), Some("log(\"Three parts\")"));

    user.click(SWARM);
    user.click_in("proposal", "Begin");
    let (.., terms) = begun(&user);
    assert_eq!((terms.formation, terms.script), (Formation::Swarm, None));
}

#[gpui_kit::test]
async fn the_user_mends_what_is_in_the_way(cx: &mut TestAppContext) {
    let mut user = proposed(Formation::Swarm, cx).await;
    let mut workbench = user.workbench();
    workbench.projects[0].trusted = false;
    let project = workbench.projects[0].id;
    user.show(Ok(workbench));
    user.click_in("proposal", "Trust the project");
    let trusted = true;
    assert_eq!(
        user.asked(),
        [ProjectCommand::Trust { project, trusted }.into()]
    );
}

#[gpui_kit::test]
async fn nobody_agrees_to_a_brief_that_they_do_not_see(cx: &mut TestAppContext) {
    let mut user = proposed(Formation::Teamwork, cx).await;
    user.open("Waits for you");
    assert!(!user.sees("Begin"));
    user.click("Read the brief");
    assert!(user.sees("There is one error type."));
    assert_eq!(user.asked(), []);
}

#[gpui_kit::test]
async fn what_waits_for_the_user_stands_below_all_that_was_said(cx: &mut TestAppContext) {
    let mut user = proposed(Formation::Swarm, cx).await;
    let more = Script::since(0).after(0, says("Tell me if a day is too long."));
    let (more, live) = (more.over().events, Live::default());
    (user.cx).update(|cx| user.backstage.tell(id(HOME), more, live, cx));
    let said = user.find("Tell me if a day is too long.").bounds();
    let card = user.find("New mission").bounds();
    assert!(said.bottom() <= card.top(), "{said:?} {card:?}");
    // Where it was proposed, a line is left.
    let groups = user.names(Role::Group);
    let is_left = |it: &String| it.starts_with("Proposed a mission for");
    assert!(groups.iter().any(is_left), "{groups:?}");
}

#[gpui_kit::test]
async fn reading_what_is_proposed_begins_at_its_top(cx: &mut TestAppContext) {
    let mut user = proposed(Formation::Workflow, cx).await;
    user.resize(1240., 480.);
    let shows_goal = |user: &mut User| user.find("Change the goal").visible();
    assert!(!shows_goal(&mut user), "the conversation is at its end");
    user.press("ctrl-1");
    user.click("Read the script");
    assert!(shows_goal(&mut user));
}

#[gpui_kit::test]
async fn a_formation_that_needs_a_script_has_the_bot_write_it_first(cx: &mut TestAppContext) {
    let mut user = proposed(Formation::Orchestrator, cx).await;
    user.click(
        "Workflow, By a script, with results in a fixed form\nFor the same steps many times over",
    );
    user.click("Have the script written");
    let words = Words {
        wish: Some(WishedMission {
            formation: Formation::Workflow,
            team: None,
        }),
        ..Words::default()
    };
    let proposal = id(MISSION);
    let dismissed = ProposalCommand::Dismiss { proposal, words };
    assert_eq!(user.asked(), [dismissed.into()]);
}

#[gpui_kit::test]
async fn whoever_steps_in_for_another_is_there_with_the_reason(cx: &mut TestAppContext) {
    let mut workbench = sample::proposed(Language::EN);
    let runs = |agent: &str| {
        Who::Agent(AgentChoice {
            agent: AgentId(agent.into()),
            selection: Selection::default(),
        })
    };
    let mut limited = sample::session(
        90,
        mia_domain::Role::Direct,
        "Exports",
        SessionState::Working,
        5,
    );
    limited.agent.agent = AgentId("codex".into());
    let outcome = Outcome::Failed {
        reason: "Usage limit reached".into(),
        retry_at: Some(sample::ago(-60)),
    };
    limited.hear(Signal::Ended(outcome), sample::ago(1));
    workbench.sessions.push(limited);
    workbench.proposals[0].terms.team = Some(Team {
        id: id(1),
        name: "Every day".into(),
        rows: vec![
            TeamRow {
                duty: Duty::Explore,
                entries: vec![runs("pi").into(), runs("claude").into()],
                elsewhere: true,
            },
            TeamRow {
                duty: Duty::Build,
                entries: vec![runs("pi").into(), runs("codex").into()],
                elsewhere: true,
            },
        ],
    });
    let mut user = at_home(workbench, cx).await;
    user.wait_to_see("Instead of Pi: Not installed");
    assert!(user.sees("On another agent than whoever builds"));
    let labels = user.names(Role::Label);
    assert!(
        labels
            .iter()
            .any(|it| it.starts_with("At its limit until ")),
        "{labels:?}"
    );
}

#[gpui_kit::test]
async fn a_mission_that_has_begun_shows_with_what(cx: &mut TestAppContext) {
    let mut user = proposed(Formation::Swarm, cx).await;
    let mut workbench = sample::halted(Language::EN);
    let mission = &mut workbench.missions[0];
    mission.terms.formation = Formation::Swarm;
    mission.terms.limits.time = Some(SignedDuration::from_hours(3));
    user.show(Ok(workbench));
    assert!(!user.sees("New mission"));
    let labels = user.names(Role::Label);
    assert!(
        labels
            .iter()
            .any(|label| label.starts_with("Swarm, ") && label.ends_with("3 h")),
        "{labels:?}"
    );
}

#[gpui_kit::test]
async fn a_wish_goes_with_words_in_the_project_room(cx: &mut TestAppContext) {
    let mut user = proposed(Formation::Swarm, cx).await;
    let shop = user.place_in("column", "shop-web");
    user.click_at(gpui_kit::MouseButton::Right, shop);
    user.choose("Open project room");
    user.click("How it works: Auto");
    user.click("Swarm");
    user.click("Message");
    user.type_in("Add coupons");
    user.press("enter");

    let wish = WishedMission {
        formation: Formation::Swarm,
        team: None,
    };
    let said: Vec<_> = user
        .asked()
        .into_iter()
        .filter_map(|command| match command {
            Command::Project(ProjectCommand::Say { project, words }) => {
                Some((project, words.text, words.wish))
            }
            _ => None,
        })
        .collect();
    assert_eq!(said, [(id(1), "Add coupons".to_owned(), Some(wish))]);
    // Sending resets the room task mode back to Auto for the next request.
    assert!(user.sees("How it works: Auto"));
}

#[gpui_kit::test]
async fn proposal_loads_and_saves_kept_workflows_with_per_mission_team_override(
    cx: &mut TestAppContext,
) {
    let mut workbench = sample::proposed(Language::EN);
    workbench.proposals[0].terms.formation = Formation::Workflow;
    workbench.proposals[0].terms.script = Some("log(\"Initial draft\")".into());
    let project_id = workbench.projects[0].id;

    let space = Space::in_project(id(CELIA), project_id);
    workbench.proposals[0].space = space;
    workbench.proposals[0].hurdle = None;
    let session = workbench.proposals[0].session;
    let home = workbench
        .sessions
        .iter_mut()
        .find(|it| it.id == session)
        .unwrap();
    home.role = mia_domain::Role::Home(space);
    home.mode = Mode::Chat;
    home.native_id = Some("1".into());
    let panes = sample::panes(&[&[HOME]]);
    workbench.settings.insert(
        "window".into(),
        json!({ "language": "English", "panes": panes }),
    );
    let talk = Script::since(3)
        .after(0, says("Here is a workflow."))
        .after(1, Entry::Act(Act::Proposed(id(MISSION), id(MISSION))))
        .over();
    let backstage = Backstage::with([(id(HOME), talk)]);
    backstage.workflows.borrow_mut().insert(
        Some(project_id),
        vec![KeptWorkflow {
            name: "audit-routes".into(),
            description: Some("Audit and fix routes".into()),
            script: "# Audit and fix routes\nlog(\"Auditing routes\")".into(),
            is_project: true,
        }],
    );
    let mut user = User::with(Ok(Arc::new(workbench)), backstage, cx).await;
    user.resize(1240., 2000.);

    // Change a duty entry for this mission alone; global "Save as a team" is retired.
    user.click_in("Build", "Opus, high");
    user.click_in("who", "Codex");
    user.press("escape");
    assert!(!user.sees("Save as a team"));

    // Load a kept .star workflow into the ProposalCard script.
    user.click("Load kept…");
    user.choose("audit-routes");

    // Save the workflow under a new name via Host::keep_workflow.
    user.click("Keep as workflow…");
    user.fill("Workflow name", "deploy-check");
    user.click("Save workflow");
    assert!(
        user.backstage
            .workflows
            .borrow()
            .get(&Some(project_id))
            .is_some_and(|list| list
                .iter()
                .any(|w| w.name == "deploy-check" && w.script.contains("Auditing routes"))),
        "expected deploy-check saved in project workflows"
    );

    user.click_in("proposal", "Begin");
    let (.., terms) = begun(&user);
    assert_eq!(
        terms.script.as_deref(),
        Some("# Audit and fix routes\nlog(\"Auditing routes\")")
    );
    assert!(
        terms
            .team
            .as_ref()
            .and_then(|t| t.row(&Duty::Build))
            .is_some()
    );
}

#[gpui_kit::test]
async fn proposal_card_previews_template_preferred_agents_and_allows_per_mission_override(
    cx: &mut TestAppContext,
) {
    let mut workbench = sample::proposed(Language::EN);
    workbench.proposals[0].terms.formation = Formation::Swarm;
    let mut templates = TemplateSettings::default();
    templates.set_agent(
        "builder",
        Some(AgentChoice {
            agent: AgentId("codex".into()),
            selection: Selection::default(),
        }),
    );
    templates.set_agent(
        "reviewer",
        Some(AgentChoice {
            agent: AgentId("claude".into()),
            selection: Selection {
                model: Some("sonnet".into()),
                ..Selection::default()
            },
        }),
    );
    workbench.settings.insert(
        TemplateSettings::NAME.into(),
        serde_json::to_value(templates).unwrap(),
    );

    let mut user = at_home(workbench, cx).await;
    // Build previews Codex's default model and Review previews Claude's Sonnet instead of Celia's Opus.
    assert!(
        user.see(|window| {
            window
                .within("Build")
                .find_all_by_role(Role::Button)
                .iter()
                .any(|it| {
                    it.label()
                        .is_some_and(|l| l.contains("GPT") || l.contains("Codex"))
                })
        }),
        "expected Build row on ProposalCard to preview template-configured Codex"
    );
    assert!(
        user.see(|window| {
            window
                .within("Review")
                .find_all_by_role(Role::Button)
                .iter()
                .any(|it| it.label().is_some_and(|l| l.contains("Sonnet")))
        }),
        "expected Review row on ProposalCard to preview template-configured Sonnet"
    );
    assert!(!user.sees("Save as a team"));
}
