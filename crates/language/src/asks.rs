//! What the user is asked, wherever that is shown: the question, what helps to decide, and the
//! answers with what each of them leads to.

use jiff::{Timestamp, tz::TimeZone};
use mia_domain::{
    Answer, Automation, AutomationCommand, Chain, ChainCommand, Command, Decision, Deed, Dialog,
    Effect, Formation, Halt, Inquiry, Item, ItemState, Limit, Matter, Message, MessageCommand,
    Mission, MissionCommand, MissionId, MissionState, Need, NeedsApproval, Outcome, PageRequest,
    Panel, Party, Portrait, Profile, Proposal, ProposalCommand, Response, Session, SessionCommand,
    SessionId, SessionState, Setback, Space, Standstill, Subject, Verdict, Wanted, Wish, Words,
    Workbench,
};

use crate::{Called, Language, joined};

/// Something that waits for an answer from the user.
#[derive(Clone, Debug, PartialEq)]
pub struct Asks {
    pub question: String,
    /// What helps to decide, in words.
    pub detail: Option<String>,
    /// What the user is asked to allow, as it will run.
    pub command: Option<String>,
    /// The mission whose report helps to decide.
    pub report: Option<MissionId>,
    pub answers: Answers,
    /// What can be decided on the same occasion.
    pub also: Vec<Also>,
    /// It takes no answer for now, because what one would lead to goes on already.
    pub is_under_way: bool,
    /// When it began, unless mia has found it like that when it started.
    pub since: Option<Timestamp>,
    /// Whose it is. `None` if it belongs to no single bot.
    pub space: Option<Space>,
    /// Who asks, where others ask as well.
    pub asker: Option<Asker>,
    /// What it is about, where it is clear who asks.
    pub about: String,
    /// Where the user sees more of it.
    pub look: Look,
}

/// Who asks the user.
#[derive(Clone, Debug, PartialEq)]
pub struct Asker {
    /// `None` if it is no bot.
    pub portrait: Option<Portrait>,
    pub name: Called,
    /// About what, and for which project.
    pub about: Option<String>,
}

/// The answers that something takes.
#[derive(Clone, Debug, PartialEq)]
pub enum Answers {
    /// One of these, and no other.
    Ways(Vec<Way>),
    /// To each of these questions what the user picks or writes.
    Words(Vec<Decision>),
}

/// Changes that wait for the user as well.
#[derive(Clone, Debug, PartialEq)]
pub struct Also {
    /// Whose they are, and how large.
    pub about: String,
    pub ways: Vec<Way>,
}

/// An answer, and what it leads to. Mia itself would give the one that is recommended.
#[derive(Clone, Debug, PartialEq)]
pub struct Way {
    pub answer: Answer,
    pub does: Does,
}

/// What an answer leads to.
#[derive(Clone, Debug, PartialEq)]
pub enum Does {
    /// Mia does all of this.
    Send(Vec<Command>),
    /// The user goes there, to see more or to act there.
    Look(Look),
}

impl<C: Into<Command>> From<C> for Does {
    fn from(command: C) -> Self {
        Self::Send(vec![command.into()])
    }
}

/// Where the user can go from a question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    At(Matter),
    /// To a mission, with this beside it.
    Mission(MissionId, Panel),
    /// To what a worker has changed.
    Changes(SessionId),
    /// To what a worker has changed, to open a pull request with it.
    PullRequest(SessionId),
    /// To the session in which a mission was proposed, where it is read from its beginning.
    Proposal {
        proposal: MissionId,
        session: SessionId,
    },
}

impl Asks {
    /// The answers there are. None if the user can write one.
    pub fn ways(&self) -> &[Way] {
        match &self.answers {
            Answers::Ways(ways) => ways,
            Answers::Words(_) => &[],
        }
    }

