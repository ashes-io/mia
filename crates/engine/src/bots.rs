//! Bots and the session in which each of them talks to the user.

use mia_domain::{
    Bot, BotCommand, BotFile, BotId, Item, Mode, Obstacle, Refused, Role, Session, SessionId,
    SessionState, Space,
};
use mia_store::BotFileError;

use crate::{
    core::{Core, new_id},
    memory::map_bot_file_error,
    workers::workers_in,
};

impl Core {
    pub fn bot_command(&mut self, command: BotCommand) -> Result<(), Refused> {
        self.stirred = true;
        match command {
            BotCommand::Create { bot, identity } => self.create_bot(bot, &identity),
            BotCommand::Edit(bot) => self.edit_bot(bot),
            BotCommand::Write {
                space,
                file,
                seen,
                text,
            } => {
                self.require_space(space)?;
                if file == BotFile::Identity {
                    self.write_bot_file(space, &file, seen.as_deref(), &text)?;
                    for home in self.homes_of(space.bot) {
                        if let Some(program) = self.programs.get_mut(&home) {
                            program.outdated = true;
                        }
                    }
                } else {
                    self.write_memory_file(space, &file, seen.as_deref(), &text)?;
                    self.note_bot_file_written(space, &file);
                }
                Ok(())
            }
            BotCommand::Pause { bot, paused } => {
                let known: &mut Bot = self.ledger.edit(bot).ok_or(Refused::Gone)?;
                known.paused = paused;
                self.pause_or_go_on(bot);
                Ok(())
            }
            BotCommand::PauseIn { space, paused } => {
                self.require_space(space)?;
                let known: &mut Bot = self.ledger.edit(space.bot).ok_or(Refused::Gone)?;
                match paused {
                    true => known.paused_in.insert(space.project),
                    false => known.paused_in.remove(&space.project),
                };
                self.pause_or_go_on_in(space);
                Ok(())
            }
            BotCommand::Join { bot, project } => {
                self.home(Space::in_project(bot, project)).map(drop)
            }
            BotCommand::Leave { bot, project } => {
                let space = Space::in_project(bot, project);
                let occupied = self.ledger.workbench().has_space(space)
                    || !self.occupied_spaces(|it| it == space).is_empty();
                if !occupied || self.ledger.workbench().bot(bot).is_none() {
                    return Err(Refused::Gone);
                }
                self.clear(space);
                Ok(())
            }
            BotCommand::Delete(bot) => self.delete_bot(bot),
            BotCommand::Tell { space, words } => {
                if words.is_empty() {
                    return Err(Refused::Empty);
                }
                let home = self.home(space)?;
                self.say(home, words, false)
            }
            BotCommand::StartSession { id, space } => self.start_bot_session(id, space),
        }
    }

    fn start_bot_session(&mut self, id: SessionId, space: Space) -> Result<(), Refused> {
        {
            let workbench = self.ledger.workbench();
            workbench.bot(space.bot).ok_or(Refused::Gone)?;
            if let Some(project) = space.project {
                let project = workbench.project(project).ok_or(Refused::Gone)?;
                if !project.trusted {
                    return Err(Obstacle::NotTrusted.into());
                }
            }
        }
        self.open_bot_home_session(id, space, String::new())
            .map(drop)
    }

    fn require_space(&self, space: Space) -> Result<(), Refused> {
        let is_there = self.ledger.workbench().has_space(space);
        is_there.then_some(()).ok_or(Refused::Gone)
    }

    fn create_bot(&mut self, bot: Bot, identity: &str) -> Result<(), Refused> {
        self.check_bot(&bot)?;
        let space = Space::without_project(bot.id);
        self.write_bot_file(space, &BotFile::Identity, None, identity)?;
        self.ledger.add(bot);
        // The user goes there next.
        self.home(space)?;
        Ok(())
    }

    pub(crate) fn write_bot_file(
        &self,
        space: Space,
        file: &BotFile,
        seen: Option<&str>,
        text: &str,
    ) -> Result<(), Refused> {
        let folder = self.ledger.space_folder(space).map_err(BotFileError::from);
        let written = folder.and_then(|folder| folder.write(file, seen, text));
        written.map_err(map_bot_file_error)
    }

    /// Makes sure that a bot can be told from all others, and run.
    fn check_bot(&self, bot: &Bot) -> Result<(), Refused> {
        if bot.name.trim().is_empty() {
            return Err(Refused::Empty);
        }
        let mut others = self.ledger.workbench().bots.iter();
        if others.any(|other| other.id != bot.id && is_same_name(&other.name, &bot.name)) {
            return Err(Refused::NameTaken);
        }
        // A picture that got lost later does not keep the user from changing something else.
        let known = self.ledger.workbench().bot(bot.id);
        let is_new = known.is_none_or(|known| known.portrait != bot.portrait);
        let picture = bot.portrait.picture().filter(|_| is_new);
        if picture.is_some_and(|picture| !self.ledger.has_picture(picture)) {
            return Err(Refused::PictureGone);
        }
        let mode = self.mode(&bot.agent.agent, bot.mode)?;
        self.check_permission(&bot.agent.agent, mode, bot.permission)
    }

