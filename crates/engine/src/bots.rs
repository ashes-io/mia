//! Bots and the session in which each of them talks to the user.

use mia_domain::{
    Bot, BotCommand, BotFile, BotId, Item, Refused, Role, Session, SessionId, SessionState,
};
use mia_store::BotFileError;

use crate::{
    core::{Core, new_id},
    workers::workers_of,
};

impl Core {
    pub fn bot_command(&mut self, command: BotCommand) -> Result<(), Refused> {
        self.stirred = true;
        match command {
            BotCommand::Create { bot, identity } => self.create_bot(bot, &identity),
            BotCommand::Edit(bot) => self.edit_bot(bot),
            BotCommand::Write {
                bot,
                file,
                seen,
                text,
            } => {
                self.ledger.workbench().bot(bot).ok_or(Refused::Gone)?;
                self.write_bot_file(bot, &file, seen.as_deref(), &text)?;
                let home = self.ledger.workbench().home(bot).map(|home| home.id);
                if file == BotFile::Identity
                    && let Some(program) = home.and_then(|home| self.programs.get_mut(&home))
                {
                    program.outdated = true;
                }
                Ok(())
            }
            BotCommand::Pause { bot, paused } => {
                let known: &mut Bot = self.ledger.edit(bot).ok_or(Refused::Gone)?;
                known.paused = paused;
                if paused {
                    self.end_programs_of_bot(bot);
                } else {
                    self.give_up_late_runs(bot);
                    self.resume_workers(bot);
                }
                Ok(())
            }
            BotCommand::Delete(bot) => self.delete_bot(bot),
            BotCommand::Tell { bot, text } => {
                if text.trim().is_empty() {
                    return Err(Refused::Empty);
                }
                let home = self.home(bot)?;
                self.say(home, text, false)
            }
        }
    }

    fn create_bot(&mut self, bot: Bot, identity: &str) -> Result<(), Refused> {
        self.check_bot(&bot)?;
        self.write_bot_file(bot.id, &BotFile::Identity, None, identity)?;
        let id = bot.id;
        self.ledger.add(bot);
        // The user goes there next.
        self.home(id)?;
        Ok(())
    }

    fn write_bot_file(
        &self,
        bot: BotId,
        file: &BotFile,
        seen: Option<&str>,
        text: &str,
    ) -> Result<(), Refused> {
        let folder = self.ledger.bot_folder(bot).map_err(BotFileError::from);
        let written = folder.and_then(|folder| folder.write(file, seen, text));
        written.map_err(|error| match error {
            BotFileError::Changed => Refused::Changed,
            error => Refused::NotWritten(error.to_string()),
        })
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
        let mode = self.mode(&bot.agent.agent, bot.mode)?;
        self.check_permission(&bot.agent.agent, mode, bot.permission)
    }

    /// The bot goes on as it is now once it is idle.
    fn edit_bot(&mut self, bot: Bot) -> Result<(), Refused> {
        self.check_bot(&bot)?;
        let known: &mut Bot = self.ledger.edit(bot.id).ok_or(Refused::Gone)?;
        let before = std::mem::replace(known, bot.clone());
        if bot.paused && !before.paused {
            self.end_programs_of_bot(bot.id);
        }
        if bot.browser != before.browser {
            self.offer_browser(bot.id, bot.browser);
        }
        let Some(home) = self.ledger.workbench().home(bot.id).map(|home| home.id) else {
            return Ok(());
        };
        let mode = self.mode(&bot.agent.agent, bot.mode)?;
        let session = self.existing(home)?;
        session.title = bot.name.clone();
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
                || (&before.name, &before.job, &before.mode, &before.agent.agent)
                    != (&bot.name, &bot.job, &bot.mode, &bot.agent.agent);
        }
        self.apply_settings(home);
        Ok(())
    }

    fn delete_bot(&mut self, bot: BotId) -> Result<(), Refused> {
        self.ledger.workbench().bot(bot).ok_or(Refused::Gone)?;
        self.withdraw_mail_to(bot);
        for session in self.sessions_of_bot(bot) {
            self.delete_session(session);
        }
        let now = self.now();
        let items = self.ledger.workbench().items.iter();
        let items: Vec<_> = items
            .filter(|item| item.owner == bot && !item.is_closed())
            .map(|item| item.id)
            .collect();
        for item in items {
            if let Some(item) = self.ledger.edit::<Item>(item) {
                let _ = item.cancel(0, now);
            }
        }
        let automations = self.ledger.workbench().automations.iter();
        let automations: Vec<_> = automations
            .filter(|automation| automation.bot == bot)
            .map(|automation| automation.id)
            .collect();
        for automation in automations {
            self.delete_automation(automation);
        }
        self.ledger.delete_bot(bot);
        Ok(())
    }

    /// The session in which a bot and the user talk. Its agent starts with the first word there.
    pub fn home(&mut self, id: BotId) -> Result<SessionId, Refused> {
        let workbench = self.ledger.workbench();
        if let Some(home) = workbench.home(id) {
            return Ok(home.id);
        }
        let title = workbench.bot(id).ok_or(Refused::Gone)?.name.clone();
        self.open_session(id, Role::Home(id), title)
    }

    /// Adds a session in which a bot works as the user has set it up.
    pub fn open_session(
        &mut self,
        bot: BotId,
        role: Role,
        title: String,
    ) -> Result<SessionId, Refused> {
        let bot = self.ledger.workbench().bot(bot).ok_or(Refused::Gone)?;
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

    /// Lets those go on whose work was cut off when the bot was paused.
    fn resume_workers(&mut self, bot: BotId) {
        let interrupted = SessionState::Stopped { interrupted: true };
        let workers = workers_of(self.ledger.workbench(), bot);
        let workers: Vec<_> = workers
            .filter(|worker| worker.has_open_job() && worker.state == interrupted)
            .map(|worker| worker.id)
            .collect();
        for worker in workers {
            let _ = self.resume(worker);
        }
    }

    fn end_programs_of_bot(&mut self, bot: BotId) {
        for session in self.sessions_of_bot(bot) {
            self.end_program(session, false);
        }
    }
}

/// Agents write names as they remember them.
pub fn is_same_name(one: &str, other: &str) -> bool {
    one.trim().to_lowercase() == other.trim().to_lowercase()
}
