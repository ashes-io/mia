use crate::{Bot, Duty, Leads, Mission, Portrait, Session, SessionId, Workbench};

/// Everybody who takes part in a mission, in the groups in which the user sees them.
pub struct Everybody<'a> {
    pub at_work: Vec<One<'a>>,
    /// They use nothing until somebody wakes them.
    pub on_standby: Vec<One<'a>>,
    /// Nobody, if a script leads.
    pub lead: Option<One<'a>>,
    /// Others go on with their work.
    pub replaced: Vec<One<'a>>,
}

/// Somebody who takes part: a member, or the bot if it leads.
#[derive(Clone, Copy)]
pub struct One<'a> {
    pub session: &'a Session,
    pub duty: &'a Duty,
    pub portrait: Portrait,
}

impl<'a> Everybody<'a> {
    /// Everybody in `mission`, as it is now.
    pub fn of(mission: &'a Mission, workbench: &'a Workbench) -> Self {
        let mut everybody = Self {
            at_work: Vec::new(),
            on_standby: Vec::new(),
            lead: None,
            replaced: Vec::new(),
        };
        if mission.terms.formation.arrangement().lead == Leads::Bot {
            let bot = workbench.bot(mission.space.bot);
            let home = workbench.mission_owner_session(mission);
            everybody.lead = home
                .zip(bot)
                .map(|(session, bot)| One::leading(session, bot));
        }
        for member in &mission.members {
            let Some(session) = workbench.session(member.session) else {
                continue;
            };
            let one = One {
                session,
                duty: &member.duty,
                portrait: member.portrait,
            };
            let mut others = mission.members.iter();
            if others.any(|other| other.takes_over == Some(session.id)) {
                everybody.replaced.push(one);
            } else if member.duty == Duty::Lead {
                everybody.lead = Some(one);
            } else if session.state.is_running() {
                everybody.at_work.push(one);
            } else {
                everybody.on_standby.push(one);
            }
        }
        everybody
    }

    /// Those who still take part.
    pub fn present(&self) -> impl Iterator<Item = &One<'a>> {
        let members = self.at_work.iter().chain(&self.on_standby);
        members.chain(&self.lead)
    }

    /// Also those whose work others have taken over.
    pub fn all(&self) -> impl Iterator<Item = &One<'a>> {
        self.present().chain(&self.replaced)
    }

    /// The one whose session it is.
    pub fn find(&self, session: SessionId) -> Option<&One<'a>> {
        self.all().find(|one| one.session.id == session)
    }

    /// Whose agent runs now.
    pub fn running(&self) -> impl Iterator<Item = &One<'a>> {
        self.present().filter(|one| one.session.state.is_running())
    }
}

impl<'a> One<'a> {
    fn leading(session: &'a Session, bot: &Bot) -> Self {
        Self {
            session,
            duty: &Duty::Lead,
            portrait: bot.portrait,
        }
    }
}
