//! Pure projection of a trusted project's unified Room: aggregate status sign, chronological
//! front-stage feed, background spectator roles and timeline steps, and inline decisions.
//! Nothing here draws.

use std::collections::HashSet;

use jiff::Timestamp;
use mia_domain::{
    Act, BotId, Duty, Entry, Event, Fate, Inquiry, Item, ItemState, LandingState, Live, Mission,
    MissionId, Party, Passage, Portrait, Presence, ProjectId, Role as SessionRole, Said, Session,
    SessionId, Speaker, Words, Workbench,
};

use crate::{
    Called, Language, Sign, closeup::Place, mission::MissionStands, window::words::joined,
};

static EMPTY_LIVE: Live = Live {
    writing: None,
    running: Vec::new(),
    inquiries: Vec::new(),
    retrying: None,
    steps: Vec::new(),
    context: None,
    commands: Vec::new(),
};

/// What the agent said before it went on working and then said something else in the same turn. It is
/// no answer to the user, so it does not stand among the replies.
fn said_on_the_way(look: SessionLook<'_>) -> HashSet<usize> {
    let is_text =
        |passage: &Passage| matches!(passage, Passage::Text(text) if !text.trim().is_empty());
    let mut says_more = look.live.writing.as_ref().is_some_and(is_text);
    let mut goes_on = false;
    let mut on_the_way = HashSet::new();
    for (nth, event) in look.events.iter().enumerate().rev() {
        match &event.entry {
            Entry::Passage(passage) if is_text(passage) => {
                if says_more && goes_on {
                    on_the_way.insert(nth);
                }
                says_more = true;
            }
            Entry::Tool { .. } | Entry::Act(_) => goes_on = says_more,
            Entry::User(_) | Entry::Messages(_) | Entry::Woken { .. } | Entry::Ended { .. } => {
                (says_more, goes_on) = (false, false);
            }
            _ => {}
        }
    }
    on_the_way
}

/// Tail signature `(item_count, last_key, last_len, has_spectator, spectating)` used to keep the
/// Room feed scrolled to new activity without jumping a reader who scrolled back.
pub type FeedTailSignature = (usize, Option<String>, usize, bool, bool);

/// Borrowed transcript and live state known for one session.
#[derive(Clone, Copy, Debug)]
pub struct SessionLook<'a> {
    pub first: isize,
    pub events: &'a [Event],
    pub live: &'a Live,
}

impl<'a> SessionLook<'a> {
    pub fn new(events: &'a [Event], live: &'a Live) -> Self {
        Self {
            first: 0,
            events,
            live,
        }
    }

    pub fn from_events(events: &'a [Event]) -> Self {
        Self::new(events, &EMPTY_LIVE)
    }

    pub fn with_first(first: isize, events: &'a [Event], live: &'a Live) -> Self {
        Self {
            first,
            events,
            live,
        }
    }
}

/// One chronological entry in the Project Room main feed.
#[derive(Clone, Debug, PartialEq)]
pub enum FeedItem {
    User {
        key: String,
        at: Timestamp,
        session: SessionId,
        words: Words,
    },
    Reply(ReplyItem),
    Merged {
        key: String,
        at: Timestamp,
        session: SessionId,
        branch: String,
        commit: Option<String>,
        extent: String,
    },
}

/// One selectable thread in the Project Room's Active threads strip.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ThreadTarget {
    Session(SessionId),
    Mission(MissionId),
}

/// Display data for a single pill in the Active threads strip.
#[derive(Clone, Debug, PartialEq)]
pub struct RoomThread {
    pub target: ThreadTarget,
    pub title: Called,
    pub portrait: Option<Portrait>,
    pub sign: Option<Sign>,
}

impl FeedItem {
    pub fn key(&self) -> &str {
        match self {
            Self::User { key, .. } | Self::Merged { key, .. } => key,
            Self::Reply(reply) => &reply.key,
        }
    }

    pub fn at(&self) -> Timestamp {
        match self {
            Self::User { at, .. } | Self::Merged { at, .. } => *at,
            Self::Reply(reply) => reply.at,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReplyItem {
    pub key: String,
    pub at: Timestamp,
    pub session: SessionId,
    pub text: String,
    pub streaming: bool,
}

/// One compact entry inside the unfolded spectator timeline.
#[derive(Clone, Debug, PartialEq)]
pub struct SpectatorStep {
    pub at: Timestamp,
    pub portrait: Option<Portrait>,
    pub who: Called,
    pub duty: Option<Duty>,
    pub summary: String,
    pub session: Option<SessionId>,
}

/// Something in the project that waits inline above the task field for the user's answer.
#[derive(Clone, Debug)]
pub enum RoomDecision<'a> {
    Proposal(MissionId),
    Inquiry {
        session: SessionId,
        inquiry: Box<Inquiry>,
        portrait: Option<Portrait>,
        asker: Called,
        numbered: bool,
    },
    Session(SessionId),
    Item(&'a Item),
    Mission(MissionId),
    Landing {
        session: SessionId,
        detail: Option<String>,
    },
}

impl RoomDecision<'_> {
    /// The originating session of this decision, used to attribute decisions across parallel threads.
    pub fn origin_session(&self, workbench: &Workbench) -> Option<SessionId> {
        match self {
            Self::Proposal(id) => workbench.proposal(*id).map(|p| p.session),
            Self::Inquiry { session, .. }
            | Self::Session(session)
            | Self::Landing { session, .. } => Some(*session),
            Self::Item(item) => workbench.session_of(item).map(|s| s.id).or(item.session),
            Self::Mission(id) => workbench
                .mission(*id)
                .and_then(|m| workbench.mission_owner_session(m))
                .map(|s| s.id),
        }
    }
}

/// Pure snapshot of a project's unified Room at `now`.
pub struct ProjectRoom<'a> {
    pub sign: Option<Sign>,
    pub threads: Vec<RoomThread>,
    pub front_sessions: usize,
    pub missions: Vec<&'a Mission>,
    pub feed: Vec<FeedItem>,
    pub spectator_roles: Vec<&'a Session>,
    pub spectator_steps: Vec<SpectatorStep>,
    pub decisions: Vec<RoomDecision<'a>>,
    pub any_running: bool,
}

impl<'a> ProjectRoom<'a> {
    pub fn of<'b>(
        project: ProjectId,
        workbench: &'a Workbench,
        look: impl Fn(SessionId) -> Option<SessionLook<'b>>,
        now: Timestamp,
        l: Language,
    ) -> Self {
        Self::with_thread(project, None, workbench, look, now, l)
    }

