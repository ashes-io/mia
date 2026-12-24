use serde::{Deserialize, Serialize};

/// Names a page. Numbers are not used again, even after the browser was started anew.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PageId(pub u32);

/// What there is to know about a page without looking at it. The texts are chosen by the page:
/// they are for display and say nothing certain.
#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub id: PageId,
    /// The page that opened this one.
    pub opener: Option<PageId>,
    pub address: String,
    pub title: String,
    pub loading: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub control: Control,
    /// Until it is answered, the page stands still.
    pub dialog: Option<Dialog>,
    /// The page has asked for files and waits for `View::give_files`.
    pub wants_files: Option<WantsFiles>,
    /// The page ended by accident. It can be opened again.
    pub crashed: bool,
}

/// Who may act on a page. The other one can only look.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Control {
    Agent,
    User {
        /// Why the agent has asked the user to take over, if it has.
        asked: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Dialog {
    pub kind: DialogKind,
    pub message: String,
    /// The answer that the page suggests for a prompt.
    pub suggested: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DialogKind {
    Alert,
    Confirm,
    Prompt,
    /// The page asks whether the user really wants to leave it.
    BeforeUnload,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WantsFiles {
    One,
    Many,
}

/// What the user can do where they asked for a menu.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Menu {
    /// The address of the link there.
    pub link: Option<String>,
    /// Something is selected.
    pub can_copy: bool,
    /// Text can be put there.
    pub can_paste: bool,
}
