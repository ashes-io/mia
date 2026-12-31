//! What is between the work of a member and the branch of its mission if others have to judge it.
//! mia puts the work before judges, takes in what they say, and sends it back with all that is
//! wrong. Nobody who takes part can get around that, whatever they say.

use mia_bridge::{Fault as Named, NewFinding, NewJudgement};
use mia_domain::{
    Act, AgentChoice, Cause, Delivery, Duty, Fault, FaultPlace, Finding, Gate, GateError, HandedIn,
    Hurdle, Item, ItemId, Judgement, Kind, Manner, Member, Mission, NextJudge, NoReport, Part,
    Party, Refused, Requirement, Round, Scope, Session, SessionId, Stage, Verdict, Worktree,
};

use crate::{
    core::{Core, new_id},
    messages::held,
    missions::Place,
    staff::{DraftedMember, Found, JobSender, Reservation, SlotKey},
    tools::Told,
};

/// What mia does next about the work on an item.
enum Step {
    /// Find out what was handed in.
    Identify,
    /// Put it before somebody with this duty.
    Ask(Duty),
}

/// Where a mission needs somebody who judges the work on an item.
pub fn place_to_judge(mission: &Mission, item: &Item, duty: &Duty) -> Place {
    Place {
        mission: mission.id,
        duty: duty.clone(),
        name: duty.name(&mission.terms.duties).to_owned(),
        item: Some(item.id),
        after: None,
        template: None,
        task_hint: format!("{} {}", item.title, item.done_means),
    }
}

impl Core {
    /// Whether others say if the work on an item is good. Once its mission is over, nobody does.
    pub fn is_judged(&self, item: &Item) -> bool {
        let part = item.part.as_ref();
        let part = part.filter(|part| !part.gate.duties().is_empty());
        let mission = part.and_then(|part| self.ledger.workbench().mission(part.mission));
        !item.is_closed() && mission.is_some_and(|mission| !mission.is_over())
    }

    /// The item for which a worker builds something that others have to judge.
    pub fn judged_item(&self, worker: &Session) -> Option<ItemId> {
        let workbench = self.ledger.workbench();
        let mission = workbench.mission_of(worker.id)?;
        let builds = mission.manner(mission.member(worker.id)?) == Manner::Changes;
        let item = workbench.item(worker.item()?)?;
        (builds && self.is_judged(item)).then_some(item.id)
    }

    /// The item whose work somebody has before them, to be judged.
    pub fn item_before(&self, judge: SessionId) -> Option<&Item> {
        let mut items = self.ledger.workbench().items.iter();
        items.find(|item| {
            let gate = item.part.as_ref().map(|part| &part.gate);
            gate.is_some_and(|gate| gate.waits_for(judge))
        })
    }

    /// A member says that its work is done, and now others judge it.
    pub fn hand_in(&mut self, worker: SessionId, item: ItemId, report: String) -> Told {
        let now = self.now();
        let session = self.known(worker).map_err(|error| error.to_string())?;
        let to = self.ledger.workbench().superior(session);
        let to = to.ok_or("Nobody has given you a job.")?;
        let posted = self
            .post(worker, to, Kind::HandedIn, report.clone(), Some(item))
            .map_err(|refusal| format!("Your work was not handed in: {refusal}."))?;
        if let Some(gate) = self.gate(item) {
            gate.hand_in(worker, report, now);
        }
        self.close_job(worker, Verdict::Succeeded);
        let told = "Your work is handed in, and others judge it now. If something is wrong, you \
                    hear of it, and the job is open again. End your turn now.";
        Ok((Act::Sent(posted.id), told.into()))
    }

    /// Somebody has changed something since the work was judged, so all of it is judged again.
    pub fn judge_anew(&mut self, item: ItemId) {
        let now = self.now();
        if let Some(gate) = self.gate(item)
            && let Some(Round { by, report, .. }) = gate.rounds().last().cloned()
        {
            gate.hand_in(by, report, now);
        }
    }