    pub fn with_thread<'b>(
        project: ProjectId,
        thread: Option<ThreadTarget>,
        workbench: &'a Workbench,
        look: impl Fn(SessionId) -> Option<SessionLook<'b>>,
        now: Timestamp,
        l: Language,
    ) -> Self {
        let all_sessions = workbench.project_sessions(project);
        let all_missions: Vec<&'a Mission> = workbench
            .missions
            .iter()
            .filter(|m| m.space.project == Some(project))
            .collect();
        let has_front = all_sessions.iter().any(|s| is_front_stage(s, workbench));
        let front_sessions = all_sessions
            .iter()
            .filter(|s| !has_front || is_front_stage(s, workbench))
            .count();

        let threads = collect_threads(&all_sessions, &all_missions, has_front, workbench, now, l);
        let active_filter = thread.filter(|t| threads.iter().any(|it| it.target == *t));

        let session_matches = |session: &Session| match active_filter {
            None => true,
            Some(target) => session_in_thread(session, target, workbench),
        };
        let mission_matches = |mission: &Mission| match active_filter {
            None => true,
            Some(ThreadTarget::Mission(mid)) => mission.id == mid,
            Some(ThreadTarget::Session(sid)) => workbench
                .mission_owner_session(mission)
                .is_some_and(|owner| owner.id == sid),
        };

        let sessions: Vec<&'a Session> = all_sessions
            .into_iter()
            .filter(|s| session_matches(s))
            .collect();
        let missions: Vec<&'a Mission> = all_missions
            .into_iter()
            .filter(|m| mission_matches(m))
            .collect();
        let any_running = missions.iter().any(|m| m.is_at_work())
            || sessions.iter().any(|s| s.state.is_running());

        let mut feed = Vec::new();
        let mut spectator_roles: Vec<&'a Session> = Vec::new();
        let mut spectator_steps: Vec<SpectatorStep> = Vec::new();

        for &session in &sessions {
            let front = if has_front {
                is_front_stage(session, workbench)
            } else {
                true
            };
            let is_auto_role = workbench.landed_mission(session.id).is_none()
                && (session.portrait.is_some()
                    || session.position.is_some()
                    || session.template.is_some()
                    || workbench.mission_of(session.id).is_some()
                    || matches!(session.role, SessionRole::Worker { .. }));
            if is_auto_role && (!front || workbench.mission_of(session.id).is_some()) {
                spectator_roles.push(session);
            }

            if let Some(landing) = &session.landing
                && landing.state == LandingState::Decided(Fate::Merged)
            {
                let branch = landing
                    .target_branch
                    .clone()
                    .or_else(|| session.worktree.as_ref().and_then(|w| w.target.clone()))
                    .unwrap_or_else(|| "main".into());
                let commit = landing
                    .merged_commit
                    .as_ref()
                    .map(|c| c.0.chars().take(7).collect::<String>())
                    .filter(|s| !s.is_empty());
                feed.push(FeedItem::Merged {
                    key: format!("merged-{}", session.id),
                    at: landing.since,
                    session: session.id,
                    branch,
                    commit,
                    extent: l.extent(&landing.extent),
                });
            }

            let Some(session_look) = look(session.id) else {
                continue;
            };
            let who = Called::speaker(session, workbench, l);
            let member = workbench
                .mission_of(session.id)
                .and_then(|m| m.member(session.id));
            let duty = member.map(|m| m.duty.clone());
            let pic = role_portrait(session, workbench);

            let on_the_way = match front {
                true => said_on_the_way(session_look),
                false => HashSet::new(),
            };
            for (nth, event) in session_look.events.iter().enumerate() {
                let front = front && !on_the_way.contains(&nth);
                let place: Place = session_look.first + nth as Place;
                match &event.entry {
                    Entry::User(words) if front => {
                        feed.push(FeedItem::User {
                            key: format!("user-{}-{place}", session.id),
                            at: event.at,
                            session: session.id,
                            words: words.clone(),
                        });
                    }
                    Entry::Passage(Passage::Text(text)) if front && !text.trim().is_empty() => {
                        feed.push(FeedItem::Reply(ReplyItem {
                            key: format!("reply-{}-{place}", session.id),
                            at: event.at,
                            session: session.id,
                            text: text.clone(),
                            streaming: false,
                        }));
                    }
                    Entry::Passage(Passage::Text(text)) if !front && !text.trim().is_empty() => {
                        if let Some(line) = text.lines().find(|line| !line.trim().is_empty()) {
                            spectator_steps.push(SpectatorStep {
                                at: event.at,
                                portrait: pic,
                                who: who.clone(),
                                duty: duty.clone(),
                                summary: truncate_line(line, 140),
                                session: Some(session.id),
                            });
                        }
                    }
                    Entry::Tool { call, .. } => {
                        if !call.title.trim().is_empty() {
                            spectator_steps.push(SpectatorStep {
                                at: event.at,
                                portrait: pic,
                                who: who.clone(),
                                duty: duty.clone(),
                                summary: truncate_line(&call.title, 120),
                                session: Some(session.id),
                            });
                        }
                    }
                    Entry::Act(act) => {
                        if let Some(summary) = summarize_act(act, workbench, l) {
                            spectator_steps.push(SpectatorStep {
                                at: event.at,
                                portrait: pic,
                                who: who.clone(),
                                duty: duty.clone(),
                                summary,
                                session: Some(session.id),
                            });
                        }
                    }
                    _ => {}
                }
            }

            if front
                && let Some(Passage::Text(writing)) = &session_look.live.writing
                && !writing.trim().is_empty()
            {
                feed.push(FeedItem::Reply(ReplyItem {
                    key: format!("live-{}", session.id),
                    at: now,
                    session: session.id,
                    text: writing.clone(),
                    streaming: true,
                }));
            }
        }

        let project_mission_ids: HashSet<MissionId> = missions.iter().map(|m| m.id).collect();
        for post in workbench
            .posts
            .iter()
            .filter(|p| project_mission_ids.contains(&p.mission))
        {
            let Speaker::Party(author) = post.from else {
                continue;
            };
            let first = post
                .words
                .text
                .lines()
                .find(|line| !line.trim().is_empty())
                .unwrap_or(&post.words.text);
            spectator_steps.push(SpectatorStep {
                at: post.at,
                portrait: workbench.portrait_of(author),
                who: Called::party(author, workbench, l),
                duty: match author {
                    Party::Worker(sid) => workbench
                        .mission(post.mission)
                        .and_then(|m| m.member(sid))
                        .map(|m| m.duty.clone()),
                    Party::Bot(_) | Party::Session(_) => Some(Duty::Lead),
                },
                summary: truncate_line(first, 140),
                session: match author {
                    Party::Session(sid) | Party::Worker(sid) => Some(sid),
                    Party::Bot(sp) => workbench.home(sp).map(|h| h.id),
                },
            });
        }

        let session_ids: HashSet<SessionId> = sessions.iter().map(|s| s.id).collect();
        for item in workbench.items.iter().filter(|it| {
            let in_project = it.owner.project == Some(project)
                || it
                    .part
                    .as_ref()
                    .is_some_and(|part| project_mission_ids.contains(&part.mission));
            in_project
                && match active_filter {
                    None => true,
                    Some(ThreadTarget::Mission(mid)) => {
                        it.part.as_ref().is_some_and(|part| part.mission == mid)
                            || workbench
                                .mission(mid)
                                .is_some_and(|m| m.terms.goal == it.id)
                    }
                    Some(ThreadTarget::Session(sid)) => {
                        it.session == Some(sid)
                            || workbench
                                .session_of(it)
                                .is_some_and(|s| session_ids.contains(&s.id))
                    }
                }
        }) {
            let Some(part) = &item.part else {
                continue;
            };
            for round in part.gate.rounds() {
                for judge in round.judges() {
                    let Some(judgement) = &judge.said else {
                        continue;
                    };
                    let judge_session = workbench.session(judge.session);
                    let who = judge_session
                        .map(|s| Called::session(s, workbench, l))
                        .unwrap_or_else(|| l.someone_who_is_gone().into());
                    let pic = judge_session.and_then(|s| {
                        s.portrait.or_else(|| {
                            workbench
                                .mission_of(s.id)
                                .and_then(|m| m.member(s.id))
                                .map(|m| m.portrait)
                        })
                    });
                    let verdict = l.judged(match judgement.faults.is_empty() {
                        true => Sign::Done,
                        false => Sign::Failed,
                    });
                    let detail = judgement
                        .faults
                        .first()
                        .map(|f| f.text.as_str())
                        .unwrap_or(judgement.checked.as_str());
                    let first = detail
                        .lines()
                        .find(|line| !line.trim().is_empty())
                        .unwrap_or_default();
                    let summary = if first.is_empty() {
                        format!("{} · {verdict}", item.title)
                    } else {
                        format!("{verdict}: {}", truncate_line(first, 120))
                    };
                    spectator_steps.push(SpectatorStep {
                        at: judgement.at,
                        portrait: pic,
                        who,
                        duty: Some(judge.duty.clone()),
                        summary,
                        session: Some(judge.session),
                    });
                }
            }
        }

        let party_in_scope = |party: Party| match party {
            Party::Bot(sp) => {
                sp.project == Some(project)
                    && match active_filter {
                        None => true,
                        Some(_) => workbench
                            .home(sp)
                            .is_some_and(|h| session_ids.contains(&h.id)),
                    }
            }
            Party::Session(sid) | Party::Worker(sid) => workbench.session(sid).is_some_and(|s| {
                !s.archived
                    && s.in_project(project)
                    && (active_filter.is_none() || session_ids.contains(&sid))
            }),
        };
        for conversation in workbench.conversations() {
            for said in &conversation.said {
                if let Said::Message(msg) = said
                    && (party_in_scope(msg.from) || party_in_scope(msg.to))
                {
                    let first = msg
                        .text
                        .lines()
                        .find(|line| !line.trim().is_empty())
                        .unwrap_or_default();
                    spectator_steps.push(SpectatorStep {
                        at: msg.sent_at,
                        portrait: workbench.portrait_of(msg.from),
                        who: Called::party(msg.from, workbench, l),
                        duty: None,
                        summary: format!("{}: {}", l.message(msg), truncate_line(first, 120)),
                        session: match msg.from {
                            Party::Session(sid) | Party::Worker(sid) => Some(sid),
                            Party::Bot(sp) => workbench.home(sp).map(|h| h.id),
                        },
                    });
                }
            }
        }

        feed.sort_by_key(FeedItem::at);
        let mut seen_feed = HashSet::new();
        feed.retain(|item| seen_feed.insert(item.key().to_owned()));
        spectator_steps.sort_by_key(|step| step.at);

        if spectator_roles.is_empty() {
            for &session in &sessions {
                if workbench.landed_mission(session.id).is_none()
                    && (session.portrait.is_some() || session.position.is_some())
                {
                    spectator_roles.push(session);
                }
            }
        }
        #[derive(Eq, Hash, PartialEq)]
        enum RoleKey {
            Bot(BotId),
            Session(SessionId),
        }
        let mut seen_roles = HashSet::new();
        spectator_roles.retain(|s| {
            let key = match s.role {
                SessionRole::Home(space) => RoleKey::Bot(space.bot),
                _ => RoleKey::Session(s.id),
            };
            seen_roles.insert(key)
        });

        let decisions = collect_decisions(
            DecisionScope {
                project,
                active_filter,
                session_ids: &session_ids,
                sessions: &sessions,
                missions: &missions,
                workbench,
                now,
                l,
            },
            &look,
        );

        Self {
            sign: project_sign(project, workbench, now, l),
            threads,
            front_sessions,
            missions,
            feed,
            spectator_roles,
            spectator_steps,
            decisions,
            any_running,
        }
    }

    pub fn has_spectator(&self) -> bool {
        !self.spectator_roles.is_empty()
            || !self.spectator_steps.is_empty()
            || !self.missions.is_empty()
    }

    pub fn spectator_headline(&self, l: Language) -> String {
        let role_count = self
            .spectator_roles
            .len()
            .max(usize::from(!self.spectator_steps.is_empty()));
        l.background_collaboration(role_count, self.spectator_steps.len())
    }

    pub fn feed_tail_signature(&self, spectating: bool) -> FeedTailSignature {
        let (last_key, last_len) = match self.feed.last() {
            Some(FeedItem::User { key, words, .. }) => (Some(key.clone()), words.text.len()),
            Some(FeedItem::Reply(reply)) => (Some(reply.key.clone()), reply.text.len()),
            Some(FeedItem::Merged { key, commit, .. }) => {
                (Some(key.clone()), commit.as_ref().map_or(0, String::len))
            }
            None => (None, 0),
        };
        (
            self.feed.len(),
            last_key,
            last_len,
            self.has_spectator(),
            spectating,
        )
    }
}