    /// The bot goes on as it is now once it is idle.
    fn edit_bot(&mut self, bot: Bot) -> Result<(), Refused> {
        self.check_bot(&bot)?;
        let known: &mut Bot = self.ledger.edit(bot.id).ok_or(Refused::Gone)?;
        // Where it is paused is up to other commands, of which whoever edits it may not know yet.
        let bot = Bot {
            paused_in: known.paused_in.clone(),
            ..bot
        };
        let before = std::mem::replace(known, bot.clone());
        if bot.paused && !before.paused {
            self.pause_or_go_on(bot.id);
        }
        if bot.browser != before.browser {
            self.offer_browser(bot.id, bot.browser);
        }
        let mode = self.mode(&bot.agent.agent, bot.mode)?;
        for home in self.homes_of(bot.id) {
            self.edit_home(home, &before, &bot, mode)?;
        }
        Ok(())
    }

    fn edit_home(
        &mut self,
        home: SessionId,
        before: &Bot,
        bot: &Bot,
        mode: Mode,
    ) -> Result<(), Refused> {
        let session = self.existing(home)?;
        if session.title.is_empty() || session.title == before.name {
            session.title = bot.name.clone();
        }
        if session.portrait == Some(before.portrait) {
            session.portrait = Some(bot.portrait);
        }
        if session.position.as_deref() == Some(before.position.as_str()) {
            session.position = (!bot.position.trim().is_empty()).then(|| bot.position.clone());
        }
        if before.agent.agent != bot.agent.agent {
            // The new agent knows nothing of the conversation with the old one.
            session.native_id = None;
            session.agent = bot.agent.clone();
            session.mode = mode;
        }
        if before.agent.selection != bot.agent.selection {
            session.agent.selection = bot.agent.selection.clone();
        }
        if before.mode != bot.mode {
            session.mode = mode;
        }
        if before.permission != bot.permission {
            session.permission = bot.permission;
        }
        if let Some(program) = self.programs.get_mut(&home) {
            program.outdated |= before.browser != bot.browser
                || (&before.name, &before.position, &before.job)
                    != (&bot.name, &bot.position, &bot.job)
                || (&before.mode, &before.agent.agent) != (&bot.mode, &bot.agent.agent);
        }
        self.apply_settings(home);
        Ok(())
    }

    pub(crate) fn delete_bot(&mut self, bot: BotId) -> Result<(), Refused> {
        self.ledger.workbench().bot(bot).ok_or(Refused::Gone)?;
        self.clear(Space::without_project(bot));
        for space in self.occupied_spaces(|space| space.bot == bot && space.project.is_some()) {
            self.clear(space);
        }
        self.ledger.delete_bot(bot);
        Ok(())
    }

    /// Every space matching `which` that still holds a session, open item, automation, mission or
    /// proposal, even after its Home was archived or deleted.
    pub(crate) fn occupied_spaces(&self, which: impl Fn(Space) -> bool) -> Vec<Space> {
        let workbench = self.ledger.workbench();
        let mut seen = std::collections::HashSet::new();
        let mut spaces = Vec::new();
        let all = workbench
            .sessions
            .iter()
            .filter_map(Session::space)
            .chain(
                workbench
                    .items
                    .iter()
                    .filter(|item| !item.is_closed())
                    .map(|item| item.owner),
            )
            .chain(workbench.automations.iter().map(|it| it.space))
            .chain(workbench.missions.iter().map(|it| it.space))
            .chain(workbench.proposals.iter().map(|it| it.space));
        for space in all {
            if which(space) && seen.insert(space) {
                spaces.push(space);
            }
        }
        spaces
    }

    /// Forgets all that there is in a space, and with its Homes the space itself. The files of the
    /// bot stay.
    pub fn clear(&mut self, space: Space) {
        // What the workers say when they are stopped goes to their parent Home, so Homes go last.
        let (homes, others): (Vec<_>, Vec<_>) = self
            .ledger
            .workbench()
            .sessions
            .iter()
            .filter(|session| session.space() == Some(space))
            .map(|session| (session.id, session.is_home()))
            .partition(|(_, is_home)| *is_home);
        for (session, _) in others {
            self.delete_session(session);
        }
        self.withdraw_mail_to(space);
        for (home, _) in homes {
            self.delete_session(home);
        }
        let now = self.now();
        let items = self.ledger.workbench().items.iter();
        let items: Vec<_> = items
            .filter(|item| item.owner == space && !item.is_closed())
            .map(|item| item.id)
            .collect();
        for item in items {
            if let Some(item) = self.ledger.edit::<Item>(item) {
                let _ = item.cancel(0, now);
            }
        }
        let automations = self.ledger.workbench().automations.iter();
        let automations: Vec<_> = automations
            .filter(|automation| automation.space == space)
            .map(|automation| automation.id)
            .collect();
        for automation in automations {
            self.delete_automation(automation);
        }
        let missions = self.ledger.workbench().missions.iter();
        let missions: Vec<_> = missions
            .filter(|mission| mission.space == space)
            .map(|mission| mission.id)
            .collect();
        for mission in missions {
            self.ledger.delete_mission(mission);
        }
        self.forget_proposals(|proposal| proposal.space == space);
        if let Some(bot) = self.ledger.edit::<Bot>(space.bot) {
            bot.paused_in.remove(&space.project);
        }
    }

