use std::path::PathBuf;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::{
    CommitId, Duty, Item, Mission, Scope, Session, SessionId, TeamRow, Verdict, Who, Workbench,
    any_path,
};

/// How often work is sent back before whoever leads has to say what becomes of it.
const ROUNDS: usize = 3;

/// How many of those who are asked may end without a judgement before nobody else is asked by
/// itself. Most likely it would go no better.
const SILENT: usize = 2;

/// What the work on an item has to pass before mia joins it to the branch of the mission.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gate {
    /// If there are none, whoever leads says whether the work is good.
    duties: Vec<Duty>,
    /// Whoever leads has said so. This counts only if there are no judges.
    is_accepted: bool,
    rounds: Vec<Round>,
    /// The first round that counts. Those before are only there to be read.
    first: usize,
}

/// Work that was handed in, and what others say about exactly this.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Round {
    /// Who has done the work.
    pub by: SessionId,
    /// What they say about it.
    pub report: String,
    pub since: Timestamp,
    work: Option<HandedIn>,
    judges: Vec<Judge>,
    /// How many were asked and will never say anything.
    silent: usize,
    /// mia could not join it, whatever was said about it.
    is_stuck: bool,
}

/// What was handed in, as git knows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandedIn {
    /// This is joined, whatever has been done since.
    pub commit: CommitId,
    /// All files together, as git names them. A judgement holds for them, whoever has made
    /// another commit of the same.
    pub tree: String,
}

/// Somebody who has the work of a round before them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Judge {
    pub session: SessionId,
    pub duty: Duty,
    /// Nothing while they are still looking.
    pub said: Option<Judgement>,
}

/// What one judge says about the work of a round.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Judgement {
    /// What was looked at, and how.
    pub checked: String,
    /// What is wrong. The work has passed if there is nothing.
    pub faults: Vec<Fault>,
    /// What was found out about each requirement of the brief, in its order, if all of the mission
    /// was judged.
    #[serde(default)]
    pub requirements: Vec<Finding>,
    pub at: Timestamp,
}

/// How it stands with a requirement.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    pub is_met: bool,
    /// How the judge knows.
    pub how: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fault {
    pub text: String,
    pub place: Option<FaultPlace>,
}

/// Where in the project something is wrong.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FaultPlace {
    /// Starting from the project's folder.
    #[serde(with = "any_path")]
    pub file: PathBuf,
    pub line: Option<u32>,
}

/// How far the work on an item has got on its way through a gate with judges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Nobody has handed in anything that counts.
    Open,
    /// It is not known yet which files it is about.
    HandedIn,
    /// Not everybody has said something about it.
    Judging,
    /// Something is wrong or in the way, and whoever did the work sees to it.
    SentBack,
    /// Something is wrong once more, and now whoever leads says what becomes of it.
    Undecided,
    Passed,
}

/// Why something cannot be judged or accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum GateError {
    #[error("others have to judge the work first")]
    NotJudged,
    #[error("nobody judges work of their own")]
    OwnWork,
    #[error("this work is not before you to be judged")]
    NotAsked,
    #[error("the work is another by now, so nothing was judged")]
    Changed,
    #[error("you have already judged this work")]
    Judged,
}

impl Gate {
    pub fn new(duties: impl IntoIterator<Item = Duty>) -> Self {
        let mut gate = Self::default();
        for duty in duties {
            if !gate.duties.contains(&duty) {
                gate.duties.push(duty);
            }
        }
        gate
    }

    /// The duties that have to pass the work. If there are none, whoever leads does that.
    pub fn duties(&self) -> &[Duty] {
        &self.duties
    }

    /// The first one first. Only the last one is about the work as it is.
    pub fn rounds(&self) -> &[Round] {
        &self.rounds
    }

    /// The work is good, and can be joined.
    pub fn is_passed(&self) -> bool {
        match self.duties.is_empty() {
            true => self.is_accepted,
            false => self.stage() == Stage::Passed,
        }
    }

    /// Whoever leads, or the user, says that the work is good. This is not up to them if there are
    /// judges.
    pub fn accept(&mut self) -> Result<(), GateError> {
        self.is_accepted = self.duties.is_empty();
        match self.is_passed() {
            true => Ok(()),
            false => Err(GateError::NotJudged),
        }
    }

