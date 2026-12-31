//! What a mission has done and how it was judged, as the user sees it when landing the branch.

use std::path::Path;

use crate::{
    Duty, Finding, InCommon, Item, ItemState, Manner, Mission, Requirement, Round, Scope,
    SessionId, Workbench,
};

/// Everything the user needs to see on the landing card and in the changes view of a mission.
#[derive(Clone, Debug, PartialEq)]
pub struct MissionReport<'a> {
    pub goal: Option<&'a Item>,
    /// Each requirement of the approved brief, with what the last auditor found, if the mission
    /// had a brief.
    pub requirements: Vec<RequirementOutcome<'a>>,
    /// Each item of the mission, in order.
    pub parts: Vec<PartOutcome<'a>>,
}

/// How one requirement of a brief stands at the end of the mission.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequirementOutcome<'a> {
    pub requirement: &'a Requirement,
    pub finding: Option<&'a Finding>,
    pub auditor: Option<JudgedBy<'a>>,
}

/// What happened to one item of a mission.
#[derive(Clone, Debug, PartialEq)]
pub struct PartOutcome<'a> {
    pub item: &'a Item,
    /// Whoever built it, or handed in the milestone.
    pub built_by: Option<SessionId>,
    /// What the judges of its last round said.
    pub judged_by: Vec<JudgedBy<'a>>,
    pub standing: PartStanding,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartStanding {
    /// Done and on the branch of the mission.
    Joined,
    /// Canceled before the mission ended.
    PutOff,
    /// Still open when the mission ended.
    StayedOpen,
}

/// One judgement that passed or last looked at an item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JudgedBy<'a> {
    pub session: SessionId,
    pub duty: &'a Duty,
    pub checked: &'a str,
    /// Set when the judge ran on the same agent, or the same agent and model, as whoever did the
    /// work.
    pub shares: Option<InCommon>,
}