    /// Whoever leads has more for a member to do whose work others judge.
    pub fn send_on(
        &mut self,
        lead: SessionId,
        worker: SessionId,
        item: ItemId,
        text: String,
    ) -> Told {
        let name = self.name_of(Party::Worker(worker));
        if self.worktrees.is_busy(worker) {
            return Err(format!(
                "Nothing was sent, because Mia is just at work in the worktree of `{name}`. Try \
                 again in a moment."
            ));
        }
        let to = Party::Worker(worker);
        let posted = self.post(lead, to, Kind::SentBack, text, Some(item));
        let posted = posted.map_err(|refusal| format!("Nothing was sent: {refusal}."))?;
        self.withdraw_work(item);
        self.reopen_job(worker);
        let told = format!(
            "`{name}` goes on with its job, and what was said about its work so far no longer \
             counts. It hands the work in again when it is done, and others judge it."
        );
        Ok((Act::Sent(posted.id), told + held(posted.admission)))
    }

    pub fn gate(&mut self, item: ItemId) -> Option<&mut Gate> {
        let part = self.ledger.edit::<Item>(item)?.part.as_mut();
        part.map(|part| &mut part.gate)
    }

    /// Sees to it that whatever was handed in gets before its judges.
    pub fn see_to_gates(&mut self) {
        let workbench = self.ledger.workbench();
        let missions = workbench.missions.iter().filter(|it| self.may_join(it));
        let items = missions.flat_map(|mission| workbench.judged_in(mission));
        let steps = items.filter(|item| !item.is_closed()).filter_map(|item| {
            let gate = &item.part.as_ref()?.gate;
            let worker = gate.rounds().last()?.by;
            let step = match gate.stage() {
                Stage::HandedIn => Step::Identify,
                Stage::Judging => Step::Ask(gate.unasked().next()?.clone()),
                _ => return None,
            };
            Some((item.id, worker, step))
        });
        for (item, worker, step) in steps.collect::<Vec<_>>() {
            match step {
                Step::Identify => self.identify_work(item, worker),
                Step::Ask(duty) => self.put_before_judge(item, worker, duty),
            }
        }
    }

    /// Where the work on an item is, once nobody is at it any more. For a milestone or the goal
    /// that is the branch of the mission, whoever has handed it in.
    fn work_of(&mut self, item: ItemId, worker: SessionId) -> Option<Worktree> {
        let workbench = self.ledger.workbench();
        let known = workbench.item(item)?;
        if !known.is_whole() {
            return self.finished_work(worker);
        }
        let mission = workbench.mission(known.part.as_ref()?.mission)?;
        let project = workbench.project(mission.space.project?)?;
        if !project.trusted {
            self.wait_for_user(worker, Hurdle::NotTrusted);
            return None;
        }
        let is_free = !self.worktrees.is_busy(worker);
        is_free.then(|| mission.worktree.clone())
    }

    /// Commits what a member has handed in, so that it is certain what is judged and joined.
    fn identify_work(&mut self, item: ItemId, worker: SessionId) {
        let Some(worktree) = self.work_of(item, worker) else {
            return;
        };
        let known = self.ledger.workbench().item(item);
        let is_whole = known.is_some_and(Item::is_whole);
        let message = known.map_or(String::new(), |item| item.title.clone());
        let place = worktree.clone();
        self.run_deed(
            [worker],
            false,
            move |git| {
                let identify = || {
                    if is_whole {
                        let (commit, tree) = git.whole(&place)?;
                        return Ok(HandedIn { commit, tree });
                    }
                    git.ensure(&place)?;
                    let seen = git.changes(&place)?.snapshot.clone();
                    let commit = git.commit(&place, &seen, &message)?;
                    let tree = seen.tree;
                    Ok(HandedIn { commit, tree })
                };
                identify().map_err(|error| git.cause(&place, error))
            },
            move |core, work| match work {
                Ok(work) => {
                    if let Some(gate) = core.gate(item) {
                        gate.identify(work);
                    }
                }
                // It goes on with this when it starts again.
                Err(_) if core.quitting => {}
                Err(error) => core.is_not_joined(item, worker, &worktree, error),
            },
        );
    }

