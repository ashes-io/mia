//! Missions: a bot leads, its members work at one goal, and mia brings their work together.

use std::{
    fs,
    path::{Path, PathBuf},
};

use jiff::Timestamp;
use mia_domain::*;
use serde_json::{Value, json};

use crate::{
    agent::*,
    bench::*,
    landing::{git, write},
};

/// A bot that is in a turn in which it has begun a mission for the item #1.
pub struct Led {
    pub home: Actor,
    /// The user's own folder.
    pub project: PathBuf,
}

impl Bench {
    pub fn led(&self) -> Led {
        self.led_as("orchestrator")
    }

    pub fn led_as(&self, formation: &str) -> Led {
        let project = self.repository("decoder");
        let space = self.joins(self.bot("Ada"), project);
        let home = self.busy_in(space);
        let goal = json!({"title": "Fast decoder", "done_means": "It takes half the time."});
        home.calls("create_item", goal).unwrap();
        let mission = json!({"item": 1, "formation": formation});
        let told = home.calls("begin_mission", mission).unwrap();
        assert!(told.contains("`mia/fast-decoder-"), "{told}");
        let home = self.renewed(home);
        let told = home.begins();
        assert!(told.contains("Nobody is at work"), "{told}");
        Led {
            home,
            project: self.folder.path().join("decoder"),
        }
    }

    /// Whoever has begun a mission or whose mission is over is started again after its turn.
    pub fn renewed(&self, home: Actor) -> Actor {
        home.ends(Outcome::Completed);
        home.leaves();
        self.stage.enter()
    }

    pub fn mission(&self) -> Mission {
        self.now().missions[0].clone()
    }

    #[track_caller]
    pub fn sees_mission_as(&self, state: MissionState) {
        self.sees(|workbench| workbench.missions.iter().any(|it| it.state() == state));
    }

    pub fn item(&self, number: u32) -> Item {
        let workbench = self.now();
        let item = workbench.items.iter().find(|item| item.number == number);
        item.unwrap().clone()
    }

    #[track_caller]
    pub fn sees_done(&self, number: u32) {
        let is_done =
            |item: &Item| item.number == number && matches!(item.state(), ItemState::Done);
        self.sees(|workbench| workbench.items.iter().any(is_done));
    }

    /// Changes the limits of the missions that begin from now on.
    pub fn limit(&self, limits: Value) {
        let name = MissionSettings::NAME.into();
        let value = json!({ "limits": limits });
        self.does(Command::Set { name, value });
    }

    /// The next member that begins, at its job already.
    #[track_caller]
    pub fn next_member(&self) -> (Actor, PathBuf) {
        self.next_member_told("kind=\"job\"")
    }

    /// The next member that begins with these words.
    #[track_caller]
    pub fn next_member_told(&self, words: &str) -> (Actor, PathBuf) {
        let actor = self.stage.enter();
        let told = actor.begins();
        assert!(told.contains(words), "{told}");
        let folder = actor.setup.folder.path().to_owned();
        (actor, folder)
    }

    pub fn asks_about(&self) -> Vec<String> {
        let workbench = self.now();
        let overview = workbench.overview(None, Timestamp::now());
        let needs = overview.needs_you.iter().map(|need| match need {
            Need::Mission { why, .. } => match why {
                Standstill::Hurdle { hurdle, .. } => format!("{hurdle:?}"),
                why => format!("{why:?}"),
            },
            Need::Changes { worker, .. } => worker.title.clone(),
            other => format!("{other:?}"),
        });
        needs.collect()
    }
}

impl Led {
    pub fn plans(&self, title: &str, after: &[u32], owns: &[&str]) {
        let item = json!({
            "title": title,
            "done_means": "Its tests pass.",
            "after": after,
            "owns": owns,
        });
        self.home.calls("add_part", item).unwrap();
    }

    pub fn adds(&self, name: &str, duty: &str, item: Option<u32>) -> Result<String, String> {
        let mut member = json!({"name": name, "duty": duty, "task": format!("Do {name}")});
        if let Some(item) = item {
            member["item"] = item.into();
        }
        self.home.calls("add_member", member)
    }