/// Portrait shown for an auto-spawned specialist, mission member, or bot-backed session.
pub fn role_portrait(session: &Session, workbench: &Workbench) -> Option<Portrait> {
    session
        .portrait
        .or_else(|| {
            workbench
                .mission_of(session.id)
                .and_then(|m| m.member(session.id))
                .map(|m| m.portrait)
        })
        .or_else(|| {
            session
                .bot()
                .and_then(|b| workbench.bot(b))
                .map(|b| b.portrait)
        })
}

/// Aggregate status `Sign` of a project for the side column and pane header.
pub fn project_sign(
    project: ProjectId,
    workbench: &Workbench,
    now: Timestamp,
    l: Language,
) -> Option<Sign> {
    let mut best: Option<Sign> = None;
    let rank = |sign: Sign| match sign {
        Sign::NeedsYou => 4,
        Sign::Failed => 3,
        Sign::AtWork => 2,
        Sign::Waiting => 1,
        Sign::News | Sign::Done | Sign::Planned | Sign::Stopped | Sign::Unknown => 0,
    };
    let mut consider = |candidate: Option<Sign>| {
        if let Some(c) = candidate
            && best.is_none_or(|b| rank(c) > rank(b))
        {
            best = Some(c);
        }
    };
    for session in workbench.project_sessions(project) {
        consider(Sign::of(Presence::of(&session.state, now)));
        if session.is_undecided()
            || session
                .landing
                .as_ref()
                .is_some_and(|ld| ld.hurdle.is_some())
        {
            consider(Some(Sign::NeedsYou));
        }
    }
    for mission in workbench
        .missions
        .iter()
        .filter(|m| m.space.project == Some(project) && !m.is_over())
    {
        consider(Some(MissionStands::of(mission, workbench, l).sign));
    }
    if workbench.project_proposals(project).next().is_some() {
        consider(Some(Sign::NeedsYou));
    }
    for item in &workbench.items {
        if item.owner.project == Some(project) && matches!(item.state(), ItemState::NeedsYou(_)) {
            consider(Some(Sign::NeedsYou));
        }
    }
    best
}

