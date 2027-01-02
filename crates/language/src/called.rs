use mia_domain::{Bot, Party, Profile, Role, Session, Workbench};

use crate::Language;

/// What somebody or something is called where that stands for it, and not in a sentence. A bot has
/// its position in brackets behind its name.
#[derive(Clone, Debug, PartialEq)]
pub struct Called {
    /// Without the position, where something else says what they do.
    pub name: String,
    /// With the brackets, and empty if there is none.
    pub position: String,
}

impl Called {
    /// A bot, in whichever session it is.
    pub fn bot(bot: &Bot, l: Language) -> Self {
        Self {
            name: l.bot(bot),
            position: l.behind_name(bot),
        }
    }

    /// A bot's name with its localized built-in template position when applicable.
    pub fn home_bot(bot: &Bot, template: Option<&str>, l: Language) -> Self {
        if let Some(pos) = template
            .filter(|id| Language::is_builtin_position(id, &bot.position))
            .and_then(|id| l.builtin_position(id))
        {
            return Self {
                name: l.bot(bot),
                position: l.in_brackets(pos),
            };
        }
        Self::bot(bot, l)
    }

    /// Whoever works or talks in a session: a bot in its Home, whatever that is about, and anybody
    /// else by what their session is called.
    pub fn speaker(session: &Session, workbench: &Workbench, l: Language) -> Self {
        if let Role::Home(space) = session.role
            && let Some(bot) = workbench.bot(space.bot)
        {
            return Self::home_bot(bot, session.template.as_deref(), l);
        }
        Self::session(session, workbench, l)
    }

    /// A Home with a distinct task title goes by that title; an untitled Home goes by its bot; an
    /// auto-spawned role session by its name and position; and any other session by its title.
    pub fn session(session: &Session, workbench: &Workbench, l: Language) -> Self {
        if let Role::Home(space) = session.role
            && let Some(bot) = workbench.bot(space.bot)
        {
            if let Some(title) = l.home_task_title(session, bot) {
                return title.to_owned().into();
            }
            return Self::home_bot(bot, session.template.as_deref(), l);
        }
        let name = l.session(session, workbench);
        let localized = session
            .template
            .as_deref()
            .and_then(|id| l.builtin_position(id));
        let position = localized.or_else(|| {
            session
                .position
                .as_deref()
                .map(str::trim)
                .filter(|it| !it.is_empty())
        });
        match position {
            Some(pos) if !name.contains(pos) => Self {
                name,
                position: l.in_brackets(pos),
            },
            _ => name.into(),
        }
    }

    /// Whoever sends a message or gets one.
    pub fn party(party: Party, workbench: &Workbench, l: Language) -> Self {
        match party {
            Party::Bot(space) => workbench.bot(space.bot).map(|bot| {
                let template = workbench
                    .home(space)
                    .and_then(|home| home.template.as_deref());
                Self::home_bot(bot, template, l)
            }),
            Party::Session(session) | Party::Worker(session) => workbench
                .session(session)
                .map(|session| Self::speaker(session, workbench, l)),
        }
        .unwrap_or_else(|| l.party(party, workbench).into())
    }

    /// All of it in one.
    pub fn spoken(&self) -> String {
        format!("{}{}", self.name, self.position)
    }
}

/// Something without a position.
impl<T: Into<String>> From<T> for Called {
    fn from(name: T) -> Self {
        let position = String::new();
        let name = name.into();
        Self { name, position }
    }
}

impl Language {
    /// Who works or talks in a session: an auto-spawned role, the member of a mission whose it is,
    /// its bot, or the `agent` itself if it has none of those.
    pub fn who(self, session: &Session, workbench: &Workbench, agent: Option<&Profile>) -> String {
        if let Role::Home(space) = session.role
            && let Some(bot) = workbench.bot(space.bot)
        {
            if session.portrait.is_some() || session.position.is_some() {
                return Called::home_bot(bot, session.template.as_deref(), self).spoken();
            }
            return self.bot(bot);
        }
        if workbench.has_own_name(session) {
            return Called::session(session, workbench, self).spoken();
        }
        let bot = session.bot().and_then(|bot| workbench.bot(bot));
        if let Some(bot) = bot {
            return self.bot(bot);
        }
        let id = &session.agent.agent;
        agent.map_or(&id.0, |agent| &agent.name).clone()
    }
}

#[cfg(test)]
mod tests {
    use mia_domain::{AgentChoice, AgentId, Bot, Portrait};
    use uuid::Uuid;

    use super::{Called, Language};