    pub fn passes(&self, item: u32) -> Result<String, String> {
        let done = json!({"item": item, "state": "done"});
        self.home.calls("update_item", done)
    }

    /// Ends its turn and begins the next one with what has come.
    #[track_caller]
    pub fn reads(&self) -> String {
        self.home.ends(Outcome::Completed);
        self.home.begins()
    }

    pub fn branch(&self, bench: &Bench) -> String {
        bench.mission().worktree.branch
    }
}

impl Actor {
    /// Ends its job and is gone.
    pub fn finishes(self, succeeded: bool) {
        let report = json!({"succeeded": succeeded, "text": "That is all."});
        self.calls("report", report).unwrap();
        self.ends(Outcome::Completed);
        self.leaves();
    }
}

pub fn files(project: &Path, commit: &str) -> Vec<String> {
    let files = git(project, &["ls-tree", "-r", "--name-only", commit]);
    files.lines().map(Into::into).collect()
}

#[test]
fn members_reach_a_goal_on_one_branch_that_the_user_lands_once() {
    let bench = Bench::new();
    let led = bench.led();
    led.plans("Codec", &[], &["codec.rs"]);
    led.plans("Tests", &[], &["tests.rs"]);
    led.plans("Manual", &[2, 3], &["manual.md"]);
    led.adds("Codec", "build", Some(2)).unwrap();
    led.adds("Tests", "build", Some(3)).unwrap();
    let told = led.adds("Manual", "build", Some(4)).unwrap();
    assert!(told.contains("#2, #3"), "{told}");
    for file in ["codec.rs", "tests.rs"] {
        let (member, folder) = bench.next_member();
        write(&folder, &[(file, "")]);
        member.finishes(true);
    }
    let mail = led.reads();
    assert_eq!(mail.matches("kind=\"report\"").count(), 2, "{mail}");
    a_while();
    assert!(bench.stage.is_empty(), "nobody has said that it is good");

    led.passes(2).unwrap();
    led.passes(3).unwrap();
    // The third one finds what the first two have done.
    let (manual, folder) = bench.next_member();
    assert!(folder.join("codec.rs").exists() && folder.join("tests.rs").exists());
    write(&folder, &[("manual.md", "")]);
    manual.finishes(true);
    led.reads();
    led.passes(4).unwrap();
    bench.sees_done(4);
    let all = ["README.md", "codec.rs", "manual.md", "tests.rs"];
    assert_eq!(files(&led.project, &led.branch(&bench)), all);
    assert_eq!(files(&led.project, "main"), ["README.md"]);

    let told = led.home.calls("end_mission", json!({"reached": true}));
    let told = told.unwrap();
    assert!(told.contains("merged into `main`"), "{told}");
    bench.sees_mission_as(MissionState::Over(Ending::Reached));
    let _home = bench.renewed(led.home);
    let workbench = bench.sees(|it| {
        it.missions.first().is_some_and(|m| {
            m.landing
                .and_then(|id| it.session(id))
                .and_then(|s| s.landing.as_ref())
                .is_some_and(|l| l.state == LandingState::Decided(Fate::Merged))
        })
    });
    assert!(bench.asks_about().is_empty());
    let worker = workbench
        .session(workbench.missions[0].landing.unwrap())
        .unwrap();
    let landing = worker.landing.as_ref().unwrap();
    assert_eq!(landing.extent.files, 3);
    assert!(landing.merged_commit.is_some());
    assert_eq!(files(&led.project, "main"), all);
}

