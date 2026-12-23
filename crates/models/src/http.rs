//! One request and its response, with every way it can fail put into words.

use std::{io, time::Duration};

use serde_json::Value;
use ureq::{
    Agent, Timeout,
    http::{HeaderMap, HeaderName, HeaderValue, Request, Uri},
    tls::{RootCerts, TlsConfig},
};

use crate::{CallError, Cancel, Provider, protocol::Api, provider::KEY};

/// How long looking up a server and connecting to it may take. Neither can be interrupted.
const CONNECTING: Duration = Duration::from_secs(10);

const _: () = assert!(
    log::STATIC_MAX_LEVEL as usize <= log::LevelFilter::Debug as usize,
    "requests would be logged byte by byte, with the key in them"
);

/// The way to one provider. It is good for several requests.
pub struct Connection {
    agent: Agent,
    base_url: String,
    headers: HeaderMap,
    proxy: Option<ureq::Proxy>,
    timeout: u32,
}

pub struct Reply {
    pub status: u16,
    pub body: Vec<u8>,
    headers: HeaderMap,
}

impl Reply {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name)?.to_str().ok()
    }
}

impl Connection {
    pub fn new(
        provider: &Provider,
        api: &dyn Api,
        key: Option<&str>,
        cancel: &Cancel,
    ) -> Result<Self, CallError> {
        let proxy = provider.route()?;
        let timeout = Duration::from_secs(provider.timeout.get().into());
        let tls = TlsConfig::builder().root_certs(RootCerts::PlatformVerifier);
        let agent: Agent = Agent::config_builder()
            .user_agent(concat!("mia/", env!("CARGO_PKG_VERSION")))
            .http_status_as_error(false)
            // Following one would hand the key to whatever address the server names.
            .max_redirects(0)
            .max_redirects_will_error(false)
            .timeout_global(Some(timeout))
            .timeout_resolve(Some(CONNECTING))
            .timeout_connect(Some(CONNECTING))
            .proxy(proxy.clone())
            .tls_config(tls.build())
            .build()
            .into();
        cancel.on_cancel({
            let agent = agent.clone();
            move || agent.shutdown()
        });

        // The provider's own headers come last and replace the protocol's.
        let placed = provider.headers.values().any(|value| value.contains(KEY));
        let mut headers = HeaderMap::new();
        insert(&mut headers, "content-type", "application/json")?;
        for (name, value) in api.headers(key.filter(|_| !placed)) {
            insert(&mut headers, name, &value)?;
        }
        for (name, value) in &provider.headers {
            if value.contains(KEY) {
                let key = key.ok_or(CallError::MissingKey)?;
                insert(&mut headers, name, &value.replace(KEY, key))?;
            } else {
                insert(&mut headers, name, value)?;
            }
        }
        Ok(Self {
            agent,
            base_url: provider.address()?.into(),
            headers,
            proxy,
            timeout: provider.timeout.get(),
        })
    }

    pub fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base_url)
    }

    /// Posts the body or, without one, gets what is there.
    pub fn send(&self, path: &str, body: Option<&Value>) -> Result<Reply, CallError> {
        let uri: Uri = self
            .url(path)
            .parse()
            .map_err(|_| CallError::InvalidAddress)?;
        let mut request = Request::builder()
            .method(if body.is_some() { "POST" } else { "GET" })
            .uri(&uri)
            .body(())
            .expect("both are valid");
        *request.headers_mut() = self.headers.clone();
        let response = match body {
            Some(body) => self.agent.run(request.map(|()| body.to_string())),
            None => self.agent.run(request),
        };
        let response = response.map_err(|error| self.unsent(&uri, error))?;
        let (parts, mut body) = response.into_parts();
        Ok(Reply {
            status: parts.status.as_u16(),
            headers: parts.headers,
            body: body.read_to_vec().map_err(|error| self.broken(error))?,
        })
    }

    /// Why there is no response at all.
    fn unsent(&self, uri: &Uri, error: ureq::Error) -> CallError {
        let connecting = match &error {
            ureq::Error::Timeout(Timeout::Resolve | Timeout::Connect) => true,
            ureq::Error::Timeout(_) => false,
            ureq::Error::Io(error) => !matches!(
                error.kind(),
                io::ErrorKind::ConnectionReset
                    | io::ErrorKind::BrokenPipe
                    | io::ErrorKind::UnexpectedEof
            ),
            _ => true,
        };
        if !connecting {
            return self.broken(error);
        }
        let reason = reason(&error);
        let proxy = self.proxy.as_ref().filter(|proxy| !proxy.is_no_proxy(uri));
        match proxy {
            Some(proxy) if !is_tls(&error) => CallError::ProxyFailed {
                proxy: format!("{}:{}", proxy.host(), proxy.port()),
                reason,
            },
            _ => CallError::Unreachable {
                host: uri.host().unwrap_or_default().into(),
                reason,
            },
        }
    }

    fn broken(&self, error: ureq::Error) -> CallError {
        match error {
            ureq::Error::Timeout(_) => CallError::TimedOut {
                seconds: self.timeout,
            },
            error => CallError::Broken(reason(&error)),
        }
    }
}

fn insert(headers: &mut HeaderMap, name: &str, value: &str) -> Result<(), CallError> {
    let invalid = || CallError::InvalidHeader(name.into());
    let name = HeaderName::try_from(name).map_err(|_| invalid())?;
    let mut value = HeaderValue::try_from(value).map_err(|_| invalid())?;
    // Any of them may hold the key. This keeps them out of debug output.
    value.set_sensitive(true);
    headers.insert(name, value);
    Ok(())
}

fn is_tls(error: &ureq::Error) -> bool {
    match error {
        ureq::Error::Rustls(_) | ureq::Error::Tls(_) => true,
        ureq::Error::Io(error) => error.kind() == io::ErrorKind::InvalidData,
        _ => false,
    }
}

/// The error without the prefixes `ureq` puts in front of it.
fn reason(error: &ureq::Error) -> String {
    match error {
        ureq::Error::Io(error) => error.to_string(),
        ureq::Error::Rustls(error) => error.to_string(),
        ureq::Error::ConnectProxyFailed(reason) => reason.clone(),
        ureq::Error::Timeout(_) => "it took too long".into(),
        other => other.to_string(),
    }
}