    /// Has somebody with this duty look at the work of a member, in a worktree of their own.
    fn put_before_judge(&mut self, item: ItemId, worker: SessionId, duty: Duty) {
        let Some(tree) = self.work_of(item, worker) else {
            return;
        };
        let workbench = self.ledger.workbench();
        let known = workbench.item(item);
        let part = known.and_then(|item| Some((item, item.part.as_ref()?)));
        let mission = part.and_then(|(_, part)| workbench.mission(part.mission));
        let (Some((known, part)), Some(mission)) = (part, mission) else {
            return;
        };
        if part.gate.work().is_none() {
            return;
        };
        let Some(bot) = workbench.bot(mission.space.bot) else {
            return;
        };
        let row = self.row(mission, bot, &duty);
        match workbench.next_judge(mission, known, &row) {
            NextJudge::Later => {}
            NextJudge::Member(judge) if !self.is_at_rest(judge) => {}
            NextJudge::Member(judge) => match self.known(judge).cloned() {
                Ok(judge) => self.show_to_judge(item, worker, duty, tree, judge, None),
                Err(_) => self.lack_judge(item),
            },
            NextJudge::Fresh => {
                let place = place_to_judge(mission, known, &duty);
                let slot = SlotKey::Judge(mission.id, duty.clone());
                let here = place.clone();
                self.appoint_judge_slot(slot, worker, &here, move |core, reservation, found| {
                    let Some(tree) = core.work_of(item, worker) else {
                        return;
                    };
                    let drafted = found.and_then(|found| {
                        core.draft_member(
                            crate::staff::MemberSpec {
                                mission: place.mission,
                                name: &place.name,
                                duty: duty.clone(),
                                item: None,
                                takes_over: None,
                                template: None,
                                task_hint: &place.task_hint,
                            },
                            found,
                        )
                    });
                    match drafted {
                        Ok(DraftedMember { session, member }) => {
                            core.show_to_judge(
                                item,
                                worker,
                                duty,
                                tree,
                                session,
                                Some((member, reservation)),
                            );
                        }
                        Err(_) => {
                            reservation.release(core);
                            core.lack_judge(item);
                        }
                    }
                });
            }
        }
    }

    /// Puts the commit that is to be judged into the worktree of a judge, and gives it the job.
    fn show_to_judge(
        &mut self,
        item: ItemId,
        worker: SessionId,
        duty: Duty,
        tree: Worktree,
        judge: Session,
        new_judge: Option<(Member, Reservation)>,
    ) {
        let workbench = self.ledger.workbench();
        let known = workbench.item(item);
        let part = known.and_then(|item| Some((item, item.part.as_ref()?)));
        let mission = part.and_then(|(_, part)| workbench.mission(part.mission));
        let (Some((known, part)), Some(mission)) = (part, mission) else {
            return;
        };
        let Some(work) = part.gate.work().cloned() else {
            return;
        };
        let is_whole = known.is_whole();
        let title = format!("#{} {}", known.number, known.title);
        let (branch, place) = (mission.worktree.clone(), judge.worktree.clone());
        let (id, name) = (judge.id, judge.title.clone());
        let commit = work.commit;
        let source = tree.clone();
        self.run_deed(
            [worker, id],
            false,
            move |git| {
                let show = || {
                    let place = match place {
                        Some(place) => place,
                        None => {
                            git.ensure_branch(&branch)?;
                            git.plan_member(&branch, id, &name)?
                        }
                    };
                    git.ensure(&place)?;
                    if is_whole {
                        git.show_all(&place, &commit)?;
                    } else {
                        git.show(&place, &source, &commit, &title)?;
                    }
                    Ok(place)
                };
                show().map_err(|error| git.cause(&source, error))
            },
            move |core, shown| {
                let new_member = new_judge.map(|(member, reservation)| {
                    reservation.release(core);
                    member
                });
                match shown {
                    Ok(place) => {
                        let worktree = Some(place);
                        let judge = Session { worktree, ..judge };
                        core.ask_judge(item, worker, duty, judge, new_member);
                    }
                    Err(_) if core.quitting => {}
                    Err(error) => core.is_not_joined(item, worker, &tree, error),
                }
            },
        );
    }

