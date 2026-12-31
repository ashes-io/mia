//! How a mission begins: the bot proposes, and the user decides if they have a say in it.

use mia_domain::*;
use serde_json::json;

use crate::{agent::*, bench::*, landing::git};

/// Its brief is for the user to agree to.
const TEAMWORK: WishedMission = WishedMission {
    formation: Formation::Teamwork,
    team: None,
};

/// A bot in a turn for something that the user wants to have done like this. The goal is its item
/// #1.
struct Asked {
    home: Actor,
    space: Space,
}

impl Bench {
    fn wished(&self, wish: Option<WishedMission>) -> Asked {
        let space = self.joins(self.bot("Ada"), self.repository("decoder"));
        let home = self.busy_in(space);
        home.ends(Outcome::Completed);
        let words = Words {
            wish,
            ..Words::from("Make the decoder faster")
        };
        self.does(SessionCommand::Say {
            session: self.home_in(space),
            words,
            steer: false,
        });
        let told = home.begins();
        let named = wish.map(|it| format!("in the formation `{}`", it.formation.name()));
        assert_eq!(told.contains("in the formation"), wish.is_some(), "{told}");
        assert!(told.contains(&named.unwrap_or_default()), "{told}");
        let goal = json!({"title": "Fast decoder", "done_means": "It takes half the time."});
        home.calls("create_item", goal).unwrap();
        Asked { home, space }
    }

    fn home_in(&self, space: Space) -> SessionId {
        self.now().home(space).unwrap().id
    }

    fn proposal(&self) -> Proposal {
        let workbench = self.now();
        let [proposal] = &workbench.proposals[..] else {
            panic!("{:?}", workbench.proposals);
        };
        proposal.clone()
    }

    fn agrees_to(&self, proposal: &Proposal) -> Result<(), Refused> {
        self.tries(as_proposed(proposal))
    }
}

impl Asked {
    fn proposes(&self) -> Result<String, String> {
        let brief = [json!({"text": "Decoding is fast.", "check": "`bench` says 10 ms."})];
        let mission = json!({"item": 1, "requirements": brief});
        self.home.calls("begin_mission", mission)
    }

    /// Goes on as whoever leads the mission that has just begun.
    fn leads(self, bench: &Bench) -> (Actor, String) {
        self.home.ends(Outcome::Completed);
        self.home.leaves();
        let home = bench.stage.enter();
        let told = home.begins();
        (home, told)
    }
}

/// The user agrees without a change.
pub fn as_proposed(proposal: &Proposal) -> ProposalCommand {
    ProposalCommand::Begin {
        proposal: proposal.id,
        title: "Fast decoder".into(),
        done_means: "It takes half the time.".into(),
        terms: Box::new(proposal.terms.clone()),
    }
}

#[test]
fn a_bot_that_decides_by_itself_begins_at_once() {
    let bench = Bench::new();
    let asked = bench.wished(None);
    asked.proposes().unwrap();
    let workbench = bench.now();
    assert!(workbench.proposals.is_empty());
    assert_eq!(
        workbench.missions[0].terms.formation,
        Formation::Orchestrator
    );
    let act = Entry::Act(Act::Began(workbench.missions[0].id));
    bench.reads(bench.home_in(asked.space), |entries| entries.contains(&act));
}

#[test]
fn a_mission_in_the_formation_that_the_user_has_chosen_begins_at_once() {
    let bench = Bench::new();
    let asked = bench.wished(Some(WishedMission {
        formation: Formation::Swarm,
        team: None,
    }));
    asked.proposes().unwrap();
    let workbench = bench.now();
    assert!(workbench.proposals.is_empty());
    assert_eq!(workbench.missions[0].terms.formation, Formation::Swarm);
    let (home, told) = asked.leads(&bench);
    assert!(
        told.contains("#1 Fast decoder") && told.contains("half the time"),
        "{told}"
    );
    let part = json!({"title": "Codec", "done_means": "Its tests pass."});
    home.calls("add_part", part).unwrap();
}

#[test]
fn a_mission_with_a_brief_begins_when_the_user_agrees() {
    let bench = Bench::new();
    let asked = bench.wished(Some(TEAMWORK));
    let other = json!({"item": 1, "formation": "orchestrator"});
    let refused = asked.home.calls("begin_mission", other).unwrap_err();
    assert!(
        refused.contains("has chosen the formation `teamwork`"),
        "{refused}"
    );
    assert!(bench.now().proposals.is_empty());

    asked.proposes().unwrap();
    let proposal = bench.proposal();
    let needs = |workbench: &Workbench| {
        let overview = workbench.overview(None, jiff::Timestamp::now());
        overview.needs_you == [Need::Proposal(&proposal)]
    };
    assert!(needs(&bench.now()) && bench.now().missions.is_empty());
    let act = Entry::Act(Act::Proposed(proposal.id, proposal.terms.goal));
    bench.reads(proposal.session, |entries| entries.contains(&act));

    bench.agrees_to(&proposal).unwrap();
    assert_eq!(bench.agrees_to(&proposal), Err(Refused::Gone));
    let workbench = bench.now();
    let [mission] = &workbench.missions[..] else {
        panic!("{:?}", workbench.missions);
    };
    assert_eq!((mission.id, &mission.terms), (proposal.id, &proposal.terms));
    assert!(workbench.proposals.is_empty());
    let (_, told) = bench.next_lead();
    assert!(told.contains("Decoding is fast."), "{told}");
}

