//! Names written with `@` in a post or message: whom they mean, and who can be named. Also where
//! the addresses in a text are.

use std::{cmp::Reverse, ops::Range};

use mia_domain::{
    Board, BotId, BotTemplate, Duty, Leads, Mission, MissionSettings, Named, Party, ProjectId,
    SessionId, Space, TemplateSettings, Workbench,
};

use crate::{Language, completion::MentionCandidate};

/// One `@` mention found in text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mention {
    pub range: Range<usize>,
    pub session: Option<SessionId>,
    pub named: Named,
}

struct Candidate {
    name: String,
    session: Option<SessionId>,
    named: Named,
    priority: u8,
}

/// Finds `@` mentions of everybody, members, the bot, or duties on the board of `mission`.
pub fn board_mentions(
    text: &str,
    mission: &Mission,
    workbench: &Workbench,
    l: Language,
) -> Vec<Mention> {
    if !text.contains('@') {
        return Vec::new();
    }
    let mut candidates = Vec::new();
    for word in ["everybody", "all", "全体", "全體", "全員", "全员"] {
        candidates.push(Candidate {
            name: word.into(),
            session: None,
            named: Named::Everybody,
            priority: 0,
        });
    }

    for member in &mission.members {
        let Some(session) = workbench.session(member.session).filter(|s| !s.archived) else {
            continue;
        };
        let is_replaced = mission
            .members
            .iter()
            .any(|other| other.takes_over == Some(member.session));
        candidates.push(Candidate {
            name: l.session(session, workbench),
            session: Some(member.session),
            named: Named::One(Party::Worker(member.session)),
            priority: if is_replaced { 2 } else { 0 },
        });
    }

    let owner = workbench.mission_owner_session(mission).map(|it| it.id);
    if let Some(bot) = workbench.bot(mission.space.bot) {
        let owner_party = mission.owner_party();
        for name in [
            bot.name.clone(),
            l.bot(bot),
            l.party(owner_party, workbench),
        ] {
            candidates.push(Candidate {
                name,
                session: owner,
                named: Named::One(owner_party),
                priority: 1,
            });
        }
    }

    let own = &mission.terms.duties;
    let duties = [Duty::Lead].into_iter().chain(mission.duties());
    for duty in duties {
        let active_member = mission.members.iter().find(|member| {
            member.duty == duty
                && !mission
                    .members
                    .iter()
                    .any(|other| other.takes_over == Some(member.session))
        });
        let any_member =
            active_member.or_else(|| mission.members.iter().rfind(|member| member.duty == duty));
        let session = match any_member {
            Some(member) => Some(member.session),
            None if duty == Duty::Lead
                && mission.terms.formation.arrangement().lead == Leads::Bot =>
            {
                owner
            }
            None => None,
        };
        for name in [l.duty(&duty, own), duty.name(own).to_string()] {
            candidates.push(Candidate {
                name,
                session,
                named: Named::Duty(duty.clone()),
                priority: 3,
            });
        }
    }

    sort_candidates(&mut candidates);
    scan_mentions(text, &candidates)
}

/// Whether `bot_id` has an active (unarchived) Home session, or has not spawned any Home session
/// yet (lazy user-created bots). Bots whose Home sessions are all archived are excluded.
fn is_bot_mentionable(workbench: &Workbench, bot_id: BotId) -> bool {
    let mut has_any_home = false;
    for session in &workbench.sessions {
        if let mia_domain::Role::Home(sp) = session.role
            && sp.bot == bot_id
        {
            if !session.archived {
                return true;
            }
            has_any_home = true;
        }
    }
    !has_any_home
}