    /// The session in which a bot and the user talk in this space, which the bot has from then on.
    /// Its agent starts with the first word there. If the user has blocked that one, they talk in
    /// another session, because no other agent knows the conversation.
    pub fn home(&mut self, space: Space) -> Result<SessionId, Refused> {
        let workbench = self.ledger.workbench();
        if let Some(home) = workbench.home(space) {
            let (home, agent) = (home.id, &home.agent.agent);
            let bot = workbench.bot(space.bot).filter(|_| self.is_blocked(agent));
            let bot = bot.map(|bot| self.as_it_runs(bot));
            return match bot.filter(|bot| !self.is_blocked(&bot.agent.agent)) {
                Some(bot) => self.open_bot_home_session(new_id(), space, bot.name),
                None => Ok(home),
            };
        }
        if let Some(project) = space.project {
            workbench.project(project).ok_or(Refused::Gone)?;
        }
        let title = workbench.bot(space.bot).ok_or(Refused::Gone)?.name.clone();
        self.open_session(Role::Home(space), title)
    }

    /// All unarchived Homes of a bot across all of its spaces.
    fn homes_of(&self, bot: BotId) -> Vec<SessionId> {
        self.ledger
            .workbench()
            .sessions
            .iter()
            .filter(|session| !session.archived && session.bot() == Some(bot) && session.is_home())
            .map(|session| session.id)
            .collect()
    }

    /// Adds a session in which a bot works as the user has set it up.
    pub fn open_session(&mut self, role: Role, title: String) -> Result<SessionId, Refused> {
        let bot = role.space().map(|space| space.bot);
        let bot = bot
            .and_then(|bot| self.ledger.workbench().bot(bot))
            .ok_or(Refused::Gone)?;
        let bot = self.as_it_runs(bot);
        let mode = self.mode(&bot.agent.agent, bot.mode)?;
        let session = Session {
            title,
            mode,
            permission: bot.permission,
            ..Session::new(new_id(), role, bot.agent.clone(), self.now())
        };
        let id = session.id;
        self.ledger.add(session);
        Ok(id)
    }

    pub fn sessions_of_bot(&self, bot: BotId) -> Vec<SessionId> {
        let sessions = self.ledger.workbench().sessions.iter();
        sessions
            .filter(|session| session.bot() == Some(bot))
            .map(|session| session.id)
            .collect()
    }

    fn spaces_of(&self, bot: BotId) -> Vec<Space> {
        self.ledger.workbench().spaces_of(bot).collect()
    }

    fn pause_or_go_on(&mut self, bot: BotId) {
        for space in self.spaces_of(bot) {
            self.pause_or_go_on_in(space);
        }
    }

    /// Ends what runs in a space if it is paused now, or else lets go on what was cut off.
    fn pause_or_go_on_in(&mut self, space: Space) {
        if self.ledger.workbench().is_paused(space) {
            for session in self.sessions_in(space) {
                self.end_program(session, false);
            }
        } else {
            self.give_up_late_runs(space);
            self.resume_workers(space);
        }
    }

    /// Lets those go on whose work was cut off when the bot was paused.
    fn resume_workers(&mut self, space: Space) {
        let interrupted = SessionState::Stopped { interrupted: true };
        let workers = workers_in(self.ledger.workbench(), space);
        let workers: Vec<_> = workers
            .filter(|worker| {
                !worker.archived && worker.has_open_job() && worker.state == interrupted
            })
            .map(|worker| worker.id)
            .collect();
        for worker in workers {
            let _ = self.resume(worker);
        }
    }

    fn sessions_in(&self, space: Space) -> Vec<SessionId> {
        let sessions = self.ledger.workbench().sessions.iter();
        let own = sessions.filter(|session| session.space() == Some(space));
        own.map(|session| session.id).collect()
    }
}

/// Agents write names as they remember them.
pub fn is_same_name(one: &str, other: &str) -> bool {
    one.trim().to_lowercase() == other.trim().to_lowercase()
}
