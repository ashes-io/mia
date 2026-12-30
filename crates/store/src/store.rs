use std::{
    fmt::Display,
    io,
    path::{Path, PathBuf},
    time::Duration,
};

use mia_domain::{
    Automation, AutomationId, Bot, BotId, Chain, Item, Message, MessageId, Mission, MissionId,
    Picture, PictureId, Post, Project, ProjectId, Proposal, Run, Session, SessionId, Space,
    Workbench,
};
use rusqlite::{Connection, ErrorCode, Params, Row, Transaction};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::{
    pictures::{self, find_picture, keep_picture},
    schema::{STEPS, migrate},
    space_folder::{ProjectFolder, SpaceFolder, create_folder},
};

/// The open database. Only one can exist for a folder at a time.
pub struct Store {
    folder: PathBuf,
    db: Connection,
    last_item: u32,
    last_message: MessageId,
}

/// One thing to write. It replaces what was stored under the same id.
#[derive(Clone, Copy, Debug)]
pub enum Change<'a> {
    Project(&'a Project),
    Bot(&'a Bot),
    Session(&'a Session),
    Item(&'a Item),
    Chain(&'a Chain),
    Message(&'a Message),
    /// The mission has to be there already.
    Post(&'a Post),
    Automation(&'a Automation),
    Mission(&'a Mission),
    Proposal(&'a Proposal),
    Run(&'a Run),
    /// A named part of the settings. It never holds a secret, only where to find one.
    Setting(&'a str, &'a Value),
    /// Goes to the end of the session's transcript, where it can never be changed.
    Event(SessionId, &'a Value),
    DeleteProject(ProjectId),
    /// Leaves the bot's folder where it is.
    DeleteBot(BotId),
    /// Takes the session's transcript along.
    DeleteSession(SessionId),
    /// Takes the automation's runs along.
    DeleteAutomation(AutomationId),
    /// Takes along what stands on its board.
    DeleteMission(MissionId),
    DeleteProposal(MissionId),
}

/// Part of a transcript, oldest event first.
#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub events: Vec<Value>,
    /// Where the page before this one ends, if there is one.
    pub earlier: Option<Position>,
}

/// A place in a session's transcript.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Position(i64);

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the data folder cannot be created: {0}")]
    Folder(#[from] io::Error),
    #[error("the value cannot be stored: {0}")]
    Unstorable(#[from] serde_json::Error),
    #[error("the database is in use by another program")]
    InUse,
    #[error("a newer mia wrote the database: it has format {found}, and this mia knows {known}")]
    Newer { found: u32, known: u32 },
    #[error("the database is damaged: {0}")]
    Damaged(String),
    #[error("the database failed: {0}")]
    Database(rusqlite::Error),
}

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        match error.sqlite_error_code() {
            Some(ErrorCode::DatabaseBusy) => Self::InUse,
            Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase) => {
                Self::Damaged(error.to_string())
            }
            _ => Self::Database(error),
        }
    }
}

impl Store {
    /// Opens the database in `folder`, mia's own place below the user's data directory, and
    /// loads what it holds. It is created if it does not exist.
    pub fn open(folder: &Path) -> Result<(Self, Workbench), Error> {
        create_folder(folder)?;
        let mut db = Connection::open(folder.join("mia.db"))?;
        // The first read locks the database until it is closed. Whoever comes second gives up.
        db.busy_timeout(Duration::ZERO)?;
        db.pragma_update(None, "locking_mode", "EXCLUSIVE")?;
        migrate(&mut db, STEPS)?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        // In this mode, only `FULL` puts every commit on the disk before it returns.
        db.pragma_update(None, "synchronous", "FULL")?;
        db.pragma_update(None, "foreign_keys", true)?;
        // shortcut: every message is loaded, 20,000 in a tenth of a second. Read them page by page
        // like transcripts when people keep far more.
        let workbench = Workbench {
            projects: load(&db, "projects")?,
            bots: load(&db, "bots")?,
            sessions: load(&db, "sessions")?,
            items: load(&db, "items")?,
            chains: load(&db, "chains")?.into(),
            messages: load(&db, "messages")?.into(),
            posts: load(&db, "posts")?.into(),
            automations: load(&db, "automations")?,
            missions: load(&db, "missions")?,
            proposals: load(&db, "proposals")?,
            settings: rows(&db, "SELECT id, data FROM settings", (), |row| {
                Ok((row.get(0)?, parse("settings", row, 1)?))
            })?
            .into_iter()
            .collect(),
        };
        // One that was chosen for somebody who never came to be is gone with this too.
        pictures::tidy(folder, workbench.pictures());
        let numbers = workbench.items.iter().map(|item| item.number);
        let ids = workbench.messages.iter().map(|message| message.id);
        let ids = ids.chain(workbench.posts.iter().map(|post| post.id));
        let store = Self {
            folder: folder.into(),
            db,
            last_item: numbers.max().unwrap_or(0),
            last_message: ids.max().unwrap_or(MessageId(0)),
        };
        Ok((store, workbench))
    }

    /// Writes all changes or, if it fails, none of them. Once this returns, not even a power
    /// cut can undo them. That takes one wait for the disk however many changes there are, often
    /// tens of milliseconds, so what comes in quickly is best saved together.
    pub fn save(&mut self, changes: &[Change]) -> Result<(), Error> {
        let transaction = self.db.transaction()?;
        for change in changes {
            change.write(&transaction)?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// A number for a new item. No other item ever had it.
    pub fn next_item_number(&mut self) -> u32 {
        self.last_item += 1;
        self.last_item
    }

    /// An id for a new message or post, higher than all before it.
    pub fn next_message_id(&mut self) -> MessageId {
        self.last_message.0 += 1;
        self.last_message
    }

    /// Up to `limit` events of a transcript: its last ones, or those just before `end`.
    pub fn transcript(
        &self,
        session: SessionId,
        end: Option<Position>,
        limit: u32,
    ) -> Result<Page, Error> {
        let end = end.map_or(i64::MAX, |Position(id)| id);
        // One more than asked for tells whether there is an earlier page.
        let mut events = rows(
            &self.db,
            "SELECT id, data FROM events WHERE session = ?1 AND id < ?2 ORDER BY id DESC LIMIT ?3",
            (session.to_string(), end, i64::from(limit) + 1),
            |row| Ok((Position(row.get(0)?), parse("events", row, 1)?)),
        )?;
        let mut earlier = None;
        if events.len() > limit as usize {
            events.pop();
            earlier = events.last().map(|(first, _)| *first);
        }
        let events = events.into_iter().rev().map(|(_, event)| event).collect();
        Ok(Page { events, earlier })
    }

    /// The automation's last runs, newest first.
    pub fn runs(&self, automation: AutomationId, limit: u32) -> Result<Vec<Run>, Error> {
        rows(
            &self.db,
            "SELECT data FROM runs WHERE automation = ?1 ORDER BY id DESC LIMIT ?2",
            (automation.to_string(), limit),
            |row| parse("runs", row, 0),
        )
    }

    /// The folder of a bot for one of its spaces, which is created if it does not exist.
    pub fn space_folder(&self, space: Space) -> io::Result<SpaceFolder> {
        SpaceFolder::open(&self.folder, space)
    }

    /// The shared memory folder of a project, which is created if it does not exist.
    pub fn project_folder(&self, project: ProjectId) -> io::Result<ProjectFolder> {
        ProjectFolder::open(&self.folder, project)
    }

    /// Keeps a picture until mia starts the next time, and for as long as the workbench names it.
    /// What was kept under this id before is never replaced.
    pub fn keep_picture(&self, id: PictureId, picture: &Picture) -> io::Result<()> {
        keep_picture(&self.pictures(), id, picture).map(drop)
    }

    pub fn has_picture(&self, id: PictureId) -> bool {
        find_picture(&self.pictures(), id).is_some()
    }

    /// Where the pictures of the user's own are.
    pub fn pictures(&self) -> PathBuf {
        pictures::folder_in(&self.folder)
    }
}

impl Change<'_> {
    fn write(self, db: &Transaction) -> Result<(), Error> {
        match self {
            Self::Project(project) => put(db, "projects", project.id, project)?,
            Self::Bot(bot) => put(db, "bots", bot.id, bot)?,
            Self::Session(session) => put(db, "sessions", session.id, session)?,
            Self::Item(item) => put(db, "items", item.id, item)?,
            Self::Chain(chain) => put(db, "chains", chain.id, chain)?,
            Self::Message(message) => put(db, "messages", message.id.0, message)?,
            Self::Post(post) => put(db, "posts", post.id.0, post)?,
            Self::Automation(automation) => put(db, "automations", automation.id, automation)?,
            Self::Mission(mission) => put(db, "missions", mission.id, mission)?,
            Self::Proposal(proposal) => put(db, "proposals", proposal.id, proposal)?,
            Self::Setting(name, value) => put(db, "settings", name, value)?,
            Self::Run(run) => db.execute(
                "INSERT INTO runs (automation, at, data) VALUES (?1, ?2, ?3)
                 ON CONFLICT (automation, at) DO UPDATE SET data = excluded.data",
                (run.automation.to_string(), run.at.to_string(), json(run)?),
            )?,
            Self::Event(session, event) => db.execute(
                "INSERT INTO events (session, data) VALUES (?1, ?2)",
                (session.to_string(), json(event)?),
            )?,
            Self::DeleteProject(id) => delete(db, "projects", id)?,
            Self::DeleteBot(id) => delete(db, "bots", id)?,
            Self::DeleteSession(id) => delete(db, "sessions", id)?,
            Self::DeleteAutomation(id) => delete(db, "automations", id)?,
            Self::DeleteMission(id) => delete(db, "missions", id)?,
            Self::DeleteProposal(id) => delete(db, "proposals", id)?,
        };
        Ok(())
    }
}

/// Inserts an entry or replaces it in place, so that what belongs to it stays.
fn put<T: Serialize + DeserializeOwned>(
    db: &Connection,
    table: &str,
    id: impl Display,
    entry: &T,
) -> Result<usize, Error> {
    let sql = format!(
        "INSERT INTO {table} (id, data) VALUES (?1, ?2)
         ON CONFLICT (id) DO UPDATE SET data = excluded.data"
    );
    Ok(db.execute(&sql, (id.to_string(), json(entry)?))?)
}

fn delete(db: &Connection, table: &str, id: impl Display) -> Result<usize, Error> {
    let sql = format!("DELETE FROM {table} WHERE id = ?1");
    Ok(db.execute(&sql, [id.to_string()])?)
}

fn load<T: DeserializeOwned>(db: &Connection, table: &str) -> Result<Vec<T>, Error> {
    let sql = format!("SELECT data FROM {table} ORDER BY rowid");
    rows(db, &sql, (), |row| parse(table, row, 0))
}

fn rows<T>(
    db: &Connection,
    sql: &str,
    params: impl Params,
    read: impl Fn(&Row) -> Result<T, Error>,
) -> Result<Vec<T>, Error> {
    let mut query = db.prepare(sql)?;
    let mut rows = query.query(params)?;
    let mut entries = Vec::new();
    while let Some(row) = rows.next()? {
        entries.push(read(row)?);
    }
    Ok(entries)
}

/// The entry as JSON that is known to be readable. One that is not, such as a number that is
/// not finite, would keep mia from starting.
fn json<T: Serialize + DeserializeOwned>(entry: &T) -> Result<String, Error> {
    let json = serde_json::to_string(entry)?;
    serde_json::from_str::<T>(&json)?;
    Ok(json)
}

fn parse<T: DeserializeOwned>(table: &str, row: &Row, column: usize) -> Result<T, Error> {
    let json = row.get_ref(column)?.as_bytes().unwrap_or_default();
    serde_json::from_slice(json)
        .map_err(|error| Error::Damaged(format!("an entry in {table} is unreadable: {error}")))
}