impl Workbench {
    /// Summarizes what a mission has built, who judged it and how, what stayed open, and how each
    /// requirement of its brief stands.
    pub fn mission_report<'a>(&'a self, mission: &'a Mission) -> MissionReport<'a> {
        let goal = self.item(mission.terms.goal);
        let requirements = match &mission.terms.brief {
            Some(brief) => {
                let round = goal
                    .and_then(|goal| goal.part.as_ref())
                    .and_then(|part| last_judged_round(part.gate.rounds()));
                let with_findings = |round: &'a Round| {
                    round
                        .judges()
                        .iter()
                        .rfind(|judge| {
                            judge
                                .said
                                .as_ref()
                                .is_some_and(|said| !said.requirements.is_empty())
                        })
                        .map(|judge| (round.by, judge))
                };
                let auditor_judge = round
                    .and_then(with_findings)
                    .or_else(|| {
                        self.milestones_of(mission)
                            .filter_map(|item| last_judged_round(item.part.as_ref()?.gate.rounds()))
                            .filter_map(with_findings)
                            .last()
                    })
                    .or_else(|| {
                        let round = round?;
                        let judge = round.judges().iter().rfind(|judge| judge.said.is_some())?;
                        Some((round.by, judge))
                    });
                let findings = auditor_judge
                    .and_then(|(_, judge)| judge.said.as_ref())
                    .map_or(&[][..], |said| &said.requirements);
                brief
                    .requirements
                    .iter()
                    .enumerate()
                    .map(|(nth, requirement)| {
                        let auditor = auditor_judge.and_then(|(by, judge)| {
                            let said = judge.said.as_ref()?;
                            Some(JudgedBy {
                                session: judge.session,
                                duty: &judge.duty,
                                checked: &said.checked,
                                shares: self.shared_between(mission, judge.session, Some(by)),
                            })
                        });
                        RequirementOutcome {
                            requirement,
                            finding: findings.get(nth),
                            auditor,
                        }
                    })
                    .collect()
            }
            None => Vec::new(),
        };
        let parts = self
            .parts_of(mission.id)
            .map(|item| {
                let part = item.part.as_ref();
                let left_open = part.is_some_and(|part| part.left_open);
                let standing = match item.state() {
                    ItemState::Done => PartStanding::Joined,
                    ItemState::Canceled if !left_open => PartStanding::PutOff,
                    _ => PartStanding::StayedOpen,
                };
                let round = part.and_then(|part| last_judged_round(part.gate.rounds()));
                let built_by = self.builder_of(mission, item, round);
                let judged_by = round
                    .into_iter()
                    .flat_map(Round::judges)
                    .filter_map(|judge| {
                        let said = judge.said.as_ref()?;
                        Some(JudgedBy {
                            session: judge.session,
                            duty: &judge.duty,
                            checked: &said.checked,
                            shares: self.shared_between(mission, judge.session, built_by),
                        })
                    })
                    .collect();
                PartOutcome {
                    item,
                    built_by,
                    judged_by,
                    standing,
                }
            })
            .collect();
        MissionReport {
            goal,
            requirements,
            parts,
        }
    }

    /// The work item of a mission that last changed or owned `file`, together with the member that
    /// built it if that session still exists.
    pub fn part_for_file<'a>(
        &'a self,
        mission: &Mission,
        file: &Path,
    ) -> Option<(&'a Item, Option<SessionId>)> {
        let work_items = || {
            self.parts_of(mission.id)
                .filter(|item| item.scope() != Some(Scope::Milestone))
                .collect::<Vec<_>>()
        };
        let items = work_items();
        let by_changed = items.iter().rev().copied().find(|item| {
            item.part
                .as_ref()
                .is_some_and(|part| part.changed.iter().any(|changed| changed == file))
        });
        let by_owns = || {
            items.iter().rev().copied().find(|item| {
                item.part
                    .as_ref()
                    .is_some_and(|part| part.owns().iter().any(|owned| file.starts_with(owned)))
            })
        };
        let item = by_changed.or_else(by_owns)?;
        let round = item
            .part
            .as_ref()
            .and_then(|part| part.gate.rounds().last());
        let builder = self.builder_of(mission, item, round).filter(|id| {
            self.session(*id)
                .is_some_and(|session| session.item() == Some(item.id))
        });
        Some((item, builder))
    }

    fn builder_of(
        &self,
        mission: &Mission,
        item: &Item,
        round: Option<&Round>,
    ) -> Option<SessionId> {
        let recorded = item.part.as_ref().and_then(|part| part.built_by);
        recorded
            .or_else(|| round.map(|round| round.by))
            .or_else(|| {
                self.workers(item.id)
                    .rfind(|worker| {
                        mission
                            .member(worker.id)
                            .is_some_and(|member| mission.manner(member) != Manner::Judges)
                    })
                    .map(|worker| worker.id)
            })
    }

    fn shared_between(
        &self,
        mission: &Mission,
        judge: SessionId,
        worker: Option<SessionId>,
    ) -> Option<InCommon> {
        let appointed = mission
            .member(judge)
            .and_then(|member| member.appointment.shares);
        let (Some(judge_session), Some(worker_session)) = (
            self.session(judge),
            worker.and_then(|worker| self.session(worker)),
        ) else {
            return appointed;
        };
        if judge_session.agent.agent != worker_session.agent.agent {
            return None;
        }
        if judge_session.agent.selection.model == worker_session.agent.selection.model {
            Some(InCommon::AgentAndModel)
        } else {
            Some(InCommon::Agent)
        }
    }
}

fn last_judged_round(rounds: &[Round]) -> Option<&Round> {
    rounds
        .iter()
        .rev()
        .find(|round| round.judges().iter().any(|judge| judge.said.is_some()))
        .or_else(|| rounds.last())
}

#[cfg(test)]
mod tests {
    use jiff::Timestamp;
    use uuid::Uuid;

    use super::*;
    use crate::{
        AgentChoice, AgentId, Appointment, Brief, CommitId, Formation, Gate, HandedIn, Judgement,
        Member, MissionLimits, Part, Portrait, Role, Scope, Selection, Session, Space, Terms,
        Worktree,
    };

    const NOW: Timestamp = Timestamp::UNIX_EPOCH;

    fn id<T: From<Uuid>>(n: u128) -> T {
        Uuid::from_u128(n).into()
    }

    fn agent(name: &str, model: Option<&str>) -> AgentChoice {
        AgentChoice {
            agent: AgentId(name.into()),
            selection: Selection {
                model: model.map(Into::into),
                options: Default::default(),
            },
        }
    }

    fn session(n: u128, title: &str, item: Option<u128>, choice: AgentChoice) -> Session {
        let role = Role::Worker {
            space: Space::without_project(id(1)),
            item: item.map(id),
            parent: None,
        };
        let mut session = Session::new(id(n), role, choice, NOW);
        session.title = title.into();
        session
    }

    fn member(n: u128, duty: Duty, shares: Option<InCommon>) -> Member {
        Member {
            session: id(n),
            duty,
            portrait: Portrait::for_new_bot(None, &[]),
            takes_over: None,
            appointment: Appointment {
                shares,
                ..Appointment::default()
            },
        }
    }

