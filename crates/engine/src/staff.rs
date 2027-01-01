//! Mission staffing and member enrollment: team entry selection, cancellable CLI/model probing,
//! exclusive duty-slot reservations, session drafting, and atomic member enrollment.

use std::{
    collections::{BTreeMap, HashMap},
    sync::mpsc,
    thread,
};

use jiff::Timestamp;
use mia_domain::{
    AgentChoice, AgentId, AgentNow, AgentSettings, Appointment, Bot, Cancel, Cause, Duty,
    Installation, ItemId, Kind, Manner, Member, Mission, MissionId, Mode, NoReport, Party,
    PassedOver, PermissionMode, Portrait, Refusal, Selection, Session, SessionId, Staff, TeamRow,
    TemplateSettings, Who, WhyNot,
};

use crate::{
    bots::is_same_name,
    core::{Core, Inbox, all_agents, new_id},
    launch::find,
    mail::Posted,
    missions::Place,
    templates::next_seed,
};

/// A mission duty slot that at most one background appointment may fill at a time.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum SlotKey {
    Lead(MissionId),
    Judge(MissionId, Duty),
    ScriptCall(MissionId, String),
}

/// Exclusive hold on a [`SlotKey`]. Releasing or dropping it frees the slot so early returns
/// cannot leave a mission duty permanently wedged.
pub struct Reservation {
    held: Option<(SlotKey, u64)>,
    inbox: Inbox,
}

impl Reservation {
    pub fn release(mut self, core: &mut Core) {
        if let Some((key, ticket)) = self.held.take() {
            core.staffing.release_slot(&key, ticket);
        }
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        if let Some((key, ticket)) = self.held.take() {
            self.inbox.put(move |core| {
                core.staffing.release_slot(&key, ticket);
                core.stirred = true;
            });
        }
    }
}

/// Which entry of a team row to try first.
pub enum Preference {
    First,
    EntryNumber(u32),
    GoodFor(String),
    Exact(AgentChoice),
}

/// Who does a duty.
pub struct Found {
    pub runs: AgentChoice,
    /// It is at a usage limit until then.
    pub waits_until: Option<Timestamp>,
    pub mode: Option<Mode>,
    pub appointment: Appointment,
}

impl Found {
    pub(crate) fn exact(runs: AgentChoice) -> Self {
        Self {
            runs,
            waits_until: None,
            mode: None,
            appointment: Appointment::default(),
        }
    }
}

/// A drafted worker session and its mission membership record, ready to be staged or enrolled.
pub struct DraftedMember {
    pub session: Session,
    pub member: Member,
}

/// Who sends the `Kind::Job` message that enrolls a member.
pub enum JobSender {
    /// Sent by a running lead or home session.
    Session(SessionId),
    /// Stored directly by Mia on behalf of the member's superior in the mission.
    Mia(Option<Cause>),
}

/// Mail redirection or takeover actions performed atomically when enrolling a replacement member.
pub enum Handoff {
    /// Redirects unread mail from a previous lead that has already stopped or ended.
    RedirectMailFrom(SessionId),
    /// Takes over an open or stopped member's worktree, workflow call slot, mail, and item work.
    TakeOver { old: SessionId, reason: NoReport },
}

/// Owns in-flight team CLI probes and mission slot reservations.
#[derive(Default)]
pub struct Staffing {
    slots: HashMap<SlotKey, (u64, Cancel)>,
    probes: HashMap<u64, Cancel>,
    next_ticket: u64,
}

impl Staffing {
    pub fn is_idle(&self) -> bool {
        self.slots.is_empty() && self.probes.is_empty()
    }

    pub fn cancel(&self) {
        self.slots.values().for_each(|(_, cancel)| cancel.cancel());
        self.probes.values().for_each(Cancel::cancel);
    }

    pub fn is_reserved(&self, key: &SlotKey) -> bool {
        self.slots.contains_key(key)
    }