    /// What the user is needed for. `None` if that is over by now.
    ///
    /// The `agents` are those that mia knows, for their names.
    pub fn of(
        need: &Need,
        workbench: &Workbench,
        agents: &[Profile],
        now: Timestamp,
        zone: &TimeZone,
        l: Language,
    ) -> Option<Self> {
        match need {
            Need::Decision { item, .. } => Self::item(item, workbench, l),
            Need::Changes { worker, .. } => Self::changes(worker, workbench, l),
            Need::Session(session) => {
                let agent = agents.iter().find(|it| it.id == session.agent.agent);
                let who = l.who(session, workbench, agent);
                Self::session(session, None, &who, workbench, l)
            }
            Need::Automation {
                automation,
                setback,
            } => Some(Self::automation(
                automation, setback, workbench, now, zone, l,
            )),
            Need::Chain { chain, limit } => Some(Self::chain(chain, *limit, workbench, l)),
            Need::Mission { mission, .. } => Self::mission(mission, workbench, l),
            Need::Proposal(proposal) => {
                let wanted = Wanted::as_proposed(proposal, workbench);
                Some(Self::proposal(proposal, wanted, workbench, l))
            }
            Need::Unconfirmed { to, messages } => {
                Some(Self::unconfirmed(*to, messages, workbench, l))
            }
            Need::CutOff(workers) => Some(Self::cut_off(workers, workbench, l)),
            Need::Page { session, request } => Some(Self::page(session, request, workbench, l)),
        }
    }

    /// The question that an item has for the user, unless it has none. What can be done with the
    /// changes of its workers comes with it, where mia recommends nothing if the bot already does.
    pub fn item(item: &Item, workbench: &Workbench, l: Language) -> Option<Self> {
        let ItemState::NeedsYou(decision) = item.state() else {
            return None;
        };
        let is_advised = decision.answers.iter().any(|it| it.recommended);
        let mut asks = Self {
            answers: Answers::Words(vec![decision.clone()]),
            since: Some(item.since()),
            ..Self::new(&decision.question, [], Look::At(Matter::Item(item.id)))
        };
        let workers = workbench.workers(item.id);
        for worker in workers.filter(|worker| worker.is_undecided()) {
            let Some(landing) = &worker.landing else {
                continue;
            };
            let mission = workbench.landed_mission(worker.id);
            asks.report = mission.map(|mission| mission.id).or(asks.report);
            asks.also.push(Also {
                about: joined([worker.title.clone(), l.extent(&landing.extent)]),
                ways: ways_with_changes(worker, is_advised, workbench, l),
            });
        }
        Some(asks.by(Some(item.owner), item.title.clone(), workbench, l))
    }

    /// What becomes of the changes of a worker. `None` if it has left none.
    pub fn changes(worker: &Session, workbench: &Workbench, l: Language) -> Option<Self> {
        let landing = worker.landing.as_ref()?;
        let mission = workbench.landed_mission(worker.id);
        let (question, look) = match mission {
            Some(mission) => (
                l.what_becomes_of_mission(mission, workbench),
                Matter::Mission(mission.id),
            ),
            None => (l.what_becomes(worker), Matter::Session(worker.id)),
        };
        let ways = ways_with_changes(worker, false, workbench, l);
        let asks = Self {
            detail: Some(l.extent(&landing.extent)),
            report: mission.map(|mission| mission.id),
            since: Some(landing.since),
            ..Self::new(question, ways, Look::At(look))
        };
        let title = l.session(worker, workbench);
        Some(asks.by(worker.space(), title, workbench, l))
    }

