//! What a window asks, and what the service says about it. Both ends are the same build, so this
//! can be changed at will.

use std::{collections::BTreeMap, path::PathBuf};

use jiff::Timestamp;
use mia_browser::{Page, PageId};
use mia_domain::{
    AgentId, AutomationId, ChangedFile, Command, Event, Live, OptionValue, Picture, PictureId,
    Secret, SessionId, Space, Trouble, any_path,
};
use mia_engine::Position;
use mia_models::{Helper, Model, Provider};
use mia_terminal::Act;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::{
    edits::Edits,
    frames::{Frame, Number},
};

#[derive(Clone, Serialize, Deserialize)]
pub enum Question {
    /// Answered again and again, until the window has heard enough.
    Workbench,
    Engine(Box<Ask>),
    /// Something that is none of the engine's business.
    Word(Value),
    /// What the window says to the word with this number.
    Reply {
        word: Number,
        reply: Option<Value>,
    },
    /// What the user does in the terminal of this name.
    Act(Uuid, Act),
    /// Nothing more is wanted under this number.
    Enough,
}

/// What the engine is asked, or has to do.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub enum Ask {
    /// Like the workbench.
    Session(SessionId),
    /// Like the workbench.
    Review(SessionId),
    Do(Command),
    /// Done at most once under this identifier, even if asked again after a connection break.
    DoOnce {
        id: Uuid,
        command: Command,
    },
    Compare {
        worker: SessionId,
        file: ChangedFile,
    },
    Loss(SessionId),
    Earlier {
        session: SessionId,
        before: Position,
        limit: u32,
    },
    Runs {
        automation: AutomationId,
        limit: u32,
    },
    Files(Space),
    Instructions(SessionId),
    Workflows(Space),
    KeepWorkflow {
        space: Space,
        name: String,
        script: String,
    },
    KeepPicture {
        session: SessionId,
        id: PictureId,
        picture: Picture,
    },
    Picture {
        session: Option<SessionId>,
        id: PictureId,
    },
    KeepFile {
        session: Option<SessionId>,
        name: String,
        content: Vec<u8>,
    },
    ListFolder(#[serde(with = "any_path::option")] Option<PathBuf>),
    ReadDownload {
        session: SessionId,
        #[serde(with = "any_path")]
        path: PathBuf,
    },
    /// Like the workbench.
    Browsing,
    OpenPage {
        session: SessionId,
        address: Option<String>,
    },
    ClosePage(PageId),
    HandBack(PageId),
    BrowserProgram,
    NewerBrowser,
    /// Like the workbench.
    DownloadBrowser,
    Models(AgentId),
    Find(AgentId),
    DeleteVariable {
        agent: AgentId,
        name: String,
    },
    DeleteKey(Provider),
    CheckKey(Provider),
    ListModels(Provider),
    TestModel {
        provider: Provider,
        model: Model,
        options: BTreeMap<String, OptionValue>,
    },
    Draft {
        helper: Helper,
        material: String,
    },
    DraftAboutChanges {
        worker: SessionId,
        helper: Helper,
    },
}

impl From<Ask> for Question {
    fn from(ask: Ask) -> Self {
        Self::Engine(Box::new(ask))
    }
}

/// The pages of all sessions that have any, each oldest first.
pub type Pages = BTreeMap<SessionId, Vec<Page>>;

/// What is said about the browser.
#[derive(Serialize, Deserialize)]
pub enum Browsed {
    /// The first time.
    Anew(Pages),
    /// This has happened, or the pages are others since the last time.
    Changed(Option<mia_browser::Event>, Option<Pages>),
}

/// What is said about the workbench, with the time on the service's clock.
#[derive(Serialize, Deserialize)]
pub enum Seen<'a> {
    Trouble(Trouble),
    /// The first time, or after trouble, these are the changes since there was nothing.
    Anew(Timestamp, Edits<'a>),
    Changed(Timestamp, Edits<'a>),
}

/// What is new in a session. News of its terminal come between these, and before the first of
/// these that names it.
#[derive(Serialize, Deserialize)]
pub struct SessionNews {
    /// These say how things are, and not what has happened since the last ones.
    pub are_first: bool,
    pub events: Vec<Event>,
    pub earlier: Option<Position>,
    pub live: Live,
    /// The name of its terminal, if it has one.
    pub terminal: Option<Uuid>,
}

/// News of a terminal, which are no JSON.
pub struct TerminalNews<'a> {
    pub terminal: Uuid,
    pub news: &'a [u8],
}

/// Begins the news of a terminal. No JSON begins like that.
const TERMINAL: u8 = 1;

impl<'a> TerminalNews<'a> {
    pub fn frame(&self, number: Number) -> Frame {
        Frame::of(number, &[&[TERMINAL], self.terminal.as_bytes(), self.news])
    }

    pub fn read(said: &'a [u8]) -> Option<Self> {
        let (terminal, news) = said.strip_prefix(&[TERMINAL])?.split_first_chunk()?;
        let terminal = Uuid::from_bytes(*terminal);
        Some(Self { terminal, news })
    }
}

/// Begins a secret sent from a window to the service. No JSON begins like that, and nothing comes
/// back in this form.
const SECRET: u8 = 2;

/// Whose secret is being handed to the service. The secret itself is never in JSON.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub enum GiveSecret {
    ProviderKey(Provider),
    Variable { agent: AgentId, name: String },
}

pub struct SecretFrame;

impl SecretFrame {
    pub fn frame(number: Number, give: &GiveSecret, secret: &Secret) -> serde_json::Result<Frame> {
        let place = serde_json::to_vec(give)?;
        let length = (place.len() as u32).to_le_bytes();
        Ok(Frame::of(
            number,
            &[&[SECRET], &length, &place, secret.expose().as_bytes()],
        ))
    }

    pub fn read(said: &[u8]) -> Option<Result<(GiveSecret, Secret), ()>> {
        let rest = said.strip_prefix(&[SECRET])?;
        let decode = || {
            let (length, rest) = rest.split_first_chunk::<4>()?;
            let length = u32::from_le_bytes(*length) as usize;
            let (place, secret) = rest.split_at_checked(length)?;
            let give = serde_json::from_slice(place).ok()?;
            let secret = std::str::from_utf8(secret).ok()?;
            Some((give, Secret::new(secret)))
        };
        Some(decode().ok_or(()))
    }
}

/// What the service says by itself.
#[derive(Serialize, Deserialize)]
pub enum Remark {
    Word { word: Number, said: Value },
    Goodbye,
}