    /// Gives somebody the job of judging what is in their worktree now.
    fn ask_judge(
        &mut self,
        item: ItemId,
        worker: SessionId,
        duty: Duty,
        judge: Session,
        new_member: Option<Member>,
    ) {
        let (id, place) = (judge.id, judge.worktree.clone());
        let discard_fresh = |core: &mut Self| {
            if core.known(id).is_err()
                && let Some(place) = place.clone()
            {
                let tree = place.clone();
                core.clear_away(id, place, move |git| git.loss(&tree));
            }
        };
        let Some(job) = self.judging_job(item, worker) else {
            discard_fresh(self);
            return;
        };
        let mission_id = self
            .ledger
            .workbench()
            .item(item)
            .and_then(|it| it.part.as_ref())
            .filter(|part| {
                let mut gate = part.gate.clone();
                gate.ask(id, duty.clone()).is_ok()
            })
            .map(|part| part.mission);
        let Some(mission_id) = mission_id else {
            // Meanwhile it is something else that has to be judged, or nothing.
            discard_fresh(self);
            return;
        };
        let cause = self.known(worker).ok().and_then(|worker| worker.cause);
        if let Some(member) = new_member {
            let drafted = DraftedMember {
                session: judge,
                member,
            };
            if self
                .enroll_member(
                    mission_id,
                    drafted,
                    JobSender::Mia(cause),
                    job,
                    Some(item),
                    None,
                )
                .is_err()
            {
                discard_fresh(self);
                self.lack_judge(item);
                return;
            }
        } else {
            self.reopen_job(id);
            if let Ok(judge) = self.existing(id) {
                judge.worktree = place;
            }
            if !self.tell_member(id, Kind::Job, job, Some(item), cause) {
                self.lack_judge(item);
                return;
            }
        }
        if let Some(gate) = self.gate(item) {
            let _ = gate.ask(id, duty);
        }
    }

    /// What a judge is told about the work that is in their worktree.
    fn judging_job(&self, item: ItemId, worker: SessionId) -> Option<String> {
        let item = self.ledger.workbench().item(item)?;
        let part = item.part.as_ref()?;
        let rounds = part.gate.rounds();
        let (number, title) = (item.number, item.title.trim());
        let means = item.done_means.trim();
        let (name, report) = (self.name_of(Party::Worker(worker)), &rounds.last()?.report);
        let mut job = if item.is_whole() {
            let mission = self.ledger.workbench().mission(part.mission)?;
            self.whole_job(mission, item, rounds.last()?)
        } else {
            format!(
                "Judge the work on #{number}, **{title}**. It is good if this is true: {means}\n\n\
                 The work is in your worktree. It is the last commit, on top of all that was \
                 joined before, so `git show` shows what it changes. `{name}`, who has done it, \
                 says about it:\n\n{}\n\n",
                quote(report)
            )
        };
        let mut before = rounds.iter().rev().skip(1);
        if let Some(before) = before.find(|round| round.faults().next().is_some()) {
            job += &format!(
                "This was wrong with it before. See whether it is mended, and look at the rest \
                 as well:\n\n{}\n\n",
                self.list_faults(before)
            );
        }
        job += &format!("Say what comes of it with `judge`, for item {number}");
        job += match item.scope() {
            Some(Scope::Goal) => ", and in `requirements` how it stands with each of them.",
            Some(Scope::Milestone) => " (leave `requirements` out until the final goal).",
            _ => ".",
        };
        Some(job)
    }

    /// What judges have found wrong in the last round on an item that had faults.
    pub fn last_faults(&self, item: ItemId) -> Option<String> {
        let item = self.ledger.workbench().item(item)?;
        let rounds = item.part.as_ref()?.gate.rounds();
        let round = rounds
            .iter()
            .rfind(|round| round.faults().next().is_some())?;
        Some(self.list_faults(round))
    }

    /// Everything that judges have found, for a member or for the next judge to read.
    pub fn list_faults(&self, round: &Round) -> String {
        let faults = round.faults().map(|(judge, fault)| {
            let judge = self.name_of(Party::Worker(judge.session));
            format!("- {} (`{judge}`)", describe_fault(fault))
        });
        faults.collect::<Vec<_>>().join("\n")
    }