    fn worktree() -> Worktree {
        Worktree {
            repository: "/work/decoder/.git".into(),
            path: "/data/worktrees/decoder/m".into(),
            folder: "/data/worktrees/decoder/m".into(),
            branch: "mia/decoder".into(),
            start: CommitId("01".into()),
            target: Some("main".into()),
            left_out: 0,
        }
    }

    #[test]
    fn a_report_names_who_built_each_part_who_judged_it_and_what_stayed_open() {
        let space = Space::without_project(id(1));
        let mut goal = Item::new(id(1), 1, "Decoder".into(), "Fast.".into(), space, NOW);
        let mut goal_gate = Gate::new([Duty::Audit]);
        goal_gate.hand_in(id(10), "All milestones done.".into(), NOW);
        goal_gate.identify(HandedIn {
            commit: CommitId("c2".into()),
            tree: "t2".into(),
        });
        goal_gate.ask(id(40), Duty::Audit).unwrap();
        goal_gate
            .judge(
                id(40),
                Judgement {
                    checked: "Ran full benchmark.".into(),
                    faults: Vec::new(),
                    requirements: vec![
                        Finding {
                            is_met: true,
                            how: "`bench` took 4 ms.".into(),
                        },
                        Finding {
                            is_met: true,
                            how: "`size` is 12 KB.".into(),
                        },
                    ],
                    at: NOW,
                },
            )
            .unwrap();
        goal.part = Some(Part::whole(id(100), Scope::Goal, Vec::new(), goal_gate));

        // #2: built on claude/sonnet, reviewed on codex (distinct agent).
        let mut two = Item::new(id(2), 2, "Tail".into(), "Splits.".into(), space, NOW);
        let mut gate_two = Gate::new([Duty::Review]);
        gate_two.hand_in(id(20), "Done.".into(), NOW);
        gate_two.identify(HandedIn {
            commit: CommitId("c1".into()),
            tree: "t1".into(),
        });
        gate_two.ask(id(30), Duty::Review).unwrap();
        gate_two
            .judge(
                id(30),
                Judgement {
                    checked: "Ran `cargo test tail`.".into(),
                    faults: Vec::new(),
                    requirements: Vec::new(),
                    at: NOW,
                },
            )
            .unwrap();
        gate_two.begin_anew();
        let mut part_two =
            Part::new(id(100), Vec::new(), ["src/tail.rs".into()], gate_two).unwrap();
        part_two.note_joined(id(20), vec!["src/tail.rs".into()]);
        two.part = Some(part_two);
        two.finish(0, NOW).unwrap();

        // #3: built on codex/o3, reviewed by the SAME reused reviewer id(30) on codex/o4-mini!
        let mut three = Item::new(id(3), 3, "Stream".into(), "Streams.".into(), space, NOW);
        let mut gate_three = Gate::new([Duty::Review]);
        gate_three.hand_in(id(21), "Streams.".into(), NOW);
        gate_three.identify(HandedIn {
            commit: CommitId("c2".into()),
            tree: "t2".into(),
        });
        gate_three.ask(id(30), Duty::Review).unwrap();
        gate_three
            .judge(
                id(30),
                Judgement {
                    checked: "Ran `cargo test stream`.".into(),
                    faults: Vec::new(),
                    requirements: Vec::new(),
                    at: NOW,
                },
            )
            .unwrap();
        gate_three.begin_anew();
        let mut part_three = Part::new(id(100), Vec::new(), Vec::new(), gate_three).unwrap();
        part_three.note_joined(id(21), vec!["src/lib.rs".into()]);
        three.part = Some(part_three);
        three.finish(0, NOW).unwrap();

        // #4: put off (canceled during the mission).
        let mut four = Item::new(id(4), 4, "Fuzz".into(), "Fuzzes.".into(), space, NOW);
        four.part = Some(Part::new(id(100), Vec::new(), Vec::new(), Gate::default()).unwrap());
        four.cancel(0, NOW).unwrap();

        // #5: stayed open when the mission ended.
        let mut five = Item::new(id(5), 5, "Docs".into(), "Documented.".into(), space, NOW);
        let mut part_five = Part::new(id(100), Vec::new(), Vec::new(), Gate::default()).unwrap();
        part_five.left_open = true;
        five.part = Some(part_five);
        five.cancel(0, NOW).unwrap();

        let terms = Terms {
            goal: id(1),
            formation: Formation::Teamwork,
            limits: MissionLimits::default(),
            duties: Vec::new(),
            team: None,
            brief: Some(Brief {
                requirements: vec![
                    Requirement {
                        text: "Under 5 ms.".into(),
                        check: "`bench`".into(),
                    },
                    Requirement {
                        text: "Under 16 KB.".into(),
                        check: "`size`".into(),
                    },
                ],
                off_limits: vec!["Public API".into()],
            }),
            script: None,
            args: Default::default(),
            permission: None,
        };
        let mut mission = Mission::new(id(100), space, id(1), terms, worktree(), NOW);
        mission.members = vec![
            member(10, Duty::Lead, None),
            member(20, Duty::Build, None),
            member(21, Duty::Build, None),
            member(30, Duty::Review, None),
            member(40, Duty::Audit, Some(InCommon::AgentAndModel)),
        ];
        let workbench = Workbench {
            items: vec![goal, two, three, four, five],
            sessions: vec![
                session(10, "lead", None, agent("claude", Some("opus"))),
                session(20, "Tail", Some(2), agent("claude", Some("sonnet"))),
                session(21, "Stream", Some(3), agent("codex", Some("o3"))),
                session(30, "review", None, agent("codex", Some("o4-mini"))),
                session(40, "audit", None, agent("claude", Some("opus"))),
            ],
            missions: vec![mission],
            ..Workbench::default()
        };

        let report = workbench.mission_report(&workbench.missions[0]);
        assert_eq!(report.goal.unwrap().title, "Decoder");
        assert_eq!(report.requirements.len(), 2);
        assert_eq!(
            report.requirements[0].finding.unwrap().how,
            "`bench` took 4 ms."
        );
        assert_eq!(
            report.requirements[0].auditor.as_ref().unwrap().shares,
            Some(InCommon::AgentAndModel)
        );

        assert_eq!(report.parts.len(), 4);
        assert_eq!(report.parts[0].built_by, Some(id(20)));
        assert_eq!(report.parts[0].standing, PartStanding::Joined);
        assert_eq!(
            report.parts[0].judged_by,
            vec![JudgedBy {
                session: id(30),
                duty: &Duty::Review,
                checked: "Ran `cargo test tail`.",
                shares: None,
            }]
        );
        assert_eq!(report.parts[1].built_by, Some(id(21)));
        assert_eq!(
            report.parts[1].judged_by[0].shares,
            Some(InCommon::Agent),
            "reused reviewer shares agent codex with second builder"
        );
        assert_eq!(report.parts[2].standing, PartStanding::PutOff);
        assert_eq!(report.parts[3].standing, PartStanding::StayedOpen);
    }