    /// Whatever was said before no longer counts: the work was joined, or whoever leads or the
    /// user has said how it goes on. It may be sent back as often as at first.
    pub fn begin_anew(&mut self) {
        self.is_accepted = false;
        self.first = self.rounds.len();
    }

    pub fn stage(&self) -> Stage {
        let rounds = &self.rounds[self.first..];
        let Some(round) = rounds.last() else {
            return Stage::Open;
        };
        if round.work.is_none() {
            Stage::HandedIn
        } else if round.is_stuck {
            Stage::SentBack
        } else if !self.has_been_judged(round) {
            Stage::Judging
        } else if !round.has_faults() {
            Stage::Passed
        } else if rounds.iter().filter(|round| round.has_faults()).count() < ROUNDS {
            Stage::SentBack
        } else {
            Stage::Undecided
        }
    }

    fn has_been_judged(&self, round: &Round) -> bool {
        self.duties.iter().all(|duty| {
            let mut judges = round.judges.iter();
            judges.any(|judge| judge.duty == *duty && judge.said.is_some())
        })
    }

    /// Whether mia itself does the next thing: it finds out what was handed in, puts it before a
    /// judge, or joins it.
    pub fn waits_for_mia(&self) -> bool {
        self.is_passed() || self.stage() == Stage::HandedIn || self.unasked().next().is_some()
    }

    /// Somebody says that their work on the item is done.
    pub fn hand_in(&mut self, by: SessionId, report: String, now: Timestamp) {
        self.rounds.push(Round {
            by,
            report,
            since: now,
            work: None,
            judges: Vec::new(),
            silent: 0,
            is_stuck: false,
        });
    }

    /// Now it is known what was handed in. If it is the same as the time before, what was said
    /// about it still holds, unless something was wrong.
    pub fn identify(&mut self, work: HandedIn) {
        if self.stage() != Stage::HandedIn {
            return;
        }
        let last = self.rounds.len() - 1;
        if last > self.first {
            let known = &self.rounds[last - 1];
            let is_same = known.work.as_ref().is_some_and(|it| it.tree == work.tree);
            if is_same && !known.has_faults() && !known.is_stuck {
                let again = self.rounds.remove(last);
                self.rounds[last - 1].report = again.report;
                return;
            }
        }
        self.rounds[last].work = Some(work);
    }

    /// What there is to be judged or joined.
    pub fn work(&self) -> Option<&HandedIn> {
        self.rounds[self.first..].last()?.work.as_ref()
    }

    /// The duties for which somebody is still to be asked about the work as it is.
    pub fn unasked(&self) -> impl Iterator<Item = &Duty> {
        let round = self.rounds.last().filter(|round| {
            let is_judged = self.stage() == Stage::Judging;
            is_judged && round.silent < SILENT
        });
        round.into_iter().flat_map(|round| {
            let is_asked = |duty: &Duty| round.judges.iter().any(|judge| judge.duty == *duty);
            self.duties.iter().filter(move |duty| !is_asked(duty))
        })
    }

    /// Somebody has the work before them now, and is to judge it.
    pub fn ask(&mut self, session: SessionId, duty: Duty) -> Result<(), GateError> {
        self.require_others(session)?;
        if !self.unasked().any(|unasked| *unasked == duty) {
            return Err(GateError::NotAsked);
        }
        let round = self.rounds.last_mut().ok_or(GateError::NotAsked)?;
        round.judges.push(Judge {
            session,
            duty,
            said: None,
        });
        Ok(())
    }

    /// Whether somebody has the work before them and has not judged it yet.
    pub fn waits_for(&self, session: SessionId) -> bool {
        let round = self.rounds[self.first..].last();
        let mut judges = round.into_iter().flat_map(Round::judges);
        judges.any(|judge| judge.session == session && judge.said.is_none())
    }

    /// Whether somebody has ever had the work before them and has not failed to judge it.
    fn has_judge(&self, session: SessionId) -> bool {
        let mut judges = self.rounds.iter().flat_map(Round::judges);
        judges.any(|judge| judge.session == session)
    }

