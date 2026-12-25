use std::time::Duration;

use mia_domain::OptionError;
use serde::{Deserialize, Serialize};

/// Why a call failed, or cannot work with these settings. The words are for the user. They quote
/// what the provider said, but never the key.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, thiserror::Error)]
pub enum CallError {
    #[error("the address must begin with http:// or https://, name a server and have no query")]
    InvalidAddress,
    #[error("the proxy must look like http://host:port or socks5://host:port")]
    InvalidProxy,
    #[error("the header {0} has a name or a value that cannot be sent")]
    InvalidHeader(String),
    /// A setting holds a secret, and settings are stored as plain text.
    #[error("{}", exposed(.0))]
    Exposed(Field),
    #[error("the option {0} does not say where in the request its value goes")]
    Undeliverable(String),
    #[error("the option {option} cannot have this value: {error}")]
    InvalidOption { option: String, error: OptionError },

    #[error("the environment variable {0} is not set")]
    MissingVariable(String),
    #[error("no key is stored for this address")]
    MissingKey,
    #[error("the key contains characters that cannot be sent")]
    InvalidKey,
    #[error("the system keyring does not work: {0}")]
    Keyring(String),
    #[error("keys go to another computer only over a paired and encrypted connection")]
    NotEncrypted,

    #[error("cannot reach {host}: {reason}")]
    Unreachable { host: String, reason: String },
    #[error("the proxy {proxy} makes no connection: {reason}")]
    ProxyFailed { proxy: String, reason: String },
    #[error("there was no answer within {seconds} seconds")]
    TimedOut { seconds: u32 },
    #[error("the connection broke before the answer was complete: {0}")]
    Broken(String),

    /// The server sends its callers to another address. mia does not follow, because the key was
    /// not meant for that one.
    #[error("the server says that its address is now {0}")]
    Moved(String),
    #[error("nothing answers at {url}: {message}")]
    WrongAddress { url: String, message: String },
    #[error("the server's answer does not follow the protocol chosen for it")]
    WrongProtocol,
    #[error("the key was refused: {0}")]
    KeyRefused(String),
    #[error("the provider has no such model: {0}")]
    NoSuchModel(String),
    #[error("the provider refused the request (status {status}): {message}")]
    Refused {
        status: u16,
        message: String,
        /// The option it objects to, if it says so.
        option: Option<String>,
    },
    #[error("too many requests: {message}")]
    RateLimited {
        message: String,
        /// How long the provider asks to be left alone.
        retry_after: Option<Duration>,
    },
    #[error("the provider has a problem (status {status}): {message}")]
    ServerFailed { status: u16, message: String },

    #[error("the answer was cut off because it reached the output limit")]
    OutputLimit,
    #[error("the model gave no answer ({0})")]
    NoText(String),
    #[error("the call was cancelled")]
    Cancelled,
}

/// The setting to change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Field {
    Protocol,
    Address,
    Key,
    Header(String),
    Timeout,
    Proxy,
    Model,
    OutputLimit,
    Option(String),
}

impl CallError {
    /// Where to look first, unless no setting is to blame.
    pub fn field(&self) -> Option<Field> {
        Some(match self {
            Self::InvalidAddress
            | Self::Unreachable { .. }
            | Self::Moved(_)
            | Self::WrongAddress { .. } => Field::Address,
            Self::InvalidProxy | Self::ProxyFailed { .. } => Field::Proxy,
            Self::InvalidHeader(name) => Field::Header(name.clone()),
            Self::Exposed(field) => field.clone(),
            Self::Undeliverable(option)
            | Self::InvalidOption { option, .. }
            | Self::Refused {
                option: Some(option),
                ..
            } => Field::Option(option.clone()),
            Self::MissingVariable(_)
            | Self::MissingKey
            | Self::InvalidKey
            | Self::Keyring(_)
            | Self::NotEncrypted
            | Self::KeyRefused(_) => Field::Key,
            Self::TimedOut { .. } => Field::Timeout,
            Self::WrongProtocol => Field::Protocol,
            Self::NoSuchModel(_) => Field::Model,
            Self::OutputLimit => Field::OutputLimit,
            Self::Broken(_)
            | Self::Refused { option: None, .. }
            | Self::RateLimited { .. }
            | Self::ServerFailed { .. }
            | Self::NoText(_)
            | Self::Cancelled => return None,
        })
    }
}

fn exposed(field: &Field) -> String {
    match field {
        Field::Header(name) => format!(
            "the header {name} would be stored as plain text; write {{key}} where the key belongs"
        ),
        Field::Proxy => "a password in the proxy address would be stored as plain text; set it in \
                         the environment variable HTTPS_PROXY instead"
            .into(),
        _ => "a password in the address would be stored as plain text; use the key instead".into(),
    }
}