/// Finds `@` mentions of bots and workers (preferring those in `project`) in a conversation
/// outside a board.
pub fn general_mentions(
    text: &str,
    project: Option<ProjectId>,
    workbench: &Workbench,
    l: Language,
) -> Vec<Mention> {
    if !text.contains('@') {
        return Vec::new();
    }
    let mut candidates = Vec::new();
    for bot in &workbench.bots {
        if !is_bot_mentionable(workbench, bot.id) {
            continue;
        }
        let in_project = project.and_then(|proj| {
            let space = Space::in_project(bot.id, proj);
            workbench
                .home(space)
                .map(|home| (space, Some(home.id), 0u8))
        });
        let fallback = || {
            let without = Space::without_project(bot.id);
            if let Some(home) = workbench.home(without) {
                return Some((without, Some(home.id), 1u8));
            }
            workbench
                .sessions
                .iter()
                .find_map(|session| match session.role {
                    mia_domain::Role::Home(space) if !session.archived && space.bot == bot.id => {
                        Some((space, Some(session.id), 1u8))
                    }
                    _ => None,
                })
                .or(Some((without, None, 1u8)))
        };
        if let Some((space, home_id, priority)) = in_project.or_else(fallback) {
            for name in [bot.name.clone(), l.bot(bot)] {
                candidates.push(Candidate {
                    name,
                    session: home_id,
                    named: Named::One(Party::Bot(space)),
                    priority,
                });
            }
        }
    }
    for session in workbench.sessions.iter().rev() {
        if session.archived || !matches!(session.role, mia_domain::Role::Worker { .. }) {
            continue;
        }
        let priority = match project.is_some_and(|proj| session.in_project(proj)) {
            true => 2,
            false => 3,
        };
        for name in [session.title.clone(), l.session(session, workbench)] {
            candidates.push(Candidate {
                name,
                session: Some(session.id),
                named: Named::One(Party::Worker(session.id)),
                priority,
            });
        }
    }
    sort_candidates(&mut candidates);
    scan_mentions(text, &candidates)
}

/// Candidates offered when completing `@` on the board of `mission`.
pub fn board_mention_candidates(
    mission: &Mission,
    workbench: &Workbench,
    l: Language,
) -> Vec<MentionCandidate> {
    let mut out = Vec::new();
    let mut push_unique = |candidate: MentionCandidate| {
        let duplicate = out.iter().any(|existing: &MentionCandidate| {
            existing.handle.eq_ignore_ascii_case(&candidate.handle)
        });
        if !duplicate && !candidate.handle.trim().is_empty() {
            out.push(candidate);
        }
    };

    let own = &mission.terms.duties;
    for replaced_pass in [false, true] {
        for member in &mission.members {
            let is_replaced = mission
                .members
                .iter()
                .any(|other| other.takes_over == Some(member.session));
            if is_replaced != replaced_pass {
                continue;
            }
            let Some(session) = workbench.session(member.session).filter(|s| !s.archived) else {
                continue;
            };
            let title = l.session(session, workbench);
            push_unique(MentionCandidate {
                handle: title.clone(),
                label: title,
                detail: Some(l.duty(&member.duty, own)),
                portrait: Some(member.portrait),
            });
        }
        if !replaced_pass {
            if let Some(bot) = workbench.bot(mission.space.bot) {
                let name = l.bot(bot);
                let detail =
                    (!bot.position.trim().is_empty()).then(|| bot.position.trim().to_owned());
                push_unique(MentionCandidate {
                    handle: name.clone(),
                    label: name,
                    detail,
                    portrait: Some(bot.portrait),
                });
            }
            for duty in [Duty::Lead].into_iter().chain(mission.duties()) {
                let label = l.duty(&duty, own);
                push_unique(MentionCandidate {
                    handle: label.clone(),
                    label,
                    detail: None,
                    portrait: None,
                });
            }
            push_unique(MentionCandidate {
                handle: "everybody".into(),
                label: l.to_everybody().into(),
                detail: None,
                portrait: None,
            });
        }
    }

    out
}

/// Candidates offered when completing `@` in a Project Room or `Start`: active auto-spawned bots
/// in `project` first, followed by all effective role templates (built-ins and custom).
pub fn project_room_mention_candidates(
    project: Option<ProjectId>,
    workbench: &Workbench,
    l: Language,
) -> Vec<MentionCandidate> {
    let mut out = Vec::new();
    let mut push_unique = |candidate: MentionCandidate| {
        let duplicate = out.iter().any(|existing: &MentionCandidate| {
            existing.handle.eq_ignore_ascii_case(&candidate.handle)
        });
        if !candidate.handle.trim().is_empty() && !duplicate {
            out.push(candidate);
        }
    };

    if let Some(proj) = project {
        for session in workbench.project_sessions(proj).into_iter().rev() {
            let title = l.session(session, workbench);
            let detail = session
                .template
                .as_deref()
                .and_then(|id| l.builtin_position(id).map(str::to_owned))
                .or_else(|| {
                    session
                        .position
                        .as_deref()
                        .map(str::trim)
                        .filter(|it| !it.is_empty())
                        .map(str::to_owned)
                })
                .or_else(|| {
                    session
                        .bot()
                        .and_then(|id| workbench.bot(id))
                        .map(|bot| bot.position.trim().to_owned())
                        .filter(|it| !it.is_empty())
                });
            let portrait = session.portrait.or_else(|| {
                workbench
                    .mission_of(session.id)
                    .and_then(|m| m.member(session.id))
                    .map(|m| m.portrait)
            });
            push_unique(MentionCandidate {
                handle: title.clone(),
                label: title,
                detail,
                portrait,
            });
        }
    }

    let own_duties = workbench
        .part::<MissionSettings>(MissionSettings::NAME)
        .duties;
    let templates = enabled_templates(workbench, l);
    for template in templates {
        let duty = l.duty(&template.duty, &own_duties);
        push_unique(MentionCandidate {
            handle: template.position.clone(),
            label: template.position,
            detail: Some(duty),
            portrait: None,
        });
    }

    out
}