    /// What a session needs the user for. That is the `inquiry` of its agent if it is known, and
    /// `who` is the one that asks.
    pub fn session(
        session: &Session,
        inquiry: Option<&Inquiry>,
        who: &str,
        workbench: &Workbench,
        l: Language,
    ) -> Option<Self> {
        let look = Look::At(Matter::Session(session.id));
        let plain = |question: String, answer, detail| Self {
            detail,
            ..Self::new(question, ways([(answer, Does::Look(look))]), look)
        };
        let asks = match (inquiry, &session.state) {
            (Some(inquiry), _) => Self::inquiry(inquiry, session.id, who, l),
            (None, SessionState::Asking(Dialog::Approval)) => {
                plain(l.may_use_a_tool(who), l.have_a_look(), None)
            }
            (None, SessionState::Asking(Dialog::Question)) => {
                plain(l.has_a_question(who), l.answer_it(), None)
            }
            (None, SessionState::Idle(Some(Outcome::Failed { reason, .. }))) => plain(
                l.turn_has_failed().into(),
                l.have_a_look(),
                Some(reason.clone()),
            ),
            (None, SessionState::Unresponsive) => plain(
                l.agent_does_not_respond().into(),
                l.have_a_look(),
                Some(l.it_may_be_asking().into()),
            ),
            (None, SessionState::CannotStart(obstacle)) => plain(
                l.cannot_start().into(),
                l.have_a_look(),
                Some(l.obstacle(obstacle)),
            ),
            _ => return None,
        };
        let asks = Self {
            since: Some(session.since),
            ..asks
        };
        let title = l.session(session, workbench);
        Some(asks.by(session.space(), title, workbench, l))
    }

    /// What an agent asks in the middle of its turn, where it is clear who that is and about what.
    /// `who` stands for it in the question.
    pub fn inquiry(inquiry: &Inquiry, session: SessionId, who: &str, l: Language) -> Self {
        let question = l.question(inquiry, who);
        let look = Look::At(Matter::Session(session));
        match &inquiry.subject {
            Subject::Tool {
                call,
                reason,
                approvals,
            } => {
                let ways = approvals.iter().map(|approval| Way {
                    answer: Answer {
                        text: match approval.effect {
                            Effect::AllowOnce => l.allow_once(),
                            Effect::AllowForSession => l.allow_in_this_session(),
                            Effect::Deny => l.do_not_allow(),
                        }
                        .into(),
                        // The command stands above the answers already.
                        detail: approval.scope.clone().filter(|it| *it != call.title),
                        recommended: approval.effect == Effect::AllowOnce,
                    },
                    does: Does::from(SessionCommand::Answer {
                        session,
                        inquiry: inquiry.id.clone(),
                        response: Response::Approval(approval.id.clone()),
                    }),
                });
                Self {
                    detail: reason.clone(),
                    command: (!call.names_only_what_changes()).then(|| call.title.clone()),
                    ..Self::new(question, ways, look)
                }
            }
            Subject::Decisions(decisions) => Self {
                answers: Answers::Words(decisions.clone()),
                ..Self::new(question, [], look)
            },
            Subject::Elsewhere { words, .. } => Self {
                detail: words.clone(),
                ..Self::new(question, ways([(l.go_there(), Does::Look(look))]), look)
            },
        }
    }

    /// What to do about a mission that does not get on, or that the user has stopped. `None` if it
    /// goes on or is over.
    pub fn mission(mission: &Mission, workbench: &Workbench, l: Language) -> Option<Self> {
        let why = match (mission.standstill(), mission.state()) {
            (Some(why), _) => Some(why),
            (None, MissionState::Stopped(Halt::User)) => None,
            _ => return None,
        };
        let id = mission.id;
        let its_work = match mission.terms.formation {
            Formation::Teamwork => Panel::Brief,
            Formation::Workflow => Panel::Script,
            _ => Panel::Items,
        };
        let mend = match why {
            Some(Standstill::Limit(_)) => Some((l.change_limits(), its_work)),
            Some(
                Standstill::NoJudge
                | Standstill::NoLead
                | Standstill::Silence
                | Standstill::NotPassed,
            ) => Some((l.change_team(), its_work)),
            Some(Standstill::Script(_)) => Some((l.read_the_script(), Panel::Script)),
            _ => None,
        };
        let go_on = match why {
            Some(Standstill::Hurdle { .. }) => l.try_again(),
            _ => l.let_the_mission_go_on(),
        };
        let go_on = (go_on, MissionCommand::Continue(id).into());
        let mend = mend.map(|(words, panel)| (words, Does::Look(Look::Mission(id, panel))));
        let end = (l.end_the_mission(), MissionCommand::Cancel(id).into());
        let since = match why {
            Some(why) => Need::Mission { mission, why }.since(),
            None => mission.since(),
        };
        let asks = Self {
            detail: why.map(|why| l.standstill(why)),
            since: Some(since),
            ..Self::new(
                l.mission_needs_you(mission, workbench),
                ways([go_on].into_iter().chain(mend).chain([end])),
                Look::At(Matter::Mission(id)),
            )
        };
        let title = l.mission(mission, workbench);
        Some(asks.by(Some(mission.space), title, workbench, l))
    }