#[test]
fn whoever_changes_the_same_line_later_gets_its_work_back_and_solves_it() {
    let bench = Bench::new();
    let led = bench.led();
    for (item, name) in [(2, "Title"), (3, "Name")] {
        led.plans(name, &[], &[]);
        led.adds(name, "build", Some(item)).unwrap();
        let (member, folder) = bench.next_member();
        write(&folder, &[("README.md", &format!("# {name}\n"))]);
        git(&folder, &["commit", "-q", "-a", "-m", name]);
        member.finishes(true);
    }
    led.reads();
    led.passes(2).unwrap();
    bench.sees_done(2);
    led.passes(3).unwrap();
    let (member, folder) = bench.next_member_told("- README.md");
    assert!(!bench.item(3).is_closed());

    let branch = led.branch(&bench);
    git(&folder, &["merge", "-q", "-X", "ours", &branch]);
    write(&folder, &[("README.md", "# Title and name\n")]);
    member.finishes(true);
    led.reads();
    led.passes(3).unwrap();
    bench.sees_done(3);
    let text = git(&led.project, &["show", &format!("{branch}:README.md")]);
    assert_eq!(text, "# Title and name");
}

#[test]
fn what_a_member_writes_that_only_looks_goes_nowhere() {
    let bench = Bench::new();
    let led = bench.led();
    led.adds("Scout", "explore", None).unwrap();
    let (scout, folder) = bench.next_member();
    write(&folder, &[("notes.md", "")]);
    git(&folder, &["add", "."]);
    git(&folder, &["commit", "-q", "-m", "Notes"]);
    scout.finishes(true);
    wait_until(|| !folder.exists());
    led.reads();
    led.home
        .calls("end_mission", json!({"reached": true}))
        .unwrap();
    led.home.ends(Outcome::Completed);
    a_while();
    assert_eq!(bench.asks_about(), [""; 0]);
    assert_eq!(files(&led.project, "main"), ["README.md"]);
}

#[test]
fn a_fresh_member_goes_on_where_the_other_has_left_off() {
    let bench = Bench::new();
    let led = bench.led();
    led.plans("Codec", &[], &["codec.rs"]);
    led.adds("Codec", "build", Some(2)).unwrap();
    let (first, folder) = bench.next_member();
    first.says("The table is wrong.");
    write(&folder, &[("codec.rs", "// half\n")]);
    let again = json!({"member": "Codec", "task": "Finish it"});
    let told = led.home.calls("replace_member", again).unwrap();
    assert!(told.contains("`Codec (2)`"), "{told}");
    a_while();
    assert!(bench.stage.is_empty(), "the first one is still there");
    first.leaves();

    let (second, same) = bench.next_member();
    assert_eq!(same, folder);
    assert_eq!(
        fs::read_to_string(folder.join("codec.rs")).unwrap(),
        "// half\n"
    );
    write(&folder, &[("codec.rs", "// whole\n")]);
    second.finishes(true);
    led.reads();
    led.passes(2).unwrap();
    bench.sees_done(2);
    let branch = led.branch(&bench);
    assert_eq!(files(&led.project, &branch), ["README.md", "codec.rs"]);
}

#[test]
fn a_member_that_fails_dies_or_says_nothing_is_heard_of_all_the_same() {
    let bench = Bench::new();
    let led = bench.led();
    for name in ["One", "Two", "Three"] {
        led.adds(name, "explore", None).unwrap();
    }
    let [(one, _), (two, _), (three, _)] = [(); 3].map(|()| bench.next_member());
    one.finishes(false);
    two.crashes(Crash::default());
    three.ends(Outcome::Completed);
    three.begins();
    three.ends(Outcome::Completed);
    three.leaves();
    for name in ["One", "Two", "Three"] {
        bench.sees_verdict(bench.worker(name));
    }
    let mail = led.reads();
    assert_eq!(mail.matches("succeeded=\"false\"").count(), 3, "{mail}");
}