#[test]
fn a_mission_begins_with_what_the_user_has_changed() {
    let bench = Bench::new();
    let asked = bench.wished(Some(TEAMWORK));
    asked.proposes().unwrap();
    let proposal = bench.proposal();
    let mut terms = proposal.terms.clone();
    terms.formation = Formation::Workflow;
    let with = |terms: &Terms| ProposalCommand::Begin {
        proposal: proposal.id,
        title: "Faster decoder".into(),
        done_means: "It takes a third of the time.".into(),
        terms: Box::new(terms.clone()),
    };
    // There is no script to agree to.
    assert_eq!(bench.tries(with(&terms)), Err(Refused::Empty));
    terms.formation = Formation::Orchestrator;
    terms.limits.turns = Some(20);
    bench.does(with(&terms));
    let workbench = bench.now();
    assert_eq!(workbench.missions[0].terms, terms);
    let (_, told) = asked.leads(&bench);
    assert!(
        told.contains("Faster decoder") && told.contains("a third"),
        "{told}"
    );
}

#[test]
fn a_mission_begins_with_the_team_that_the_user_has_seen() {
    let bench = Bench::new();
    let chosen = Team {
        id: new_id(),
        name: "Careful".into(),
        rows: vec![TeamRow {
            duty: Duty::Build,
            entries: vec![Who::Agent(agent_of("elsewhere")).into()],
            elsewhere: false,
        }],
    };
    let asked = bench.wished(Some(TEAMWORK));
    asked.proposes().unwrap();
    let mut proposal = bench.proposal();
    assert_eq!(proposal.terms.team, None);

    proposal.terms.team = Some(chosen.clone());
    bench.agrees_to(&proposal).unwrap();
    assert_eq!(bench.now().missions[0].terms.team, Some(chosen));
}

#[test]
fn a_brief_waits_for_the_user_also_if_the_bot_has_chosen_the_formation() {
    let bench = Bench::new();
    let asked = bench.wished(None);
    let without = json!({"item": 1, "formation": "teamwork"});
    let refused = asked.home.calls("begin_mission", without).unwrap_err();
    assert!(refused.contains("`requirements`"), "{refused}");
    let brief = json!({
        "item": 1,
        "formation": "teamwork",
        "requirements": [{"text": "Decoding is fast.", "check": "`bench` says 10 ms."}],
        "off_limits": ["The API"],
    });
    asked.home.calls("begin_mission", brief).unwrap();
    let proposal = bench.proposal();
    let brief = proposal.terms.brief.clone().unwrap();
    assert_eq!(brief.requirements[0].check, "`bench` says 10 ms.");
    assert_eq!(brief.off_limits, ["The API"]);

    // The bot goes by the one that the user has agreed to.
    let mut changed = proposal;
    let brief = changed.terms.brief.as_mut().unwrap();
    brief.requirements[0].check = "`bench` says 5 ms.".into();
    bench.agrees_to(&changed).unwrap();
    let (_, _) = bench.next_lead();
    let home = bench.renewed(asked.home);
    let told = home.calls("overview", json!({})).unwrap();
    assert!(told.contains("`bench` says 5 ms."), "{told}");
    assert!(told.contains("off limits: The API"), "{told}");
}

#[test]
fn another_proposal_takes_the_place_of_the_one_that_the_user_looks_at() {
    let bench = Bench::new();
    let asked = bench.wished(Some(TEAMWORK));
    asked.proposes().unwrap();
    let seen = bench.proposal();
    asked.proposes().unwrap();
    assert_ne!(bench.proposal().id, seen.id);
    assert_eq!(bench.agrees_to(&seen), Err(Refused::Gone));
    assert!(bench.now().missions.is_empty());
    bench.agrees_to(&bench.proposal()).unwrap();
}

#[test]
fn a_bot_hears_what_the_user_wants_instead_of_its_proposal() {
    let bench = Bench::new();
    let asked = bench.wished(Some(TEAMWORK));
    asked.proposes().unwrap();
    asked.home.ends(Outcome::Completed);
    let dismiss = |words| ProposalCommand::Dismiss {
        proposal: bench.proposal().id,
        words,
    };
    bench.does(dismiss("One of you is enough.".into()));
    assert!(bench.now().proposals.is_empty());
    let told = asked.home.begins();
    assert_eq!(told, "~~#1 Fast decoder~~\n\nOne of you is enough.");
    // The user has not said again how they want it.
    asked.proposes().unwrap();
    assert_eq!(bench.now().missions.len(), 1);
}

