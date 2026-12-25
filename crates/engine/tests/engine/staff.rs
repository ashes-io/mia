//! Who does the duties of a mission.

use std::path::Path;

use mia_domain::*;
use serde_json::{Value, json};

use crate::{agent::*, bench::*, landing::write, missions::Led};

fn runs(agent: &str) -> Who {
    Who::Agent(agent_of(agent))
}

impl Bench {
    /// The team of all missions that begin from now on.
    fn sets_up(&self, rows: &[(Duty, &[Who])]) -> Team {
        let rows = rows.iter().map(|(duty, entries)| TeamRow {
            duty: duty.clone(),
            entries: entries.iter().cloned().map(Into::into).collect(),
            elsewhere: true,
        });
        let team = Team {
            id: new_id(),
            name: "Every day".into(),
            rows: rows.collect(),
        };
        let settings = TeamSettings {
            usual: Some(team.id),
            teams: vec![team.clone()],
            ..TeamSettings::default()
        };
        self.does(Command::Set {
            name: TeamSettings::NAME.into(),
            value: serde_json::to_value(settings).unwrap(),
        });
        team
    }

    fn last_member(&self) -> Member {
        self.mission().members.last().unwrap().clone()
    }

    /// A builder with something in its worktree that is not committed.
    fn builds(&self) -> (Led, Actor, std::path::PathBuf) {
        let led = self.led();
        led.plans("Codec", &[], &["codec.rs"]);
        led.adds("Codec", "build", Some(2)).unwrap();
        let (builder, folder) = self.next_member();
        write(&folder, &[("codec.rs", "// half\n")]);
        builder.says("The table is wrong.");
        (led, builder, folder)
    }
}

fn is_there(folder: &Path) -> bool {
    folder.join("codec.rs").exists()
}

#[test]
fn a_duty_is_done_by_the_first_of_the_team_who_can() {
    let bench = Bench::new();
    let [gone, other] = [runs("gone"), runs(OTHER)];
    bench.sets_up(&[
        (Duty::Explore, &[gone.clone(), other.clone(), Who::AsTheBot]),
        (Duty::Build, std::slice::from_ref(&gone)),
    ]);
    let led = bench.led();
    led.adds("Scout", "explore", None).unwrap();
    assert_eq!(bench.next_member().0.agent, OTHER);
    let missing = WhyNot::CannotStart(Obstacle::UnknownAgent("gone".into()));
    let appointment = bench.last_member().appointment;
    assert_eq!(appointment.instead_of, [(gone, missing)]);

    led.plans("Codec", &[], &[]);
    let nobody = led.adds("Codec", "build", Some(2)).unwrap_err();
    assert!(nobody.contains("`ask_user`"), "{nobody}");
    assert_eq!(bench.mission().members.len(), 1);
}

#[test]
fn without_a_team_all_run_like_the_bot_and_judges_elsewhere() {
    let bench = Bench::new();
    let led = bench.led();
    led.adds("Scout", "explore", None).unwrap();
    assert_eq!(bench.next_member().0.agent, SCRIPTED);
    led.adds("Critic", "review", None).unwrap();
    assert_ne!(bench.next_member().0.agent, SCRIPTED);
    assert_eq!(bench.last_member().appointment.shares, None);
}

#[test]
fn whoever_leads_can_ask_for_somebody_in_the_team() {
    let bench = Bench::new();
    bench.sets_up(&[(Duty::Explore, &[Who::AsTheBot, runs(OTHER), runs("gone")])]);
    let led = bench.led();
    let sees = led.home.calls("overview", json!({})).unwrap();
    assert!(sees.contains("`explore`: 1. "), "{sees}");
    assert!(sees.contains(&format!("2. {OTHER}; 3. gone")), "{sees}");
    let adds = |who: u32| {
        let member = json!({"name": "Scout", "duty": "explore", "task": "Look", "who": who});
        led.home.calls("add_member", member)
    };
    for (who, agent) in [(2, OTHER), (3, SCRIPTED)] {
        adds(who).unwrap();
        assert_eq!(bench.next_member().0.agent, agent);
    }
    let refused = adds(4).unwrap_err();
    assert!(refused.contains("there is no 4 for `explore`"), "{refused}");
}