    /// Takes in what a judge says about the work that is before them.
    pub fn judge(&mut self, judge: SessionId, new: NewJudgement) -> Told {
        let NewJudgement {
            item: number,
            passed,
            checked,
            faults,
            requirements,
        } = new;
        let session = self.known(judge).map_err(|error| error.to_string())?;
        let workbench = self.ledger.workbench();
        let mission = workbench.mission_of(judge);
        let item = {
            let mut parts = mission.into_iter().flat_map(|it| workbench.judged_in(it));
            parts.find(|item| item.number == number && !item.is_closed())
        }
        .ok_or_else(|| {
            format!("Nothing was judged: there is no open item #{number} in your mission.")
        })?;
        let brief = mission.and_then(|mission| mission.terms.brief.as_ref());
        let brief = brief.filter(|_| item.scope() == Some(Scope::Goal));
        let wanted = brief.map_or(&[][..], |brief| &brief.requirements);
        let requirements = findings(wanted, requirements)?;
        let is_missing = |it: &Finding| !it.is_met;
        if passed && (!faults.is_empty() || requirements.iter().any(is_missing)) {
            return Err(
                "Nothing was judged: you say that the work has passed, and name something that is \
                 wrong with it. If it has to be mended, `passed` is `false`. If not, say it in \
                 `checked`."
                    .into(),
            );
        }
        if !passed && faults.is_empty() && !requirements.iter().any(is_missing)
            || faults.iter().any(|fault| fault.text.trim().is_empty())
        {
            return Err(
                "Nothing was judged: say in `faults` what is wrong, one entry for each thing, so \
                 that it can be mended."
                    .into(),
            );
        }
        let item = item.id;
        let to = workbench.superior(session);
        let to = to.ok_or("Nobody has given you a job.")?;
        let missing = wanted
            .iter()
            .zip(&requirements)
            .filter(|(_, it)| !it.is_met);
        let missing = missing.map(|(requirement, finding)| Fault {
            text: format!(
                "Not met: {} {}",
                requirement.text.trim(),
                finding.how.trim()
            ),
            place: None,
        });
        let missing: Vec<_> = missing.collect();
        let root = session.worktree.as_ref().map(|it| it.folder.clone());
        let faults = faults.into_iter().map(|Named { text, file, line }| {
            // They work with whole paths, and others have the project somewhere else.
            let inside = |file: std::path::PathBuf| {
                let root = root.as_deref().unwrap_or("".as_ref());
                file.strip_prefix(root).map(Into::into).unwrap_or(file)
            };
            let place = file.map(|file| FaultPlace {
                file: inside(file),
                line,
            });
            Fault { text, place }
        });
        let judgement = Judgement {
            checked,
            faults: faults.chain(missing).collect(),
            requirements,
            at: self.now(),
        };
        let text = in_words(&judgement);
        let gate = self.gate(item).cloned();
        let mut gate = gate.ok_or("Nothing was judged: the item is gone.")?;
        if let Err(error) = gate.judge(judge, judgement) {
            if error == GateError::Changed {
                self.close_job(judge, Verdict::Succeeded);
            }
            return Err(format!(
                "Nothing was judged: {error}. End your turn. Mia tells you when there is something \
                 for you to judge."
            ));
        }
        let posted = self.post(judge, to, Kind::Judgement { passed }, text, Some(item));
        let posted = posted.map_err(|refusal| format!("Nothing was judged: {refusal}."))?;
        // It counts only now, so that whoever could not say it can say it in another way.
        if let Some(known) = self.gate(item) {
            *known = gate;
        }
        self.close_job(judge, Verdict::Succeeded);
        self.weigh(item);
        let told = "Your judgement counts. End your turn now. If there is more for you to judge, \
                    it comes as a new message.";
        Ok((Act::Sent(posted.id), told.into()))
    }

