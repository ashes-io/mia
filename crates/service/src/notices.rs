//! Tells the desktop when something begins to need the user while they do not look at mia. Nothing
//! else is worth calling them for.

use std::time::{Duration, Instant};

use jiff::Timestamp;
use mia_domain::{BotId, Matter, Need, NoticeSettings, Role, Session, Workbench};
use mia_language::{Language, joined};
use serde::Deserialize as _;

/// What begins to need the user within this time is told at once.
const TOGETHER: Duration = Duration::from_secs(2);

/// What a window in front has shown for this long, the user has seen. Before that they may just be
/// turning away.
const GLANCE: Duration = Duration::from_secs(2);

/// How long after a notice there is no other.
const PAUSE: Duration = Duration::from_secs(30);

/// How many of several things a notice names.
const NAMED: usize = 3;

/// Something for the user to read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub body: String,
    /// Where it leads. `None` if it is about several things.
    pub about: Option<Matter>,
}

/// Knows what the user has seen and been told.
pub struct Notices {
    /// What needed the user when they last looked at mia.
    seen: Vec<(Matter, Timestamp)>,
    /// What is before them now, and when they will have seen it.
    glance: Option<(Instant, Vec<(Matter, Timestamp)>)>,
    /// What they have been told of since.
    told: Vec<(Matter, Timestamp)>,
    /// Something needs them that they have not seen and want to be called for.
    is_calling: bool,
    /// When the next notice is due, if there is something to tell.
    due: Option<Instant>,
    /// Until then there is none.
    quiet_until: Instant,
}

impl Notices {
    /// `workbench` is what mia knows when it starts. Whoever starts it looks at that.
    pub fn new(workbench: &Workbench, now: Instant) -> Self {
        let needs = workbench.overview(None, Timestamp::now()).needs_you;
        Self {
            seen: needs.iter().map(place).collect(),
            glance: None,
            told: Vec::new(),
            is_calling: false,
            due: None,
            quiet_until: now,
        }
    }

    /// When to [look](Self::look) again, even if nothing happens until then.
    pub fn due(&self) -> Option<Instant> {
        self.due.or(self.glance.as_ref().map(|(end, _)| *end))
    }

    /// Whether the user is being called, or was and has not come yet.
    pub fn is_calling(&self) -> bool {
        self.is_calling
    }

    /// Takes in how things are now, and whether the user looks at mia. Returns a notice when it
    /// is time for one.
    pub fn look(
        &mut self,
        workbench: &Workbench,
        is_seen: bool,
        language: Language,
        now: Instant,
    ) -> Option<Notice> {
        let needs = workbench.overview(None, Timestamp::now()).needs_you;
        if is_seen {
            self.see(needs.iter().map(place).collect(), now);
        } else {
            self.glance = None;
        }
        let settings = settings(workbench);
        let is_unseen = |need: &&Need| settings.call_for(need) && !self.seen.contains(&place(need));
        let unseen: Vec<_> = needs.iter().filter(is_unseen).collect();
        self.is_calling = !unseen.is_empty();
        let is_new = |need: &&Need| !self.told.contains(&place(need));
        let new: Vec<_> = unseen.iter().copied().filter(is_new).collect();
        if is_seen || new.is_empty() {
            self.due = None;
            return None;
        }
        let due = self
            .due
            .unwrap_or_else(|| self.quiet_until.max(now + TOGETHER));
        if now < due {
            self.due = Some(due);
            return None;
        }
        self.due = None;
        self.quiet_until = now + PAUSE;
        self.told = unseen.into_iter().map(place).collect();
        Some(notice(&new, language, workbench))
    }

    /// The user has this before them.
    fn see(&mut self, needs: Vec<(Matter, Timestamp)>, now: Instant) {
        if let Some((_, seen)) = self.glance.take_if(|(end, _)| *end <= now) {
            self.seen = seen;
            self.told.clear();
        }
        if needs.iter().any(|need| !self.seen.contains(need)) {
            self.glance.get_or_insert((now + GLANCE, needs));
        }
    }
}

fn settings(workbench: &Workbench) -> NoticeSettings {
    let settings = workbench.settings.get(NoticeSettings::NAME);
    let settings = settings.and_then(|it| NoticeSettings::deserialize(it).ok());
    settings.unwrap_or_default()
}

fn place(need: &Need) -> (Matter, Timestamp) {
    (need.matter(), need.since())
}

