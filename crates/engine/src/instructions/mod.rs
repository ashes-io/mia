//! What mia tells the agents. How well bots behave is decided here, so all of it is in one place
//! and written to be read: the texts beside this file, put together with what the user and the
//! bot have written.

use mia_domain::{Bot, Nudge, Role};
use mia_store::{BotFile, BotFileError, BotFolder};

/// How much of a bot's memory is part of its instructions, in lines. The rest stays in the file.
const MEMORY_LINES: usize = 200;

/// What an agent is told when it starts. A session of the user's own needs nothing from mia.
pub fn of(role: Role, bot: Option<(&Bot, &BotFolder)>) -> Result<String, BotFileError> {
    let Some((bot, folder)) = bot else {
        return Ok(String::new());
    };
    let text = match role {
        Role::Home(_) => concat!(include_str!("bot.md"), include_str!("home.md")),
        Role::Run { .. } => concat!(include_str!("bot.md"), include_str!("run.md")),
        Role::Worker { .. } => include_str!("worker.md"),
        Role::Direct => "",
    };
    let mut text = text
        .replace("{name}", bot.name.trim())
        .replace("{job}", bot.job.trim());
    let identity = folder.read(BotFile::Identity)?.unwrap_or_default();
    if !identity.trim().is_empty() {
        text += &format!("\n<identity>\n{}\n</identity>\n", identity.trim());
    }
    // A worker is told what its job needs. What the bot remembers would only distract it.
    if !matches!(role, Role::Worker { .. }) {
        text += &memory(folder)?;
    }
    Ok(text)
}

fn memory(folder: &BotFolder) -> Result<String, BotFileError> {
    let memory = folder.read(BotFile::Memory)?.unwrap_or_default();
    let lines: Vec<_> = memory.trim().lines().collect();
    let mut text = String::new();
    if !lines.is_empty() {
        let shown = &lines[..lines.len().min(MEMORY_LINES)];
        text += &format!("\n<memory>\n{}\n</memory>\n", shown.join("\n"));
        if shown.len() < lines.len() {
            text += &format!(
                "The first {MEMORY_LINES} of {} lines. The rest is in the file.\n",
                lines.len()
            );
        }
    }
    let topics = folder.topics()?;
    if !topics.is_empty() {
        text += &format!("Topics in `memory/`: {}\n", topics.join(", "));
    }
    Ok(text)
}

/// What mia says to an agent by itself, while that is running.
pub fn nudge(nudge: Nudge) -> &'static str {
    match nudge {
        Nudge::GoOn => {
            "Your program ended in the middle of your last turn. See what has already been done, \
             then go on from there."
        }
        Nudge::ReportMissing => {
            "You ended your turn, but your bot has not got your report and is waiting for it. If \
             the job is over, call `report` now, also if it failed. If it is not, go on with it."
        }
    }
}
