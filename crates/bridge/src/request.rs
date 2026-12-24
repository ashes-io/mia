use base64::{Engine as _, prelude::BASE64_STANDARD};
use mia_domain::SessionId;
use serde::{Deserialize, Serialize};

use crate::Call;

/// Something an agent wants from the engine.
///
/// It can still arrive a moment after its session was revoked.
pub struct Request {
    pub session: SessionId,
    pub ask: Ask,
}

/// Except for `WaitingHook`, the agent stands still until it is answered, so do that at once.
pub enum Ask {
    /// The agent calls a tool its role has.
    Call(Call, Responder<ToolResult>),
    /// One of the agent's hooks has run.
    Hook(HookInput, Responder<HookOutput>),
    /// A hook that stays open in the background. Keep the responder until there is mail for the
    /// agent. Dropping it, for example in favour of a newer one, ends the hook without a word.
    WaitingHook(HookInput, Responder<HookOutput>),
}

/// What an agent told its hook. Only the agent's adapter can make sense of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HookInput {
    /// The event named in the hook's configuration.
    pub event: String,
    /// What the hook read from its standard input, unchanged.
    pub input: String,
}

/// What a hook says to its agent and how it exits. The default is silence and success.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HookOutput {
    pub stdout: String,
    pub stderr: String,
    pub code: u8,
}

/// What a tool tells the model.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolResult {
    pub(crate) content: Content,
    pub(crate) is_error: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Content {
    Text(String),
    /// A PNG file in Base64.
    Picture(String),
}

impl ToolResult {
    pub fn ok(text: impl Into<String>) -> Self {
        Self {
            content: Content::Text(text.into()),
            is_error: false,
        }
    }

    /// `png` is a file in that format.
    pub fn picture(png: &[u8]) -> Self {
        Self {
            content: Content::Picture(BASE64_STANDARD.encode(png)),
            is_error: false,
        }
    }

    /// The call had no effect. `text` says why, and how to do it right.
    pub fn error(text: impl Into<String>) -> Self {
        Self {
            content: Content::Text(text.into()),
            is_error: true,
        }
    }
}

/// Takes the answer to one request. Dropping it tells the agent that there is none.
pub struct Responder<T>(Option<Deliver<T>>);

type Deliver<T> = Box<dyn FnOnce(Option<T>) -> bool + Send>;

/// Nobody is there to take the answer: the agent has ended, given up or canceled its call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gone;

impl<T> Responder<T> {
    /// `deliver` gets the answer, or `None` if there is none, and says whether it arrived.
    pub fn new(deliver: impl FnOnce(Option<T>) -> bool + Send + 'static) -> Self {
        Self(Some(Box::new(deliver)))
    }

    pub fn send(mut self, answer: T) -> Result<(), Gone> {
        let deliver = self.0.take().expect("only sending or dropping takes it");
        if deliver(Some(answer)) {
            Ok(())
        } else {
            Err(Gone)
        }
    }
}

impl<T> Drop for Responder<T> {
    fn drop(&mut self) {
        if let Some(deliver) = self.0.take() {
            deliver(None);
        }
    }
}