    fn reserve(&mut self, key: SlotKey, inbox: Inbox) -> Option<(Reservation, Cancel)> {
        if self.slots.contains_key(&key) {
            return None;
        }
        self.next_ticket += 1;
        let ticket = self.next_ticket;
        let cancel = Cancel::new();
        self.slots.insert(key.clone(), (ticket, cancel.clone()));
        let reservation = Reservation {
            held: Some((key, ticket)),
            inbox,
        };
        Some((reservation, cancel))
    }

    fn release_slot(&mut self, key: &SlotKey, ticket: u64) {
        if self.slots.get(key).is_some_and(|(id, _)| *id == ticket) {
            self.slots.remove(key);
        }
    }

    fn track_probe(&mut self, cancel: Cancel) -> u64 {
        self.next_ticket += 1;
        let ticket = self.next_ticket;
        self.probes.insert(ticket, cancel);
        ticket
    }

    fn finish_probe(&mut self, ticket: u64) {
        self.probes.remove(&ticket);
    }
}

/// Parameters for drafting a mission member session.
pub struct MemberSpec<'a> {
    pub mission: MissionId,
    pub name: &'a str,
    pub duty: Duty,
    pub item: Option<ItemId>,
    pub takes_over: Option<SessionId>,
    pub template: Option<&'a str>,
    pub task_hint: &'a str,
}

impl Core {
    /// Selects somebody for a place in a mission according to `preference`. When probing agent
    /// programs is needed, it runs in the background and aborts promptly if Mia quits.
    pub fn select_for(
        &mut self,
        place: &Place,
        preference: Preference,
        then: impl FnOnce(&mut Self, Result<Found, String>) + Send + 'static,
    ) {
        self.select_for_with_cancel(place, preference, Cancel::new(), then);
    }

    /// Reserves `slot`, selects somebody for `place`, and releases `slot` before running `then`.
    /// Does nothing if `slot` is already reserved or Mia is quitting.
    pub fn appoint_slot(
        &mut self,
        slot: SlotKey,
        place: &Place,
        preference: Preference,
        then: impl FnOnce(&mut Self, Result<Found, String>) + Send + 'static,
    ) {
        if self.quitting {
            return;
        }
        let Some((reservation, cancel)) = self.staffing.reserve(slot, self.inbox.clone()) else {
            return;
        };
        self.select_for_with_cancel(place, preference, cancel, move |core, found| {
            reservation.release(core);
            core.stirred = true;
            if !core.quitting {
                then(core, found);
            }
        });
    }

    /// Reserves a judge `slot` while holding `worker`'s worktree during team selection, then hands
    /// the [`Reservation`] to `then` so the slot stays reserved until the judge's worktree staging
    /// finishes.
    pub fn appoint_judge_slot(
        &mut self,
        slot: SlotKey,
        worker: SessionId,
        place: &Place,
        then: impl FnOnce(&mut Self, Reservation, Result<Found, String>) + Send + 'static,
    ) {
        if self.quitting {
            return;
        }
        let Some((reservation, cancel)) = self.staffing.reserve(slot, self.inbox.clone()) else {
            return;
        };
        self.worktrees.hold(worker, cancel.clone());
        self.select_for_with_cancel(place, Preference::First, cancel, move |core, found| {
            core.worktrees.release(worker);
            core.stirred = true;
            if core.quitting {
                reservation.release(core);
            } else {
                then(core, reservation, found);
            }
            core.after_worktree_released(worker);
        });
    }

