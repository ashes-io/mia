//! Who does the duties of a mission: for each the first in its team that can work now.

use std::{collections::BTreeMap, thread};

use jiff::Timestamp;
use mia_domain::{
    AgentChoice, AgentId, AgentNow, AgentSettings, Appointment, Bot, Duty, Installation, Manner,
    Mission, Mode, PassedOver, Selection, Staff, TeamRow, Who, WhyNot,
};

use crate::{
    bots::is_same_name,
    core::{Core, all_agents},
    launch::find,
    missions::Place,
};

/// Who does it.
pub struct Found {
    pub runs: AgentChoice,
    /// It is at a usage limit until then.
    pub waits_until: Option<Timestamp>,
    pub mode: Option<Mode>,
    pub appointment: Appointment,
}

impl Core {
    /// Finds somebody for a place in a mission: the one with this `number` in the team, counted from
    /// 1, if they can, and otherwise the first who can. If there is a choice, the programs of agents
    /// are run to find that out, which can take seconds.
    pub fn find_somebody(
        &mut self,
        place: &Place,
        number: Option<u32>,
        then: impl FnOnce(&mut Self, Result<Found, String>) + Send + 'static,
    ) {
        let workbench = self.ledger.workbench();
        let mission = workbench.mission(place.mission);
        let bot = mission.and_then(|mission| workbench.bot(mission.space.bot));
        let Some((mission, bot)) = mission.zip(bot.cloned()) else {
            return then(self, Err("the mission is gone".into()));
        };
        let mut row = self.row(mission, &bot, &place.duty);
        if let Some(number) = number {
            let count = number as usize;
            if !(1..=row.entries.len()).contains(&count) {
                let there = self.describe_row(mission, &row);
                return then(self, Err(format!("there is no {number} for {there}")));
            }
            row.entries[..count].rotate_right(1);
        }
        self.appoint_from(
            mission.space,
            self.judged(mission, &bot, place),
            bot,
            row,
            then,
        );
    }

    /// The same for a script, which asks for an entry of the team by the words on it.
    pub fn find_for_script(
        &mut self,
        place: &Place,
        entry: Option<&str>,
        then: impl FnOnce(&mut Self, Result<Found, String>) + Send + 'static,
    ) {
        let workbench = self.ledger.workbench();
        let mission = workbench.mission(place.mission);
        let bot = mission.and_then(|mission| workbench.bot(mission.space.bot));
        let Some((mission, bot)) = mission.zip(bot.cloned()) else {
            return then(self, Err("the mission is gone".into()));
        };
        let mut row = self.row(mission, &bot, &place.duty);
        if let Some(words) = entry {
            if !row
                .entries
                .iter()
                .any(|it| is_same_name(&it.good_for, words))
            {
                return then(
                    self,
                    Err(format!("the team has no entry `{words}` for this duty")),
                );
            }
            row.entries
                .sort_by_key(|it| !is_same_name(&it.good_for, words));
        }
        self.appoint_from(
            mission.space,
            self.judged(mission, &bot, place),
            bot,
            row,
            then,
        );
    }

    fn appoint_from(
        &mut self,
        space: mia_domain::Space,
        judged: Option<AgentChoice>,
        bot: Bot,
        row: TeamRow,
        then: impl FnOnce(&mut Self, Result<Found, String>) + Send + 'static,
    ) {
        let workbench = self.ledger.workbench();
        if row.entries.iter().all(|entry| entry.who == Who::AsTheBot) {
            let found = Found {
                waits_until: workbench.limited_until(&bot.agent.agent, self.now()),
                runs: bot.agent,
                mode: bot.mode,
                appointment: Appointment::default(),
            };
            return then(self, Ok(found));
        }
        let choices = row.entries.iter().filter_map(|entry| match &entry.who {
            Who::AsTheBot => Some(&bot.agent),
            Who::Agent(choice) => Some(choice),
            Who::Bot(id) => workbench.bot(*id).map(|bot| &bot.agent),
        });
        let choices = choices.cloned().collect();
        self.look_into(choices, move |core, agents| {
            let workbench = core.ledger.workbench();
            // Whoever does not work in this project does not take part there either.
            let bots = workbench.bots.iter().map(|bot| Bot {
                paused: workbench.is_paused(space.of(bot.id)),
                ..bot.clone()
            });
            let staff = Staff {
                bots: &bots.collect::<Vec<_>>(),
                agents: &agents,
                settings: &core.setting(AgentSettings::NAME),
            };
            let found = appoint(&staff, &bot, &row, judged.as_ref());
            let found = found.map_err(|passed_over| core.nobody(&row, &passed_over));
            then(core, found);
        });
    }