/// Finds `@` mentions of active project bots and role templates in a Project Room message.
pub fn project_room_mentions(
    text: &str,
    project: ProjectId,
    workbench: &Workbench,
    l: Language,
) -> Vec<Mention> {
    if !text.contains('@') {
        return Vec::new();
    }
    let mut candidates = Vec::new();
    let project_sessions = workbench.project_sessions(project);
    for session in project_sessions.iter().copied().rev() {
        let named = match session.role {
            mia_domain::Role::Home(space) => Named::One(Party::Bot(space)),
            _ => Named::One(Party::Worker(session.id)),
        };
        for name in [session.title.clone(), l.session(session, workbench)] {
            candidates.push(Candidate {
                name,
                session: Some(session.id),
                named: named.clone(),
                priority: 0,
            });
        }
    }

    let templates = enabled_templates(workbench, l);
    for template in templates {
        let matching_session = project_sessions.iter().copied().rfind(|s| {
            s.template.as_deref() == Some(template.id.as_str())
                || s.position.as_deref() == Some(template.position.as_str())
        });
        for name in [template.position, template.id] {
            candidates.push(Candidate {
                name,
                session: matching_session.map(|s| s.id),
                named: Named::Duty(template.duty.clone()),
                priority: 1,
            });
        }
    }

    sort_candidates(&mut candidates);
    scan_mentions(text, &candidates)
}

/// Candidates offered when completing `@` in a conversation or message chain.
pub fn general_mention_candidates(
    project: Option<ProjectId>,
    space: Option<Space>,
    prioritized: &[Party],
    workbench: &Workbench,
    l: Language,
) -> Vec<MentionCandidate> {
    let mut out = Vec::new();
    let mut push_unique = |candidate: MentionCandidate| {
        let duplicate = out.iter().any(|existing: &MentionCandidate| {
            existing.handle.eq_ignore_ascii_case(&candidate.handle)
        });
        if !candidate.handle.trim().is_empty() && !duplicate {
            out.push(candidate);
        }
    };

    for &party in prioritized {
        match party {
            Party::Bot(bot_space) => {
                if is_bot_mentionable(workbench, bot_space.bot)
                    && let Some(bot) = workbench.bot(bot_space.bot)
                {
                    let name = l.bot(bot);
                    let detail =
                        (!bot.position.trim().is_empty()).then(|| bot.position.trim().to_owned());
                    push_unique(MentionCandidate {
                        handle: name.clone(),
                        label: name,
                        detail,
                        portrait: Some(bot.portrait),
                    });
                }
            }
            Party::Session(session_id) => {
                if let Some(session) = workbench.session(session_id).filter(|s| !s.archived)
                    && let Some(bot_id) = session.bot()
                    && is_bot_mentionable(workbench, bot_id)
                    && let Some(bot) = workbench.bot(bot_id)
                {
                    let name = l.bot(bot);
                    let detail =
                        (!bot.position.trim().is_empty()).then(|| bot.position.trim().to_owned());
                    push_unique(MentionCandidate {
                        handle: name.clone(),
                        label: name,
                        detail,
                        portrait: Some(bot.portrait),
                    });
                }
            }
            Party::Worker(session_id) => {
                if let Some(session) = workbench.session(session_id).filter(|s| !s.archived) {
                    let title = l.session(session, workbench);
                    let detail = session
                        .bot()
                        .and_then(|id| workbench.bot(id))
                        .map(|bot| l.bot(bot));
                    push_unique(MentionCandidate {
                        handle: title.clone(),
                        label: title,
                        detail,
                        portrait: workbench.portrait_of(party),
                    });
                }
            }
        }
    }

    for in_same_project in [true, false] {
        for bot in &workbench.bots {
            if !is_bot_mentionable(workbench, bot.id) {
                continue;
            }
            let has_in_project = project
                .is_some_and(|proj| workbench.home(Space::in_project(bot.id, proj)).is_some());
            if in_same_project != (project.is_none() || has_in_project) {
                continue;
            }
            let name = l.bot(bot);
            let detail = (!bot.position.trim().is_empty()).then(|| bot.position.trim().to_owned());
            push_unique(MentionCandidate {
                handle: name.clone(),
                label: name,
                detail,
                portrait: Some(bot.portrait),
            });
        }
    }

    for tier in 0..3 {
        for session in workbench.sessions.iter().rev() {
            if session.archived || !session.has_open_job() {
                continue;
            }
            let matches_tier = match tier {
                0 => space.is_some() && session.space() == space,
                1 => project.is_some_and(|proj| session.in_project(proj)),
                _ => true,
            };
            if !matches_tier {
                continue;
            }
            let title = l.session(session, workbench);
            let detail = session
                .bot()
                .and_then(|id| workbench.bot(id))
                .map(|bot| l.bot(bot));
            push_unique(MentionCandidate {
                handle: title.clone(),
                label: title,
                detail,
                portrait: workbench.portrait_of(Party::Worker(session.id)),
            });
        }
    }

    out
}

