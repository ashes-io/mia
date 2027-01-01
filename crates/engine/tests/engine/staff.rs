//! Who does the duties of a mission.

use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use jiff::Timestamp;
use mia_domain::*;
use serde_json::json;

use crate::{agent::*, bench::*, landing::write, missions::Led, proposals::as_proposed, script};

const MORNING: &str = "2026-12-25T09:00:00Z";

fn runs(agent: &str) -> Who {
    Who::Agent(agent_of(agent))
}

impl Bench {
    /// Sets the team of the active mission.
    pub fn sets_team(&self, rows: &[(Duty, &[Who])]) -> Team {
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
        self.does(MissionCommand::SetTeam(self.mission().id, team.clone()));
        team
    }

    fn last_member(&self) -> Member {
        self.mission().members.last().unwrap().clone()
    }

    /// The turns of a member fail until Mia does not let it try again any more, from this hour on.
    fn keeps_failing(&self, member: &Actor, hour: u8) {
        for minute in [1, 2, 5] {
            member.ends(failed());
            a_while();
            self.at(&format!("2026-12-25T{hour:02}:{minute:02}:00Z"));
            assert!(member.begins().contains("cut off"));
        }
        member.ends(failed());
    }

    /// A builder with something in its worktree that is not committed, under a mission `team`.
    fn builds_with(&self, rows: &[(Duty, &[Who])]) -> (Led, Actor, std::path::PathBuf) {
        let led = self.led();
        self.sets_team(rows);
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
    let led = bench.led();
    bench.sets_team(&[
        (Duty::Explore, &[gone.clone(), other.clone(), Who::AsTheBot]),
        (Duty::Build, std::slice::from_ref(&gone)),
    ]);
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
    let led = bench.led();
    bench.sets_team(&[(Duty::Explore, &[Who::AsTheBot, runs(OTHER), runs("gone")])]);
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
    let (led, first, folder) = bench.builds_with(&[
        (Duty::Build, &[runs(OTHER), runs(SUPPLE)]),
        (Duty::Review, &[runs(SUPPLE), Who::AsTheBot]),
    ]);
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
    let (led, builder, _) = bench.builds_with(&[(Duty::Build, &[runs(OTHER), runs("gone")])]);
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
fn whoever_keeps_failing_makes_way_for_the_next_in_the_team() {
    let bench = Bench::new();
    bench.at(MORNING);
    let (led, first, folder) = bench.builds_with(&[(Duty::Build, &[runs(OTHER), runs(SUPPLE)])]);
    let failing = bench.last_member().session;
    bench.keeps_failing(&first, 9);
    first.leaves();

    let (second, same) = bench.next_member_told("Do Codec");
    assert_eq!((second.agent, &same), (SUPPLE, &folder));
    assert!(is_there(&folder));
    let instead_of = [(runs(OTHER), WhyNot::KeepsFailing)];
    assert_eq!(bench.last_member().appointment.instead_of, instead_of);
    let verdict = bench.now().session(failing).unwrap().verdict;
    assert_eq!(verdict, Some(Verdict::Missing(NoReport::KeepsFailing)));

    // Nobody has to find that out once more.
    led.plans("Table", &[], &["table.rs"]);
    led.adds("Table", "build", Some(3)).unwrap();
    let (table, _) = bench.next_member();
    assert_eq!(table.agent, SUPPLE);
    assert_eq!(bench.last_member().appointment.instead_of, instead_of);

    // The user has mended it, and it gets something done.
    bench.does(MissionCommand::Reassign {
        member: bench.last_member().session,
        runs: agent_of(OTHER),
    });
    table.leaves();
    let (table, _) = bench.next_member();
    assert_eq!(table.agent, OTHER);
    table.finishes(true);
    led.plans("Docs", &[], &["docs.md"]);
    led.adds("Docs", "build", Some(4)).unwrap();
    assert_eq!(bench.next_member().0.agent, OTHER);
}

#[test]
fn work_gets_before_somebody_else_if_its_judge_cannot_go_on() {
    // As long as there is somebody else, the user is not asked.
    let team = [runs(OTHER), runs(SUPPLE), Who::AsTheBot];
    for why in [NoReport::KeepsFailing, NoReport::AtLimit] {
        let bench = Bench::new();
        bench.at(MORNING);
        let led = bench.led();
        bench.sets_team(&[(Duty::Review, &team)]);
        let (builder, folder) = led.has_codec_built(&bench, &["review"]);
        write(&folder, &[("codec.rs", "// done\n")]);
        builder.finishes(true);
        for (hour, agent) in [(9, OTHER), (10, SUPPLE)] {
            let (judge, _) = bench.next_judge();
            assert_eq!(judge.agent, agent);
            let session = bench.last_member().session;
            match why {
                NoReport::KeepsFailing => bench.keeps_failing(&judge, hour),
                _ => judge.ends(limited(60_000)),
            }
            assert_eq!(bench.sees_verdict(session), Verdict::Missing(why));
        }
        let (judge, _) = bench.next_judge();
        assert_eq!(judge.agent, SCRIPTED);
        assert!(bench.mission().standstill().is_none());
        judge.judges(2, &[]);
        bench.sees_done(2);
    }
}

#[test]
fn whoever_keeps_failing_is_for_the_user_if_nobody_else_can_go_on() {
    let bench = Bench::new();
    bench.at(MORNING);
    let team = [(Duty::Build, &[runs(OTHER), runs("gone")][..])];
    let (_led, builder, _) = bench.builds_with(&team);
    bench.keeps_failing(&builder, 9);
    let member = bench.last_member().session;
    let needs_user = |it: &Session| it.state.needs_user(Timestamp::MIN);
    bench.sees(|it| it.session(member).is_some_and(needs_user));
    a_while();
    assert!(bench.stage.is_empty());
    assert_eq!(bench.mission().members.len(), 1);

    // Mia still knows why after it was started again.
    let after = bench.after_power_cut();
    let why = Verdict::Missing(NoReport::KeepsFailing);
    assert_eq!(after.sees_verdict(member), why);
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
    let led = bench.led();
    bench.sets_team(&[(Duty::Explore, &[who.clone(), Who::AsTheBot])]);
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
    let (led, builder, folder) = bench.builds_with(&[(Duty::Build, &[Who::AsTheBot])]);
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

#[test]
fn the_user_reassigns_a_judge_to_another_agent_without_losing_handed_in_work() {
    let bench = Bench::new();
    let led = bench.led();
    bench.sets_team(&[
        (Duty::Build, &[Who::AsTheBot]),
        (Duty::Review, &[runs(OTHER)]),
    ]);
    led.home
        .calls(
            "add_part",
            json!({"title": "Codec", "done_means": "Works.", "owns": ["codec.rs"], "judges": ["review"]}),
        )
        .unwrap();
    led.adds("Codec", "build", Some(2)).unwrap();
    let (builder, folder) = bench.next_member();
    write(&folder, &[("codec.rs", "pub fn decode() -> u8 { 7 }\n")]);
    builder.finishes(true);

    let judge = bench.stage.enter();
    assert_eq!(judge.agent, OTHER);
    let judge_folder = judge.setup.folder.path().to_owned();
    let first_prompt = judge.begins();
    assert!(
        first_prompt.contains("Judge the work on #2"),
        "{first_prompt}"
    );
    judge.ends(Outcome::Failed {
        reason: "gateway error".into(),
        retry_at: None,
    });

    let old_judge_id = bench
        .mission()
        .members
        .iter()
        .find(|m| m.duty == Duty::Review)
        .unwrap()
        .session;
    bench.does(MissionCommand::Reassign {
        member: old_judge_id,
        runs: agent_of(SUPPLE),
    });
    judge.leaves();

    let replacement = bench.stage.enter();
    assert_eq!(replacement.agent, SUPPLE);
    assert_eq!(replacement.setup.folder.path(), judge_folder);
    assert!(judge_folder.join("codec.rs").exists());
    let second_prompt = replacement.begins();
    assert!(
        second_prompt.contains("Judge the work on #2"),
        "{second_prompt}"
    );

    let wb = bench.now();
    let old_session = wb.session(old_judge_id).unwrap();
    assert_eq!(
        old_session.verdict,
        Some(Verdict::Missing(NoReport::StoppedByUser))
    );
    assert!(old_session.worktree.is_none());
    let new_member = wb.missions[0].members.last().unwrap();
    assert_eq!(new_member.duty, Duty::Review);
    assert_eq!(new_member.takes_over, Some(old_judge_id));

    replacement
        .calls(
            "judge",
            json!({"item": 2, "passed": true, "checked": "Verified decode() returns 7."}),
        )
        .unwrap();
    replacement.ends(Outcome::Completed);
    replacement.leaves();

    bench.sees_done(2);
}

struct ReleaseProbe(PathBuf);

impl Drop for ReleaseProbe {
    fn drop(&mut self) {
        let _ = fs::write(&self.0, "");
    }
}

#[test]
fn ending_mia_cancels_in_flight_team_probes_without_waiting_for_them() {
    let bench = Bench::new();
    let probe = bench.folder.path().join("slow-probe");
    let stage = bench.folder.path().display();
    script::write(
        &probe,
        &format!(
            r#"touch "{stage}/probing"; until [ -e "{stage}/probed" ]; do sleep 0.01; done; exit 1"#
        ),
    );
    let slow_id = AgentId("slow-probe".into());
    bench.does(Command::Set {
        name: AgentSettings::NAME.into(),
        value: json!(AgentSettings {
            custom: vec![CustomAgent {
                id: slow_id.clone(),
                name: "Slow".into(),
                program: probe.to_string_lossy().into_owned(),
                arguments: Vec::new(),
                mode: Mode::Chat,
            }],
            ..AgentSettings::default()
        }),
    });
    let slow = Who::Agent(AgentChoice {
        agent: slow_id,
        selection: Selection {
            model: Some("m".into()),
            options: Default::default(),
        },
    });
    let led = bench.led();
    bench.sets_team(&[(Duty::Review, std::slice::from_ref(&slow))]);
    let space = bench.mission().space;
    led.home
        .calls(
            "add_part",
            json!({"title": "Codec", "done_means": "Works.", "judges": ["review"]}),
        )
        .unwrap();
    led.adds("Codec", "build", Some(2)).unwrap();
    let (builder, folder) = bench.next_member();
    write(&folder, &[("codec.rs", "pub fn decode() {}\n")]);
    let home_id = bench.now().home(space).unwrap().id;
    bench.does(SessionCommand::Stop(home_id));
    led.home.leaves();
    builder.finishes(true);

    wait_until(|| bench.folder.path().join("probing").exists());
    let _release = ReleaseProbe(bench.folder.path().join("probed"));
    assert!(bench.engine.quit(Duration::from_secs(2)));
}

#[test]
fn a_refused_job_message_leaves_no_orphan_lead_or_judge_and_recovers_when_continued() {
    // 1. A teamwork lead whose initial job message is refused by limits leaves no orphan member
    // and starts cleanly once the limit is restored and the mission continues.
    let bench = Bench::new();
    let space = bench.joins(bench.bot("Ada"), bench.repository("decoder"));
    let home = bench.busy_in(space);
    home.calls(
        "create_item",
        json!({"title": "Fast decoder", "done_means": "Half the time."}),
    )
    .unwrap();
    home.calls(
        "begin_mission",
        json!({
            "item": 1,
            "formation": "teamwork",
            "requirements": [{"text": "Fast.", "check": "Benchmark."}],
        }),
    )
    .unwrap();
    home.ends(Outcome::Completed);
    bench.does(Command::Set {
        name: Limits::NAME.into(),
        value: json!(Limits {
            text_bytes: 20,
            ..Limits::default()
        }),
    });
    bench.does(as_proposed(&bench.now().proposals[0]));
    bench.sees(|it| {
        it.missions
            .first()
            .is_some_and(|m| m.state() == MissionState::Stopped(Halt::NoLead))
    });
    assert!(bench.mission().members.is_empty());

    bench.does(Command::Set {
        name: Limits::NAME.into(),
        value: json!(Limits::default()),
    });
    let mission_id = bench.mission().id;
    bench.does(MissionCommand::Continue(mission_id));
    let (lead, _) = bench.next_lead();
    assert_eq!(bench.mission().members.len(), 1);

    // 2. A fresh judge whose job message is refused leaves neither an orphan member nor a stuck
    // gate entry, and judges cleanly once the limit is restored and the mission continues.
    lead.calls(
        "add_milestone",
        json!({"title": "Table", "done_means": "Table exists."}),
    )
    .unwrap();
    lead.calls(
        "add_part",
        json!({"title": "table.rs", "done_means": "There.", "owns": ["table.rs"]}),
    )
    .unwrap();
    lead.calls(
        "add_member",
        json!({"name": "table.rs", "duty": "build", "task": "Write it", "item": 3}),
    )
    .unwrap();
    let (builder, folder) = bench.next_member();
    write(&folder, &[("table.rs", "pub struct Table;\n")]);
    bench.does(Command::Set {
        name: Limits::NAME.into(),
        value: json!(Limits {
            text_bytes: 20,
            ..Limits::default()
        }),
    });
    builder.finishes(true);
    bench.sees(|it| {
        it.missions
            .first()
            .is_some_and(|m| m.state() == MissionState::Stopped(Halt::NoJudge))
    });
    assert_eq!(bench.mission().members.len(), 2);

    bench.does(Command::Set {
        name: Limits::NAME.into(),
        value: json!(Limits::default()),
    });
    bench.does(MissionCommand::Continue(mission_id));
    let judge = bench.stage.enter();
    let told = judge.begins();
    assert!(told.contains("Judge the work on #3"), "{told}");
    assert_eq!(bench.mission().members.len(), 3);
}