#[test]
fn items_say_what_belongs_to_them_and_what_they_come_after() {
    let bench = Bench::new();
    let led = bench.led();
    led.plans("Codec", &[], &["src/codec"]);
    let plan = |after: &[u32], owns: &[&str]| {
        let item = json!({"title": "X", "done_means": "Y", "after": after, "owns": owns});
        led.home.calls("add_part", item).unwrap_err()
    };
    assert!(plan(&[], &["src"]).contains("belongs to #2"));
    assert!(plan(&[], &["../other"]).contains("inside the project"));
    assert!(plan(&[1], &[]).contains("others of its mission"));
    assert!(plan(&[9], &[]).contains("#9"));
    assert_eq!(bench.now().items.len(), 2);
    led.plans("Tests of the codec", &[2], &["src/codec/tests.rs"]);

    assert!(
        led.adds("A", "build", None)
            .unwrap_err()
            .contains("needs an item")
    );
    assert!(
        led.adds("A", "build", Some(1))
            .unwrap_err()
            .contains("needs an item")
    );
    assert!(
        led.adds("A", "paint", Some(2))
            .unwrap_err()
            .contains("explore")
    );
    led.adds("A", "build", Some(2)).unwrap();
    let refused = led.adds("B", "build", Some(2)).unwrap_err();
    assert!(refused.contains("`A` works on #2"), "{refused}");
    let early = led.home.calls("end_mission", json!({"reached": true}));
    assert!(early.unwrap_err().contains("#2"));
}

#[test]
fn only_whoever_leads_a_mission_is_told_how_and_has_the_tools() {
    let bench = Bench::new();
    let led = bench.led();
    let is_told = |actor: &Actor| actor.setup.instructions.contains("Leading a mission");
    assert!(is_told(&led.home));
    led.home
        .calls("begin_mission", json!({"item": 1}))
        .unwrap_err();
    led.adds("Scout", "explore", None).unwrap();
    let (scout, _) = bench.next_member();
    let member = json!({"name": "X", "duty": "explore", "task": "Y"});
    let end = json!({"reached": true});
    for (tool, arguments) in [
        ("add_part", json!({"title": "X", "done_means": "Y"})),
        ("add_member", member.clone()),
        ("replace_member", json!({"member": "Scout", "task": "Y"})),
        ("end_mission", end.clone()),
        ("begin_mission", json!({"item": 1})),
        ("update_item", json!({"item": 1, "state": "done"})),
    ] {
        scout.calls(tool, arguments).unwrap_err();
    }
    assert!(!is_told(&scout) && bench.mission().members.len() == 1);

    led.home.calls("end_mission", end).unwrap();
    let home = bench.renewed(led.home);
    assert!(!is_told(&home));
    home.calls("add_member", member).unwrap_err();
}

#[test]
fn a_mission_belongs_to_a_project() {
    let bench = Bench::new();
    let (_, home) = bench.busy_bot("Grace");
    let item = json!({"title": "X", "done_means": "Y"});
    home.calls("create_item", item).unwrap();
    home.calls("begin_mission", json!({"item": 1})).unwrap_err();
    assert!(bench.now().missions.is_empty());
}

#[test]
fn only_so_many_members_work_at_once() {
    let bench = Bench::new();
    bench.limit(json!({"members": 1}));
    let led = bench.led();
    led.adds("One", "explore", None).unwrap();
    led.adds("Two", "explore", None).unwrap();
    let (one, _) = bench.next_member();
    a_while();
    assert!(bench.stage.is_empty());
    one.finishes(true);
    bench.next_member();
}

#[test]
fn a_mission_at_its_limit_stops_until_the_user_lets_it_go_on() {
    let bench = Bench::new();
    bench.limit(json!({"turns": 2}));
    let led = bench.led();
    led.adds("One", "explore", None).unwrap();
    let (one, _) = bench.next_member();
    led.adds("Two", "explore", None).unwrap();
    let limit = MissionState::Stopped(Halt::Limit(MissionLimit::Turns));
    bench.sees_mission_as(limit);
    assert_eq!(bench.asks_about(), ["Limit(Turns)"]);
    // Whoever is at it comes to an end, and nobody hears of it yet.
    one.finishes(true);
    led.home.ends(Outcome::Completed);
    a_while();
    assert!(led.home.is_left_alone());

    let id = bench.mission().id;
    bench.does(MissionCommand::Continue(id));
    let told = led.home.begins();
    assert!(told.contains("from=\"One\" kind=\"report\""), "{told}");
    bench.next_member();
    assert!(bench.mission().is_at_work());
}

