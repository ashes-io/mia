use std::path::PathBuf;

use crate::{Dialog, NoBrowser, PageId};

/// Why an action was not carried out, in words for the agent. What a page says in them is quoted
/// and named untrusted.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum Refusal {
    /// The user has to say yes first. Once `Browser::allow` was told, the agent can try again.
    #[error("the user has to allow this first: {0}")]
    NeedsApproval(Approval),
    #[error("there is no page {}", .0.0)]
    NoSuchPage(PageId),
    #[error(
        "element {0} is gone, because it was removed or its document was replaced; take a new snapshot"
    )]
    StaleRef(u32),
    #[error("element {element} is covered by another one; untrusted_element: {by:?}")]
    Covered { element: u32, by: String },
    #[error("element {element} cannot be used like this: {reason}")]
    NotUsable { element: u32, reason: String },
    #[error(
        "the user has control of this page; you can look at it, and will get a message when it is yours again"
    )]
    UserHasControl,
    #[error(
        "the page shows a dialog that has to be answered first; kind: {:?}, untrusted_message: {:?}",
        .0.kind, .0.message
    )]
    DialogOpen(Dialog),
    #[error("the page shows no dialog")]
    NoDialog,
    #[error("{address} could not be opened: {reason}")]
    NotOpened { address: String, reason: String },
    #[error("{0} leads out of the browser; only http and https addresses are opened")]
    OtherProgram(String),
    #[error("the page has not asked for files; name one of its file fields")]
    NoFilesWanted,
    #[error("{} is not in the folder of this session; only files from there can be uploaded", .0.display())]
    OutsideFolder(PathBuf),
    #[error("the page crashed; open an address in it to start it again")]
    PageCrashed,
    #[error("the page does not respond; open an address in it to stop what it does")]
    Unresponsive,
    #[error("this did not come true in time")]
    TimedOut,
    #[error("the script failed; untrusted_error: {0:?}")]
    Script(String),
    #[error("there is no key {0}; examples are Enter, ArrowDown, a and Control+a")]
    UnknownKey(String),
    #[error("the browser ended; opening a page starts it again")]
    BrowserEnded,
    #[error(transparent)]
    NoBrowser(NoBrowser),
    /// The browser itself said no.
    #[error("the browser refused: {0}")]
    Failed(String),
}

/// Something an agent may do once the user has said yes. It holds for one session.
#[derive(Clone, Debug, PartialEq, Eq, Hash, thiserror::Error)]
pub enum Approval {
    /// Open pages of a host in a private network.
    #[error("open pages of {host}, which is in a private network")]
    PrivateHost { host: String },
    /// Give these files to a page of this host.
    #[error("upload {} to {to}", list(files))]
    Upload { files: Vec<PathBuf>, to: String },
}

fn list(files: &[PathBuf]) -> String {
    let names = files.iter().map(|file| file.display().to_string());
    names.collect::<Vec<_>>().join(", ")
}