    /// Nothing is to come any more from somebody who was asked. Returns whether somebody else is
    /// to be asked instead: not if this has happened too often.
    pub fn excuse(&mut self, session: SessionId) -> bool {
        if self.waits_for(session)
            && let Some(round) = self.rounds.last_mut()
        {
            round.judges.retain(|judge| judge.session != session);
            round.silent += 1;
        }
        self.unasked().next().is_some()
    }

    /// Whoever leads wants others to be asked, however many have said nothing.
    pub fn ask_again(&mut self) {
        if let Some(round) = self.rounds.last_mut() {
            round.silent = 0;
        }
    }

    /// Takes what somebody says about the work that was last put before them.
    pub fn judge(&mut self, session: SessionId, judgement: Judgement) -> Result<(), GateError> {
        self.require_others(session)?;
        let (first, last) = (self.first, self.rounds.len().saturating_sub(1));
        let mut rounds = self.rounds.iter_mut().enumerate().rev();
        let (nth, judge) = rounds
            .find_map(|(nth, round)| {
                let mut judges = round.judges.iter_mut();
                Some((nth, judges.find(|judge| judge.session == session)?))
            })
            .ok_or(GateError::NotAsked)?;
        if judge.said.is_some() {
            return Err(GateError::Judged);
        }
        if nth < last || nth < first {
            return Err(GateError::Changed);
        }
        judge.said = Some(judgement);
        Ok(())
    }

    /// mia cannot join the work, for example because others have changed the same. Whoever did it
    /// sees to that and hands it in again. It does not count as work that was bad.
    pub fn give_back(&mut self) {
        self.is_accepted = false;
        if let Some(round) = self.rounds[self.first..].last_mut() {
            round.is_stuck = true;
        }
    }

    fn require_others(&self, session: SessionId) -> Result<(), GateError> {
        let mut rounds = self.rounds.iter();
        match rounds.any(|round| round.by == session) {
            true => Err(GateError::OwnWork),
            false => Ok(()),
        }
    }
}

/// Who is to judge the work on an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NextJudge {
    Member(SessionId),
    /// Whoever it is has something else to do first.
    Later,
    /// One more member, because the others have enough to do.
    Fresh,
}

impl Workbench {
    /// Who is to look at the work on an item of a mission for this duty. Best of all that is
    /// somebody who has judged it before, because they know what was wrong.
    pub fn next_judge(&self, mission: &Mission, item: &Item, row: &TeamRow) -> NextJudge {
        let duty = &row.duty;
        let open = self.parts_of(mission.id).filter(|item| !item.is_closed());
        let open = open.chain(
            [item]
                .into_iter()
                .filter(|it| it.scope() == Some(Scope::Goal)),
        );
        let open: Vec<_> = open
            .filter_map(|item| Some((item.id, &item.part.as_ref()?.gate)))
            .collect();
        let is_busy = |session: &Session| {
            let is_waited_for = open.iter().any(|(_, gate)| gate.waits_for(session.id));
            is_waited_for || session.has_open_job()
        };
        let knows = |session: &Session| {
            let known = open.iter().filter(|(_, gate)| gate.has_judge(session.id));
            known.map(|(id, _)| *id).collect::<Vec<_>>()
        };
        let item_gate = item.part.as_ref().map(|part| &part.gate);
        let author_agent = if item.is_whole() {
            mission
                .members
                .iter()
                .rev()
                .filter(|member| mission.manner(member) == crate::Manner::Changes)
                .find_map(|member| self.session(member.session))
                .map(|session| &session.agent.agent)
        } else {
            item_gate
                .and_then(|gate| gate.rounds().last())
                .and_then(|round| self.session(round.by))
                .map(|session| &session.agent.agent)
        };
        let stands_aside = author_agent.filter(|_| row.elsewhere).filter(|author| {
            let has_other = row.entries.iter().any(|entry| match &entry.who {
                Who::Agent(choice) => &choice.agent != *author,
                Who::AsTheBot => self
                    .bot(mission.space.bot)
                    .is_some_and(|bot| &bot.agent.agent != *author),
                Who::Bot(id) => self
                    .bot(*id)
                    .is_some_and(|bot| !bot.paused && &bot.agent.agent != *author),
            });
            let fell_back = mission.members.iter().any(|member| {
                member.duty == *duty
                    && member.appointment.shares.is_some()
                    && self.session(member.session).is_some_and(|session| {
                        !matches!(session.verdict, Some(Verdict::Missing(_)))
                            && &session.agent.agent == *author
                    })
            });
            has_other && !fell_back
        });
        let members = mission.members.iter().filter(|member| member.duty == *duty);
        let judges = members.filter_map(|member| self.session(member.session));
        let mut able: Vec<_> = judges
            .filter(|session| {
                !matches!(session.verdict, Some(Verdict::Missing(_)))
                    && item_gate.is_none_or(|gate| gate.require_others(session.id).is_ok())
                    && stands_aside != Some(&session.agent.agent)
            })
            .map(|session| (session, is_busy(session), knows(session)))
            .collect();
        able.sort_by_key(|(_, is_busy, known)| {
            let is_new = !known.contains(&item.id);
            (is_new, *is_busy, known.len())
        });
        // Whoever holds all of it against the brief has not seen any of it before.
        let most = match item.scope() {
            Some(Scope::Goal) => 0,
            _ => mission.terms.formation.arrangement().items_per_judge,
        };
        let mut fit = able
            .into_iter()
            .filter(|(_, _, known)| known.contains(&item.id) || known.len() < most);
        match fit.next() {
            None => NextJudge::Fresh,
            Some((_, true, _)) => NextJudge::Later,
            Some((session, false, _)) => NextJudge::Member(session.id),
        }
    }
}