#[test]
fn a_mission_keeps_what_each_one_in_it_has_used_and_a_portrait_for_each_member() {
    let bench = Bench::new();
    let led = bench.led();
    led.adds("One", "explore", None).unwrap();
    led.adds("Two", "explore", None).unwrap();
    let uses = |actor: &Actor, output| {
        let usage = Usage {
            output,
            ..Usage::default()
        };
        actor.tell(Update::Entry(Entry::Ended {
            outcome: Outcome::Completed,
            usage: Some(usage),
        }));
    };
    for (member, _) in [(); 2].map(|()| bench.next_member()) {
        uses(&member, 20);
    }
    uses(&led.home, 300);
    let has_used = |mission: &Mission| mission.used().tokens() == 340;
    let workbench = bench.sees(|workbench| workbench.missions.iter().any(has_used));
    let mission = &workbench.missions[0];
    let used = |session| mission.used().tokens_of(session);
    let home = workbench.home(mission.space).unwrap().id;
    let [one, two] = &mission.members[..] else {
        panic!("{:?}", mission.members);
    };
    assert_eq!([home, one.session, two.session].map(used), [300, 20, 20]);
    let portraits = [workbench.bots[0].portrait, one.portrait, two.portrait];
    let is_unique = |it| portraits.iter().filter(|other| **other == it).count() == 1;
    assert!(portraits.into_iter().all(is_unique), "{portraits:?}");
}

#[test]
fn whoever_leads_is_woken_from_a_silence_once_and_then_the_user_is_asked() {
    let bench = Bench::new();
    let led = bench.led();
    led.plans("Codec", &[], &["codec.rs"]);
    let told = led.reads();
    assert!(told.contains("#2 Codec"), "{told}");
    led.home.ends(Outcome::Completed);
    bench.sees_mission_as(MissionState::Stopped(Halt::Silence));
    assert_eq!(bench.asks_about(), ["Silence"]);
    a_while();
    assert!(led.home.is_left_alone());

    bench.does(MissionCommand::Continue(bench.mission().id));
    led.home.begins();
    // As long as the user has something to answer, nobody else has to be woken.
    let question = json!({"question": "Which codec?", "item": 2});
    led.home.calls("ask_user", question).unwrap();
    led.home.ends(Outcome::Completed);
    a_while();
    assert!(led.home.is_left_alone() && bench.mission().is_at_work());
}

#[test]
fn what_has_passed_is_joined_also_if_mia_ends_before_that() {
    let bench = Bench::new();
    let led = bench.led();
    led.plans("Codec", &[], &["codec.rs"]);
    led.adds("Codec", "build", Some(2)).unwrap();
    let (codec, folder) = bench.next_member();
    write(&folder, &[("codec.rs", "")]);
    let report = json!({"succeeded": true, "text": "That is all."});
    codec.calls("report", report).unwrap();
    led.reads();
    // It cannot be joined as long as the agent is there.
    led.passes(2).unwrap();
    assert!(!bench.item(2).is_closed());
    let later = bench.after_power_cut();
    later.sees_done(2);
    let branch = led.branch(&later);
    assert_eq!(files(&led.project, &branch), ["README.md", "codec.rs"]);
}

/// A member has done its part, and it is to be joined.
fn passed(bench: &Bench) -> (Led, PathBuf) {
    let led = bench.led();
    led.plans("Codec", &[], &["codec.rs"]);
    led.adds("Codec", "build", Some(2)).unwrap();
    let (codec, folder) = bench.next_member();
    write(&folder, &[("codec.rs", "")]);
    codec.finishes(true);
    led.reads();
    (led, folder)
}

impl Bench {
    /// Waits until the user is asked to mend something, and returns since when.
    #[track_caller]
    fn sees_hurdle(&self, hurdle: &Hurdle) -> Timestamp {
        let mends = |mission: &Mission| match mission.standstill() {
            Some(Standstill::Hurdle { hurdle: it, since }) if it == hurdle => Some(since),
            _ => None,
        };
        let workbench = self.sees(|it| it.missions.iter().any(|it| mends(it).is_some()));
        mends(&workbench.missions[0]).unwrap()
    }
}