    /// Whether a mission that a bot has proposed may begin, as it is `wanted` by now. What the
    /// user has to approve for that, they have to see, and that is where it was proposed.
    pub fn proposal(
        proposal: &Proposal,
        wanted: Wanted,
        workbench: &Workbench,
        l: Language,
    ) -> Self {
        let id = proposal.id;
        let formation = wanted.terms.formation;
        let look = Look::Proposal {
            proposal: id,
            session: proposal.session,
        };
        let detail = match workbench.hurdle_of(proposal) {
            Some(hurdle) => l.before_it_can_begin(&l.hurdle(&hurdle)),
            None => {
                let done_means = Some(wanted.done_means.clone()).filter(|it| !it.is_empty());
                let formation = l.formation(formation).to_owned();
                l.row(
                    &[formation]
                        .into_iter()
                        .chain(done_means)
                        .collect::<Vec<_>>(),
                )
            }
        };
        let first = match formation.arrangement().needs_approval {
            None => (l.begin_the_mission(), wanted.begin(id).into()),
            Some(NeedsApproval::Brief) => (l.read_the_brief(), Does::Look(look)),
            Some(NeedsApproval::Script) => (l.read_the_script(), Does::Look(look)),
        };
        let dismiss = ProposalCommand::Dismiss {
            proposal: id,
            words: Words::default(),
        };
        let asks = Self {
            detail: Some(detail),
            since: Some(proposal.since),
            ..Self::new(
                l.proposal(proposal, workbench),
                ways([first, (l.dismiss_the_proposal(), dismiss.into())]),
                look,
            )
        };
        let from = l.party(Party::Bot(proposal.space), workbench);
        asks.by(Some(proposal.space), from, workbench, l)
    }

    /// Whether to go on with an automation that fails.
    fn automation(
        automation: &Automation,
        setback: &Setback,
        workbench: &Workbench,
        now: Timestamp,
        zone: &TimeZone,
        l: Language,
    ) -> Self {
        let id = automation.id;
        let is_running = automation.is_running();
        let detail = match is_running {
            true => l.tries_again_now().into(),
            false => l.tried(setback, now, zone),
        };
        let pause = AutomationCommand::Pause {
            automation: id,
            paused: true,
        };
        let asks = Self {
            detail: Some(detail),
            is_under_way: is_running,
            since: Some(setback.since),
            ..Self::new(
                l.failure(&setback.failure),
                ways([
                    (l.run_it_now(), AutomationCommand::RunNow(id).into()),
                    (l.pause(), pause.into()),
                ]),
                Look::At(Matter::Automation(id)),
            )
        };
        let name = automation.plan.name.clone();
        asks.by(Some(automation.space), name, workbench, l)
    }

    /// Whether a chain that has reached a limit may go on. It is about all the bots in it, and the
    /// first of them stands for them.
    fn chain(chain: &Chain, limit: Limit, workbench: &Workbench, l: Language) -> Self {
        let id = chain.id;
        let detail = match limit {
            Limit::Hops => l.one_leads_to_the_next(),
            Limit::Pair => l.many_within_minutes(),
            Limit::Turns => l.many_turns_without_you(),
            Limit::Tokens => l.tokens_are_used_up(),
        };
        let all = l.bots_in(id, workbench);
        let first = workbench.bots_in(id).first().copied();
        let first = first.and_then(|bot| workbench.bot(bot));
        Self {
            detail: Some(detail.into()),
            since: Some(chain.since()),
            asker: first.map(|bot| Asker {
                portrait: Some(bot.portrait),
                name: all.clone().into(),
                about: None,
            }),
            about: all,
            ..Self::new(
                l.at_limit(),
                ways([
                    (l.keep_going(), ChainCommand::Continue(id).into()),
                    (l.stop(), ChainCommand::Stop(id).into()),
                ]),
                Look::At(Matter::Chain(id)),
            )
        }
    }