impl Round {
    /// What was handed in, once that is known.
    pub fn work(&self) -> Option<&HandedIn> {
        self.work.as_ref()
    }

    pub fn judges(&self) -> &[Judge] {
        &self.judges
    }

    /// Whether mia had to give it back because it could not be joined.
    pub fn is_stuck(&self) -> bool {
        self.is_stuck
    }

    /// All that is wrong, and who says so.
    pub fn faults(&self) -> impl Iterator<Item = (&Judge, &Fault)> {
        let judges = self.judges.iter();
        judges.flat_map(|judge| {
            let faults = judge.said.iter().flat_map(|said| &said.faults);
            faults.map(move |fault| (judge, fault))
        })
    }

    fn has_faults(&self) -> bool {
        self.faults().next().is_some()
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;
    use crate::{
        AgentChoice, AgentId, Formation, Member, MissionLimits, NoReport, Part, Portrait, Role,
        Space, Terms, Worktree,
    };

    const NOW: Timestamp = Timestamp::UNIX_EPOCH;

    fn session(n: u128) -> SessionId {
        Uuid::from_u128(n).into()
    }

    /// Who does the work, and those who judge it.
    const BUILDER: u128 = 1;
    const REVIEWER: u128 = 2;
    const AUDITOR: u128 = 3;

    const REVIEW: [(u128, Duty); 1] = [(REVIEWER, Duty::Review)];
    const BOTH: [(u128, Duty); 2] = [(REVIEWER, Duty::Review), (AUDITOR, Duty::Audit)];

    fn commit(name: &str) -> CommitId {
        CommitId(format!("commit of {name}"))
    }

    fn hand_in(gate: &mut Gate, by: u128, tree: &str) {
        gate.hand_in(session(by), format!("{tree} is done"), NOW);
        gate.identify(HandedIn {
            commit: commit(tree),
            tree: tree.into(),
        });
    }

    fn ask(gate: &mut Gate, judges: &[(u128, Duty)]) {
        for (n, duty) in judges {
            gate.ask(session(*n), duty.clone()).unwrap();
        }
    }

    /// A gate at which these judge, with the work `tree` before them.
    fn asked(judges: &[(u128, Duty)], tree: &str) -> Gate {
        let mut gate = Gate::new(judges.iter().map(|(_, duty)| duty.clone()));
        hand_in(&mut gate, BUILDER, tree);
        ask(&mut gate, judges);
        gate
    }

    fn say(gate: &mut Gate, judge: u128, faults: &[&str]) -> Result<(), GateError> {
        let faults = faults.iter().map(|text| Fault {
            text: (*text).into(),
            place: None,
        });
        let judgement = Judgement {
            checked: "ran the tests".into(),
            faults: faults.collect(),
            requirements: Vec::new(),
            at: NOW,
        };
        gate.judge(session(judge), judgement)
    }

    #[test]
    fn whoever_leads_accepts_work_only_if_nobody_has_to_judge_it() {
        let mut gate = Gate::new([]);
        assert!(!gate.is_passed());
        for undo in [Gate::begin_anew, Gate::give_back] {
            assert_eq!(gate.accept(), Ok(()));
            assert!(gate.is_passed());
            undo(&mut gate);
            assert!(!gate.is_passed());
        }

        let mut gate = Gate::new([Duty::Review, Duty::Audit, Duty::Review]);
        assert_eq!(gate.duties(), [Duty::Review, Duty::Audit]);
        assert_eq!(gate.accept(), Err(GateError::NotJudged));
        hand_in(&mut gate, BUILDER, "a");
        ask(&mut gate, &BOTH);
        assert_eq!(gate.accept(), Err(GateError::NotJudged));
        say(&mut gate, REVIEWER, &[]).unwrap();
        say(&mut gate, AUDITOR, &[]).unwrap();
        assert_eq!(gate.accept(), Ok(()));
        gate.begin_anew();
        assert_eq!((gate.is_passed(), gate.stage()), (false, Stage::Open));
    }

    #[test]
    fn work_has_passed_once_every_duty_has_found_nothing_wrong() {
        let mut gate = Gate::new([Duty::Review, Duty::Audit]);
        let next = |gate: &Gate| (gate.stage(), gate.waits_for_mia());
        assert_eq!(next(&gate), (Stage::Open, false));
        gate.hand_in(session(BUILDER), "Done".into(), NOW);
        assert_eq!(next(&gate), (Stage::HandedIn, true));
        assert_eq!((gate.unasked().count(), gate.work()), (0, None));

        let work = HandedIn {
            commit: commit("a"),
            tree: "a".into(),
        };
        gate.identify(work.clone());
        assert_eq!((gate.stage(), gate.work()), (Stage::Judging, Some(&work)));
        assert!(gate.unasked().eq(&[Duty::Review, Duty::Audit]));

        ask(&mut gate, &REVIEW);
        assert!(gate.waits_for(session(REVIEWER)));
        say(&mut gate, REVIEWER, &[]).unwrap();
        assert!(!gate.waits_for(session(REVIEWER)));
        assert_eq!(next(&gate), (Stage::Judging, true));
        assert!(gate.unasked().eq(&[Duty::Audit]));

        ask(&mut gate, &BOTH[1..]);
        assert_eq!(next(&gate), (Stage::Judging, false));
        say(&mut gate, AUDITOR, &[]).unwrap();
        assert_eq!(next(&gate), (Stage::Passed, true));
    }

    #[test]
    fn work_is_sent_back_when_all_have_spoken_and_one_of_them_has_found_something() {
        let opinions: [[&[&str]; 2]; 3] =
            [[&["slow"], &[]], [&[], &["slow"]], [&["slow"], &["ugly"]]];
        for [review, audit] in opinions {
            let mut gate = asked(&BOTH, "a");
            say(&mut gate, REVIEWER, review).unwrap();
            assert_eq!(gate.stage(), Stage::Judging);
            say(&mut gate, AUDITOR, audit).unwrap();
            assert_eq!(gate.stage(), Stage::SentBack);

            let faults = gate.rounds()[0].faults();
            let faults: Vec<_> = faults.map(|(judge, it)| (&judge.duty, &*it.text)).collect();
            let review = review.iter().map(|text| (&Duty::Review, *text));
            let audit = audit.iter().map(|text| (&Duty::Audit, *text));
            assert_eq!(faults, review.chain(audit).collect::<Vec<_>>());
        }
    }

    #[test]
    fn nobody_judges_their_own_work_or_what_is_not_before_them() {
        let mut gate = Gate::new([Duty::Review, Duty::Audit]);
        assert_eq!(say(&mut gate, REVIEWER, &[]), Err(GateError::NotAsked));
        hand_in(&mut gate, BUILDER, "a");
        ask(&mut gate, &REVIEW);
        assert_eq!(say(&mut gate, BUILDER, &[]), Err(GateError::OwnWork));
        assert_eq!(say(&mut gate, AUDITOR, &[]), Err(GateError::NotAsked));
        let own = gate.ask(session(BUILDER), Duty::Audit);
        assert_eq!(own, Err(GateError::OwnWork));
        for duty in [Duty::Review, Duty::Challenge] {
            let not_asked = gate.ask(session(AUDITOR), duty);
            assert_eq!(not_asked, Err(GateError::NotAsked));
        }

        // Whoever has ever worked on it stays out, also when others go on with it.
        gate.begin_anew();
        hand_in(&mut gate, 4, "b");
        let own = gate.ask(session(BUILDER), Duty::Review);
        assert_eq!(own, Err(GateError::OwnWork));
    }

    #[test]
    fn a_judgement_holds_for_the_work_that_was_looked_at_and_for_no_other() {
        let mut gate = asked(&REVIEW, "a");
        hand_in(&mut gate, BUILDER, "b");
        assert_eq!(say(&mut gate, REVIEWER, &[]), Err(GateError::Changed));
        assert_eq!(gate.stage(), Stage::Judging);

        ask(&mut gate, &REVIEW);
        say(&mut gate, REVIEWER, &[]).unwrap();
        assert_eq!(say(&mut gate, REVIEWER, &["slow"]), Err(GateError::Judged));
        assert_eq!(gate.stage(), Stage::Passed);

        hand_in(&mut gate, BUILDER, "c");
        assert_eq!(gate.stage(), Stage::Judging);
        assert!(gate.unasked().eq(&[Duty::Review]));

        // The user has something else done in the middle.
        ask(&mut gate, &REVIEW);
        gate.begin_anew();
        assert!(!gate.waits_for(session(REVIEWER)));
        assert_eq!(say(&mut gate, REVIEWER, &[]), Err(GateError::Changed));
        assert_eq!(gate.stage(), Stage::Open);
    }

    #[test]
    fn what_was_said_holds_on_if_the_files_are_the_same_and_only_the_commit_is_another() {
        let again = |gate: &mut Gate| {
            gate.hand_in(session(BUILDER), "Merged".into(), NOW);
            gate.identify(HandedIn {
                commit: commit("a merge"),
                tree: "a".into(),
            });
        };
        let mut gate = asked(&BOTH, "a");
        say(&mut gate, REVIEWER, &[]).unwrap();
        again(&mut gate);
        say(&mut gate, AUDITOR, &[]).unwrap();
        again(&mut gate);
        assert_eq!(gate.stage(), Stage::Passed);
        assert_eq!(gate.rounds().len(), 1);
        assert_eq!(gate.rounds()[0].report, "Merged");
        // The merge could undo what others have done, and nobody has judged that.
        assert_eq!(gate.work().map(|work| &work.commit), Some(&commit("a")));
    }

    #[test]
    fn the_same_work_is_judged_again_if_something_was_wrong_or_in_the_way() {
        let spoil: [fn(&mut Gate); 3] = [
            |gate| say(gate, REVIEWER, &["slow"]).unwrap(),
            Gate::give_back,
            |gate| {
                say(gate, REVIEWER, &[]).unwrap();
                gate.give_back();
            },
        ];
        for spoil in spoil {
            let mut gate = asked(&REVIEW, "a");
            spoil(&mut gate);
            assert_eq!(gate.stage(), Stage::SentBack);
            hand_in(&mut gate, BUILDER, "a");
            assert_eq!(gate.stage(), Stage::Judging);
            assert_eq!(gate.rounds().len(), 2);
            ask(&mut gate, &REVIEW);
            say(&mut gate, REVIEWER, &[]).unwrap();
            assert_eq!(gate.stage(), Stage::Passed);
        }
    }

    #[test]
    fn others_are_asked_in_place_of_one_who_says_nothing_but_not_for_ever() {
        let mut gate = asked(&BOTH, "a");
        say(&mut gate, AUDITOR, &["slow"]).unwrap();
        // Whoever has spoken is not waited for.
        gate.excuse(session(AUDITOR));
        assert!(gate.excuse(session(REVIEWER)));
        assert!(gate.unasked().eq(&[Duty::Review]));
        let late = say(&mut gate, REVIEWER, &[]);
        assert_eq!(late, Err(GateError::NotAsked));

        ask(&mut gate, &[(4, Duty::Review)]);
        assert!(!gate.excuse(session(4)));
        assert_eq!(gate.stage(), Stage::Judging);
        assert_eq!(gate.unasked().count(), 0);

        gate.ask_again();
        ask(&mut gate, &[(5, Duty::Review)]);
        say(&mut gate, 5, &[]).unwrap();
        assert_eq!(gate.stage(), Stage::SentBack);
    }

    #[test]
    fn whoever_leads_decides_once_work_was_sent_back_three_times() {
        let mut gate = Gate::new([Duty::Review]);
        let send_back = |gate: &mut Gate, tree: &str| {
            hand_in(gate, BUILDER, tree);
            ask(gate, &REVIEW);
            say(gate, REVIEWER, &["slow"]).unwrap();
            gate.stage()
        };
        assert_eq!(send_back(&mut gate, "a"), Stage::SentBack);
        // Nobody has said anything about these.
        hand_in(&mut gate, BUILDER, "b");
        hand_in(&mut gate, BUILDER, "c");
        gate.give_back();
        assert_eq!(send_back(&mut gate, "d"), Stage::SentBack);
        assert_eq!(send_back(&mut gate, "e"), Stage::Undecided);
        assert_eq!(gate.accept(), Err(GateError::NotJudged));

        gate.begin_anew();
        assert_eq!(gate.stage(), Stage::Open);
        assert_eq!(gate.rounds().len(), 5);
        for tree in ["f", "g"] {
            assert_eq!(send_back(&mut gate, tree), Stage::SentBack);
        }
        assert_eq!(send_back(&mut gate, "h"), Stage::Undecided);
        hand_in(&mut gate, BUILDER, "i");
        ask(&mut gate, &REVIEW);
        say(&mut gate, REVIEWER, &[]).unwrap();
        assert_eq!(gate.stage(), Stage::Passed);
    }

    /// A mission with these judges, each with what came of its last job, and an item with each of
    /// these gates.
    fn mission(judges: &[(u128, Option<Verdict>)], gates: Vec<Gate>) -> (Mission, Workbench) {
        let space = Space::without_project(Uuid::from_u128(1).into());
        let terms = Terms {
            goal: Uuid::from_u128(99).into(),
            formation: Formation::Orchestrator,
            limits: MissionLimits::default(),
            duties: Vec::new(),
            team: None,
            brief: None,
            script: None,
            args: Default::default(),
            permission: None,
        };
        let worktree = Worktree {
            repository: "/work/.git".into(),
            path: "/data/mission".into(),
            folder: "/data/mission".into(),
            branch: "mia/mission".into(),
            start: commit("nothing"),
            target: None,
            left_out: 0,
        };
        let mut mission = Mission::new(
            Uuid::from_u128(1).into(),
            space,
            Uuid::from_u128(100).into(),
            terms,
            worktree,
            NOW,
        );
        let members = judges.iter().map(|(n, _)| Member {
            session: session(*n),
            duty: Duty::Review,
            portrait: Portrait::for_new_bot(None, &[]),
            takes_over: None,
            appointment: Default::default(),
        });
        mission.members = members.collect();
        let sessions = judges.iter().map(|(n, verdict)| {
            let agent = AgentChoice {
                agent: AgentId("pi".into()),
                selection: Default::default(),
            };
            let role = Role::Worker {
                space,
                item: None,
                parent: None,
            };
            Session {
                verdict: *verdict,
                ..Session::new(session(*n), role, agent, NOW)
            }
        });
        let items = (1..).zip(gates).map(|(n, gate)| {
            let id = Uuid::from_u128(n.into()).into();
            let mut item = Item::new(id, n, String::new(), String::new(), space, NOW);
            item.part = Part::new(mission.id, Vec::new(), [], gate).ok();
            item
        });
        let workbench = Workbench {
            sessions: sessions.collect(),
            items: items.collect(),
            ..Workbench::default()
        };
        (mission, workbench)
    }

    #[test]
    fn a_judge_keeps_the_items_it_knows_and_takes_on_only_so_many() {
        const DONE: Option<Verdict> = Some(Verdict::Succeeded);
        const GONE: Option<Verdict> = Some(Verdict::Missing(NoReport::ProgramEnded));
        let fresh = || {
            let mut gate = Gate::new([Duty::Review]);
            hand_in(&mut gate, BUILDER, "a");
            gate
        };
        // Once sent back by this judge, and handed in again.
        let known_to = |judge: u128| {
            let mut gate = asked(&[(judge, Duty::Review)], "a");
            say(&mut gate, judge, &["slow"]).unwrap();
            hand_in(&mut gate, BUILDER, "b");
            gate
        };
        let before = |judge: u128| asked(&[(judge, Duty::Review)], "a");
        let row = TeamRow {
            duty: Duty::Review,
            entries: Vec::new(),
            elsewhere: true,
        };
        let next = |judges: &[_], others: Vec<Gate>, gate: Gate| {
            let gates = [others, vec![gate]].concat();
            let (mission, workbench) = mission(judges, gates);
            let item = workbench.items.last().unwrap();
            workbench.next_judge(&mission, item, &row)
        };
        let member = |n| NextJudge::Member(session(n));

        assert_eq!(next(&[], vec![], fresh()), NextJudge::Fresh);
        assert_eq!(next(&[(2, GONE)], vec![], fresh()), NextJudge::Fresh);
        assert_eq!(next(&[(2, DONE)], vec![], fresh()), member(2));
        // It does something that whoever leads has asked of it.
        assert_eq!(next(&[(2, None)], vec![], fresh()), NextJudge::Later);
        let both = [(2, DONE), (3, DONE)];
        assert_eq!(next(&both, vec![], known_to(3)), member(3));
        assert_eq!(next(&both, vec![before(3)], known_to(3)), NextJudge::Later);
        assert_eq!(next(&both, vec![before(2)], fresh()), member(3));
        assert_eq!(next(&both, vec![known_to(2)], fresh()), member(3));
        assert_eq!(
            next(&both, vec![before(2), before(3)], fresh()),
            NextJudge::Later
        );
        let three = || vec![known_to(2), known_to(2), known_to(2)];
        assert_eq!(next(&both[..1], three(), fresh()), NextJudge::Fresh);
        assert_eq!(
            next(&both[..1], three()[1..].to_vec(), known_to(2)),
            member(2)
        );
        assert_eq!(
            next(&[(2, GONE), (3, DONE)], vec![], known_to(2)),
            member(3)
        );
    }

    #[test]
    fn a_judge_that_shares_the_authors_agent_stands_aside_when_the_row_has_another() {
        let choice = |name: &str| AgentChoice {
            agent: AgentId(name.into()),
            selection: Default::default(),
        };
        let row = TeamRow {
            duty: Duty::Review,
            entries: [
                Who::Agent(choice("pi")).into(),
                Who::Agent(choice("claude")).into(),
            ]
            .into(),
            elsewhere: true,
        };
        let mut gate = Gate::new([Duty::Review]);
        hand_in(&mut gate, BUILDER, "a");
        let (mut mission, mut workbench) = mission(&[(2, Some(Verdict::Succeeded))], vec![gate]);
        let space = mission.space;
        // Builder (session 1) also ran on `pi`, just like existing Review member 2.
        workbench.sessions.push(Session::new(
            session(BUILDER),
            Role::Worker {
                space,
                item: None,
                parent: None,
            },
            choice("pi"),
            NOW,
        ));
        let item = workbench.items.last().unwrap();
        assert_eq!(workbench.next_judge(&mission, item, &row), NextJudge::Fresh);

        // If `Staff::choose` already had to fall back to `pi` with `shares = Some(InCommon::Agent)`,
        // reuse member 2 instead of asking for fresh judges forever.
        mission.members[0].appointment.shares = Some(crate::InCommon::Agent);
        let item = workbench.items.last().unwrap();
        assert_eq!(
            workbench.next_judge(&mission, item, &row),
            NextJudge::Member(session(2))
        );

        // Once Review member 3 on `claude` exists, pick member 3 over member 2.
        mission.members[0].appointment.shares = None;
        mission.members.push(Member {
            session: session(3),
            duty: Duty::Review,
            portrait: Portrait::for_new_bot(None, &[]),
            takes_over: None,
            appointment: Default::default(),
        });
        workbench.sessions.push(Session {
            verdict: Some(Verdict::Succeeded),
            ..Session::new(
                session(3),
                Role::Worker {
                    space,
                    item: None,
                    parent: None,
                },
                choice("claude"),
                NOW,
            )
        });
        let item = workbench.items.last().unwrap();
        assert_eq!(
            workbench.next_judge(&mission, item, &row),
            NextJudge::Member(session(3))
        );
    }
}