#[test]
fn a_proposal_is_still_there_after_a_restart() {
    let bench = Bench::new();
    let asked = bench.wished(Some(TEAMWORK));
    asked.proposes().unwrap();
    let proposal = bench.proposal();
    asked.home.ends(Outcome::Completed);
    let later = bench.after_power_cut();
    assert_eq!(later.proposal(), proposal);
    later.agrees_to(&proposal).unwrap();
    let told = later.stage.enter().begins();
    assert!(told.contains("Decoding is fast."), "{told}");
}

#[test]
fn a_mission_does_not_begin_for_a_bot_that_is_paused_or_gone() {
    let bench = Bench::new();
    let asked = bench.wished(Some(TEAMWORK));
    asked.proposes().unwrap();
    let (proposal, bot) = (bench.proposal(), asked.space.bot);
    let pause = |paused| BotCommand::Pause { bot, paused };
    bench.does(pause(true));
    assert_eq!(bench.agrees_to(&proposal), Err(Refused::BotPaused));
    assert_eq!(bench.proposal(), proposal);
    bench.does(pause(false));
    bench.does(BotCommand::Delete(bot));
    assert!(bench.now().proposals.is_empty());
    assert_eq!(bench.agrees_to(&proposal), Err(Refused::Gone));
}

#[test]
fn a_mission_waits_for_what_only_the_user_can_mend() {
    let bench = Bench::new();
    let project = bench.project("notes", true);
    let space = bench.joins(bench.bot("Ada"), project);
    let trust = |trusted| bench.does(ProjectCommand::Trust { project, trusted });
    let home = bench.busy_in(space);
    let goal = json!({"title": "Fast decoder", "done_means": "It takes half the time."});
    home.calls("create_item", goal).unwrap();
    let told = home.calls("begin_mission", json!({"item": 1})).unwrap();
    assert!(told.contains("no git repository"), "{told}");
    let proposal = bench.proposal();
    let refused = bench.agrees_to(&proposal);
    let hurdle = bench.now().hurdle_of(&proposal).unwrap();
    assert!(told.contains(&hurdle.to_string()), "{hurdle}");
    assert_eq!(refused, Err(Refused::Landing(hurdle)));

    trust(false);
    home.calls("begin_mission", json!({"item": 1})).unwrap();
    let proposal = bench.proposal();
    let in_the_way = || bench.now().hurdle_of(&proposal);
    assert_eq!(in_the_way(), Some(Hurdle::NotTrusted));
    assert_eq!(
        bench.agrees_to(&proposal),
        Err(Refused::Landing(Hurdle::NotTrusted))
    );
    trust(true);
    assert_eq!(in_the_way(), None);
    let folder = bench.folder.path().join("notes");
    git(&folder, &["init", "-q"]);
    git(&folder, &["commit", "-q", "--allow-empty", "-m", "Begin"]);
    bench.has_author(false);
    let refused = bench.agrees_to(&proposal);
    assert_eq!(refused, Err(Refused::Landing(Hurdle::NoAuthor)));
    bench.has_author(true);
    bench.agrees_to(&proposal).unwrap();
    assert_eq!(bench.now().missions.len(), 1);
}

#[test]
fn nothing_is_proposed_for_what_is_closed() {
    let bench = Bench::new();
    let asked = bench.wished(Some(TEAMWORK));
    asked.proposes().unwrap();
    let canceled = json!({"item": 1, "state": "canceled"});
    asked.home.calls("update_item", canceled).unwrap();
    assert!(bench.now().proposals.is_empty());
    asked.proposes().unwrap_err();
}

#[test]
fn no_mission_begins_while_another_goes_on() {
    let bench = Bench::new();
    let asked = bench.wished(None);
    asked.proposes().unwrap();
    let refused = asked.proposes().unwrap_err();
    assert!(
        refused.contains("the mission for #1 goes on here"),
        "{refused}"
    );
}

#[test]
fn archiving_or_deleting_the_proposing_session_forgets_its_open_proposal() {
    let bench = Bench::new();
    let asked = bench.wished(Some(TEAMWORK));
    asked.proposes().unwrap();
    let home_id = bench.home_in(asked.space);
    assert_eq!(bench.now().proposals.len(), 1);

    bench.does(SessionCommand::Archive {
        session: home_id,
        archived: true,
    });
    asked.home.leaves();
    assert!(bench.now().proposals.is_empty());

    let bench = Bench::new();
    let second = bench.wished(Some(TEAMWORK));
    second.proposes().unwrap();
    let second_home = bench.home_in(second.space);
    assert_eq!(bench.now().proposals.len(), 1);
    bench.does(SessionCommand::Delete(second_home));
    second.home.leaves();
    assert!(bench.now().proposals.is_empty());
}