#[test]
fn at_a_limit_the_next_in_the_team_goes_on_in_the_same_worktree() {
    let bench = Bench::new();
    bench.sets_up(&[
        (Duty::Build, &[runs(OTHER), runs(SUPPLE)]),
        (Duty::Review, &[runs(SUPPLE), Who::AsTheBot]),
    ]);
    let (led, first, folder) = bench.builds();
    for (name, duty, agent) in [("Scout", "explore", SCRIPTED), ("Critic", "review", SUPPLE)] {
        led.adds(name, duty, None).unwrap();
        let (other, _) = bench.next_member();
        assert_eq!(other.agent, agent);
        other.finishes(true);
    }
    assert_eq!(first.agent, OTHER);
    first.ends(limited(60_000));
    first.leaves();

    let (second, same) = bench.next_member_told("Do Codec");
    assert_eq!((second.agent, &same), (SUPPLE, &folder));
    assert!(is_there(&folder));
    let appointment = bench.last_member().appointment;
    let [(who, WhyNot::Limited(_))] = &appointment.instead_of[..] else {
        panic!("{appointment:?}");
    };
    assert_eq!(*who, runs(OTHER));
    let workbench = bench.now();
    let notes = workbench.messages.iter();
    let mut notes = notes.filter(|it| it.kind == Kind::Note).map(|it| &it.text);
    assert!(notes.any(|note| note.contains("The table is wrong.")));
    let mail = led.reads();
    assert!(mail.contains("given to `Codec (2)`"), "{mail}");

    // Nobody is left now.
    second.ends(limited(60_000));
    a_while();
    assert!(bench.stage.is_empty());
    assert_eq!(bench.mission().members.len(), 4);
}

#[test]
fn a_member_waits_for_the_end_of_a_limit_if_nobody_else_can_go_on() {
    let bench = Bench::new();
    bench.at("2026-12-25T09:00:00Z");
    bench.sets_up(&[(Duty::Build, &[runs(OTHER), runs("gone")])]);
    let (led, builder, _) = bench.builds();
    let ends = "2026-12-25T09:05:00Z".parse().unwrap();
    builder.ends(Outcome::Failed {
        reason: "429".into(),
        retry_at: Some(ends),
    });
    bench.at("2026-12-25T09:04:59Z");
    a_while();
    assert!(bench.stage.is_empty());
    assert_eq!(bench.mission().members.len(), 1);
    let session = bench.last_member().session;
    let waiting = bench.now().session(session).unwrap().clone();
    assert!(waiting.has_open_job());
    assert!(
        !waiting
            .state
            .needs_user("2026-12-25T09:04:59Z".parse().unwrap())
    );

    bench.at("2026-12-25T09:05:00Z");
    let nudged = builder.begins();
    assert!(
        nudged.contains("cut off in the middle of your last turn"),
        "{nudged}"
    );
    builder.finishes(true);
    led.passes(2).unwrap();
    bench.sees_done(2);
}

#[test]
fn a_bot_of_the_user_takes_part_as_itself() {
    let bench = Bench::new();
    let grace = Bot {
        agent: agent_of(OTHER),
        ..new_bot("Grace")
    };
    let who = Who::Bot(grace.id);
    bench.does(BotCommand::Create {
        bot: grace.clone(),
        identity: "You are patient.".into(),
    });
    bench.sets_up(&[(Duty::Explore, &[who.clone(), Who::AsTheBot])]);
    let led = bench.led();
    led.adds("Scout", "explore", None).unwrap();
    let (scout, _) = bench.next_member();
    assert_eq!(scout.agent, OTHER);
    let told = &scout.setup.instructions;
    for words in [
        "You are also Grace",
        "The bot Ada leads",
        "You are patient.",
    ] {
        assert!(told.contains(words), "{told}");
    }
    let member = bench.last_member();
    assert_eq!(member.portrait, grace.portrait);
    assert_eq!(member.appointment.bot, Some(grace.id));

    let space = bench.joins(grace.id, bench.mission().space.project.unwrap());
    let paused = true;
    bench.does(BotCommand::PauseIn { space, paused });
    led.adds("Other", "explore", None).unwrap();
    assert_eq!(bench.next_member().0.agent, SCRIPTED);
    let appointment = bench.last_member().appointment;
    assert_eq!(appointment.instead_of, [(who, WhyNot::BotPaused)]);
}

#[test]
fn the_user_changes_who_works_while_the_mission_goes_on() {
    let bench = Bench::new();
    bench.sets_up(&[(Duty::Build, &[Who::AsTheBot])]);
    let (led, builder, folder) = bench.builds();
    let mission = bench.mission().id;
    let team = Team {
        rows: vec![TeamRow {
            duty: Duty::Explore,
            entries: vec![runs(OTHER).into()],
            elsewhere: true,
        }],
        ..bench.mission().terms.team.unwrap()
    };
    bench.does(MissionCommand::SetTeam(mission, team));
    led.adds("Scout", "explore", None).unwrap();
    assert_eq!(bench.next_member().0.agent, OTHER);
    // The settings are for other missions.
    let kept: Value = bench.now().settings[TeamSettings::NAME].clone();
    assert!(!kept.to_string().contains(OTHER));

    let reassign = MissionCommand::Reassign {
        member: bench.mission().members[0].session,
        runs: agent_of(SUPPLE),
    };
    bench.does(reassign.clone());
    builder.leaves();
    let (fresh, same) = bench.next_member_told("Do Codec");
    assert_eq!((fresh.agent, same), (SUPPLE, folder));
    let nobody = MissionCommand::Reassign {
        member: new_id(),
        runs: agent_of(SUPPLE),
    };
    assert_eq!(bench.tries(nobody), Err(Refused::Gone));
}
