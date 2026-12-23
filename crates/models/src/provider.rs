use std::{collections::BTreeMap, num::NonZeroU32};

use mia_domain::ProviderId;
use serde::{Deserialize, Serialize};
use ureq::http::{HeaderName, HeaderValue, Uri};

use crate::{CallError, Field, Model};

/// Stands for the key in the value of an extra header.
pub const KEY: &str = "{key}";

/// Headers that serve to prove who is calling.
const SECRET_HEADERS: [&str; 6] = [
    "api-key",
    "authorization",
    "cookie",
    "proxy-authorization",
    "x-api-key",
    "x-goog-api-key",
];

/// An AI API that mia can call, with the models that are set up for it.
///
/// It holds no key, only where to find one, so it can be stored and shown as it is. That is true
/// only as long as it has no [`problems`](Self::problems): these include passwords in places
/// where they do not belong.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Provider {
    pub id: ProviderId,
    pub name: String,
    pub protocol: Protocol,
    /// The address without the part that the protocol sets, as in the provider's own instructions:
    /// `https://api.anthropic.com`, but `https://api.openai.com/v1`.
    pub base_url: String,
    #[serde(default)]
    pub key: KeySource,
    /// Sent with every request, in place of mia's own header of the same name. [`KEY`] in a value
    /// stands for the key, which is then sent only there.
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    /// How many seconds one try may take.
    #[serde(default = "default_timeout")]
    pub timeout: NonZeroU32,
    /// How often a call is tried again after a failure that may pass.
    #[serde(default = "default_retries")]
    pub retries: u8,
    #[serde(default)]
    pub proxy: Proxy,
    #[serde(default)]
    pub models: Vec<Model>,
}

/// The language an API speaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Protocol {
    AnthropicMessages,
    OpenAiResponses,
    /// What nearly all other providers and local servers imitate.
    OpenAiChat,
    Gemini,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeySource {
    /// The provider asks for none.
    #[default]
    None,
    /// The environment variable with this name, as mia itself sees it.
    Environment(String),
    /// The system's keyring, where [`Provider::store_key`] puts it.
    Keyring,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Proxy {
    /// What `ALL_PROXY`, `HTTPS_PROXY`, `HTTP_PROXY` and `NO_PROXY` say.
    #[default]
    Environment,
    /// Straight to the provider.
    None,
    /// `http://host:port`, `https://host:port`, `socks4://host:port` or `socks5://host:port`.
    Address(String),
}

fn default_timeout() -> NonZeroU32 {
    const { NonZeroU32::new(60).unwrap() }
}

fn default_retries() -> u8 {
    2
}

impl Provider {
    pub fn new(
        id: ProviderId,
        name: impl Into<String>,
        protocol: Protocol,
        base_url: impl Into<String>,
    ) -> Self {
        Self {
            id,
            name: name.into(),
            protocol,
            base_url: base_url.into(),
            key: KeySource::default(),
            headers: BTreeMap::new(),
            timeout: default_timeout(),
            retries: default_retries(),
            proxy: Proxy::default(),
            models: Vec::new(),
        }
    }

    /// Everything about the connection that cannot work or must not be stored. Nothing is sent to
    /// find out. The models have [`problems`](Model::problems) of their own.
    pub fn problems(&self) -> Vec<CallError> {
        let headers = self.headers.iter();
        let headers = headers.filter_map(|(name, value)| check_header(name, value).err());
        let mut problems: Vec<_> = self.address().err().into_iter().chain(headers).collect();
        problems.extend(self.route().err());
        problems
    }

    /// The base URL without a slash at its end, once it is known to be usable.
    pub(crate) fn address(&self) -> Result<&str, CallError> {
        let address = self.base_url.trim().trim_end_matches('/');
        let uri: Uri = address.parse().map_err(|_| CallError::InvalidAddress)?;
        if uri
            .authority()
            .is_some_and(|server| server.as_str().contains('@'))
        {
            return Err(CallError::Exposed(Field::Address));
        }
        let is_web = matches!(uri.scheme_str(), Some("http" | "https"));
        if !is_web || !names_server(&uri) || uri.query().is_some() {
            return Err(CallError::InvalidAddress);
        }
        Ok(address)
    }

    pub(crate) fn route(&self) -> Result<Option<ureq::Proxy>, CallError> {
        let address = match &self.proxy {
            Proxy::Environment => return Ok(ureq::Proxy::try_from_env()),
            Proxy::None => return Ok(None),
            Proxy::Address(address) => address.trim(),
        };
        let proxy = ureq::Proxy::new(address).map_err(|_| CallError::InvalidProxy)?;
        if proxy.username().is_some() || proxy.password().is_some() {
            return Err(CallError::Exposed(Field::Proxy));
        }
        if !names_server(proxy.uri()) {
            return Err(CallError::InvalidProxy);
        }
        Ok(Some(proxy))
    }
}

/// Whether there is a host and, if there is anything after it, a port.
fn names_server(uri: &Uri) -> bool {
    uri.authority().is_some_and(|server| {
        let host = server.host();
        let port = server.port().map(|port| format!(":{port}"));
        !host.is_empty() && server.as_str() == format!("{host}{}", port.unwrap_or_default())
    })
}

fn check_header(name: &str, value: &str) -> Result<(), CallError> {
    let sendable = HeaderName::try_from(name).is_ok() && HeaderValue::try_from(value).is_ok();
    if !sendable {
        return Err(CallError::InvalidHeader(name.into()));
    }
    if SECRET_HEADERS.contains(&name.to_lowercase().as_str()) && !value.contains(KEY) {
        return Err(CallError::Exposed(Field::Header(name.into())));
    }
    Ok(())
}