    #[test]
    fn a_file_leads_back_to_whoever_changed_it_last_unless_that_member_is_gone() {
        let space = Space::without_project(id(1));
        let mut first = Item::new(id(2), 2, "First".into(), "x".into(), space, NOW);
        let mut p1 = Part::new(id(100), Vec::new(), ["src/a.rs".into()], Gate::default()).unwrap();
        p1.note_joined(id(20), vec!["src/a.rs".into(), "src/shared.rs".into()]);
        first.part = Some(p1);

        let mut second = Item::new(id(3), 3, "Second".into(), "x".into(), space, NOW);
        let mut p2 = Part::new(id(100), Vec::new(), ["docs".into()], Gate::default()).unwrap();
        p2.note_joined(id(21), vec!["src/shared.rs".into(), "docs/guide.md".into()]);
        second.part = Some(p2);

        let terms = Terms {
            goal: id(1),
            formation: Formation::Swarm,
            limits: MissionLimits::default(),
            duties: Vec::new(),
            team: None,
            brief: None,
            script: None,
            args: Default::default(),
            permission: None,
        };
        let mut mission = Mission::new(id(100), space, id(1), terms, worktree(), NOW);
        mission.members = vec![member(20, Duty::Build, None), member(21, Duty::Build, None)];

        // Only session 20 is still there; session 21 was deleted.
        let workbench = Workbench {
            items: vec![first, second],
            sessions: vec![session(20, "First", Some(2), agent("claude", None))],
            missions: vec![mission],
            ..Workbench::default()
        };
        let mission = &workbench.missions[0];

        let (item, who) = workbench
            .part_for_file(mission, Path::new("src/a.rs"))
            .unwrap();
        assert_eq!((item.number, who), (2, Some(id(20))));

        let (item, who) = workbench
            .part_for_file(mission, Path::new("src/shared.rs"))
            .unwrap();
        assert_eq!(
            (item.number, who),
            (3, None),
            "most recent part wins, and deleted builder yields None so the lead gets it"
        );

        let (item, who) = workbench
            .part_for_file(mission, Path::new("docs/extra.md"))
            .unwrap();
        assert_eq!((item.number, who), (3, None), "falls back to owned folder");
    }
}