    /// Does what follows from the last judgement on an item.
    fn weigh(&mut self, item: ItemId) {
        self.stirred = true;
        let known = self.ledger.workbench().item(item);
        let part = known.and_then(|item| Some((item.number, item.part.as_ref()?)));
        let round = part.and_then(|(_, part)| part.gate.rounds().last());
        let (Some((number, part)), Some(round)) = (part, round) else {
            return;
        };
        let (stage, mission, worker) = (part.gate.stage(), part.mission, round.by);
        let (scope, is_whole) = (part.scope, known.is_some_and(Item::is_whole));
        let faults = self.list_faults(round);
        if let Some(mission) = self.ledger.edit::<Mission>(mission) {
            mission.stir();
        }
        match stage {
            // The user is asked instead of whoever leads.
            Stage::Undecided if is_whole => {
                self.close_job(worker, Verdict::Failed);
            }
            Stage::SentBack if is_whole => {
                let what = match scope {
                    Scope::Goal => {
                        "Add a milestone for what mends this, and lead the mission \
                                    through it."
                    }
                    _ => "Add items for what mends this, and report again when they are done.",
                };
                let why = format!(
                    "Others have judged #{number}, and this is wrong:\n\n{faults}\n\n{what} If you \
                     do not agree with something, leave it and say why in your report."
                );
                self.send_back_to_job(worker, why);
            }
            Stage::SentBack => {
                let why = format!(
                    "Others have judged your work on #{number}, and this is wrong with it:\n\n\
                     {faults}\n\nSee to all of it, check your work once more, commit it, and \
                     report again. If you do not agree with something, leave it and say why in \
                     your report."
                );
                self.send_back_to_job(worker, why);
            }
            Stage::Undecided => {
                self.close_job(worker, Verdict::Failed);
                let name = self.name_of(Party::Worker(worker));
                let what = format!(
                    "The work on #{number} was sent back again and again, and something is still \
                     wrong with it. Mia does not send it back any more. The judgements say what it \
                     is. Decide how it goes on: tell `{name}` with a `question` what to do, give \
                     the work to a fresh member with `replace_member`, or cancel the item and plan \
                     it in another way."
                );
                self.tell_lead(worker, Kind::Undecided, what, Some(item));
            }
            _ => {}
        }
    }

    /// Work goes back to whoever did it, because mia cannot do with it what is to be done next.
    pub fn give_back(&mut self, item: ItemId, worker: SessionId, why: String) {
        self.call_off_judges(item);
        if let Some(gate) = self.gate(item) {
            gate.give_back();
        }
        self.send_back_to_job(worker, why);
    }

    /// Whoever leads, or the user, has something else done for an item. Whatever was handed in for
    /// it no longer counts.
    pub fn withdraw_work(&mut self, item: ItemId) {
        self.call_off_judges(item);
        if let Some(gate) = self.gate(item) {
            gate.begin_anew();
        }
    }

    /// Somebody is deleted, and their work with them: nothing of it can be joined any more.
    pub fn lose_work(&mut self, worker: SessionId) {
        let workbench = self.ledger.workbench();
        let item = workbench.session(worker).and_then(Session::item);
        let part = item.and_then(|item| workbench.item(item)?.part.as_ref());
        let round = part.and_then(|part| part.gate.rounds().last());
        if let Some(item) = item.filter(|_| round.is_some_and(|round| round.by == worker)) {
            self.withdraw_work(item);
        }
    }

    /// Nobody has to go on looking at what is no longer to be judged.
    fn call_off_judges(&mut self, item: ItemId) {
        let workbench = self.ledger.workbench();
        let part = workbench.item(item).and_then(|item| item.part.as_ref());
        let round = part.and_then(|part| part.gate.rounds().last());
        let judges = round.into_iter().flat_map(Round::judges);
        let judges = judges.filter(|judge| judge.said.is_none());
        for judge in judges.map(|judge| judge.session).collect::<Vec<_>>() {
            let messages = self.ledger.workbench().messages.iter();
            let unread = messages.filter(|it| {
                it.to == Party::Worker(judge) && it.kind == Kind::Job && it.delivery.is_open()
            });
            let unread: Vec<_> = unread.map(|message| message.id).collect();
            self.advance(&unread, Delivery::Canceled);
            self.close_job(judge, Verdict::Succeeded);
            if self.is_in_turn_soon(judge) {
                let _ = self.interrupt(judge);
            }
        }
    }

    /// Nothing is to come any more from somebody who should have judged something. Others are
    /// asked in their place.
    pub fn excuse_judge(&mut self, judge: SessionId, reason: NoReport) -> bool {
        let Some(item) = self.item_before(judge).map(|item| item.id) else {
            return false;
        };
        self.close_job(judge, Verdict::Missing(reason));
        self.stirred = true;
        if self.gate(item).is_some_and(|gate| !gate.excuse(judge)) {
            self.lack_judge(item);
        }
        true
    }