/// Whom a user post written in the board composer wakes: whoever is `@`-named and still listens on
/// `board`, or `Named::Everybody` when nobody specific is named.
pub fn composer_targets(
    text: &str,
    board: &Board<'_>,
    workbench: &Workbench,
    l: Language,
) -> Vec<Named> {
    let mission = board.mission();
    let there = board.there();
    let successor = |party: Party| {
        let next = |current| {
            mission
                .members
                .iter()
                .find(|it| it.takes_over.map(Party::Worker) == Some(current))
                .map(|it| Party::Worker(it.session))
        };
        std::iter::successors(Some(party), |p| next(*p))
            .last()
            .unwrap_or(party)
    };
    let is_listening = |named: &Named| match named {
        Named::Everybody => true,
        Named::One(one) => {
            let target = successor(*one);
            there.contains(&target)
        }
        Named::Duty(duty) => there.iter().any(|party| match *party {
            Party::Bot(space) => {
                space == mission.space
                    && mission.terms.formation.arrangement().lead == Leads::Bot
                    && *duty == Duty::Lead
            }
            Party::Session(session) => {
                mission.session == Some(session)
                    && mission.terms.formation.arrangement().lead == Leads::Bot
                    && *duty == Duty::Lead
            }
            Party::Worker(session) => mission
                .member(session)
                .is_some_and(|member| member.duty == *duty),
        }),
    };

    let mut targets = Vec::new();
    for mention in board_mentions(text, mission, workbench, l) {
        if !is_listening(&mention.named) {
            continue;
        }
        if mention.named == Named::Everybody {
            return vec![Named::Everybody];
        }
        if !targets.contains(&mention.named) {
            targets.push(mention.named);
        }
    }
    if targets.is_empty() {
        targets.push(Named::Everybody);
    }
    targets
}

fn enabled_templates(workbench: &Workbench, l: Language) -> Vec<BotTemplate> {
    let settings: TemplateSettings = workbench.part(TemplateSettings::NAME);
    l.effective_enabled_templates(&settings)
}

fn sort_candidates(candidates: &mut Vec<Candidate>) {
    candidates.retain(|it| !it.name.trim().is_empty());
    candidates.sort_by_key(|it| {
        (
            Reverse(it.name.chars().count()),
            Reverse(it.name.len()),
            it.priority,
        )
    });
}

fn scan_mentions(text: &str, candidates: &[Candidate]) -> Vec<Mention> {
    if candidates.is_empty() {
        return Vec::new();
    }
    let protected = protected_ranges(text);
    let mut found = Vec::new();
    let mut cursor = 0;
    for (at, _) in text.match_indices('@') {
        if at < cursor || protected.iter().any(|range| range.contains(&at)) {
            continue;
        }
        let prev = text[..at].chars().next_back();
        if prev.is_some_and(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '@') {
            continue;
        }
        let after = &text[at + 1..];
        for candidate in candidates {
            let Some(matched_len) = starts_with_ignore_case(after, &candidate.name) else {
                continue;
            };
            let end = at + 1 + matched_len;
            if protected
                .iter()
                .any(|range| range.start < end && end <= range.end)
            {
                continue;
            }
            let last_char = after[..matched_len].chars().next_back();
            let next_char = after[matched_len..].chars().next();
            if last_char.is_some_and(|ch| ch.is_ascii_alphanumeric() || ch == '_')
                && next_char.is_some_and(|ch| ch.is_ascii_alphanumeric() || ch == '_')
            {
                continue;
            }
            found.push(Mention {
                range: at..end,
                session: candidate.session,
                named: candidate.named.clone(),
            });
            cursor = end;
            break;
        }
    }
    found
}