    /// What has done the work that somebody is to judge there.
    fn judged(&self, mission: &Mission, bot: &Bot, place: &Place) -> Option<AgentChoice> {
        if place.duty.manner(&mission.terms.duties) != Manner::Judges {
            return None;
        }
        let workbench = self.ledger.workbench();
        let by_gate = place
            .item
            .and_then(|id| workbench.item(id))
            .filter(|item| !item.is_whole())
            .and_then(|item| item.part.as_ref()?.gate.rounds().last())
            .and_then(|round| workbench.session(round.by));
        let members = mission.members.iter().rev();
        let changed = members.filter(|member| mission.manner(member) == Manner::Changes);
        let changed = changed.filter_map(|member| workbench.session(member.session));
        // Rather who has handed in the part, or else who has worked on the same item last.
        let judged = by_gate.or_else(|| changed.min_by_key(|session| session.item() != place.item));
        Some(judged.map_or(&bot.agent, |session| &session.agent).clone())
    }

    /// Who can do a duty, the first one first.
    pub(crate) fn row(&self, mission: &Mission, bot: &Bot, duty: &Duty) -> TeamRow {
        let team = mission.terms.team.as_ref();
        let row = team.and_then(|team| team.row(duty));
        if let Some(row) = row.filter(|row| !row.entries.is_empty()) {
            return row.clone();
        }
        let judges = duty.manner(&mission.terms.duties) == Manner::Judges;
        let agents = all_agents(&self.agents, &self.setting(AgentSettings::NAME));
        let agents = agents.iter().map(|agent| agent.profile());
        let agents = agents.map(|profile| AgentNow::new(&profile, None, None, None));
        let staff = Staff {
            bots: &[],
            agents: &agents.collect::<Vec<_>>(),
            settings: &AgentSettings::default(),
        };
        staff.usual_row(bot, duty.clone(), judges)
    }

    /// Finds out whether these can work now, all at the same time. Only an agent of which something
    /// special is wanted is asked for its models.
    fn look_into(
        &mut self,
        choices: Vec<AgentChoice>,
        then: impl FnOnce(&mut Self, Vec<AgentNow>) + Send + 'static,
    ) {
        let mut settings: AgentSettings = self.setting(AgentSettings::NAME);
        let mut agents = BTreeMap::<AgentId, bool>::new();
        for AgentChoice { agent, selection } in choices {
            *agents.entry(agent).or_default() |= selection != Selection::default();
        }
        let agents = agents.into_iter().filter_map(|(id, is_special)| {
            let (agent, profile) = self.agent(&id)?;
            let preferences = settings.agents.remove(&id).unwrap_or_default();
            Some((agent, profile, preferences, is_special))
        });
        let agents: Vec<_> = agents.collect();
        let keyring = self.keyring.clone();
        let folder = self.private.join("nobody");
        let look = move || {
            let _ = mia_store::create_folder(&folder);
            thread::scope(|scope| {
                let looks = agents
                    .into_iter()
                    .map(|(agent, profile, preferences, is_special)| {
                        let (folder, keyring) = (&folder, &*keyring);
                        scope.spawn(move || {
                            let cli = find(&*agent, preferences, keyring);
                            let models = cli.as_ref().ok().filter(|_| is_special);
                            let models = models.and_then(|cli| agent.models(cli, folder).ok());
                            let found = cli.map(|cli| Installation {
                                program: cli.program,
                                version: cli.version,
                            });
                            (profile, found, models)
                        })
                    });
                let looks: Vec<_> = looks.collect();
                let found = looks.into_iter().filter_map(|look| look.join().ok());
                found.collect::<Vec<_>>()
            })
        };
        self.in_background(look, move |core, found| {
            let now = core.now();
            let agents = found.into_iter().map(|(profile, found, models)| {
                let limited_until = core.ledger.workbench().limited_until(&profile.id, now);
                AgentNow::new(&profile, Some(&found), models, limited_until)
            });
            let agents = agents.collect();
            then(core, agents);
        });
    }