struct DecisionScope<'a, 's> {
    project: ProjectId,
    active_filter: Option<ThreadTarget>,
    session_ids: &'s HashSet<SessionId>,
    sessions: &'s [&'a Session],
    missions: &'s [&'a Mission],
    workbench: &'a Workbench,
    now: Timestamp,
    l: Language,
}

fn collect_decisions<'a, 'b>(
    scope: DecisionScope<'a, '_>,
    look: impl Fn(SessionId) -> Option<SessionLook<'b>>,
) -> Vec<RoomDecision<'a>> {
    let DecisionScope {
        project,
        active_filter,
        session_ids,
        sessions,
        missions,
        workbench,
        now,
        l,
    } = scope;
    let mut decisions = Vec::new();

    for proposal in workbench.project_proposals(project) {
        if active_filter.is_none() || session_ids.contains(&proposal.session) {
            decisions.push(RoomDecision::Proposal(proposal.id));
        }
    }

    let mut is_first_inquiry = true;
    for &session in sessions {
        if workbench.landed_mission(session.id).is_some() {
            continue;
        }
        let inquiry = look(session.id).and_then(|lk| lk.live.inquiries.first().cloned());
        if let Some(inquiry) = inquiry {
            let portrait = session.portrait.or_else(|| {
                workbench
                    .mission_of(session.id)
                    .and_then(|m| m.member(session.id))
                    .map(|m| m.portrait)
            });
            let numbered = is_first_inquiry;
            is_first_inquiry = false;
            decisions.push(RoomDecision::Inquiry {
                session: session.id,
                inquiry: Box::new(inquiry),
                portrait,
                asker: Called::speaker(session, workbench, l),
                numbered,
            });
        } else if session.state.needs_user(now) {
            decisions.push(RoomDecision::Session(session.id));
        }
    }

    for item in &workbench.items {
        if item.owner.project == Some(project)
            && matches!(item.state(), ItemState::NeedsYou(_))
            && (active_filter.is_none()
                || item.session.is_some_and(|sid| session_ids.contains(&sid))
                || workbench
                    .session_of(item)
                    .is_some_and(|s| session_ids.contains(&s.id)))
        {
            decisions.push(RoomDecision::Item(item));
        }
    }

    for &mission in missions {
        if mission.standstill().is_some() {
            decisions.push(RoomDecision::Mission(mission.id));
        }
    }

    for &session in sessions {
        let Some(landing_state) = &session.landing else {
            continue;
        };
        let is_completed = matches!(
            landing_state.state,
            LandingState::Decided(Fate::Merged | Fate::Discarded)
        );
        let needs_decision =
            !is_completed && (session.is_undecided() || landing_state.hurdle.is_some());
        if needs_decision {
            let detail = landing_state
                .hurdle
                .as_ref()
                .map(|hurdle| joined([l.hurdle(hurdle), l.extent(&landing_state.extent)]));
            decisions.push(RoomDecision::Landing {
                session: session.id,
                detail,
            });
        }
    }

    decisions
}

/// Whether `session` belongs to the selected Project Room thread.
pub fn session_in_thread(session: &Session, target: ThreadTarget, workbench: &Workbench) -> bool {
    match target {
        ThreadTarget::Session(sid) => {
            session.id == sid || workbench.worker_belongs_to_session(session, sid)
        }
        ThreadTarget::Mission(mid) => {
            workbench
                .mission_of(session.id)
                .is_some_and(|m| m.id == mid)
                || workbench
                    .landed_mission(session.id)
                    .is_some_and(|m| m.id == mid)
                || workbench
                    .mission(mid)
                    .and_then(|m| workbench.mission_owner_session(m))
                    .is_some_and(|owner| owner.id == session.id)
        }
    }
}

fn collect_threads(
    sessions: &[&Session],
    missions: &[&Mission],
    has_front: bool,
    workbench: &Workbench,
    now: Timestamp,
    l: Language,
) -> Vec<RoomThread> {
    let mut threads = Vec::new();
    let mut covered_sessions = HashSet::new();

    for &mission in missions {
        if mission.is_over() {
            continue;
        }
        if let Some(owner) = workbench.mission_owner_session(mission) {
            covered_sessions.insert(owner.id);
        }
        for member in &mission.members {
            covered_sessions.insert(member.session);
        }
        if let Some(landing) = mission.landing {
            covered_sessions.insert(landing);
        }
        let stands = MissionStands::of(mission, workbench, l);
        threads.push(RoomThread {
            target: ThreadTarget::Mission(mission.id),
            title: l.mission(mission, workbench).into(),
            portrait: workbench.bot(mission.space.bot).map(|b| b.portrait),
            sign: Some(stands.sign),
        });
    }

    for &session in sessions {
        if covered_sessions.contains(&session.id) {
            continue;
        }
        let front = if has_front {
            is_front_stage(session, workbench)
        } else {
            true
        };
        if !front || workbench.landed_mission(session.id).is_some() {
            continue;
        }
        threads.push(RoomThread {
            target: ThreadTarget::Session(session.id),
            title: Called::session(session, workbench, l),
            portrait: role_portrait(session, workbench),
            sign: Sign::of(Presence::of(&session.state, now)),
        });
    }

    threads
}

