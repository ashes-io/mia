//! Agents that the user has blocked.

use mia_domain::*;
use serde_json::json;

use crate::{agent::*, bench::*};

impl Bench {
    /// Blocks these agents, and no others. The user wants `usual` wherever nothing else is chosen.
    fn blocks(&self, agents: &[&str], usual: Option<&str>) {
        let blocked = agents.iter().map(|id| (*id, json!({"blocked": true})));
        let blocked: serde_json::Map<_, _> = blocked.map(|(id, it)| (id.into(), it)).collect();
        self.does(Command::Set {
            name: AgentSettings::NAME.into(),
            value: json!({"default": usual, "agents": blocked}),
        });
    }
}

#[test]
fn it_is_started_for_nothing_until_the_user_unblocks_it() {
    let bench = Bench::new();
    bench.blocks(&[SCRIPTED], None);
    let id = || AgentId(SCRIPTED.into());
    let blocked = || Refused::Agent(Obstacle::Blocked);
    assert_eq!(bench.engine.find(id()).wait(), Err(blocked()));
    assert_eq!(bench.engine.models(id()).wait(), Err(blocked()));
    let new = bench.new_session(bench.project("work", true));
    let session = new.id;
    bench.does(SessionCommand::Start(new));
    bench.sees_state(session, &SessionState::CannotStart(Obstacle::Blocked));
    assert!(bench.stage.is_empty());

    bench.blocks(&[], None);
    bench.does(SessionCommand::Resume(session));
    bench.stage.enter();
    bench.sees_state(session, &SessionState::Idle(None));
}

#[test]
fn what_it_is_doing_it_finishes_and_then_it_ends() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    bench.say(session, "Fix the parser");
    agent.begins();
    bench.blocks(&[SCRIPTED], None);
    a_while();
    assert!(agent.is_left_alone());
    agent.ends(Outcome::Completed);
    agent.leaves();
    bench.sees_state(session, &SessionState::Stopped { interrupted: false });

    bench.say(session, "And the manual");
    bench.sees_state(session, &SessionState::CannotStart(Obstacle::Blocked));
    assert!(bench.stage.is_empty());
}

#[test]
fn a_bot_begins_what_is_new_with_the_usual_agent_and_may_do_no_more() {
    let bench = Bench::new();
    let space = bench.joins(bench.bot("Ada"), bench.repository("decoder"));
    let old = bench.now().home(space).unwrap().id;
    let all = json!({"permission": "FullAccess"});
    bench.does(Command::Set {
        name: AgentSettings::NAME.into(),
        value: json!({"default": OTHER, "agents": {SCRIPTED: {"blocked": true}, OTHER: all}}),
    });
    bench.tell_in(space, "Begin");
    let home = bench.stage.enter();
    assert_eq!(home.agent, OTHER);
    home.begins();
    let workbench = bench.now();
    let new = workbench.home(space).unwrap();
    assert_ne!(
        new.id, old,
        "the conversation with the other agent is left alone"
    );
    assert_eq!(new.permission, PermissionMode::Ask);
    assert_eq!(workbench.session(old).unwrap().agent, agent_of(SCRIPTED));
    let job = json!({"project": "decoder", "task": "Fix the parser"});
    home.calls("start_worker", job).unwrap();
    assert_eq!(bench.stage.enter().agent, OTHER);

    // Nothing of what the user has set up has changed.
    assert_eq!(workbench.bot(space.bot).unwrap().agent, agent_of(SCRIPTED));
    bench.blocks(&[], None);
    assert_eq!(bench.now().home(space).unwrap().id, old);
}

#[test]
fn the_usual_agent_counts_as_not_chosen_while_it_is_blocked() {
    let bench = Bench::new();
    bench.blocks(&[SCRIPTED], Some(SCRIPTED));
    let project = bench.repository("decoder");
    let begins = |words: &str| {
        let words = words.into();
        bench.does(ProjectCommand::Say { project, words });
        let agent = bench.stage.enter();
        agent.begins();
        agent.agent
    };
    assert_eq!(begins("Make it faster"), OTHER);
}

#[test]
fn what_is_said_in_the_room_goes_to_a_line_that_can_work() {
    let bench = Bench::new();
    let project = bench.repository("decoder");
    let say = |words: &str| {
        let words = words.into();
        bench.does(ProjectCommand::Say { project, words });
    };
    say("Make it faster");
    let agent = bench.stage.enter();
    assert_eq!(agent.agent, SCRIPTED);
    agent.begins();
    agent.ends(Outcome::Completed);
    let lead = bench.now().bots[0].name.clone();
    bench.blocks(&[SCRIPTED], None);
    agent.leaves();

    say("And smaller");
    let other = bench.stage.enter();
    assert_eq!(other.agent, OTHER);
    assert!(other.begins().contains("And smaller"));
    other.ends(Outcome::Completed);
    say(&format!("@{lead} And nicer"));
    assert!(other.begins().contains("And nicer"));
    assert_eq!(bench.now().bots.len(), 1, "it is the same bot");
}

#[test]
fn somebody_who_is_told_something_while_all_are_blocked_says_so() {
    let bench = Bench::new();
    let bot = bench.bot("Ada");
    bench.tell(bot, "Begin");
    let agent = bench.stage.enter();
    agent.begins();
    agent.ends(Outcome::Completed);
    bench.blocks(&[SCRIPTED, OTHER, SUPPLE], None);
    agent.leaves();
    let sessions = bench.now().sessions.len();
    bench.tell(bot, "Go on");
    let home = bench.home(bot);
    bench.sees_state(home, &SessionState::CannotStart(Obstacle::Blocked));
    assert_eq!(bench.now().sessions.len(), sessions);
}

#[test]
fn a_bot_in_a_team_takes_part_with_the_usual_agent() {
    let bench = Bench::new();
    let grace = Bot {
        agent: agent_of(OTHER),
        ..new_bot("Grace")
    };
    bench.does(BotCommand::Create {
        bot: grace.clone(),
        identity: String::new(),
    });
    let led = bench.led();
    bench.sets_team(&[(Duty::Explore, &[Who::Bot(grace.id)])]);
    bench.blocks(&[OTHER], Some(SCRIPTED));
    led.adds("Scout", "explore", None).unwrap();
    assert_eq!(bench.next_member().0.agent, SCRIPTED);
    let member = bench.mission().members[0].clone();
    assert_eq!(member.appointment.bot, Some(grace.id));
}

#[test]
fn another_agent_writes_the_helper_texts() {
    let bench = Bench::new();
    bench.blocks(&[SCRIPTED], Some(SCRIPTED));
    let draft = bench.commit_message();
    let agent = bench.stage.enter();
    assert_eq!(agent.agent, OTHER);
    agent.begins();
    agent.ends(Outcome::Completed);
    agent.leaves();
    draft.wait().unwrap();
}