#[test]
fn what_only_the_user_can_mend_is_asked_once_and_joined_by_itself_after_that() {
    let bench = Bench::new();
    let (led, _) = passed(&bench);
    bench.at("2026-07-01T08:00:00Z");
    bench.has_author(false);
    led.passes(2).unwrap();
    let since = bench.sees_hurdle(&Hurdle::NoAuthor);
    assert_eq!(bench.asks_about(), ["NoAuthor"]);
    // It tries again, and neither asks once more nor bothers an agent.
    bench.at("2026-07-01T08:01:00Z");
    a_while();
    assert_eq!(bench.sees_hurdle(&Hurdle::NoAuthor), since);
    led.home.ends(Outcome::Completed);
    a_while();
    assert!(led.home.is_left_alone() && bench.stage.is_empty());
    // Whoever has something else to do goes on.
    assert!(bench.mission().is_at_work());

    bench.has_author(true);
    a_while();
    assert!(!bench.item(2).is_closed(), "not before a minute has passed");
    bench.at("2026-07-01T08:02:00Z");
    bench.sees_done(2);
    bench.sees(|it| it.missions[0].standstill().is_none());
    let branch = led.branch(&bench);
    assert_eq!(files(&led.project, &branch), ["README.md", "codec.rs"]);
}

#[test]
fn what_waits_for_the_user_is_joined_as_soon_as_they_say_so_or_start_mia_again() {
    let bench = Bench::new();
    let (led, _) = passed(&bench);
    let branch = led.branch(&bench);
    let lock = led.project.join(format!(".git/refs/heads/{branch}.lock"));
    fs::write(&lock, "").unwrap();
    led.passes(2).unwrap();
    let first = bench.sees_hurdle(&Hurdle::Locked(lock.clone()));
    let again = MissionCommand::Continue(bench.mission().id);
    bench.does(again.clone());
    bench.sees(|it| {
        matches!(
            it.missions[0].standstill(),
            Some(Standstill::Hurdle { hurdle, since })
                if *hurdle == Hurdle::Locked(lock.clone()) && since > first
        )
    });
    let later = bench.after_power_cut();
    later.sees_hurdle(&Hurdle::Locked(lock.clone()));

    fs::remove_file(lock).unwrap();
    later.does(again);
    later.sees_done(2);
    assert_eq!(files(&led.project, &branch), ["README.md", "codec.rs"]);
}

#[test]
fn the_user_has_nothing_to_mend_for_an_item_that_is_canceled() {
    let bench = Bench::new();
    let (led, _) = passed(&bench);
    bench.at("2026-07-01T08:00:00Z");
    bench.has_author(false);
    led.passes(2).unwrap();
    bench.sees_hurdle(&Hurdle::NoAuthor);
    let cancel = json!({"item": 2, "state": "canceled"});
    led.home.calls("update_item", cancel).unwrap();
    bench.at("2026-07-01T08:01:00Z");
    bench.sees(|it| it.missions[0].standstill().is_none());
}

#[test]
fn nothing_is_joined_to_a_project_that_the_user_does_not_trust_any_more() {
    let bench = Bench::new();
    let (led, _) = passed(&bench);
    let project = bench.mission().space.project.unwrap();
    let trust = |trusted| ProjectCommand::Trust { project, trusted };
    bench.does(trust(false));
    led.passes(2).unwrap();
    bench.sees_hurdle(&Hurdle::NotTrusted);
    bench.does(trust(true));
    bench.does(MissionCommand::Continue(bench.mission().id));
    bench.sees_done(2);
}

#[test]
fn a_member_mends_what_comes_from_its_own_work() {
    let bench = Bench::new();
    let (led, folder) = passed(&bench);
    // A git that was cut off leaves this behind.
    let private = git(&folder, &["rev-parse", "--absolute-git-dir"]);
    fs::write(Path::new(&private).join("index.lock"), "").unwrap();
    led.passes(2).unwrap();
    let (_, same) = bench.next_member_told("index.lock");
    assert_eq!(same, folder);
    assert_eq!(bench.asks_about(), [""; 0]);
}