fn is_front_stage(session: &Session, workbench: &Workbench) -> bool {
    match session.role {
        SessionRole::Direct | SessionRole::Home(_) => true,
        SessionRole::Run { .. } => false,
        SessionRole::Worker { .. } => workbench
            .mission_of(session.id)
            .and_then(|m| m.member(session.id))
            .is_some_and(|member| member.duty == Duty::Lead),
    }
}

fn truncate_line(line: &str, max_chars: usize) -> String {
    let trimmed = line.trim();
    let count = trimmed.chars().count();
    if count <= max_chars {
        trimmed.to_owned()
    } else {
        let prefix: String = trimmed.chars().take(max_chars).collect();
        format!("{prefix}…")
    }
}

fn summarize_act(act: &Act, workbench: &Workbench, l: Language) -> Option<String> {
    match act {
        Act::Began(id) => workbench
            .mission(*id)
            .map(|m| l.mission(m, workbench).to_string()),
        Act::Created(id) => workbench.item(*id).map(|it| it.title.clone()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use mia_domain::*;
    use uuid::Uuid;

    use super::*;

    fn id<T: From<Uuid>>(n: u128) -> T {
        Uuid::from_u128(n).into()
    }

    fn at(seconds: i64) -> Timestamp {
        Timestamp::from_second(1_700_000_000 + seconds).unwrap()
    }

    fn agent() -> AgentChoice {
        AgentChoice {
            agent: AgentId("claude".into()),
            selection: Selection::default(),
        }
    }

    fn project(n: u128, name: &str) -> Project {
        Project {
            id: id(n),
            name: name.into(),
            path: format!("/work/{name}").into(),
            trusted: true,
            leftovers: Vec::new(),
            lasting_logins: false,
        }
    }

    #[test]
    fn what_is_said_on_the_way_to_an_answer_is_no_reply() {
        let proj = project(1, "shop-web");
        let mut direct = Session::new(id(100), Role::Direct, agent(), at(0));
        direct.project = Some(proj.id);
        let wb = Workbench {
            projects: vec![proj.clone()],
            sessions: vec![direct.clone()],
            ..Workbench::default()
        };
        let says = |text: &str| Entry::Passage(Passage::Text(text.into()));
        let reads = || Entry::Tool {
            call: ToolCall {
                id: "c1".into(),
                title: "Read src/cart.rs".into(),
                kind: ToolKind::Read,
                input: String::new(),
                changes: Vec::new(),
            },
            end: ToolEnd::Succeeded,
            output: String::new(),
        };
        let over = || Entry::Ended {
            outcome: Outcome::Completed,
            usage: None,
        };
        let entries = [
            Entry::User("Round the bill".into()),
            says("Let me read."),
            reads(),
            says("It is rounded."),
            says("Shall I add a test?"),
            over(),
            Entry::User("Yes".into()),
            says("Here it comes."),
            reads(),
            over(),
            Entry::User("Thanks".into()),
            says("One more look."),
            reads(),
        ];
        let events = (1..).zip(entries);
        let events: Vec<_> = events.map(|(n, entry)| Event::new(at(n), entry)).collect();
        let live = Live {
            writing: Some(Passage::Text("All is".into())),
            ..Live::default()
        };
        let look = SessionLook::new(&events, &live);
        let room = ProjectRoom::of(proj.id, &wb, |_| Some(look), at(20), Language::EN);
        let replies = room.feed.iter().filter_map(|item| match item {
            FeedItem::Reply(reply) => Some(&*reply.text),
            _ => None,
        });
        assert_eq!(
            replies.collect::<Vec<_>>(),
            // The second turn has ended without another word.
            [
                "It is rounded.",
                "Shall I add a test?",
                "Here it comes.",
                "All is"
            ]
        );
        let steps = room.spectator_steps.iter().map(|step| &*step.summary);
        assert_eq!(
            steps.collect::<Vec<_>>(),
            [
                "Let me read.",
                "Read src/cart.rs",
                "Read src/cart.rs",
                "One more look.",
                "Read src/cart.rs"
            ]
        );
    }

    #[test]
    fn front_stage_prompts_replies_and_merges_appear_in_feed_while_specialists_fold_into_spectator()
    {
        let proj = project(1, "shop-web");
        let space = Space::in_project(id(10), proj.id);

        let mut home = Session::new(id(100), Role::Home(space), agent(), at(0));
        home.project = Some(proj.id);
        home.state = SessionState::Working;

        let mut worker = Session::new(
            id(101),
            Role::Worker {
                space,
                item: None,
                parent: None,
            },
            agent(),
            at(1),
        );
        worker.project = Some(proj.id);
        worker.title = "Builder".into();
        worker.position = Some("Engineer".into());
        worker.portrait = Some(Portrait::Drawn(Character::Person(Person::Astronaut)));
        worker.state = SessionState::Idle(Some(Outcome::Completed));
        worker.landing = Some(Landing {
            target_branch: Some("main".into()),
            merged_commit: Some(CommitId("a1b2c3d4e5f6".into())),
            state: LandingState::Decided(Fate::Merged),
            ..Landing::new(Extent::default(), at(15))
        });

        let wb = Workbench {
            projects: vec![proj.clone()],
            bots: vec![Bot {
                id: id(10),
                name: "Qing".into(),
                position: "Tech lead".into(),
                job: String::new(),
                portrait: Portrait::Drawn(Character::Person(Person::Chef)),
                agent: agent(),
                mode: None,
                permission: PermissionMode::Ask,
                paused: false,
                paused_in: Default::default(),
                browser: false,
                template: None,
            }],
            sessions: vec![home.clone(), worker.clone()],
            ..Workbench::default()
        };

        let home_events = vec![
            Event::new(at(2), Entry::User("Build checkout coupons".into())),
            Event::new(
                at(5),
                Entry::Tool {
                    call: ToolCall {
                        id: "c1".into(),
                        title: "Read src/checkout.rs".into(),
                        kind: ToolKind::Read,
                        input: String::new(),
                        changes: Vec::new(),
                    },
                    end: ToolEnd::Succeeded,
                    output: String::new(),
                },
            ),
            Event::new(
                at(10),
                Entry::Passage(Passage::Text("Delegating to Builder.".into())),
            ),
        ];
        let home_live = Live {
            writing: Some(Passage::Text("Verifying final merge...".into())),
            ..Live::default()
        };
        let worker_events = vec![Event::new(
            at(8),
            Entry::Passage(Passage::Text(
                "Implemented coupon math\nAll tests pass".into(),
            )),
        )];

        let mut talks: HashMap<SessionId, SessionLook<'_>> = HashMap::new();
        talks.insert(home.id, SessionLook::new(&home_events, &home_live));
        talks.insert(worker.id, SessionLook::from_events(&worker_events));

        let room = ProjectRoom::of(
            proj.id,
            &wb,
            |sid| talks.get(&sid).copied(),
            at(20),
            Language::EN,
        );

        assert_eq!(room.sign, Some(Sign::AtWork));
        assert!(room.any_running);
        assert_eq!(room.feed.len(), 4);
        assert!(matches!(
            &room.feed[0],
            FeedItem::User { words, .. } if words.text == "Build checkout coupons"
        ));
        assert!(matches!(
            &room.feed[1],
            FeedItem::Reply(r) if r.session == home.id && r.text == "Delegating to Builder." && !r.streaming
        ));
        assert!(matches!(
            &room.feed[2],
            FeedItem::Merged { session, branch, commit, .. }
                if *session == worker.id && branch == "main" && commit.as_deref() == Some("a1b2c3d")
        ));
        assert!(matches!(
            &room.feed[3],
            FeedItem::Reply(r) if r.session == home.id && r.text == "Verifying final merge..." && r.streaming
        ));

        assert_eq!(
            room.spectator_roles
                .iter()
                .map(|s| s.id)
                .collect::<Vec<_>>(),
            vec![worker.id]
        );
        let summaries: Vec<&str> = room
            .spectator_steps
            .iter()
            .map(|step| step.summary.as_str())
            .collect();
        assert_eq!(
            summaries,
            vec!["Read src/checkout.rs", "Implemented coupon math"]
        );
    }

    fn worktree() -> Worktree {
        Worktree {
            repository: "/work/shop-web/.git".into(),
            path: "/data/worktrees/shop-web/coupons".into(),
            folder: "/data/worktrees/shop-web/coupons".into(),
            branch: "mia/coupons".into(),
            start: CommitId("0123abc".into()),
            target: Some("main".into()),
            left_out: 0,
        }
    }

    #[test]
    fn spectator_collects_board_posts_judgements_messages_and_omits_landed_holders_and_archived_sessions()
     {
        let proj = project(1, "shop-web");
        let space = Space::in_project(id(10), proj.id);
        let goal = Item::new(
            id(50),
            1,
            "Coupon support".into(),
            String::new(),
            space,
            at(0),
        );

        let mut mission = Mission::new(
            id(60),
            space,
            id(100),
            Terms {
                goal: goal.id,
                formation: Formation::Swarm,
                limits: MissionLimits::default(),
                duties: Vec::new(),
                team: None,
                brief: None,
                script: None,
                args: Default::default(),
            },
            worktree(),
            at(1),
        );

        let mut builder = Session::new(
            id(201),
            Role::Worker {
                space,
                item: Some(goal.id),
                parent: None,
            },
            agent(),
            at(2),
        );
        builder.project = Some(proj.id);
        builder.title = "Field".into();
        builder.portrait = Some(Portrait::Drawn(Character::Person(Person::Astronaut)));
        builder.state = SessionState::Working;
        mission.members.push(Member {
            session: builder.id,
            portrait: builder.portrait.unwrap(),
            duty: Duty::Build,
            takes_over: None,
            appointment: Appointment::default(),
        });

        let mut judge = Session::new(
            id(202),
            Role::Worker {
                space,
                item: Some(goal.id),
                parent: None,
            },
            agent(),
            at(3),
        );
        judge.project = Some(proj.id);
        judge.title = "Judge".into();
        judge.portrait = Some(Portrait::Drawn(Character::Person(Person::Elder)));
        judge.state = SessionState::Idle(Some(Outcome::Completed));
        mission.members.push(Member {
            session: judge.id,
            portrait: judge.portrait.unwrap(),
            duty: Duty::Review,
            takes_over: None,
            appointment: Appointment::default(),
        });

        // Synthetic landed-mission holder: merged notice stays in feed, chip omitted from spectator_roles.
        let mut holder = Session::new(
            id(203),
            Role::Worker {
                space,
                item: Some(goal.id),
                parent: None,
            },
            agent(),
            at(25),
        );
        holder.project = Some(proj.id);
        holder.title = "Coupon support".into();
        holder.portrait = Some(Portrait::Drawn(Character::Person(Person::Chef)));
        holder.state = SessionState::Idle(Some(Outcome::Completed));
        holder.landing = Some(Landing {
            target_branch: Some("main".into()),
            merged_commit: Some(CommitId("c0ffee123456".into())),
            state: LandingState::Decided(Fate::Merged),
            ..Landing::new(Extent::default(), at(26))
        });
        mission.landing = Some(holder.id);

        // Archived session in the same project: completely excluded from Room projection and sign.
        let mut archived = Session::new(id(204), Role::Direct, agent(), at(4));
        archived.project = Some(proj.id);
        archived.title = "Old spike".into();
        archived.archived = true;
        archived.state = SessionState::CannotStart(Obstacle::NotInstalled("codex".into()));

        // Gate judgement on a mission part item.
        let mut gate = mission.gate(Vec::new()).unwrap();
        gate.hand_in(builder.id, "ready".into(), at(10));
        gate.identify(HandedIn {
            commit: CommitId("abc1234".into()),
            tree: "tree1".into(),
        });
        gate.ask(judge.id, Duty::Review).unwrap();
        gate.judge(
            judge.id,
            Judgement {
                checked: "cargo test".into(),
                faults: vec![Fault {
                    text: "Discount order wrong".into(),
                    place: None,
                }],
                requirements: Vec::new(),
                at: at(12),
            },
        )
        .unwrap();
        let mut part_item = Item::new(id(51), 2, "Price sum".into(), String::new(), space, at(5));
        part_item.part = Some(
            Part::new(
                mission.id,
                Vec::new(),
                [std::path::PathBuf::from("src")],
                gate,
            )
            .unwrap(),
        );

        // Inter-bot message in project.
        let mut chain = Chain::new(id(70));
        chain.user_spoke(Word {
            to: Party::Bot(space),
            words: "Check coupons".into(),
            at: at(6),
        });
        let msg = Message {
            id: MessageId(1),
            chain: chain.id,
            hop: 1,
            from: Party::Worker(builder.id),
            to: Party::Bot(space),
            kind: Kind::Report(Verdict::Succeeded),
            text: "Coupon UI wired".into(),
            item: None,
            sent_at: at(14),
            delivery: Delivery::Delivered,
        };

        // Board post from builder + user post (user post should not duplicate into spectator).
        let member_post = Post {
            id: MessageId(2),
            mission: mission.id,
            from: Speaker::Party(Party::Worker(builder.id)),
            words: "@Judge fixed the rounding".into(),
            wakes: Vec::new(),
            item: None,
            answers: None,
            at: at(16),
            hop: 0,
        };
        let user_post = Post {
            id: MessageId(3),
            mission: mission.id,
            from: Speaker::User,
            words: "Keep going".into(),
            wakes: Vec::new(),
            item: None,
            answers: None,
            at: at(17),
            hop: 0,
        };

        let act_events = vec![
            Event::new(at(7), Entry::Act(Act::Began(mission.id))),
            Event::new(at(8), Entry::Act(Act::Created(part_item.id))),
        ];
        let archived_events = vec![Event::new(at(9), Entry::User("Old prompt".into()))];

        let wb = Workbench {
            projects: vec![proj.clone()],
            items: vec![goal, part_item],
            missions: vec![mission],
            sessions: vec![
                builder.clone(),
                judge.clone(),
                holder.clone(),
                archived.clone(),
            ],
            posts: vec![member_post, user_post].into(),
            chains: vec![chain].into(),
            messages: vec![msg].into(),
            ..Workbench::default()
        };

        let mut talks = HashMap::new();
        talks.insert(builder.id, SessionLook::from_events(&act_events));
        talks.insert(archived.id, SessionLook::from_events(&archived_events));

        let room = ProjectRoom::of(
            proj.id,
            &wb,
            |sid| talks.get(&sid).copied(),
            at(30),
            Language::EN,
        );

        // Archived CannotStart session does not taint project_sign or feed.
        assert_eq!(room.sign, Some(Sign::AtWork));
        assert_eq!(room.feed.len(), 1);
        assert!(matches!(
            &room.feed[0],
            FeedItem::Merged { session, commit, .. }
                if *session == holder.id && commit.as_deref() == Some("c0ffee1")
        ));

        // Spectator roles include builder and judge, omitting synthetic holder and archived session.
        assert_eq!(
            room.spectator_roles
                .iter()
                .map(|s| s.id)
                .collect::<Vec<_>>(),
            vec![builder.id, judge.id]
        );

        let summaries: Vec<&str> = room
            .spectator_steps
            .iter()
            .map(|step| step.summary.as_str())
            .collect();
        assert_eq!(
            summaries,
            vec![
                "Coupon support",
                "Price sum",
                "sent back: Discount order wrong",
                "reports: done: Coupon UI wired",
                "@Judge fixed the rounding",
            ]
        );
        assert_eq!(
            room.feed_tail_signature(false),
            (1, Some(format!("merged-{}", holder.id)), 7, true, false,)
        );
    }

    #[test]
    fn inline_decisions_discover_proposals_numbered_inquiries_failures_items_standstills_and_conflict_landings()
     {
        let proj = project(1, "shop-web");
        let space = Space::in_project(id(10), proj.id);
        let now = at(100);

        let mut home = Session::new(id(300), Role::Home(space), agent(), at(1));
        home.project = Some(proj.id);

        // Two asking sessions: only the first is numbered for Alt 1..9.
        let mut ask_first = Session::new(id(301), Role::Direct, agent(), at(2));
        ask_first.project = Some(proj.id);
        ask_first.title = "Release".into();
        ask_first.state = SessionState::Asking(Dialog::Approval);

        let mut ask_second = Session::new(id(302), Role::Direct, agent(), at(3));
        ask_second.project = Some(proj.id);
        ask_second.title = "Deploy".into();
        ask_second.state = SessionState::Asking(Dialog::Approval);

        // Failed without retry -> decision; failed with future retry_at -> waiting (not a decision).
        let mut failed_now = Session::new(id(303), Role::Direct, agent(), at(4));
        failed_now.project = Some(proj.id);
        failed_now.state = SessionState::Idle(Some(Outcome::Failed {
            reason: "exit 137".into(),
            retry_at: None,
        }));

        let mut waiting_retry = Session::new(id(304), Role::Direct, agent(), at(5));
        waiting_retry.project = Some(proj.id);
        waiting_retry.state = SessionState::Idle(Some(Outcome::Failed {
            reason: "rate limit".into(),
            retry_at: Some(at(500)),
        }));

        let mut cannot_start = Session::new(id(305), Role::Direct, agent(), at(6));
        cannot_start.project = Some(proj.id);
        cannot_start.state = SessionState::CannotStart(Obstacle::NotInstalled("codex".into()));

        // Conflict landing -> decision with detail; merged landing -> feed notice only.
        let mut conflict_worker = Session::new(id(306), Role::Direct, agent(), at(7));
        conflict_worker.project = Some(proj.id);
        conflict_worker.verdict = Some(Verdict::Succeeded);
        conflict_worker.landing = Some(Landing {
            hurdle: Some(Hurdle::DiskFull),
            ..Landing::new(Extent::default(), at(8))
        });

        // Open item decision.
        let mut item_needs_you = Item::new(
            id(400),
            1,
            "Pick schema".into(),
            String::new(),
            space,
            at(9),
        );
        item_needs_you
            .ask(
                Decision {
                    question: "Use UUIDv7?".into(),
                    ..Decision::default()
                },
                at(10),
            )
            .unwrap();

        // Halted mission with standstill -> decision; user-stopped mission without standstill -> no Room list card.
        let goal = Item::new(id(401), 2, "Checkout".into(), String::new(), space, at(1));
        let terms = Terms {
            goal: goal.id,
            formation: Formation::Swarm,
            limits: MissionLimits {
                turns: Some(0),
                ..MissionLimits::default()
            },
            duties: Vec::new(),
            team: None,
            brief: None,
            script: None,
            args: Default::default(),
        };
        let mut halted_mission =
            Mission::new(id(500), space, home.id, terms.clone(), worktree(), at(11));
        halted_mission.begin_turn(at(12));

        let mut user_paused_mission = Mission::new(
            id(501),
            space,
            home.id,
            Terms {
                limits: MissionLimits::default(),
                ..terms.clone()
            },
            worktree(),
            at(13),
        );
        user_paused_mission.stop(at(14));

        // Open proposal.
        let proposal = Proposal {
            id: id(600),
            space,
            session: home.id,
            terms,
            hurdle: None,
            since: at(15),
        };

        let inquiry = |tag: &str| Live {
            inquiries: vec![Inquiry {
                id: InquiryId(tag.into()),
                subject: Subject::Tool {
                    call: ToolCall {
                        id: tag.into(),
                        kind: ToolKind::Run,
                        title: "npm publish".into(),
                        input: String::new(),
                        changes: Vec::new(),
                    },
                    reason: None,
                    approvals: vec![Approval {
                        id: "once".into(),
                        effect: Effect::AllowOnce,
                        scope: None,
                    }],
                },
            }],
            ..Live::default()
        };
        let live_first = inquiry("q1");
        let live_second = inquiry("q2");

        let wb = Workbench {
            projects: vec![proj.clone()],
            sessions: vec![
                home,
                ask_first.clone(),
                ask_second.clone(),
                failed_now.clone(),
                waiting_retry,
                cannot_start.clone(),
                conflict_worker.clone(),
            ],
            items: vec![item_needs_you.clone(), goal],
            missions: vec![halted_mission.clone(), user_paused_mission],
            proposals: vec![proposal.clone()],
            ..Workbench::default()
        };

        let mut talks = HashMap::new();
        talks.insert(ask_first.id, SessionLook::new(&[], &live_first));
        talks.insert(ask_second.id, SessionLook::new(&[], &live_second));

        let room = ProjectRoom::of(
            proj.id,
            &wb,
            |sid| talks.get(&sid).copied(),
            now,
            Language::EN,
        );

        assert_eq!(room.sign, Some(Sign::NeedsYou));
        assert_eq!(room.decisions.len(), 8, "{:#?}", room.decisions);
        assert!(matches!(room.decisions[0], RoomDecision::Proposal(pid) if pid == proposal.id));
        assert!(matches!(
            &room.decisions[1],
            RoomDecision::Inquiry { session, numbered: true, .. } if *session == ask_first.id
        ));
        assert!(matches!(
            &room.decisions[2],
            RoomDecision::Inquiry { session, numbered: false, .. } if *session == ask_second.id
        ));
        assert!(matches!(room.decisions[3], RoomDecision::Session(sid) if sid == failed_now.id));
        assert!(matches!(room.decisions[4], RoomDecision::Session(sid) if sid == cannot_start.id));
        assert!(
            matches!(room.decisions[5], RoomDecision::Item(item) if item.id == item_needs_you.id)
        );
        assert!(
            matches!(room.decisions[6], RoomDecision::Mission(mid) if mid == halted_mission.id)
        );
        assert!(matches!(
            &room.decisions[7],
            RoomDecision::Landing { session, detail: Some(detail) }
                if *session == conflict_worker.id && detail.contains("disk is full")
        ));
    }

    #[test]
    fn spectator_roles_deduplicates_concurrent_home_lines_by_bot_while_keeping_distinct_workers() {
        let proj = project(1, "shop-web");
        let jacob_id: BotId = id(11);
        let frank_id: BotId = id(12);
        let jacob_space = Space::in_project(jacob_id, proj.id);
        let frank_space = Space::in_project(frank_id, proj.id);

        let mut jacob_line_1 = Session::new(id(701), Role::Home(jacob_space), agent(), at(1));
        jacob_line_1.project = Some(proj.id);
        jacob_line_1.position = Some("Tech lead".into());
        jacob_line_1.portrait = Some(Portrait::Drawn(Character::Person(Person::Chef)));

        let mut jacob_line_2 = Session::new(id(702), Role::Home(jacob_space), agent(), at(2));
        jacob_line_2.project = Some(proj.id);
        jacob_line_2.position = Some("Tech lead".into());
        jacob_line_2.portrait = Some(Portrait::Drawn(Character::Person(Person::Chef)));

        let mut frank_line = Session::new(id(703), Role::Home(frank_space), agent(), at(3));
        frank_line.project = Some(proj.id);
        frank_line.position = Some("Tech lead".into());
        frank_line.portrait = Some(Portrait::Drawn(Character::Person(Person::Elder)));

        let bots = vec![
            Bot {
                id: jacob_id,
                name: "Jacob".into(),
                position: "Tech lead".into(),
                job: String::new(),
                portrait: Portrait::Drawn(Character::Person(Person::Chef)),
                agent: agent(),
                mode: None,
                permission: PermissionMode::Ask,
                paused: false,
                paused_in: Default::default(),
                browser: false,
                template: Some("tech-lead".into()),
            },
            Bot {
                id: frank_id,
                name: "Frank".into(),
                position: "Tech lead".into(),
                job: String::new(),
                portrait: Portrait::Drawn(Character::Person(Person::Elder)),
                agent: agent(),
                mode: None,
                permission: PermissionMode::Ask,
                paused: false,
                paused_in: Default::default(),
                browser: false,
                template: Some("tech-lead".into()),
            },
        ];

        let home_only_wb = Workbench {
            projects: vec![proj.clone()],
            bots: bots.clone(),
            sessions: vec![
                jacob_line_1.clone(),
                jacob_line_2.clone(),
                frank_line.clone(),
            ],
            ..Workbench::default()
        };
        let home_only = ProjectRoom::of(proj.id, &home_only_wb, |_| None, at(10), Language::EN);
        assert_eq!(
            home_only
                .spectator_roles
                .iter()
                .map(|s| s.id)
                .collect::<Vec<_>>(),
            vec![jacob_line_1.id, frank_line.id]
        );
        assert_eq!(
            home_only.spectator_headline(Language::EN),
            Language::EN.background_collaboration(2, 0)
        );

        let mut worker_a = Session::new(
            id(704),
            Role::Worker {
                space: jacob_space,
                item: None,
                parent: Some(jacob_line_1.id),
            },
            agent(),
            at(4),
        );
        worker_a.project = Some(proj.id);
        worker_a.position = Some("Engineer".into());
        worker_a.portrait = Some(Portrait::Drawn(Character::Person(Person::Astronaut)));

        let mut worker_b = Session::new(
            id(705),
            Role::Worker {
                space: jacob_space,
                item: None,
                parent: Some(jacob_line_2.id),
            },
            agent(),
            at(5),
        );
        worker_b.project = Some(proj.id);
        worker_b.position = Some("Reviewer".into());
        worker_b.portrait = Some(Portrait::Drawn(Character::Person(Person::Witch)));

        let with_workers_wb = Workbench {
            projects: vec![proj.clone()],
            bots,
            sessions: vec![
                jacob_line_1,
                jacob_line_2,
                frank_line,
                worker_a.clone(),
                worker_b.clone(),
            ],
            ..Workbench::default()
        };
        let with_workers =
            ProjectRoom::of(proj.id, &with_workers_wb, |_| None, at(10), Language::EN);
        assert_eq!(
            with_workers
                .spectator_roles
                .iter()
                .map(|s| s.id)
                .collect::<Vec<_>>(),
            vec![worker_a.id, worker_b.id]
        );
    }
}