fn notice(needs: &[&Need], l: Language, workbench: &Workbench) -> Notice {
    if let [need] = needs {
        let (title, body) = about_one(need, l, workbench);
        let about = Some(need.matter());
        return Notice { title, body, about };
    }
    let named = needs.iter().take(NAMED);
    let mut lines: Vec<_> = named.map(|need| about_one(need, l, workbench).1).collect();
    if let Some(more) = needs.len().checked_sub(NAMED + 1) {
        lines.push(l.and_more(more + 1));
    }
    Notice {
        title: l.needs_you(needs.len()),
        body: lines.join("\n"),
        about: None,
    }
}

/// What it needs the user for, and what it belongs to.
fn about_one(need: &Need, l: Language, workbench: &Workbench) -> (String, String) {
    let bot = |bot: BotId| workbench.bot(bot).map(|it| l.bot(it) + &l.behind_name(it));
    let whose = |session: &Session| {
        // A Home goes by its bot.
        let is_home = matches!(session.role, Role::Home(_));
        let title = (!is_home).then(|| l.session(session, workbench));
        joined(session.bot().and_then(bot).into_iter().chain(title))
    };
    match need {
        Need::Decision { item, decision } => {
            let title = format!("#{} {}", item.number, item.title);
            let about = joined(bot(item.owner.bot).into_iter().chain([title]));
            (decision.question.clone(), about)
        }
        Need::Changes { worker, .. } => (l.what_becomes(worker).into(), whose(worker)),
        Need::Session(session) => (l.doing(&session.state, Timestamp::now()), whose(session)),
        Need::Page { session, request } => (l.wish(&request.wish), whose(session)),
        Need::Automation {
            automation,
            setback,
        } => {
            let name = automation.plan.name.clone();
            let about = joined(bot(automation.space.bot).into_iter().chain([name]));
            (l.failure(&setback.failure), about)
        }
        Need::Chain { chain, .. } => (l.at_limit().into(), l.bots_in(chain.id, workbench)),
        Need::Mission { mission, .. } => (
            l.mission_needs_you(mission, workbench),
            bot(mission.space.bot).unwrap_or_default(),
        ),
        Need::Proposal(proposal) => (
            l.proposal(proposal, workbench),
            bot(proposal.space.bot).unwrap_or_default(),
        ),
        Need::Unconfirmed { to, messages } => {
            let to = l.party(*to, workbench);
            let about = l.bots_in(messages[0].chain, workbench);
            (l.did_it_arrive(messages.len(), &to), about)
        }
        Need::CutOff(workers) => {
            let titles = workers.iter().map(|it| l.session(it, workbench));
            let what = l.cut_off(workers.len(), &workers[0].title);
            (what, joined(titles.take(NAMED)))
        }
    }
}

#[cfg(test)]
mod tests {
    use mia_domain::*;
    use uuid::Uuid;

    use super::{Notice, *};

    fn id<T: From<Uuid>>(n: u128) -> T {
        Uuid::from_u128(n).into()
    }

    /// A mia in which so many workers of Celia wait for the user.
    fn asking(workers: u128) -> Workbench {
        let agent = AgentChoice {
            agent: AgentId("pi".into()),
            selection: Default::default(),
        };
        let bot = Bot {
            id: id(1),
            name: "Celia".into(),
            position: "Engineer".into(),
            job: String::new(),
            portrait: Portrait::for_new_bot(None, &[]),
            agent: agent.clone(),
            mode: None,
            permission: Default::default(),
            paused: false,
            paused_in: Default::default(),
            browser: true,
            template: None,
        };
        let sessions = (1..=workers).map(|n| {
            let role = Role::Worker {
                space: Space::without_project(bot.id),
                item: None,
                parent: None,
            };
            let mut session = Session::new(id(200 + n), role, agent.clone(), Timestamp::UNIX_EPOCH);
            session.title = format!("Job {n}");
            session.state = SessionState::Asking(Dialog::Approval);
            session
        });
        Workbench {
            sessions: sessions.collect(),
            bots: vec![bot],
            ..Default::default()
        }
    }

    /// Someone whom mia may call, and how much time has passed.
    struct User {
        notices: Notices,
        start: Instant,
        seconds: u64,
        told: Vec<Notice>,
    }

    impl User {
        fn new() -> Self {
            let start = Instant::now();
            Self {
                notices: Notices::new(&asking(0), start),
                start,
                seconds: 0,
                told: Vec::new(),
            }
        }

