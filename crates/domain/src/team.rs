use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::{
    AgentChoice, AgentId, AgentSettings, Bot, BotId, Duty, Installation, ModelSpec, Obstacle,
    Profile, Selection, TeamId, TemplateSettings,
};

/// Who does which duty. A duty without a row is done by whoever does it
/// [as usual](Staff::usual_row).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Team {
    pub id: TeamId,
    pub name: String,
    pub rows: Vec<TeamRow>,
}

/// Who can do one duty.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TeamRow {
    pub duty: Duty,
    /// The first that can work does.
    pub entries: Vec<TeamEntry>,
    /// Whoever judges rather runs on another agent than the work it judges, or at least on another
    /// model. Without a meaning for a duty that does not judge.
    #[serde(default = "yes")]
    pub elsewhere: bool,
}

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TeamEntry {
    pub who: Who,
    /// What it is good for, in a few words. Whoever leads can ask for it by them.
    #[serde(default)]
    pub good_for: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Who {
    /// Runs like the bot whose mission it is.
    AsTheBot,
    Agent(AgentChoice),
    /// A bot of the user, with its own identity and agent.
    Bot(BotId),
}

impl From<Who> for TeamEntry {
    fn from(who: Who) -> Self {
        let good_for = String::new();
        Self { who, good_for }
    }
}

impl Team {
    pub fn row(&self, duty: &Duty) -> Option<&TeamRow> {
        self.rows.iter().find(|row| row.duty == *duty)
    }

    /// Says who can do a duty. If that is nobody, whoever is like the bot does. What is as usual
    /// anyway needs no row.
    pub fn set_row(&mut self, mut row: TeamRow) {
        self.rows.retain(|it| it.duty != row.duty);
        let usual = TeamRow::as_the_bot(row.duty.clone());
        if row.entries.is_empty() {
            row.entries.clone_from(&usual.entries);
        }
        if row != usual {
            self.rows.push(row);
        }
    }
}

impl TeamRow {
    /// Where nothing is set up: the bot's own agent, or rather another one if this duty judges.
    pub fn as_the_bot(duty: Duty) -> Self {
        Self {
            duty,
            entries: vec![Who::AsTheBot.into()],
            elsewhere: true,
        }
    }

    /// With this entry as the one that the user wants: it comes first, and does the duty whatever
    /// it has in common with the work to judge.
    pub fn led_by(mut self, entry: usize) -> Self {
        self.entries[..=entry].rotate_right(1);
        self.elsewhere = false;
        self
    }
}

/// Everybody who could do a duty, as things stand.
#[derive(Clone, Copy, Debug)]
pub struct Staff<'a> {
    pub bots: &'a [Bot],
    /// All agents there are.
    pub agents: &'a [AgentNow],
    pub settings: &'a AgentSettings,
    pub templates: &'a TemplateSettings,
}

/// What decides whether an agent can work now.
#[derive(Clone, Debug, PartialEq)]
pub struct AgentNow {
    pub id: AgentId,
    /// Why it cannot start.
    pub obstacle: Option<Obstacle>,
    /// It has mia's tools. Without them it could not even report.
    pub has_tools: bool,
    /// The one it uses by itself comes first. `None` if it has not said which there are.
    pub models: Option<Vec<ModelSpec>>,
    /// When its usage limit ends, if it has reached one.
    pub limited_until: Option<Timestamp>,
    /// It keeps failing somebody who takes part in the same mission.
    pub keeps_failing: bool,
}

impl AgentNow {
    /// As far as anybody has found out. An agent that nobody has looked for yet may well work.
    pub fn new(
        profile: &Profile,
        found: Option<&Result<Installation, Obstacle>>,
        models: Option<Vec<ModelSpec>>,
        limited_until: Option<Timestamp>,
    ) -> Self {
        let mut modes = [&profile.chat, &profile.terminal].into_iter().flatten();
        Self {
            id: profile.id.clone(),
            obstacle: found.and_then(|it| it.as_ref().err()).cloned(),
            has_tools: modes.any(|mode| mode.has_tools),
            models,
            limited_until,
            keeps_failing: false,
        }
    }

