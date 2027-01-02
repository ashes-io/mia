//! Keeps the promise of [`PROTOCOL`](super::PROTOCOL) for all that goes over as JSON. What does
//! not, such as the news of a terminal, has nobody to watch over it.

#[path = "../../tests/recording/mod.rs"]
mod recording;

use mia_browser::{Fetched, NoBrowser, Program};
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

#[test]
#[cfg_attr(windows, ignore = "a path that is no text is other bytes there")]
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
    all.compare::<AgentSettings>("settings of agents");
    all.compare::<BrowserSettings>("settings of the browser");
    all.compare::<Limits>("limits");
    all.compare::<MissionSettings>("settings of missions");
    all.compare::<NoticeSettings>("settings of notices");
    all.compare::<TemplateSettings>("templates");
    all.compare::<UserSettings>("settings of the user");
    all.compare::<SessionNews>("session");
    all.compare::<Refused>("refused");
    all.compare::<Review>("review");
    all.compare::<Loss>("loss");
    all.compare::<Page>("earlier entries");
    all.compare::<Run>("run");
    all.compare::<(BotFile, Written)>("file of a bot");
    all.compare::<MemoryHit>("memory that was found");
    all.compare::<MemoryRecord>("memory");
    all.compare::<SessionInstructions>("instructions");
    all.compare::<KeptWorkflow>("workflow");
    all.compare::<Picture>("picture");
    all.compare::<FolderListing>("folder");
    all.compare::<Profile>("agent");
    all.compare::<ModelSpec>("model");
    all.compare::<Installation>("installation");
    all.compare::<Draft>("draft");
    all.compare::<Browsed>("browser");
    all.compare::<Program>("program of the browser");
    all.compare::<NoBrowser>("no browser");
    all.compare::<Fetched>("download of a browser");
    all.compare::<pages::Said>("said to a page");
    all.compare::<pages::Shown>("shown of a page");
    all.compare::<Remark>("remark");
    all.conclude();
}