        /// For so many seconds things are like this. mia looks when they begin to be so, and when
        /// it has said that it will.
        fn lives(&mut self, seconds: u64, workbench: &Workbench, is_seen: bool) {
            let from = self.start + Duration::from_secs(self.seconds);
            self.seconds += seconds;
            let to = self.start + Duration::from_secs(self.seconds);
            let mut next = Some(from);
            while let Some(now) = next.filter(|now| *now < to) {
                let notice = self.notices.look(workbench, is_seen, Language::EN, now);
                self.told.extend(notice);
                next = self.notices.due();
            }
        }
    }

    #[test]
    fn a_notice_says_once_what_is_needed_and_leads_there() {
        let mut user = User::new();
        user.lives(1, &asking(1), false);
        assert_eq!(user.told, []);
        user.lives(120, &asking(1), false);
        let expected = Notice {
            title: "Waits for your approval".into(),
            body: "Celia (Engineer)  ·  Job 1".into(),
            about: Some(Matter::Session(id(201))),
        };
        assert_eq!(user.told, [expected]);
    }

    #[test]
    fn many_things_at_once_are_one_notice() {
        let mut user = User::new();
        user.lives(1, &asking(3), false);
        user.lives(3, &asking(5), false);
        let expected = Notice {
            title: "Five things need you".into(),
            body: "Celia (Engineer)  ·  Job 1\nCelia (Engineer)  ·  Job 2\nCelia (Engineer)  ·  Job 3\nand 2 more".into(),
            about: None,
        };
        assert_eq!(user.told, [expected]);

        // What comes soon after is told later, and without what has been told.
        user.lives(20, &asking(6), false);
        assert_eq!(user.told.len(), 1);
        user.lives(20, &asking(6), false);
        assert_eq!(user.told[1].body, "Celia (Engineer)  ·  Job 6");
    }

    #[test]
    fn nobody_is_called_who_looks_at_mia_or_for_what_is_over() {
        let mut user = User::new();
        user.lives(60, &asking(1), true);
        user.lives(60, &asking(1), false);
        // Something else asks, and the user comes to see it before mia has said anything.
        user.lives(1, &asking(2), false);
        user.lives(60, &asking(2), true);
        user.lives(60, &asking(2), false);
        // The next one is content again just as soon.
        user.lives(1, &asking(3), false);
        user.lives(60, &asking(2), false);
        assert_eq!(user.told, []);
    }

    #[test]
    fn the_user_is_called_until_they_look_or_it_is_over() {
        let mut user = User::new();
        user.lives(1, &asking(1), false);
        assert!(user.notices.is_calling());
        user.lives(60, &asking(1), false);
        assert!(user.notices.is_calling());
        user.lives(3, &asking(1), true);
        user.lives(60, &asking(1), false);
        assert!(!user.notices.is_calling());

        user.lives(60, &asking(2), false);
        assert!(user.notices.is_calling());
        user.lives(60, &asking(1), false);
        assert!(!user.notices.is_calling());
    }

    #[test]
    fn what_comes_just_as_the_user_turns_away_has_not_been_seen() {
        let mut user = User::new();
        user.lives(60, &asking(1), true);
        user.lives(1, &asking(2), true);
        user.lives(10, &asking(2), false);
        assert_eq!(user.told.len(), 1);
        assert_eq!(user.told[0].body, "Celia (Engineer)  ·  Job 2");
    }

    #[test]
    fn nobody_is_called_for_what_they_do_not_want_to_hear_of() {
        let mut quietly = asking(1);
        let settings = NoticeSettings {
            questions: false,
            ..NoticeSettings::default()
        };
        let settings = serde_json::json!(settings);
        (quietly.settings).insert(NoticeSettings::NAME.into(), settings);
        let mut user = User::new();
        user.lives(60, &quietly, false);
        assert_eq!(user.told, []);
        assert!(!user.notices.is_calling());

        quietly.sessions[0].state = SessionState::CannotStart(Obstacle::NoProject);
        user.lives(60, &quietly, false);
        assert_eq!(user.told.len(), 1);
    }

    #[test]
    fn what_goes_well_is_no_reason_to_call() {
        let mut user = User::new();
        let mut later = asking(1);
        later.sessions[0].state = SessionState::Working;
        user.lives(60, &later, false);
        later.sessions[0].state = SessionState::Idle(Some(Outcome::Completed));
        user.lives(60, &later, false);
        assert_eq!(user.told, []);
    }
}