#[test]
fn a_member_that_is_stopped_while_it_is_joined_is_joined_all_the_same() {
    let bench = Bench::new();
    let led = bench.led();
    led.plans("Codec", &[], &["codec.rs"]);
    led.adds("Codec", "build", Some(2)).unwrap();
    let (codec, folder) = bench.next_member();
    write(&folder, &[("codec.rs", "")]);
    codec.finishes(true);
    led.reads();
    led.passes(2).unwrap();
    let id = bench.worker("Codec");
    bench.does(SessionCommand::Stop(id));
    let refused = led.home.calls("stop_worker", json!({"worker": "Codec"}));
    refused.unwrap_err();
    bench.sees_done(2);
    let branch = led.branch(&bench);
    assert_eq!(files(&led.project, &branch), ["README.md", "codec.rs"]);
}

#[test]
fn the_user_cancels_a_mission_and_decides_on_what_was_joined() {
    let bench = Bench::new();
    let led = bench.led();
    let [(codec, folder), (tests, _)] = [(2, "Codec"), (3, "Tests")].map(|(item, name)| {
        led.plans(name, &[], &[]);
        led.adds(name, "build", Some(item)).unwrap();
        bench.next_member()
    });
    write(&folder, &[("codec.rs", "")]);
    codec.finishes(true);
    led.reads();
    led.passes(2).unwrap();
    bench.sees_done(2);
    let reopen = ItemCommand::Reopen(bench.item(2).id);
    assert_eq!(bench.tries(reopen.clone()), Err(Refused::InMission));
    let id = bench.mission().id;
    bench.does(MissionCommand::Cancel(id));
    bench.sees_mission_as(MissionState::Over(Ending::Canceled));
    assert_eq!(
        bench.tries(MissionCommand::Continue(id)),
        Err(Refused::Gone)
    );
    tests.leaves();
    let verdict = bench.sees_verdict(bench.worker("Tests"));
    assert_eq!(verdict, Verdict::Missing(NoReport::StoppedByUser));
    assert_eq!(bench.item(3).state(), &ItemState::Canceled);
    let home = bench.renewed(led.home);
    let mail = home.begins();
    assert!(mail.contains("canceled the mission"), "{mail}");
    home.ends(Outcome::Completed);
    bench.sees(|it| it.sessions.iter().any(Session::is_undecided));
    assert_eq!(bench.asks_about(), ["Fast decoder"]);
    bench.does(reopen);
}

#[test]
fn the_user_says_once_what_the_members_of_a_mission_may_do() {
    let bench = Bench::new();
    let led = bench.led();
    let id = bench.mission().id;
    led.adds("One", "explore", None).unwrap();
    let (one, _) = bench.next_member();
    let before = one.setup.settings.permission;
    assert_eq!(before, PermissionMode::AcceptEdits);
    let approval = |id: &str, effect| Approval {
        id: id.into(),
        effect,
        scope: None,
    };
    let inquiry = Inquiry {
        id: InquiryId("run".into()),
        subject: Subject::Tool {
            call: ToolCall {
                id: "1".into(),
                kind: ToolKind::Run,
                title: "cargo test".into(),
                input: String::new(),
                changes: Vec::new(),
            },
            reason: None,
            approvals: vec![
                approval("yes", Effect::AllowOnce),
                approval("no", Effect::Deny),
            ],
        },
    };
    one.tell(Update::Asking(inquiry.clone()));
    one.tell(Update::Signal(Signal::Asking(Dialog::Approval)));
    let asks = SessionState::Asking(Dialog::Approval);
    bench.sees(|it| it.sessions.iter().any(|it| it.state == asks));

    let everything = PermissionMode::FullAccess;
    bench.does(MissionCommand::SetPermission(id, everything));
    let Asked::Change(settings) = one.is_asked() else {
        panic!("its settings change");
    };
    assert_eq!(settings.permission, everything);
    // What it has asked before needs no answer of the user any more.
    let allowed = Response::Approval("yes".into());
    assert_eq!(one.is_asked(), Asked::Answer(inquiry.id, allowed));

    led.adds("Two", "explore", None).unwrap();
    let (two, _) = bench.next_member();
    assert_eq!(two.setup.settings.permission, everything);
    // Whoever leads works elsewhere, so what it may do is a matter of its own.
    let home = bench.mission().session.unwrap();
    let may = |bench: &Bench, id| bench.now().session(id).unwrap().permission;
    assert_eq!(may(&bench, home), PermissionMode::Ask);
    let selection = bench.now().session(home).unwrap().agent.selection.clone();
    bench.does(SessionCommand::Change {
        session: home,
        selection,
        permission: PermissionMode::AcceptEdits,
    });
    assert_eq!(may(&bench, home), PermissionMode::AcceptEdits);
    let members = bench.mission().members;
    assert!(
        members
            .iter()
            .all(|it| may(&bench, it.session) == everything)
    );
}

