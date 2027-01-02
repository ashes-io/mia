//! Keeps the promise of [`PROTOCOL`](super::PROTOCOL) for all that goes over as JSON. What does
//! not, such as the news of a terminal, has nobody to watch over it.

#[path = "../../tests/recording/mod.rs"]
mod recording;

use mia_browser::{DownloadError, Fetched, NoBrowser, Program};
use mia_domain::*;
use mia_models::Draft;
use mia_news::Page;

use self::recording::Recording;
use super::{Challenge, CodePayload, Knock, Welcome};
use crate::{
    meeting::Purpose,
    pages,
    questions::{Browsed, GiveSecret, Question, Remark, Seen, SessionNews},
};

/// What the engine answers to one question or another, and what is in the settings.
type Answers = (
    Refused,
    Review,
    Loss,
    Page,
    Vec<Run>,
    Vec<(BotFile, Written)>,
    Vec<MemoryHit>,
    Vec<MemoryRecord>,
    SessionInstructions,
    Vec<KeptWorkflow>,
    Picture,
    FolderListing,
    Vec<ModelSpec>,
    Installation,
    Draft,
);
type BrowserAnswers = (Result<Program, NoBrowser>, Fetched, DownloadError);
type Settings = (
    AgentSettings,
    BrowserSettings,
    Limits,
    MissionSettings,
    NoticeSettings,
    TemplateSettings,
    UserSettings,
);

#[test]
fn what_goes_over_is_as_it_was_recorded() {
    let mut all = Recording::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/protocol.json"));
    all.compare::<CodePayload>("pairing code");
    all.compare::<Challenge>("challenge");
    all.compare::<Knock>("knock");
    all.compare::<Welcome>("welcome");
    all.compare::<Purpose>("purpose");
    all.compare::<Question>("question");
    all.compare::<GiveSecret>("secret");
    all.compare::<Seen>("workbench");
    all.compare::<Settings>("settings");
    all.compare::<SessionNews>("session");
    all.compare::<Answers>("answers");
    all.compare::<Browsed>("browser");
    all.compare::<BrowserAnswers>("answers about the browser");
    all.compare::<pages::Said>("said to a page");
    all.compare::<pages::Shown>("shown of a page");
    all.compare::<Remark>("remark");
    all.conclude();
}