    fn bot(name: &str, position: &str) -> Bot {
        Bot {
            id: Uuid::nil().into(),
            name: name.into(),
            position: position.into(),
            job: String::new(),
            portrait: Portrait::for_new_bot(None, &[]),
            agent: AgentChoice {
                agent: AgentId("pi".into()),
                selection: Default::default(),
            },
            mode: None,
            permission: Default::default(),
            paused: false,
            paused_in: Default::default(),
            browser: false,
            template: None,
        }
    }

    #[test]
    fn what_a_bot_has_from_its_template_is_told_in_the_language_of_the_user() {
        let l = Language::EN;
        let job = l.builtin_job("tech-lead").unwrap();
        let mut lead = Bot {
            job: job.into(),
            template: Some("tech-lead".into()),
            ..bot("Florence", l.builtin_position("tech-lead").unwrap())
        };
        assert_eq!(
            Called::bot(&lead, Language::ZH_HANT).spoken(),
            "Florence（技術領隊）"
        );
        assert_ne!(Language::ZH_HANT.job_of(&lead), job);
        assert_eq!(l.job_of(&lead), job);

        // What the user has written stays.
        (lead.position, lead.job) = ("Captain".into(), "Steers.".into());
        assert_eq!(
            Called::bot(&lead, Language::ZH_HANT).spoken(),
            "Florence（Captain）"
        );
        assert_eq!(Language::ZH_HANT.job_of(&lead), "Steers.");
    }

    #[test]
    fn the_position_of_a_bot_stands_in_brackets_behind_its_name() {
        for (language, name, position, called) in [
            (Language::EN, "Qing", "Engineer", "Qing (Engineer)"),
            (Language::ZH_HANS, "阿青", "工程师", "阿青（工程师）"),
            (Language::EN, "Qing", " ", "Qing"),
            (Language::EN, "", "Engineer", "Unnamed bot (Engineer)"),
        ] {
            let bot = bot(name, position);
            assert_eq!(Called::bot(&bot, language).spoken(), called);
        }
    }

    #[test]
    fn home_session_from_a_builtin_template_localizes_its_position_live() {
        use jiff::Timestamp;
        use mia_domain::{
            Mode, Party, PermissionMode, Role, Session, SessionState, Space, Workbench,
        };

        let lead = bot("Edgar", "Tech lead");
        let space = Space::without_project(lead.id);
        let home = Session {
            id: Uuid::from_u128(1).into(),
            role: Role::Home(space),
            title: String::new(),
            project: None,
            agent: lead.agent.clone(),
            mode: Mode::Chat,
            permission: PermissionMode::Ask,
            native_id: None,
            state: SessionState::Working,
            since: Timestamp::UNIX_EPOCH,
            queue: Default::default(),
            cause: None,
            verdict: None,
            worktree: None,
            landing: None,
            spent: Default::default(),
            wish: None,
            limited_until: None,
            setbacks: 0,
            finished: None,
            page_requests: Default::default(),
            portrait: Some(lead.portrait),
            position: Some("Tech lead".into()),
            template: Some("tech-lead".into()),
            archived: false,
        };
        let mut wb = Workbench {
            bots: vec![lead],
            sessions: vec![home],
            ..Workbench::default()
        };
        assert_eq!(
            Called::session(&wb.sessions[0], &wb, Language::EN).spoken(),
            "Edgar (Tech lead)"
        );
        assert_eq!(
            Called::session(&wb.sessions[0], &wb, Language::ZH_HANS).spoken(),
            "Edgar（技术领队）"
        );
        assert_eq!(
            Called::session(&wb.sessions[0], &wb, Language::JA).spoken(),
            "Edgar（テックリード）"
        );

        // The session goes by its task, and whoever speaks in it by the name of the bot.
        wb.sessions[0].title = "Fix the parser".into();
        let (home, l) = (&wb.sessions[0], Language::EN);
        assert_eq!(Called::session(home, &wb, l).spoken(), "Fix the parser");
        for speaker in [
            Called::speaker(home, &wb, l),
            Called::party(Party::Session(home.id), &wb, l),
        ] {
            assert_eq!(speaker.spoken(), "Edgar (Tech lead)");
        }
        wb.sessions[0].title = String::new();

        // A user-customized bot position that is not one of the built-in titles stays untouched.
        wb.bots[0].position = "Chief".into();
        assert_eq!(
            Called::session(&wb.sessions[0], &wb, Language::ZH_HANS).spoken(),
            "Edgar（Chief）"
        );
    }
}