    fn select_for_with_cancel(
        &mut self,
        place: &Place,
        preference: Preference,
        cancel: Cancel,
        then: impl FnOnce(&mut Self, Result<Found, String>) + Send + 'static,
    ) {
        if let Preference::Exact(runs) = preference {
            return then(self, Ok(Found::exact(runs)));
        }
        let workbench = self.ledger.workbench();
        let mission = workbench.mission(place.mission);
        let bot = mission.and_then(|mission| workbench.bot(mission.space.bot));
        let Some((mission, bot)) = mission.zip(bot.cloned()) else {
            return then(self, Err("the mission is gone".into()));
        };
        let mut row = self.row(mission, &bot, &place.duty);
        let has_custom_team_row = mission
            .terms
            .team
            .as_ref()
            .and_then(|team| team.row(&place.duty))
            .is_some_and(|r| !r.entries.is_empty());
        if !has_custom_team_row
            && matches!(preference, Preference::First)
            && (place.template.is_some() || !place.task_hint.trim().is_empty())
        {
            let tpl = self.resolve_template(
                place.template.as_deref(),
                Some(&place.duty),
                &place.task_hint,
                1,
            );
            if let Some(choice) = tpl.agent {
                let target = Who::Agent(choice);
                row.entries.retain(|entry| entry.who != target);
                row.entries.insert(0, target.into());
            }
        }
        match preference {
            Preference::First | Preference::Exact(_) => {}
            Preference::EntryNumber(number) => {
                let count = number as usize;
                if !(1..=row.entries.len()).contains(&count) {
                    let there = self.describe_row(mission, &row);
                    return then(self, Err(format!("there is no {number} for {there}")));
                }
                row.entries[..count].rotate_right(1);
            }
            Preference::GoodFor(words) => {
                if !row
                    .entries
                    .iter()
                    .any(|it| is_same_name(&it.good_for, &words))
                {
                    return then(
                        self,
                        Err(format!("the team has no entry `{words}` for this duty")),
                    );
                }
                row.entries
                    .sort_by_key(|it| !is_same_name(&it.good_for, &words));
            }
        }
        self.appoint_from(
            mission.id,
            self.judged(mission, &bot, place),
            bot,
            row,
            cancel,
            then,
        );
    }