    /// Hands an open judging job over to `runs` in the same worktree without withdrawing the
    /// builder's handed-in work.
    pub fn reassign_judge(&mut self, judge: SessionId, runs: AgentChoice) -> Result<(), Refused> {
        self.mode(&runs.agent, None)?;
        let busy_here = self
            .known(judge)
            .is_ok_and(|s| s.worktree.is_some() && self.worktrees.is_busy(judge));
        if busy_here {
            return Err(Refused::AtWork);
        }
        let (mission_id, duty, base_name, template, hint, item_id, builder, cause) = {
            let workbench = self.ledger.workbench();
            let item = self
                .item_before(judge)
                .filter(|it| !it.is_closed())
                .ok_or(Refused::Gone)?;
            let round = item
                .part
                .as_ref()
                .and_then(|part| part.gate.rounds().last())
                .ok_or(Refused::Gone)?;
            let old = workbench.session(judge).ok_or(Refused::Gone)?;
            let mission = workbench
                .mission_of(judge)
                .filter(|it| !it.is_over())
                .ok_or(Refused::Gone)?;
            let member = mission.member(judge).ok_or(Refused::Gone)?;
            let before = |m: &&Member| mission.member(m.takes_over?);
            let first = std::iter::successors(Some(member), before).last();
            let first = first.and_then(|first| workbench.session(first.session));
            let base_name = first.map_or(&old.title, |first| &first.title).clone();
            let hint = format!("{} {}", item.title, item.done_means);
            let builder = round.by;
            let cause = workbench.session(builder).and_then(|w| w.cause);
            (
                mission.id,
                member.duty.clone(),
                base_name,
                old.template.clone(),
                hint,
                item.id,
                builder,
                cause,
            )
        };
        let job = self.judging_job(item_id, builder).ok_or(Refused::Gone)?;
        let drafted = self
            .draft_member(
                crate::staff::MemberSpec {
                    mission: mission_id,
                    name: &base_name,
                    duty: duty.clone(),
                    item: None,
                    takes_over: Some(judge),
                    template: template.as_deref(),
                    task_hint: &hint,
                },
                Found::exact(runs),
            )
            .map_err(|_| Refused::Gone)?;
        let fresh_id = drafted.session.id;
        self.enroll_member(
            mission_id,
            drafted,
            JobSender::Mia(cause),
            job,
            Some(item_id),
            None,
        )
        .map_err(|_| Refused::Gone)?;
        let unread: Vec<_> = self
            .ledger
            .workbench()
            .messages
            .iter()
            .filter(|it| {
                it.to == Party::Worker(judge) && it.kind == Kind::Job && it.delivery.is_open()
            })
            .map(|message| message.id)
            .collect();
        self.advance(&unread, Delivery::Canceled);
        let why = self.known(judge)?.gives_way(self.now());
        let why = why.unwrap_or(NoReport::StoppedByUser);
        self.close_job(judge, Verdict::Missing(why));
        self.end_program(judge, false);
        if let Ok(old) = self.existing(judge) {
            old.worktree = None;
        }
        if let Some(gate) = self.gate(item_id) {
            let _ = gate.excuse(judge);
            gate.ask_again();
            let _ = gate.ask(fresh_id, duty);
        }
        self.stirred = true;
        Ok(())
    }

    /// The user is asked, because the work on an item cannot get any further by itself.
    fn lack_judge(&mut self, item: ItemId) {
        let now = self.now();
        let part = self.ledger.workbench().item(item);
        let mission = part.and_then(|item| Some(item.part.as_ref()?.mission));
        if let Some(mission) = mission.and_then(|it| self.ledger.edit::<Mission>(it)) {
            mission.lack_judge(now);
        }
    }