    /// Why somebody else had better work, though this one can.
    fn hindrance(&self) -> Option<WhyNot> {
        let limited = self.limited_until.map(WhyNot::Limited);
        limited.or_else(|| self.keeps_failing.then_some(WhyNot::KeepsFailing))
    }
}

/// Who does a duty.
#[derive(Clone, Debug, PartialEq)]
pub struct Chosen {
    /// Its place in the row.
    pub entry: usize,
    /// Takes part itself, with its identity.
    pub bot: Option<BotId>,
    /// Without options that the model no longer takes.
    pub runs: AgentChoice,
    /// What it has in common with the work that it judges, if there was nobody better.
    pub shares: Option<InCommon>,
    /// Nobody in the row can work now, and this is when it can, which is before all others.
    pub waits_until: Option<Timestamp>,
    /// Those before it in the row.
    pub passed_over: Vec<PassedOver>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PassedOver {
    pub entry: usize,
    pub why: WhyNot,
}

/// How somebody has come to do a duty in a mission.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appointment {
    /// The bot of the user that takes part itself, with its identity.
    pub bot: Option<BotId>,
    /// Those of the team who come before it, and why it was none of them.
    pub instead_of: Vec<(Who, WhyNot)>,
    /// What it has in common with the work that it judges.
    pub shares: Option<InCommon>,
}

/// Why an entry does not do the duty.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum WhyNot {
    CannotStart(Obstacle),
    NoTools,
    /// The agent does not offer this model any more.
    NoSuchModel(String),
    Limited(Timestamp),
    /// It has failed somebody else in this mission, however often they tried.
    KeepsFailing,
    BotGone,
    BotPaused,
    /// Somebody else has less in common with the work to judge.
    Shares(InCommon),
}

/// What two of them have in common. The more it is, the more likely both overlook the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum InCommon {
    Agent,
    AgentAndModel,
}