    fn appoint_from(
        &mut self,
        mission: MissionId,
        judged: Option<AgentChoice>,
        bot: Bot,
        row: TeamRow,
        cancel: Cancel,
        then: impl FnOnce(&mut Self, Result<Found, String>) + Send + 'static,
    ) {
        let workbench = self.ledger.workbench();
        let bot = self.as_it_runs(&bot);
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
            Who::AsTheBot => Some(bot.agent.clone()),
            Who::Agent(choice) => Some(choice.clone()),
            Who::Bot(id) => workbench.bot(*id).map(|bot| self.as_it_runs(bot).agent),
        });
        let choices = choices.collect();
        self.look_into(choices, cancel, move |core, agents| {
            let found = agents.and_then(|mut agents| {
                let workbench = core.ledger.workbench();
                let mission = workbench.mission(mission).ok_or("the mission is gone")?;
                for agent in &mut agents {
                    agent.keeps_failing = workbench.keeps_failing(&agent.id, mission);
                }
                // Whoever does not work in this project does not take part there either.
                let bots = workbench.bots.iter().map(|bot| Bot {
                    paused: workbench.is_paused(mission.space.of(bot.id)),
                    ..core.as_it_runs(bot)
                });
                let staff = Staff {
                    bots: &bots.collect::<Vec<_>>(),
                    agents: &agents,
                    settings: &core.setting(AgentSettings::NAME),
                    templates: &core.setting(TemplateSettings::NAME),
                };
                let found = appoint(&staff, &bot, &row, judged.as_ref());
                found.map_err(|passed_over| core.nobody(&row, &passed_over))
            });
            then(core, found);
        });
    }

    /// A portrait for one more member, if possible one that neither a bot nor a member has.
    pub fn unused_portrait(&self, mission: &Mission) -> Portrait {
        let bots = self.ledger.workbench().bots.iter();
        let bots = bots.map(|bot| bot.portrait);
        let members = mission.members.iter().map(|member| member.portrait);
        Portrait::for_new_bot(None, &bots.chain(members).collect::<Vec<_>>())
    }

    /// Prepares a session and its entry in the mission for somebody who was chosen from the team.
    pub fn draft_member(
        &self,
        spec: MemberSpec<'_>,
        found: Found,
    ) -> Result<DraftedMember, String> {
        let MemberSpec {
            mission,
            name,
            duty,
            item,
            takes_over,
            template,
            task_hint,
        } = spec;
        let workbench = self.ledger.workbench();
        let mission = workbench.mission(mission).ok_or("The mission is gone.")?;
        let project = mission.space.project.ok_or("The project is gone.")?;
        let old = takes_over.and_then(|old| workbench.session(old));
        let mode = self.mode(&found.runs.agent, found.mode);
        let mut session = Session {
            worktree: old.and_then(|old| old.worktree.clone()),
            mode: mode.map_err(|obstacle| format!("Nothing was done: {obstacle}."))?,
            agent: found.runs,
            ..self.new_worker(mission.space, mission.session, project, name, item)?
        };
        session.permission = mission.terms.permission.unwrap_or(session.permission);
        let agent = &session.agent.agent;
        if self
            .check_permission(agent, session.mode, session.permission)
            .is_err()
        {
            // Not every agent knows every mode, and nobody may do more than whoever leads.
            session.permission = PermissionMode::Ask;
        }
        let bot = found.appointment.bot.and_then(|bot| workbench.bot(bot));
        let inherited_template = template.or_else(|| old.and_then(|o| o.template.as_deref()));
        let auto_template = bot.is_none()
            && (inherited_template.is_some()
                || mission
                    .session
                    .is_some_and(|host| self.is_template_session(host))
                || self.is_template_space(mission.space));
        let portrait = if auto_template {
            let seed = next_seed();
            let tpl = self.resolve_template(inherited_template, Some(&duty), task_hint, seed);
            let (gen_name, gen_portrait) = self.generate_persona(Some(project), seed);
            session.title = self.unused_name(mission.space, &gen_name);
            session.portrait = Some(gen_portrait);
            session.position = (!tpl.position.trim().is_empty()).then_some(tpl.position);
            session.template = Some(tpl.id);
            gen_portrait
        } else {
            bot.map_or_else(|| self.unused_portrait(mission), |bot| bot.portrait)
        };
        let member = Member {
            session: session.id,
            duty,
            portrait,
            takes_over: old.map(|old| old.id),
            appointment: found.appointment,
        };
        Ok(DraftedMember { session, member })
    }

    /// Atomically adds a drafted member to `mission_id`, delivers its `Kind::Job` message, records
    /// its session in the ledger, and performs any mail or worktree takeover—rolling back the
    /// mission membership if the job message is refused.
    pub fn enroll_member(
        &mut self,
        mission_id: MissionId,
        drafted: DraftedMember,
        sender: JobSender,
        job: String,
        item: Option<ItemId>,
        handoff: Option<Handoff>,
    ) -> Result<Posted, String> {
        let DraftedMember {
            session: worker,
            member,
        } = drafted;
        let is_lead = member.duty == Duty::Lead;
        let worker_id = worker.id;
        let name = worker.title.clone();

        let mission = self
            .ledger
            .edit::<Mission>(mission_id)
            .ok_or("The mission is gone.")?;
        // What it is told is a message of the mission already.
        mission.members.push(member);
        if let Some(Handoff::TakeOver { old, .. }) = handoff
            && let Some(call) = mission.workflow.as_mut().and_then(|it| it.call_of(old))
        {
            call.member = Some(worker_id);
        }
        mission.stir();

        let to = Party::Worker(worker_id);
        let posted = match &sender {
            JobSender::Session(lead) => self.post(*lead, to, Kind::Job, job, item),
            JobSender::Mia(cause) => {
                let from = self
                    .ledger
                    .workbench()
                    .superior(&worker)
                    .ok_or(Refusal::NotAllowed);
                let cause = cause.unwrap_or_else(|| Cause::new(new_id()));
                from.and_then(|from| self.store(from, to, Kind::Job, job, item, cause))
            }
        };
        let posted = match posted {
            Ok(posted) => posted,
            Err(refusal) => {
                if let Some(mission) = self.ledger.edit::<Mission>(mission_id) {
                    mission.members.pop();
                    if let Some(Handoff::TakeOver { old, .. }) = handoff
                        && let Some(call) = mission
                            .workflow
                            .as_mut()
                            .and_then(|it| it.call_of(worker_id))
                    {
                        call.member = Some(old);
                    }
                }
                return Err(refusal.to_string());
            }
        };

        if let (JobSender::Session(lead), Some(Handoff::TakeOver { .. })) = (&sender, &handoff)
            && let Some(faults) = item.and_then(|id| self.last_faults(id))
        {
            let note = format!("Mia: this was found wrong with the work so far:\n\n{faults}");
            let _ = self.post(*lead, to, Kind::Note, note, item);
        }

        self.ledger.add(worker);
        match handoff {
            Some(Handoff::RedirectMailFrom(old)) => {
                self.redirect_mail(Party::Worker(old), to);
            }
            Some(Handoff::TakeOver { old, reason }) => {
                if let Some(item) = item {
                    self.withdraw_work(item);
                }
                if is_lead {
                    self.redirect_mail(Party::Worker(old), to);
                }
                self.give_up(old, reason, &format!("Its work was given to `{name}`."));
                self.end_program(old, false);
                if let Ok(old) = self.existing(old) {
                    old.worktree = None;
                }
            }
            None => {}
        }
        Ok(posted)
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
        let judges = duty.manner(&mission.terms.duties) == Manner::Judges;
        let settings: AgentSettings = self.setting(AgentSettings::NAME);
        let agents = all_agents(&self.agents, &settings);
        let agents = agents.iter().map(|agent| agent.profile());
        let agents = agents.map(|profile| AgentNow::new(&profile, None, None, None));
        let staff = Staff {
            bots: &[],
            agents: &agents.collect::<Vec<_>>(),
            settings: &settings,
            templates: &self.setting(TemplateSettings::NAME),
        };
        staff.duty_row(bot, duty.clone(), judges, mission.terms.team.as_ref())
    }

    /// Finds out whether these can work now, all at the same time, aborting waiting immediately if
    /// `cancel` fires. Only an agent of which something special is wanted is asked for its models.
    fn look_into(
        &mut self,
        choices: Vec<AgentChoice>,
        cancel: Cancel,
        then: impl FnOnce(&mut Self, Result<Vec<AgentNow>, String>) + Send + 'static,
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
        let ticket = self.staffing.track_probe(cancel.clone());
        let look = move || {
            if cancel.is_canceled() {
                return None;
            }
            let _ = mia_store::create_folder(&folder);
            let (tx, rx) = mpsc::channel();
            cancel.on_cancel({
                let tx = tx.clone();
                move || drop(tx.send(None))
            });
            thread::spawn(move || {
                let found = thread::scope(|scope| {
                    let looks =
                        agents
                            .into_iter()
                            .map(|(agent, profile, preferences, is_special)| {
                                let (folder, keyring) = (&folder, &*keyring);
                                scope.spawn(move || {
                                    let cli = find(&*agent, preferences, keyring);
                                    let models = cli.as_ref().ok().filter(|_| is_special);
                                    let models =
                                        models.and_then(|cli| agent.models(cli, folder).ok());
                                    let found = cli.map(|cli| Installation {
                                        program: cli.program,
                                        version: cli.version,
                                    });
                                    (profile, found, models)
                                })
                            });
                    let looks: Vec<_> = looks.collect();
                    looks
                        .into_iter()
                        .filter_map(|look| look.join().ok())
                        .collect::<Vec<_>>()
                });
                let _ = tx.send(Some(found));
            });
            rx.recv().ok().flatten()
        };
        self.in_background(look, move |core, found| {
            core.staffing.finish_probe(ticket);
            let Some(found) = found.filter(|_| !core.quitting) else {
                return then(core, Err("Mia is ending".into()));
            };
            let now = core.now();
            let agents = found.into_iter().map(|(profile, found, models)| {
                let limited_until = core.ledger.workbench().limited_until(&profile.id, now);
                AgentNow::new(&profile, Some(&found), models, limited_until)
            });
            then(core, Ok(agents.collect()));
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
        WhyNot::NoTools => "does not have the tools of Mia".into(),
        WhyNot::NoSuchModel(_) => "does not offer this model".into(),
        WhyNot::Limited(_) => "has reached its usage limit".into(),
        WhyNot::KeepsFailing => "keeps failing in this mission".into(),
        WhyNot::BotGone => "is gone".into(),
        WhyNot::BotPaused => "is paused by the user".into(),
        WhyNot::Shares(_) => "has done the work itself".into(),
    }
}