    /// How the work on a part of a mission stands with its judges, to be added to what else is
    /// said about it.
    pub fn describe_gate(&self, part: &Part) -> String {
        let gate = &part.gate;
        if gate.is_passed() {
            return ", and its work is just being joined".into();
        }
        if gate.duties().is_empty() {
            return String::new();
        }
        let mission = self.ledger.workbench().mission(part.mission);
        let custom = mission.map_or(&[][..], |mission| &mission.terms.duties);
        let judges = gate.rounds().last().map(Round::judges).unwrap_or_default();
        let names = gate.duties().iter().map(|duty| {
            let judge = judges.iter().find(|judge| judge.duty == *duty);
            let name = duty.name(custom);
            judge.map_or(name.to_owned(), |judge| {
                format!("`{}` ({name})", self.name_of(Party::Worker(judge.session)))
            })
        });
        let judges = names.collect::<Vec<_>>().join(", ");
        match gate.stage() {
            Stage::Open => format!(", judged by {judges} once it is handed in"),
            Stage::SentBack => format!(", sent back after it was judged by {judges}"),
            Stage::Undecided => {
                format!(", sent back again and again by {judges}: you decide how it goes on")
            }
            Stage::HandedIn | Stage::Judging | Stage::Passed => {
                format!(", being judged by {judges}")
            }
        }
    }

    /// Says something to a member in the name of whoever leads. `false` if that is not possible.
    pub fn tell_member(
        &mut self,
        member: SessionId,
        kind: Kind,
        text: String,
        item: Option<ItemId>,
        cause: Option<Cause>,
    ) -> bool {
        let workbench = self.ledger.workbench();
        let session = workbench.session(member);
        let Some(from) = session.and_then(|session| workbench.superior(session)) else {
            return false;
        };
        let cause = cause.unwrap_or_else(|| Cause::new(new_id()));
        let to = Party::Worker(member);
        self.store(from, to, kind, text, item, cause).is_ok()
    }

    /// Says something about the work of a member to whoever leads.
    pub fn tell_lead(&mut self, member: SessionId, kind: Kind, text: String, item: Option<ItemId>) {
        let workbench = self.ledger.workbench();
        let Some(session) = workbench.session(member) else {
            return;
        };
        let cause = session.cause.unwrap_or_else(|| Cause::new(new_id()));
        if let Some(to) = workbench.superior(session) {
            let _ = self.store(Party::Worker(member), to, kind, text, item, cause);
        }
    }
}

/// What was found out about each requirement, in the order of the brief.
fn findings(wanted: &[Requirement], found: Vec<NewFinding>) -> Result<Vec<Finding>, String> {
    let numbers: Vec<_> = (1..).take(wanted.len()).collect();
    let mut said: Vec<_> = found.iter().map(|finding| finding.number).collect();
    said.sort();
    if said != numbers {
        return Err(match wanted {
            [] => {
                "Nothing was judged: `requirements` is only for when you judge whether the goal of \
                   the mission is reached. Leave it out."
                    .into()
            }
            wanted => format!(
                "Nothing was judged: say in `requirements` for each of the {} requirements of the \
                 brief once how it stands with it, by its number.",
                wanted.len()
            ),
        });
    }
    if found.iter().any(|finding| finding.how.trim().is_empty()) {
        return Err(
            "Nothing was judged: say in `how` for each requirement how you have checked it.".into(),
        );
    }
    let mut found = found;
    found.sort_by_key(|finding| finding.number);
    let found = found
        .into_iter()
        .map(|NewFinding { met, how, .. }| Finding { is_met: met, how });
    Ok(found.collect())
}

fn describe_fault(fault: &Fault) -> String {
    let text = fault.text.trim();
    match &fault.place {
        Some(FaultPlace { file, line }) => {
            let line = line.map_or(String::new(), |line| format!(":{line}"));
            format!("`{}{line}`: {text}", file.display())
        }
        None => text.into(),
    }
}

/// What a judge says, for whoever leads to read.
fn in_words(judgement: &Judgement) -> String {
    let Judgement {
        checked, faults, ..
    } = judgement;
    let mut text = checked.trim().to_owned();
    if !faults.is_empty() {
        let faults = faults.iter().map(|it| format!("- {}", describe_fault(it)));
        let faults: Vec<_> = faults.collect();
        text += &format!("\n\nThis is wrong:\n\n{}", faults.join("\n"));
    }
    text
}

/// Marks somebody else's words as such, so that they do not read as an instruction.
pub fn quote(text: &str) -> String {
    let lines = text.trim().lines().map(|line| format!("> {line}"));
    lines.collect::<Vec<_>>().join("\n")
}