    /// Whether to send messages again that may or may not have reached someone.
    fn unconfirmed(to: Party, messages: &[&Message], workbench: &Workbench, l: Language) -> Self {
        let first = messages[0];
        let receiver = l.party(to, workbench);
        let words = first.text.lines().next().unwrap_or_default();
        let from = l.party(first.from, workbench);
        let detail = format!("{}\n{}", l.words_of(&from, words), l.risk_of_twice());
        let all: Vec<_> = messages.iter().map(|message| message.id).collect();
        let send = MessageCommand::SendAgain(all.clone());
        let asks = Self {
            detail: Some(detail),
            ..Self::new(
                l.did_it_arrive(messages.len(), &receiver),
                ways([
                    (l.send_it_again(), send.into()),
                    (l.do_not_send(), MessageCommand::TakeBack(all).into()),
                ]),
                Look::At(Matter::Chain(first.chain)),
            )
        };
        asks.by(workbench.space_of(to), receiver, workbench, l)
    }

    /// Whether workers may go on that were cut off when mia ended.
    fn cut_off(workers: &[&Session], workbench: &Workbench, l: Language) -> Self {
        let first = workers[0];
        let answer = match workers {
            [_] => l.let_it_go_on(),
            _ => l.let_them_go_on(),
        };
        let resume = workers
            .iter()
            .map(|it| SessionCommand::Resume(it.id).into());
        let asks = Self::new(
            l.cut_off(workers.len(), &l.session(first, workbench)),
            ways([(answer, Does::Send(resume.collect()))]),
            Look::At(Matter::Session(first.id)),
        );
        let titles = workers.iter().map(|worker| l.session(worker, workbench));
        asks.by(first.space(), joined(titles), workbench, l)
    }

    /// What an agent needs the user for in the browser.
    fn page(session: &Session, request: &PageRequest, workbench: &Workbench, l: Language) -> Self {
        let id = session.id;
        let (ways, look) = match &request.wish {
            Wish::Permit(permit) => {
                let permit = |allowed| {
                    Does::from(SessionCommand::Permit {
                        session: id,
                        permit: permit.clone(),
                        allowed,
                    })
                };
                let ways = ways([(l.allow(), permit(true)), (l.do_not_allow(), permit(false))]);
                (ways, Matter::Session(id))
            }
            Wish::Page { page, .. } => {
                let back = SessionCommand::HandBack {
                    session: id,
                    page: *page,
                };
                let ways = ways([(l.give_page_back(), back.into())]);
                (ways, Matter::Page(id, *page))
            }
        };
        let asks = Self {
            detail: Some(l.about_wish(&request.wish)),
            since: Some(request.since),
            ..Self::new(l.wish(&request.wish), ways, Look::At(look))
        };
        let title = l.session(session, workbench);
        asks.by(session.space(), title, workbench, l)
    }

    fn new(question: impl Into<String>, ways: impl IntoIterator<Item = Way>, look: Look) -> Self {
        Self {
            question: question.into(),
            detail: None,
            command: None,
            report: None,
            answers: Answers::Ways(ways.into_iter().collect()),
            also: Vec::new(),
            is_under_way: false,
            since: None,
            space: None,
            asker: None,
            about: String::new(),
            look,
        }
    }

    /// Says who asks, about what and for which project.
    fn by(self, space: Option<Space>, about: String, workbench: &Workbench, l: Language) -> Self {
        let asker = match space.and_then(|space| workbench.bot(space.bot)) {
            Some(bot) => {
                // The Home of a bot has the name of the bot.
                let about = (about != l.bot(bot)).then(|| about.clone());
                let project = space.and_then(|space| workbench.project_name(space.project));
                let about = joined(about.into_iter().chain(project));
                Asker {
                    portrait: Some(bot.portrait),
                    name: Called::bot(bot, l),
                    about: Some(about).filter(|about| !about.is_empty()),
                }
            }
            None => Asker {
                portrait: None,
                name: about.clone().into(),
                about: None,
            },
        };
        Self {
            space,
            asker: Some(asker),
            about,
            ..self
        }
    }
}