    /// Why a duty has to wait for the user.
    fn nobody(&self, row: &TeamRow, passed_over: &[PassedOver]) -> String {
        let why = passed_over.iter().map(|it| {
            let who = self.describe_who(&row.entries[it.entry].who);
            format!("{who} {}", why_in_words(&it.why))
        });
        let why: Vec<_> = why.collect();
        format!(
            "nobody in the team can do this now: {}. Tell the user with `ask_user`",
            why.join("; ")
        )
    }

    /// Who can do the duties of a mission, where there is more than one.
    pub fn describe_team(&self, mission: &Mission) -> Vec<String> {
        let Some(bot) = self.ledger.workbench().bot(mission.space.bot) else {
            return Vec::new();
        };
        let rows = mission.duties().map(|duty| self.row(mission, bot, &duty));
        let rows = rows.filter(|row| row.entries.len() > 1);
        rows.map(|row| self.describe_row(mission, &row)).collect()
    }

    fn describe_row(&self, mission: &Mission, row: &TeamRow) -> String {
        let entries = (1..).zip(&row.entries).map(|(number, entry)| {
            let who = self.describe_who(&entry.who);
            match entry.good_for.trim() {
                "" => format!("{number}. {who}"),
                good_for => format!("{number}. {who}, for {good_for}"),
            }
        });
        let entries: Vec<_> = entries.collect();
        let duty = row.duty.name(&mission.terms.duties);
        format!("`{duty}`: {}", entries.join("; "))
    }

    fn describe_who(&self, who: &Who) -> String {
        match who {
            Who::AsTheBot => "the same agent as yours".into(),
            Who::Agent(choice) => {
                let name = self.agent(&choice.agent).map(|(_, profile)| profile.name);
                let name = name.unwrap_or_else(|| choice.agent.0.clone());
                match &choice.selection.model {
                    Some(model) => format!("{name} with `{model}`"),
                    None => name,
                }
            }
            Who::Bot(id) => {
                let bot = self.ledger.workbench().bot(*id);
                bot.map_or("a deleted bot".into(), |bot| {
                    format!("the bot `{}`", bot.name)
                })
            }
        }
    }
}

/// Whoever of a row is to do it.
fn appoint(
    staff: &Staff,
    bot: &Bot,
    row: &TeamRow,
    judged: Option<&AgentChoice>,
) -> Result<Found, Vec<PassedOver>> {
    let chosen = staff.choose(bot, row, judged)?;
    let mode = |id| staff.bots.iter().find(|bot| bot.id == id)?.mode;
    let passed_over = chosen.passed_over.into_iter();
    let instead_of = passed_over.map(|it| (row.entries[it.entry].who.clone(), it.why));
    Ok(Found {
        runs: chosen.runs,
        waits_until: chosen.waits_until,
        mode: chosen.bot.map_or(bot.mode, mode),
        appointment: Appointment {
            bot: chosen.bot,
            instead_of: instead_of.collect(),
            shares: chosen.shares,
        },
    })
}

/// Said of somebody.
fn why_in_words(why: &WhyNot) -> String {
    match why {
        WhyNot::CannotStart(obstacle) => format!("cannot start: {obstacle}"),
        WhyNot::NoTools => "does not have the tools of mia".into(),
        WhyNot::NoSuchModel(_) => "does not offer this model".into(),
        WhyNot::Limited(_) => "has reached its usage limit".into(),
        WhyNot::BotGone => "is gone".into(),
        WhyNot::BotPaused => "is paused by the user".into(),
        WhyNot::Shares(_) => "has done the work itself".into(),
    }
}