impl Staff<'_> {
    /// Who does a duty when `team` overrides it for one mission, or else as configured in
    /// [`TemplateSettings`], falling back to [`Self::usual_row`].
    pub fn duty_row(&self, bot: &Bot, duty: Duty, judges: bool, team: Option<&Team>) -> TeamRow {
        if let Some(row) = team
            .and_then(|team| team.row(&duty))
            .filter(|row| !row.entries.is_empty())
        {
            return row.clone();
        }
        let mut preferred = self.templates.duty_agents(&duty);
        preferred.retain(|it| !self.settings.is_blocked(&it.agent));
        match preferred.len() {
            0 => self.usual_row(bot, duty, judges),
            1 => TeamRow {
                duty,
                entries: vec![Who::Agent(preferred.remove(0)).into(), Who::AsTheBot.into()],
                elsewhere: false,
            },
            _ => TeamRow {
                duty,
                entries: preferred
                    .into_iter()
                    .map(|c| Who::Agent(c).into())
                    .collect(),
                elsewhere: true,
            },
        }
    }

    /// Who does a duty for `bot` if nothing is set up for it: whoever runs like the bot. For whoever
    /// `judges`, the other agents stand behind that.
    pub fn usual_row(&self, bot: &Bot, duty: Duty, judges: bool) -> TeamRow {
        let others = self.agents.iter().map(|agent| agent.id.clone());
        let others = others.filter(|agent| {
            judges && *agent != bot.agent.agent && !self.settings.is_blocked(agent)
        });
        let others = others.map(|agent| {
            let selection = Selection::default();
            Who::Agent(AgentChoice { agent, selection })
        });
        TeamRow {
            duty,
            entries: [Who::AsTheBot]
                .into_iter()
                .chain(others)
                .map(Into::into)
                .collect(),
            elsewhere: true,
        }
    }

    /// Who of a row works now for `bot`, or else as soon as a usage limit ends. `judged` is what has
    /// done the work, if this is a duty that judges. Tells why not for every entry if none can work.
    pub fn choose(
        &self,
        bot: &Bot,
        row: &TeamRow,
        judged: Option<&AgentChoice>,
    ) -> Result<Chosen, Vec<PassedOver>> {
        let mut able = Vec::new();
        let mut passed_over = Vec::new();
        for (entry, it) in row.entries.iter().enumerate() {
            let choice = self.choice(&it.who);
            let runs = choice.and_then(|it| self.able(it.unwrap_or_else(|| bot.agent.clone())));
            match runs {
                Ok((runs, agent)) => {
                    let shares = judged.and_then(|judged| self.shared(&runs, judged));
                    able.push((entry, runs, shares, agent));
                }
                Err(why) => passed_over.push(PassedOver { entry, why }),
            }
        }
        // Those without a limit come before all others, then those that do not keep failing, and of
        // equal ones it is the first.
        let best = able.iter().min_by_key(|(_, _, shares, agent)| {
            let shares = shares.filter(|_| row.elsewhere);
            (agent.limited_until, agent.keeps_failing, shares)
        });
        let Some((entry, runs, shares, agent)) = best.cloned() else {
            return Err(passed_over);
        };
        let others = able.into_iter().filter_map(|(entry, _, shares, agent)| {
            let why = agent.hindrance().or(shares.map(WhyNot::Shares))?;
            Some(PassedOver { entry, why })
        });
        passed_over.extend(others);
        passed_over.retain(|it| it.entry < entry);
        passed_over.sort_by_key(|it| it.entry);
        let bot = match row.entries[entry].who {
            Who::Bot(bot) => Some(bot),
            Who::AsTheBot | Who::Agent(_) => None,
        };
        Ok(Chosen {
            entry,
            bot,
            runs,
            shares,
            waits_until: agent.limited_until,
            passed_over,
        })
    }

    /// Why somebody cannot work now. Nothing is known about whoever runs [as the bot](Who::AsTheBot)
    /// before there is one.
    pub fn why_not(&self, who: &Who) -> Option<WhyNot> {
        match self.choice(who) {
            Ok(None) => None,
            Ok(Some(choice)) => match self.able(choice) {
                Ok((_, agent)) => agent.hindrance(),
                Err(why) => Some(why),
            },
            Err(why) => Some(why),
        }
    }

    /// What somebody runs. `None` if that is up to the bot whose mission it is.
    fn choice(&self, who: &Who) -> Result<Option<AgentChoice>, WhyNot> {
        match who {
            Who::AsTheBot => Ok(None),
            Who::Agent(choice) => Ok(Some(choice.clone())),
            Who::Bot(id) => {
                let bot = self.bots.iter().find(|bot| bot.id == *id);
                let bot = bot.ok_or(WhyNot::BotGone)?;
                match bot.paused {
                    true => Err(WhyNot::BotPaused),
                    false => Ok(Some(bot.agent.clone())),
                }
            }
        }
    }

    /// With what this would run, and its agent as things stand. Or else why it cannot run at all.
    fn able(&self, mut choice: AgentChoice) -> Result<(AgentChoice, &AgentNow), WhyNot> {
        let agent = self.agent(&choice.agent).ok_or_else(|| {
            let id = choice.agent.0.clone();
            WhyNot::CannotStart(Obstacle::UnknownAgent(id))
        })?;
        if let Some(obstacle) = &agent.obstacle {
            return Err(WhyNot::CannotStart(obstacle.clone()));
        }
        if !agent.has_tools {
            return Err(WhyNot::NoTools);
        }
        if let (Some(id), Some(models)) = (self.model(&choice), &agent.models) {
            let model = models.iter().find(|model| model.id == id);
            choice.selection.fit(model.ok_or(WhyNot::NoSuchModel(id))?);
        }
        Ok((choice, agent))
    }

    fn shared(&self, one: &AgentChoice, other: &AgentChoice) -> Option<InCommon> {
        (one.agent == other.agent).then(|| match self.model(one) == self.model(other) {
            true => InCommon::AgentAndModel,
            false => InCommon::Agent,
        })
    }

    /// The model that a choice comes to, as far as that is known.
    fn model(&self, choice: &AgentChoice) -> Option<String> {
        let first = || {
            Some(
                self.agent(&choice.agent)?
                    .models
                    .as_ref()?
                    .first()?
                    .id
                    .clone(),
            )
        };
        self.settings.selection(choice).model.or_else(first)
    }

    fn agent(&self, id: &AgentId) -> Option<&AgentNow> {
        self.agents.iter().find(|agent| agent.id == *id)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use uuid::Uuid;

    use super::{InCommon::*, WhyNot::*, *};
    use crate::{
        AgentPreferences, AgentTile, Capabilities, Choice, Mode, OptionKind, OptionSpec,
        OptionValue, PermissionMode, Portrait, TileColor,
    };

    fn id<T: From<Uuid>>(n: u128) -> T {
        Uuid::from_u128(n).into()
    }

    /// An agent with a model of its own, such as `claude/opus`, and an effort.
    fn runs(name: &str, effort: Option<&str>) -> AgentChoice {
        let (agent, model) = name
            .split_once('/')
            .map_or((name, None), |(a, m)| (a, Some(m)));
        let effort = effort.map(|it| ("effort".into(), OptionValue::Text(it.into())));
        AgentChoice {
            agent: AgentId(agent.into()),
            selection: Selection {
                model: model.map(Into::into),
                options: effort.into_iter().collect(),
            },
        }
    }

    fn agent(name: &str) -> Who {
        Who::Agent(runs(name, None))
    }

    fn bot(n: u128, agent: &str) -> Bot {
        Bot {
            id: id(n),
            name: "Ada".into(),
            position: String::new(),
            job: String::new(),
            portrait: Portrait::for_new_bot(None, &[]),
            agent: runs(agent, None),
            mode: Some(Mode::Chat),
            permission: PermissionMode::Ask,
            paused: false,
            paused_in: Default::default(),
            browser: true,
            template: None,
        }
    }

    /// Offers these models, each with two levels of effort.
    fn agent_now(name: &str, models: &[&str]) -> AgentNow {
        let level = |it: &str| Choice {
            value: it.into(),
            label: it.into(),
        };
        let effort = OptionSpec {
            id: "effort".into(),
            label: "Effort".into(),
            kind: OptionKind::Choice(vec![level("low"), level("high")]),
            default: None,
            sets_effort: true,
        };
        let models = models.iter().map(|model| ModelSpec {
            id: model.to_string(),
            name: model.to_string(),
            context_window: None,
            output_limit: None,
            options: Some(vec![effort.clone()]),
        });
        AgentNow {
            id: AgentId(name.into()),
            obstacle: None,
            has_tools: true,
            models: Some(models.collect()),
            limited_until: None,
            keeps_failing: false,
        }
    }

    /// The place of who does a duty, and what it shares.
    type Does = (usize, Option<InCommon>);

    /// A bot on Claude with a paused colleague on Codex, and what those agents are up to.
    struct House {
        bots: Vec<Bot>,
        agents: Vec<AgentNow>,
        settings: AgentSettings,
        templates: TemplateSettings,
    }

    impl House {
        fn new() -> Self {
            let mut paused = bot(2, "codex");
            paused.paused = true;
            Self {
                bots: vec![bot(1, "claude"), paused, bot(3, "codex/small")],
                agents: vec![
                    agent_now("claude", &["opus", "haiku"]),
                    agent_now("codex", &["large", "small"]),
                    AgentNow {
                        obstacle: Some(Obstacle::NotInstalled("pi".into())),
                        ..agent_now("pi", &[])
                    },
                    AgentNow {
                        has_tools: false,
                        ..agent_now("own", &[])
                    },
                ],
                settings: AgentSettings::default(),
                templates: TemplateSettings::default(),
            }
        }

        fn staff(&self) -> Staff<'_> {
            self.staff_with(&self.templates)
        }

        fn staff_with<'a>(&'a self, templates: &'a TemplateSettings) -> Staff<'a> {
            Staff {
                bots: &self.bots,
                agents: &self.agents,
                settings: &self.settings,
                templates,
            }
        }

        /// Who does it, and why nobody before it does.
        fn choose(
            &self,
            entries: Vec<Who>,
            judged: Option<&str>,
        ) -> (Option<Does>, Vec<(usize, WhyNot)>) {
            let row = TeamRow {
                duty: Duty::Build,
                entries: entries.into_iter().map(Into::into).collect(),
                elsewhere: true,
            };
            let judged = judged.map(|name| runs(name, None));
            let chosen = self.staff().choose(&self.bots[0], &row, judged.as_ref());
            let (chosen, passed_over) = match chosen {
                Ok(it) => (Some((it.entry, it.shares)), it.passed_over),
                Err(passed_over) => (None, passed_over),
            };
            let passed_over = passed_over.into_iter().map(|it| (it.entry, it.why));
            (chosen, passed_over.collect())
        }
    }

    #[test]
    fn the_first_that_can_work_does() {
        let mut house = House::new();
        let until = Timestamp::UNIX_EPOCH;
        let limited = AgentNow {
            limited_until: Some(until),
            ..agent_now("tired", &["any"])
        };
        let broken = AgentNow {
            keeps_failing: true,
            ..agent_now("broken", &["any"])
        };
        house.agents.extend([limited, broken]);
        let missing = CannotStart(Obstacle::NotInstalled("pi".into()));
        let unknown = CannotStart(Obstacle::UnknownAgent("gone".into()));
        let first = |entry| Some((entry, None));
        let cases = [
            (vec![Who::AsTheBot, agent("codex")], first(0), vec![]),
            (
                vec![agent("pi"), agent("own"), agent("tired"), Who::Bot(id(3))],
                first(3),
                vec![(0, missing.clone()), (1, NoTools), (2, Limited(until))],
            ),
            (
                vec![
                    agent("claude/sonnet"),
                    agent("gone"),
                    Who::Bot(id(2)),
                    Who::Bot(id(9)),
                    agent("claude/haiku"),
                ],
                first(4),
                vec![
                    (0, NoSuchModel("sonnet".into())),
                    (1, unknown),
                    (2, BotPaused),
                    (3, BotGone),
                ],
            ),
            (
                vec![agent("pi"), agent("own")],
                None,
                vec![(0, missing), (1, NoTools)],
            ),
            (vec![], None, vec![]),
            (
                vec![agent("broken"), agent("claude/haiku")],
                first(1),
                vec![(0, KeepsFailing)],
            ),
            // It may work again before the limit of the other one ends.
            (
                vec![agent("tired"), agent("broken")],
                first(1),
                vec![(0, Limited(until))],
            ),
        ];
        for (entries, expected, passed_over) in cases {
            let chosen = house.choose(entries.clone(), None);
            assert_eq!(chosen, (expected, passed_over), "{entries:?}");
        }
    }

    #[test]
    fn if_all_are_at_a_limit_it_is_whoever_can_go_on_first() {
        let mut house = House::new();
        let at = |second| Timestamp::from_second(second).unwrap();
        for (nth, second) in [(0, 60), (1, 30)] {
            house.agents[nth].limited_until = Some(at(second));
        }
        let row = |entries: &[&str]| TeamRow {
            duty: Duty::Review,
            entries: entries.iter().map(|it| agent(it).into()).collect(),
            elsewhere: true,
        };
        let choose = |entries: &[&str]| {
            let judged = runs("codex", None);
            let chosen = house
                .staff()
                .choose(&house.bots[0], &row(entries), Some(&judged));
            chosen.unwrap()
        };
        let chosen = choose(&["claude", "own", "codex"]);
        let expected = (2, Some(at(30)), Some(AgentAndModel));
        assert_eq!((chosen.entry, chosen.waits_until, chosen.shares), expected);
        let why = chosen.passed_over.into_iter().map(|it| it.why);
        assert_eq!(why.collect::<Vec<_>>(), [Limited(at(60)), NoTools]);
        assert_eq!(
            house.staff().why_not(&agent("codex")),
            Some(Limited(at(30)))
        );

        // Whoever can work now goes first, whatever it shares.
        house.agents[1].limited_until = None;
        let judged = runs("codex", None);
        let row = row(&["claude", "codex"]);
        let chosen = house.staff().choose(&house.bots[0], &row, Some(&judged));
        let chosen = chosen.unwrap();
        assert_eq!((chosen.entry, chosen.waits_until), (1, None));
    }

    #[test]
    fn who_cannot_work_is_known_before_there_is_a_mission() {
        let house = House::new();
        let missing = CannotStart(Obstacle::NotInstalled("pi".into()));
        let cases = [
            (Who::AsTheBot, None),
            (agent("claude"), None),
            (agent("pi"), Some(missing)),
            (Who::Bot(id(2)), Some(BotPaused)),
            (Who::Bot(id(3)), None),
        ];
        for (who, expected) in cases {
            assert_eq!(house.staff().why_not(&who), expected, "{who:?}");
        }
    }

    #[test]
    fn whoever_judges_rather_runs_elsewhere() {
        let house = House::new();
        let row = || vec![agent("claude"), agent("claude/haiku"), agent("codex")];
        let shares = |entry, shared| (entry, Shares(shared));
        let cases = [
            // The first model is the one that Claude uses by itself.
            (
                row(),
                "claude/opus",
                Some((2, None)),
                vec![shares(0, AgentAndModel), shares(1, Agent)],
            ),
            (row(), "codex", Some((0, None)), vec![]),
            (
                vec![agent("claude"), agent("claude/haiku"), agent("pi")],
                "claude",
                Some((1, Some(Agent))),
                vec![shares(0, AgentAndModel)],
            ),
            (
                vec![Who::AsTheBot],
                "claude",
                Some((0, Some(AgentAndModel))),
                vec![],
            ),
        ];
        for (entries, judged, expected, passed_over) in cases {
            let chosen = house.choose(entries.clone(), Some(judged));
            assert_eq!(chosen, (expected, passed_over), "{entries:?}");
        }

        // The user can want another one all the same, and is told what that means.
        let (ada, staff) = (&house.bots[0], house.staff());
        let row = TeamRow {
            elsewhere: true,
            entries: row().into_iter().map(Into::into).collect(),
            duty: Duty::Review,
        };
        let row = row.led_by(1);
        let chosen = staff
            .choose(ada, &row, Some(&runs("claude", None)))
            .unwrap();
        assert_eq!((chosen.entry, chosen.shares), (0, Some(Agent)));
        assert_eq!(row.entries[0].who, agent("claude/haiku"));
        assert_eq!(row.entries.len(), 3, "the others stand in for it");
    }

    #[test]
    fn without_any_setup_all_are_as_the_bot_and_judges_run_elsewhere() {
        let house = House::new();
        let (ada, staff) = (&house.bots[0], house.staff());
        let build = staff.usual_row(ada, Duty::Build, false);
        let built = staff.choose(ada, &build, None).unwrap();
        assert_eq!(built.runs, runs("claude", None));
        let review = staff.usual_row(ada, Duty::Review, true);
        let reviewed = staff.choose(ada, &review, Some(&built.runs)).unwrap();
        assert_eq!(reviewed.runs, runs("codex", None));

        // There is no other agent.
        let mut alone = House::new();
        alone.agents.truncate(1);
        let (ada, staff) = (&alone.bots[0], alone.staff());
        let review = staff.usual_row(ada, Duty::Review, true);
        let reviewed = staff.choose(ada, &review, Some(&built.runs)).unwrap();
        assert_eq!(reviewed.runs, runs("claude", None));
        assert_eq!(reviewed.shares, Some(AgentAndModel));
    }

    #[test]
    fn nobody_proposes_an_agent_that_the_user_has_blocked() {
        let mut house = House::new();
        let blocked = AgentPreferences {
            blocked: true,
            ..AgentPreferences::default()
        };
        let codex = AgentId("codex".into());
        house.settings.agents.insert(codex, blocked);
        let mut templates = TemplateSettings::default();
        templates.set_agent("builder", Some(runs("codex/small", None)));
        let (ada, staff) = (&house.bots[0], house.staff_with(&templates));
        let who = |duty: Duty, judges| {
            let row = staff.duty_row(ada, duty, judges, None);
            let who = row.entries.into_iter().map(|entry| entry.who);
            who.collect::<Vec<_>>()
        };
        assert_eq!(who(Duty::Build, false), [Who::AsTheBot]);
        assert_eq!(
            who(Duty::Review, true),
            [Who::AsTheBot, agent("pi"), agent("own")]
        );
    }

    #[test]
    fn whoever_is_chosen_runs_as_its_entry_says() {
        let mut house = House::new();
        let preferences = AgentPreferences {
            selection: runs("codex/small", Some("low")).selection,
            ..AgentPreferences::default()
        };
        let codex = AgentId("codex".into());
        house.settings.agents.insert(codex, preferences);
        let (ada, staff) = (&house.bots[0], house.staff());
        let run = |who: Who| {
            let row = TeamRow {
                duty: Duty::Explore,
                entries: vec![who.into()],
                elsewhere: true,
            };
            let chosen = staff.choose(ada, &row, None).unwrap();
            (chosen.bot, chosen.runs)
        };
        let high = runs("claude/haiku", Some("high"));
        assert_eq!(run(Who::Agent(high.clone())), (None, high));
        // The model has never had this level, or has lost it.
        let max = runs("claude/haiku", Some("max"));
        let without = runs("claude/haiku", None);
        assert_eq!(run(Who::Agent(max)), (None, without));
        assert_eq!(
            run(Who::Bot(id(3))),
            (Some(id(3)), runs("codex/small", None))
        );

        // What it leaves open is as usual for the agent, which counts for whoever judges it, too.
        let small = runs("codex/small", None);
        assert_eq!(
            staff.shared(&runs("codex", None), &small),
            Some(AgentAndModel)
        );
    }

    #[test]
    fn a_team_keeps_only_what_is_not_as_usual() {
        let translate = Duty::Custom(id(5));
        let mut team = Team {
            id: id(1),
            name: "Every day".into(),
            rows: Vec::new(),
        };
        for duty in [Duty::Build, translate] {
            let entries = vec![agent("codex").into()];
            team.set_row(TeamRow {
                duty,
                entries,
                elsewhere: true,
            });
        }
        assert_eq!(team.rows.len(), 2);
        team.set_row(TeamRow::as_the_bot(Duty::Build));
        assert_eq!(team.row(&Duty::Build), None);
        let nobody = |elsewhere| TeamRow {
            duty: Duty::Review,
            entries: Vec::new(),
            elsewhere,
        };
        team.set_row(nobody(false));
        let row = team.row(&Duty::Review).unwrap();
        assert_eq!(row.entries, [Who::AsTheBot.into()]);
        team.set_row(nobody(true));
        assert_eq!(team.row(&Duty::Review), None);
    }

    #[test]
    fn what_is_known_of_an_agent_decides_whether_it_can_work() {
        let capabilities = |has_tools| Capabilities {
            permissions: Vec::new(),
            keeps_drafts: true,
            takes_settings: true,
            reports_usage: true,
            has_tools,
            takes_pictures: false,
            marks_files: false,
            runs_commands: false,
        };
        let profile = |has_tools| Profile {
            id: AgentId("pi".into()),
            name: "Pi".into(),
            tile: AgentTile {
                letter: 'P',
                color: TileColor::Violet,
            },
            program: "pi".into(),
            needs: None,
            guide: None,
            chat: Some(capabilities(has_tools)),
            terminal: None,
        };
        let missing = Obstacle::NotInstalled("pi".into());
        let known = AgentNow::new(&profile(true), None, None, None);
        assert_eq!((known.obstacle, known.has_tools), (None, true));
        let known = AgentNow::new(&profile(false), Some(&Err(missing.clone())), None, None);
        assert_eq!((known.obstacle, known.has_tools), (Some(missing), false));
    }

    #[test]
    fn a_team_is_stored_as_plain_json() {
        let stored = json!({
            "id": id::<TeamId>(1),
            "name": "Every day",
            "rows": [{
                "duty": "Explore",
                "entries": [
                    {"who": {"Agent": {"agent": "codex"}}, "good_for": "simple and repetitive"},
                    {"who": "AsTheBot"},
                ],
            }],
        });
        let team: Team = serde_json::from_value(stored).unwrap();
        let row = team.row(&Duty::Explore).unwrap();
        let expected = TeamRow {
            duty: Duty::Explore,
            entries: vec![
                TeamEntry {
                    who: agent("codex"),
                    good_for: "simple and repetitive".into(),
                },
                Who::AsTheBot.into(),
            ],
            elsewhere: true,
        };
        assert_eq!(*row, expected);
        assert_eq!(team.row(&Duty::Build), None);
        let again = serde_json::to_value(&team).unwrap();
        assert_eq!(serde_json::from_value::<Team>(again).unwrap(), team);
    }

    #[test]
    fn template_preferences_staff_duties_and_per_mission_team_overrides_them() {
        use crate::TemplateSettings;

        let house = House::new();
        let ada = house.bots[0].clone();

        // 1. Single template preference on Build (`codex/small`) and Review (`claude/haiku`):
        let mut templates = TemplateSettings::default();
        templates.set_agent("builder", Some(runs("codex/small", None)));
        templates.set_agent("reviewer", Some(runs("claude/haiku", Some("high"))));
        let staff = house.staff_with(&templates);

        let build_row = staff.duty_row(&ada, Duty::Build, false, None);
        let built = staff.choose(&ada, &build_row, None).unwrap();
        assert_eq!(built.runs, runs("codex/small", None));

        let review_row = staff.duty_row(&ada, Duty::Review, true, None);
        let reviewed = staff.choose(&ada, &review_row, Some(&built.runs)).unwrap();
        assert_eq!(reviewed.runs, runs("claude/haiku", Some("high")));
        assert_eq!(reviewed.shares, None);

        // Even when the user explicitly configures Reviewer on the same agent as the builder,
        // that single explicit template preference wins over unconfigured agents; if missing, it
        // falls back to AsTheBot.
        templates.set_agent("builder", None);
        templates.set_agent("reviewer", Some(runs("claude/haiku", None)));
        let staff = house.staff_with(&templates);
        let default_build = staff
            .choose(&ada, &staff.duty_row(&ada, Duty::Build, false, None), None)
            .unwrap();
        assert_eq!(default_build.runs, runs("claude", None));
        let same_agent_review = staff
            .choose(
                &ada,
                &staff.duty_row(&ada, Duty::Review, true, None),
                Some(&default_build.runs),
            )
            .unwrap();
        assert_eq!(same_agent_review.runs, runs("claude/haiku", None));
        assert_eq!(same_agent_review.shares, Some(Agent));

        templates.set_agent("reviewer", Some(runs("pi", None)));
        let staff = house.staff_with(&templates);
        let fallback = staff
            .choose(
                &ada,
                &staff.duty_row(&ada, Duty::Review, true, None),
                Some(&default_build.runs),
            )
            .unwrap();
        assert_eq!(fallback.runs, runs("claude", None));
        assert_eq!(
            fallback.passed_over,
            [PassedOver {
                entry: 0,
                why: CannotStart(Obstacle::NotInstalled("pi".into())),
            }]
        );

        // 2. Multiple template preferences on a duty preserve order and per-mission Team overrides win:
        templates.set_agent("builder", Some(runs("codex/large", None)));
        templates.set_agent("frontend-engineer", Some(runs("claude/haiku", None)));
        let staff = house.staff_with(&templates);
        let multi_build = staff.duty_row(&ada, Duty::Build, false, None);
        assert_eq!(
            multi_build.entries,
            vec![
                Who::Agent(runs("codex/large", None)).into(),
                Who::Agent(runs("claude/haiku", None)).into(),
            ]
        );

        let mut override_team = Team {
            id: id(99),
            name: String::new(),
            rows: Vec::new(),
        };
        override_team.set_row(TeamRow {
            duty: Duty::Build,
            entries: vec![Who::Agent(runs("claude/opus", None)).into()],
            elsewhere: true,
        });
        let overridden = staff.duty_row(&ada, Duty::Build, false, Some(&override_team));
        assert_eq!(
            overridden.entries,
            vec![Who::Agent(runs("claude/opus", None)).into()]
        );
    }
}