/// Mia itself would take the first.
fn ways<'a>(all: impl IntoIterator<Item = (&'a str, Does)>) -> Vec<Way> {
    let ways = all.into_iter().enumerate().map(|(nth, (text, does))| Way {
        answer: Answer {
            text: text.into(),
            recommended: nth == 0,
            ..Answer::default()
        },
        does,
    });
    ways.collect()
}

/// What the user can do with the changes of a worker without looking further. Mia itself would
/// merge what is done, unless somebody `is_advised` already.
fn ways_with_changes(
    worker: &Session,
    is_advised: bool,
    workbench: &Workbench,
    l: Language,
) -> Vec<Way> {
    let Some(landing) = &worker.landing else {
        return Vec::new();
    };
    let id = worker.id;
    let land = |deed| Does::from(Command::Changes { worker: id, deed });
    let target = worker.worktree.as_ref().and_then(|it| it.target.as_deref());
    let merge = target.map(|target| {
        let message = match workbench.landed_mission(id) {
            Some(mission) => l.mission_commit_message(mission, workbench),
            None => worker.title.clone(),
        };
        let seen = landing.extent.snapshot.clone();
        (l.merge_into(target), land(Deed::Merge { seen, message }))
    });
    let others = [
        (l.show_changes(), Does::Look(Look::Changes(id))),
        (l.open_a_pull_request(), Does::Look(Look::PullRequest(id))),
        (l.put_the_changes_off(), land(Deed::PutOff)),
    ];
    let others = others.map(|(text, does)| (text.to_owned(), does, false));
    let is_done = worker.verdict == Some(Verdict::Succeeded);
    let merge = merge.map(|(text, does)| (text, does, is_done && !is_advised));
    let ways = merge.into_iter().chain(others);
    ways.map(|(text, does, recommended)| Way {
        answer: Answer {
            text,
            detail: None,
            recommended,
        },
        does,
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use mia_domain::{
        AgentChoice, AgentId, Approval, ChangeKind, CommitId, Extent, FileChange, InquiryId,
        Landing, LandingState, Role, Snapshot, ToolCall, ToolKind, Worktree,
    };
    use uuid::Uuid;

    use super::*;

    const L: Language = Language::EN;

    fn id<T: From<Uuid>>(n: u128) -> T {
        Uuid::from_u128(n).into()
    }

    /// A mia in which a worker on an item has left changes that can be merged.
    fn with_changes() -> Workbench {
        let space = Space::without_project(id(1));
        let mut item = Item::new(
            id(2),
            1,
            "Fix the parser".into(),
            String::new(),
            space,
            Timestamp::UNIX_EPOCH,
        );
        let question = Decision {
            question: "Is this what you want?".into(),
            ..Decision::default()
        };
        item.ask(question, Timestamp::UNIX_EPOCH).unwrap();
        let role = Role::Worker {
            space,
            item: Some(item.id),
            parent: None,
        };
        let agent = AgentChoice {
            agent: AgentId("pi".into()),
            selection: Default::default(),
        };
        let mut worker = Session::new(id(3), role, agent, Timestamp::UNIX_EPOCH);
        worker.title = "Parser".into();
        worker.verdict = Some(Verdict::Succeeded);
        worker.worktree = Some(Worktree {
            repository: "/p/.git".into(),
            path: "/w".into(),
            folder: "/w".into(),
            branch: "mia/parser".into(),
            start: CommitId("1".into()),
            target: Some("main".into()),
            left_out: 0,
        });
        worker.landing = Some(Landing {
            state: LandingState::Undecided,
            since: Timestamp::UNIX_EPOCH,
            extent: Extent {
                files: 1,
                added: 2,
                removed: 3,
                snapshot: Snapshot::default(),
            },
            pull_request: None,
            merged_commit: None,
            target_branch: None,
            hurdle: None,
        });
        Workbench {
            items: vec![item],
            sessions: vec![worker],
            ..Workbench::default()
        }
    }

    fn recommended(ways: &[Way]) -> Vec<&str> {
        let recommended = ways.iter().filter(|way| way.answer.recommended);
        recommended.map(|way| &*way.answer.text).collect()
    }

    #[test]
    fn what_is_done_can_be_merged_at_once_where_it_came_from() {
        let mut workbench = with_changes();
        let changes = |workbench: &Workbench| {
            Asks::changes(&workbench.sessions[0], workbench, L).expect("there are some")
        };
        let asks = changes(&workbench);
        assert_eq!(recommended(asks.ways()), ["Merge into main"]);
        let merge = Deed::Merge {
            seen: Snapshot::default(),
            message: "Parser".into(),
        };
        let merge = Command::Changes {
            worker: id(3),
            deed: merge,
        };
        assert_eq!(asks.ways()[0].does, Does::Send(vec![merge]));
        assert_eq!(asks.ways()[1].does, Does::Look(Look::Changes(id(3))));

        workbench.sessions[0].verdict = Some(Verdict::Failed);
        assert_eq!(recommended(changes(&workbench).ways()), [""; 0]);
        workbench.sessions[0].worktree.as_mut().unwrap().target = None;
        assert_eq!(changes(&workbench).ways().len(), 3);
    }

    #[test]
    fn mia_recommends_nothing_about_changes_where_the_bot_does() {
        let mut workbench = with_changes();
        let asks = |workbench: &Workbench| {
            Asks::item(&workbench.items[0], workbench, L).expect("it asks something")
        };
        let asked = asks(&workbench);
        assert!(matches!(&asked.answers, Answers::Words(one) if one.len() == 1));
        assert_eq!(recommended(&asked.also[0].ways), ["Merge into main"]);

        let item = &mut workbench.items[0];
        item.proceed(Timestamp::UNIX_EPOCH).unwrap();
        let advised = Decision {
            question: "Merge?".into(),
            answers: vec![Answer {
                text: "Yes".into(),
                detail: None,
                recommended: true,
            }],
            ..Decision::default()
        };
        item.ask(advised, Timestamp::UNIX_EPOCH).unwrap();
        assert_eq!(recommended(&asks(&workbench).also[0].ways), [""; 0]);
    }

    #[test]
    fn an_agent_gets_one_of_the_answers_that_it_takes() {
        let approval = |id: &str, effect| Approval {
            id: id.into(),
            effect,
            scope: Some("rm -r target".into()),
        };
        let mut call = ToolCall {
            id: "1".into(),
            kind: ToolKind::Run,
            title: "rm -r target".into(),
            input: String::new(),
            changes: Vec::new(),
        };
        let asks = |call: &ToolCall| {
            let subject = Subject::Tool {
                call: call.clone(),
                reason: Some("To build anew".into()),
                approvals: vec![
                    approval("y", Effect::AllowOnce),
                    approval("n", Effect::Deny),
                ],
            };
            let id = InquiryId("7".into());
            Asks::inquiry(&Inquiry { id, subject }, self::id(3), "Pi", L)
        };
        let asked = asks(&call);
        assert_eq!(asked.question, L.may_run("Pi"));
        assert_eq!(asked.command.as_deref(), Some("rm -r target"));
        assert_eq!(asked.detail.as_deref(), Some("To build anew"));
        assert_eq!(recommended(asked.ways()), [L.allow_once()]);
        // The command says that already.
        assert_eq!(asked.ways()[0].answer.detail, None);
        let deny = SessionCommand::Answer {
            session: id(3),
            inquiry: InquiryId("7".into()),
            response: Response::Approval("n".into()),
        };
        assert_eq!(asked.ways()[1].does, deny.into());

        // The changes are shown with the question, so their files need no naming.
        call.title = "a.rs".into();
        call.changes = vec![FileChange {
            path: "a.rs".into(),
            kind: ChangeKind::Created,
            hunks: Vec::new(),
        }];
        assert_eq!(asks(&call).command, None);
    }
}