#[test]
fn raising_a_limit_lets_a_mission_go_on_and_more_members_begin() {
    let bench = Bench::new();
    let led = bench.led();
    let id = bench.mission().id;
    let tight = MissionLimits {
        members: Some(1),
        turns: Some(2),
        ..MissionLimits::default()
    };
    bench.does(MissionCommand::SetLimits(id, tight.clone()));
    led.adds("One", "explore", None).unwrap();
    led.adds("Two", "explore", None).unwrap();
    let (one, _) = bench.next_member();
    a_while();
    assert!(bench.stage.is_empty(), "only one member may work at once");

    // One took the second turn, so the third stops the mission at its turn limit.
    one.finishes(true);
    bench.sees_mission_as(MissionState::Stopped(Halt::Limit(MissionLimit::Turns)));
    assert_eq!(bench.mission().used().turns, 2);

    // Raising both limits resumes the mission without losing what it has already used.
    let wider = MissionLimits {
        members: Some(2),
        turns: Some(5),
        ..tight
    };
    bench.does(MissionCommand::SetLimits(id, wider.clone()));
    let (two, _) = bench.next_member();
    assert!(bench.mission().is_at_work());
    assert_eq!(bench.mission().terms.limits, wider);
    assert!(bench.mission().used().turns >= 3);
    two.finishes(true);
}

#[test]
fn closing_a_mission_refuses_overlapping_close_and_cancels_cleanly_when_mia_ends() {
    let bench = Bench::new();
    let led = bench.led();
    let id = bench.mission().id;
    let space = bench.mission().space;
    led.plans("Codec", &[], &["codec.rs"]);
    led.adds("Codec", "build", Some(2)).unwrap();
    let (builder, folder) = bench.next_member();
    write(&folder, &[("codec.rs", "pub fn decode() {}\n")]);
    builder.finishes(true);
    let _ = led.reads();
    led.passes(2).unwrap();
    bench.sees_done(2);

    let filter = bench.folder.path().join("pause-close");
    let stage = bench.folder.path().display();
    crate::script::write(
        &filter,
        &format!("touch \"{stage}/closing\"; sleep 60; exec cat"),
    );
    fs::create_dir_all(led.project.join(".git/info")).unwrap();
    fs::write(
        led.project.join(".git/info/attributes"),
        "codec.rs filter=pause\n",
    )
    .unwrap();
    git(
        &led.project,
        &["config", "filter.pause.smudge", filter.to_str().unwrap()],
    );

    let _canceled = bench.engine.send(MissionCommand::Cancel(id));
    wait_until(|| bench.folder.path().join("closing").exists());
    assert_eq!(
        bench.tries(MissionCommand::Cancel(id)),
        Err(Refused::AtWork)
    );
    let end_refused = led
        .home
        .calls("end_mission", json!({"reached": false}))
        .unwrap_err();
    assert!(end_refused.contains("Try again"), "{end_refused}");

    let home_id = bench.now().home(space).unwrap().id;
    bench.does(SessionCommand::Stop(home_id));
    led.home.leaves();
    assert!(bench.engine.quit(std::time::Duration::from_secs(5)));
}