fn starts_with_ignore_case(haystack: &str, needle: &str) -> Option<usize> {
    let mut h_chars = haystack.char_indices();
    for n_ch in needle.chars() {
        let (_, h_ch) = h_chars.next()?;
        if h_ch != n_ch && !h_ch.eq_ignore_ascii_case(&n_ch) {
            return None;
        }
    }
    Some(match h_chars.next() {
        Some((idx, _)) => idx,
        None => haystack.len(),
    })
}

/// Ranges of fenced code blocks, inline code spans and Markdown links inside which `@` is left
/// untouched.
pub fn protected_ranges(text: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    let mut line_start = true;
    while i < bytes.len() {
        if line_start {
            let mut j = i;
            while j < bytes.len() && bytes[j] == b' ' && j - i < 3 {
                j += 1;
            }
            if j + 3 <= bytes.len() && (&bytes[j..j + 3] == b"```" || &bytes[j..j + 3] == b"~~~") {
                let fence = bytes[j];
                let mut fence_len = 0;
                while j + fence_len < bytes.len() && bytes[j + fence_len] == fence {
                    fence_len += 1;
                }
                let start = i;
                i = j + fence_len;
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                let mut closed = bytes.len();
                while i < bytes.len() {
                    i += 1;
                    let mut k = i;
                    while k < bytes.len() && bytes[k] == b' ' && k - i < 3 {
                        k += 1;
                    }
                    let mut close_len = 0;
                    while k + close_len < bytes.len() && bytes[k + close_len] == fence {
                        close_len += 1;
                    }
                    while i < bytes.len() && bytes[i] != b'\n' {
                        i += 1;
                    }
                    if close_len >= fence_len {
                        closed = (i + 1).min(bytes.len());
                        i = closed;
                        break;
                    }
                }
                ranges.push(start..closed);
                line_start = true;
                continue;
            }
        }

        match bytes[i] {
            b'\n' => {
                line_start = true;
                i += 1;
            }
            b'`' => {
                line_start = false;
                let start = i;
                let mut ticks = 0;
                while i + ticks < bytes.len() && bytes[i + ticks] == b'`' {
                    ticks += 1;
                }
                i += ticks;
                let mut closed = None;
                while i < bytes.len() {
                    if bytes[i] == b'`' {
                        let mut end_ticks = 0;
                        while i + end_ticks < bytes.len() && bytes[i + end_ticks] == b'`' {
                            end_ticks += 1;
                        }
                        i += end_ticks;
                        if end_ticks == ticks {
                            closed = Some(i);
                            break;
                        }
                    } else {
                        i += 1;
                    }
                }
                if let Some(end) = closed {
                    ranges.push(start..end);
                } else {
                    i = start + ticks;
                }
            }
            b'[' => {
                line_start = false;
                let start = if i > 0 && bytes[i - 1] == b'!' {
                    i - 1
                } else {
                    i
                };
                if let Some(close_bracket) = text[i + 1..].find(']').map(|off| i + 1 + off)
                    && bytes.get(close_bracket + 1) == Some(&b'(')
                    && let Some(close_paren) = text[close_bracket + 2..]
                        .find(')')
                        .map(|off| close_bracket + 2 + off)
                {
                    ranges.push(start..close_paren + 1);
                    i = close_paren + 1;
                    continue;
                }
                i += 1;
            }
            _ => {
                line_start = false;
                i += 1;
            }
        }
    }
    ranges.extend(links(text));
    ranges
}

/// Where the addresses in a text are.
pub fn links(text: &str) -> Vec<Range<usize>> {
    let mut links = Vec::new();
    let mut from = 0;
    while let Some(at) = ["https://", "http://"]
        .iter()
        .filter_map(|it| text[from..].find(it))
        .min()
    {
        let begin = from + at;
        let rest = &text[begin..];
        let end =
            rest.find(|it: char| it.is_whitespace() || "<>\"，。；：！？）】」”".contains(it));
        let link = &rest[..end.unwrap_or(rest.len())];
        // What ends a sentence is no part of it.
        let link = link.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '\'']);
        from = begin + link.len();
        links.push(begin..from);
    }
    links
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use jiff::Timestamp;
    use mia_domain::{
        AgentChoice, AgentId, Appointment, Bot, CommitId, Duty, Formation, Item, Member, Mission,
        MissionLimits, Named, Outcome, Party, PermissionMode, Portrait, Role, Selection, Session,
        SessionState, Space, Terms, Verdict, Workbench, Worktree,
    };
    use uuid::Uuid;

    use super::{
        board_mentions, composer_targets, general_mention_candidates, general_mentions, links,
        project_room_mention_candidates, project_room_mentions,
    };
    use crate::Language;

    fn id<T: From<Uuid>>(n: u128) -> T {
        Uuid::from_u128(n).into()
    }

    fn sample_board() -> Workbench {
        let agent = AgentChoice {
            agent: AgentId("claude".into()),
            selection: Selection::default(),
        };
        let space = Space::without_project(id(1));
        let now = Timestamp::UNIX_EPOCH;
        let worktree = Worktree {
            repository: PathBuf::from("/work/shop/.git"),
            path: PathBuf::from("/work/shop/coupons"),
            folder: PathBuf::from("/work/shop/coupons"),
            branch: "mia/coupons".into(),
            start: CommitId("abc".into()),
            target: Some("main".into()),
            left_out: 0,
        };
        let terms = Terms {
            goal: id(10),
            formation: Formation::Swarm,
            limits: MissionLimits::default(),
            duties: Vec::new(),
            team: None,
            brief: None,
            script: None,
            args: Default::default(),
            permission: None,
        };
        let mut mission = Mission::new(id(10), space, id(100), terms, worktree, now);
        let worker = |n: u128, title: &str, state: SessionState| Session {
            title: title.into(),
            state,
            ..Session::new(
                id(n),
                Role::Worker {
                    space,
                    item: Some(id(10)),
                    parent: None,
                },
                agent.clone(),
                now,
            )
        };
        let home = Session::new(id(100), Role::Home(space), agent.clone(), now);
        let portrait = Portrait::for_new_bot(None, &[]);
        for (n, duty) in [(1, Duty::Build), (2, Duty::Build), (3, Duty::Review)] {
            mission.members.push(Member {
                session: id(n),
                duty,
                portrait,
                takes_over: None,
                appointment: Appointment::default(),
            });
        }
        let mut closed_end = worker(1, "End", SessionState::Idle(Some(Outcome::Completed)));
        closed_end.verdict = Some(Verdict::Succeeded);
        Workbench {
            bots: vec![Bot {
                id: id(1),
                name: "Celia".into(),
                position: String::new(),
                job: String::new(),
                portrait,
                agent: agent.clone(),
                mode: None,
                permission: PermissionMode::Ask,
                paused: false,
                paused_in: Default::default(),
                browser: false,
                template: None,
            }],
            sessions: vec![
                home,
                closed_end,
                worker(2, "End to end", SessionState::Working),
                worker(3, "Prices", SessionState::Working),
            ],
            items: vec![Item::new(
                id(10),
                10,
                "Coupons".into(),
                String::new(),
                space,
                now,
            )],
            missions: vec![mission],
            ..Workbench::default()
        }
    }

    #[test]
    fn mentions_match_the_longest_known_name_and_skip_code_and_addresses() {
        let workbench = sample_board();
        let mission = &workbench.missions[0];
        let text = "@everybody ping @End to end and @Prices, ignore dev@Prices.io, `@Prices` and [link @Prices](https://example.com), ask @Review";
        let found = board_mentions(text, mission, &workbench, Language::EN);
        let slices: Vec<_> = found.iter().map(|it| &text[it.range.clone()]).collect();
        assert_eq!(slices, ["@everybody", "@End to end", "@Prices", "@Review"]);
        assert_eq!(found[0].session, None);
        assert_eq!(found[1].session, Some(id(2)));
        assert_eq!(found[2].session, Some(id(3)));
        assert_eq!(found[3].session, Some(id(3)));

        let board = workbench.board(id(10)).unwrap();
        assert_eq!(
            composer_targets(
                "Plain update without mentions",
                &board,
                &workbench,
                Language::EN
            ),
            vec![Named::Everybody]
        );
        assert_eq!(
            composer_targets("@Prices check line 48", &board, &workbench, Language::EN),
            vec![Named::One(Party::Worker(id(3)))]
        );
        // Member 1 ("End") has completed its job and no longer listens, so naming it falls back cleanly.
        assert_eq!(
            composer_targets("@End thanks", &board, &workbench, Language::EN),
            vec![Named::Everybody]
        );
    }

    #[test]
    fn general_mentions_prefer_the_same_project_and_include_workers() {
        let mut workbench = sample_board();
        let shop = id(50);
        let in_shop = Space::in_project(id(1), shop);
        let agent = workbench.bots[0].agent.clone();
        let now = Timestamp::UNIX_EPOCH;
        let mut shop_home = Session::new(id(101), Role::Home(in_shop), agent.clone(), now);
        shop_home.project = Some(shop);
        let mut shop_worker = Session::new(
            id(102),
            Role::Worker {
                space: in_shop,
                item: None,
                parent: None,
            },
            agent,
            now,
        );
        shop_worker.project = Some(shop);
        shop_worker.title = "Prices".into();
        workbench.sessions.push(shop_home);
        workbench.sessions.push(shop_worker);

        let text = "Ask @Celia and @Prices, or @End to end";
        let in_project = general_mentions(text, Some(shop), &workbench, Language::EN);
        let sessions: Vec<_> = in_project.iter().map(|it| it.session).collect();
        assert_eq!(sessions, [Some(id(101)), Some(id(102)), Some(id(2))]);

        let outside = general_mentions(text, None, &workbench, Language::EN);
        assert_eq!(outside[0].session, Some(id(100)));
    }

    #[test]
    fn mentions_work_inside_cjk_prose_and_leave_bare_addresses_alone() {
        let workbench = sample_board();
        let mission = &workbench.missions[0];
        let board = workbench.board(id(10)).unwrap();

        let cjk = "请@Prices看一下，これは@Celiaに任せる；看 https://example.com/@Celia/spec 和 <https://npmjs.com/package/@Prices>";
        let found = board_mentions(cjk, mission, &workbench, Language::ZH_HANS);
        let slices: Vec<_> = found.iter().map(|it| &cjk[it.range.clone()]).collect();
        assert_eq!(slices, ["@Prices", "@Celia"]);

        for (text, language, tag) in [
            ("請@Prices確認，並通知@全體", Language::ZH_HANT, "@全體"),
            ("@Prices でも@全員に知らせる", Language::JA, "@全員"),
            ("请@Prices同步给@全员", Language::ZH_HANS, "@全员"),
        ] {
            let found = board_mentions(text, mission, &workbench, language);
            let slices: Vec<_> = found.iter().map(|it| &text[it.range.clone()]).collect();
            assert_eq!(slices, ["@Prices", tag], "{text}");
            assert_eq!(found[1].named, Named::Everybody);
            assert_eq!(found[1].session, None);
            assert_eq!(
                composer_targets(text, &board, &workbench, language),
                vec![Named::Everybody]
            );
        }
    }

    #[test]
    fn archived_sessions_and_projectless_homes_never_leak_into_mentions_or_candidates() {
        let mut workbench = sample_board();
        let shop = id(50);
        let portrait = workbench.bots[0].portrait;
        let agent = workbench.bots[0].agent.clone();
        let now = Timestamp::UNIX_EPOCH;

        // Projectless Home for Celia must not leak into shop's Project Room even if `project` is set.
        workbench.sessions[0].project = Some(shop);

        // Archived auto-generated project bot + archived worker in `shop`.
        let ghost_bot_id = id(9);
        workbench.bots.push(Bot {
            id: ghost_bot_id,
            name: "GhostLead".into(),
            position: "Engineer".into(),
            job: String::new(),
            portrait,
            agent: agent.clone(),
            mode: None,
            permission: PermissionMode::Ask,
            paused: false,
            paused_in: Default::default(),
            browser: false,
            template: None,
        });
        let ghost_space = Space::in_project(ghost_bot_id, shop);
        let mut archived_home = Session {
            title: "GhostLead".into(),
            project: Some(shop),
            position: Some("Engineer".into()),
            template: Some("builder".into()),
            archived: true,
            ..Session::new(id(201), Role::Home(ghost_space), agent.clone(), now)
        };
        archived_home.portrait = Some(portrait);

        let archived_worker = Session {
            title: "GhostWorker".into(),
            project: Some(shop),
            state: SessionState::Working,
            archived: true,
            ..Session::new(
                id(202),
                Role::Worker {
                    space: ghost_space,
                    item: None,
                    parent: None,
                },
                agent.clone(),
                now,
            )
        };

        // Active specialist worker in `shop`.
        let active_worker = Session {
            title: "LiveWorker".into(),
            project: Some(shop),
            state: SessionState::Working,
            ..Session::new(
                id(203),
                Role::Worker {
                    space: Space::in_project(id(1), shop),
                    item: None,
                    parent: None,
                },
                agent,
                now,
            )
        };

        workbench
            .sessions
            .extend([archived_home, archived_worker, active_worker]);

        // 1. Project Room / Start autocomplete candidates:
        let room_candidates: Vec<_> =
            project_room_mention_candidates(Some(shop), &workbench, Language::EN)
                .into_iter()
                .map(|c| c.handle)
                .collect();
        assert!(room_candidates.contains(&"LiveWorker".to_owned()));
        assert!(
            !room_candidates.contains(&"GhostLead".to_owned()),
            "{room_candidates:?}"
        );
        assert!(
            !room_candidates.contains(&"GhostWorker".to_owned()),
            "{room_candidates:?}"
        );
        assert!(
            !room_candidates.contains(&"Celia".to_owned()),
            "projectless Home must not leak into project room candidates: {room_candidates:?}"
        );

        // 2. Project Room mention links:
        let room_text = "Ping @GhostLead @GhostWorker @Celia @LiveWorker @Engineer";
        let room_found = project_room_mentions(room_text, shop, &workbench, Language::EN);
        let room_slices: Vec<_> = room_found
            .iter()
            .map(|m| (&room_text[m.range.clone()], m.session))
            .collect();
        assert_eq!(
            room_slices,
            vec![("@LiveWorker", Some(id(203))), ("@Engineer", None)]
        );

        // 3. General conversation mention links (both in-project and projectless):
        let gen_text = "Ask @GhostLead or @GhostWorker or @LiveWorker";
        for scope in [Some(shop), None] {
            let gen_found = general_mentions(gen_text, scope, &workbench, Language::EN);
            let gen_slices: Vec<_> = gen_found
                .iter()
                .map(|m| (&gen_text[m.range.clone()], m.session))
                .collect();
            assert_eq!(gen_slices, vec![("@LiveWorker", Some(id(203)))]);
        }

        // 4. General conversation / message chain autocomplete candidates:
        let prioritized = [Party::Bot(ghost_space), Party::Worker(id(202))];
        let gen_candidates: Vec<_> = general_mention_candidates(
            Some(shop),
            Some(ghost_space),
            &prioritized,
            &workbench,
            Language::EN,
        )
        .into_iter()
        .map(|c| c.handle)
        .collect();
        assert!(gen_candidates.contains(&"LiveWorker".to_owned()));
        assert!(
            !gen_candidates.contains(&"GhostLead".to_owned()),
            "{gen_candidates:?}"
        );
        assert!(
            !gen_candidates.contains(&"GhostWorker".to_owned()),
            "{gen_candidates:?}"
        );
    }

    #[test]
    fn disabled_builtin_templates_are_excluded_from_room_mentions_and_candidates() {
        let mut workbench = sample_board();
        let shop = id(50);
        let mut settings = mia_domain::TemplateSettings::default();
        settings.set_enabled("frontend-engineer", false);
        workbench.settings.insert(
            mia_domain::TemplateSettings::NAME.into(),
            serde_json::to_value(settings).unwrap(),
        );

        let handles: Vec<_> = project_room_mention_candidates(Some(shop), &workbench, Language::EN)
            .into_iter()
            .map(|c| c.handle)
            .collect();
        assert!(handles.contains(&"Backend engineer".to_owned()));
        assert!(
            !handles.contains(&"Frontend engineer".to_owned()),
            "disabled built-in must stay out of mention candidates: {handles:?}"
        );

        let text = "Ask @Frontend engineer and @Backend engineer";
        let found = project_room_mentions(text, shop, &workbench, Language::EN);
        let slices: Vec<_> = found.iter().map(|m| &text[m.range.clone()]).collect();
        assert_eq!(slices, vec!["@Backend engineer"]);
    }

    #[test]
    fn an_address_ends_where_the_sentence_goes_on() {
        for (text, expected) in [
            ("no address here: https", &[][..]),
            (
                "See https://example.com/a?b=c#d.",
                &["https://example.com/a?b=c#d"],
            ),
            ("(http://localhost:3000), then", &["http://localhost:3000"]),
            (
                "看 https://example.com/路径，还有https://example.org",
                &["https://example.com/路径", "https://example.org"],
            ),
        ] {
            let found: Vec<_> = links(text).into_iter().map(|link| &text[link]).collect();
            assert_eq!(found, expected, "{text}");
        }
    }
}
