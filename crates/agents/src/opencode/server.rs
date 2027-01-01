//! `opencode serve --stdio`, spoken to over loopback HTTP and Server-Sent Events.

use std::{
    io::{BufRead as _, BufReader},
    path::Path,
    process::Command,
    thread,
    time::{Duration, Instant},
};

use base64::{Engine as _, prelude::BASE64_STANDARD};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::{Value, json};
use ureq::{
    Agent,
    http::{HeaderValue, Request, Uri},
};
use uuid::Uuid;

use super::{Defaults, model_ref, permission_rules, wire};
use crate::{
    Leash, OpenError, Settings,
    program::{CLIENT, Output, PATIENCE, Program, Said},
};

const CONNECTING: Duration = Duration::from_secs(10);

pub struct Server {
    pub client: Client,
    pub output: Output,
    pub password: String,
    pub base: String,
}

pub struct Client {
    program: Program,
    sse: Agent,
    line: Line,
}

/// The way to the server, which does not hold on to its program.
#[derive(Clone)]
struct Line {
    http: Agent,
    base: String,
    directory: String,
    auth: HeaderValue,
}

impl Server {
    /// Starts a loopback OpenCode server that exits when dropped or canceled.
    pub fn start(mut command: Command, folder: &Path, leash: &Leash) -> Result<Self, OpenError> {
        let password = Uuid::new_v4().to_string();
        command
            .args(["serve", "--stdio", "--port", "0", "--hostname", "127.0.0.1"])
            .env("OPENCODE_DISABLE_MODELS_FETCH", "1")
            // It passes the name on to its provider.
            .env("OPENCODE_CLIENT", CLIENT)
            .env("OPENCODE_PASSWORD", &password);
        let (program, output) = Program::start(command, leash)?;
        let end = Instant::now() + PATIENCE;
        let base = loop {
            let said = output.next_until(end).ok_or(OpenError::TimedOut)?;
            let line = match said {
                Said::Line(line) => line,
                Said::End(crash) => return Err(OpenError::Crashed(crash.unwrap_or_default())),
            };
            if let Ok(parsed) = serde_json::from_str::<Value>(&line)
                && let Some(url) = parsed["url"].as_str()
            {
                break url.trim_end_matches('/').to_owned();
            }
        };

        let http: Agent = Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .proxy(None)
            .timeout_global(Some(PATIENCE))
            .timeout_connect(Some(CONNECTING))
            .build()
            .into();
        let sse: Agent = Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .proxy(None)
            .timeout_global(None)
            .timeout_connect(Some(CONNECTING))
            .build()
            .into();
        leash.cancel.on_cancel({
            let (http, sse) = (http.clone(), sse.clone());
            move || {
                http.shutdown();
                sse.shutdown();
            }
        });

        let basic = BASE64_STANDARD.encode(format!("opencode:{password}"));
        let mut auth = HeaderValue::try_from(format!("Basic {basic}"))
            .expect("base64 fits into an HTTP header");
        auth.set_sensitive(true);
        let folder = folder.to_string_lossy();
        let directory = utf8_percent_encode(&folder, NON_ALPHANUMERIC).to_string();
        let client = Client {
            program,
            sse,
            line: Line {
                http,
                base: base.clone(),
                directory,
                auth,
            },
        };
        Ok(Self {
            client,
            output,
            password,
            base,
        })
    }

    /// Connects to `/api/event` before any turn runs and streams every event followed by `Said::End`.
    pub fn events(self) -> Result<(Client, Output), OpenError> {
        let Self { client, output, .. } = self;
        let uri: Uri = format!("{}/api/event", client.line.base)
            .parse()
            .map_err(|_| OpenError::Refused("invalid server address".into()))?;
        let mut request = Request::builder()
            .method("GET")
            .uri(&uri)
            .header("accept", "text/event-stream")
            .body(())
            .expect("valid request");
        request
            .headers_mut()
            .insert("authorization", client.line.auth.clone());
        let response = client
            .sse
            .run(request)
            .map_err(|error| OpenError::Refused(error.to_string()))?;
        let (parts, body) = response.into_parts();
        if !parts.status.is_success() {
            return Err(OpenError::Refused(format!(
                "event stream returned {}",
                parts.status
            )));
        }
        let lines = BufReader::new(body.into_reader())
            .split(b'\n')
            .map_while(Result::ok)
            .filter_map(|line| {
                let line = String::from_utf8_lossy(&line);
                let rest = line.trim_end_matches('\r').strip_prefix("data:")?;
                let payload = rest.strip_prefix(' ').unwrap_or(rest);
                (!payload.is_empty()).then(|| payload.to_owned())
            });
        Ok((client, output.instead(lines)))
    }
}

impl Client {
    pub fn call(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<(u16, Value), OpenError> {
        self.program
            .is_told(&json!({"method": method, "path": path, "body": body}));
        self.line.call(method, path, body)
    }

    /// Asks for something that can take as long as it likes, and lets `then` have the answer.
    pub fn post_aside(
        &self,
        path: String,
        body: Value,
        then: impl FnOnce(Result<(u16, Value), OpenError>) + Send + 'static,
    ) {
        self.program
            .is_told(&json!({"method": "POST", "path": path, "body": body}));
        let line = self.line.clone();
        thread::spawn(move || then(line.call("POST", &path, Some(&body))));
    }

    pub fn ask(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value, OpenError> {
        let (status, parsed) = self.call(method, path, body)?;
        if (200..300).contains(&status) {
            Ok(parsed)
        } else {
            Err(OpenError::Refused(wire::error_message(status, &parsed)))
        }
    }

    /// Whether the agent is at work in this session.
    pub(crate) fn is_running(&self, session: &str) -> bool {
        let active = self.ask("GET", "/api/session/active", None);
        active.is_ok_and(|active| active["data"][session].is_object())
    }

    /// Applies Mia's permissions, model selection and instructions to an OpenCode session.
    /// Returns any model-selection complaint from the server without failing the session.
    pub(crate) fn configure_session(
        &self,
        session: &str,
        settings: &Settings,
        session_allows: &[(String, String)],
        defaults: &Defaults,
        instructions: Option<&str>,
    ) -> Result<Option<String>, OpenError> {
        let rules = permission_rules(settings.permission, session_allows);
        self.ask(
            "PATCH",
            &format!("/api/session/{session}"),
            Some(&json!({"permissions": rules})),
        )?;
        let mut model_remark = None;
        if let Some(model) = model_ref(defaults, &settings.selection) {
            let (status, body) = self.call(
                "POST",
                &format!("/api/session/{session}/model"),
                Some(&json!({"model": model})),
            )?;
            if !(200..300).contains(&status) {
                model_remark = Some(wire::error_message(status, &body));
            }
        }
        if let Some(instructions) = instructions {
            let path = format!("/api/experimental/session/{session}/instructions/entries/mia");
            if instructions.is_empty() {
                let _ = self.call("DELETE", &path, None)?;
            } else {
                self.ask("PUT", &path, Some(&json!({"value": instructions})))?;
            }
        }
        Ok(model_remark)
    }

    pub fn end(&self) {
        self.line.http.clone().shutdown();
        self.sse.clone().shutdown();
        self.program.end();
    }
}

impl Line {
    fn call(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<(u16, Value), OpenError> {
        let join = if path.contains('?') { '&' } else { '?' };
        let url = format!("{}{path}{join}directory={}", self.base, self.directory);
        let uri: Uri = url
            .parse()
            .map_err(|_| OpenError::Refused("invalid request address".into()))?;
        let mut request = Request::builder()
            .method(method)
            .uri(&uri)
            .header("content-type", "application/json")
            .body(())
            .expect("valid request");
        request
            .headers_mut()
            .insert("authorization", self.auth.clone());
        let response = match body {
            Some(body) => self.http.run(request.map(|()| body.to_string())),
            None => self.http.run(request),
        };
        let response = response.map_err(|error| OpenError::Refused(error.to_string()))?;
        let (parts, mut body) = response.into_parts();
        let bytes = body
            .read_to_vec()
            .map_err(|error| OpenError::Refused(error.to_string()))?;
        let parsed = serde_json::from_slice(&bytes).unwrap_or_else(|_| {
            let text = String::from_utf8_lossy(&bytes).trim().to_owned();
            if text.is_empty() {
                Value::Null
            } else {
                Value::String(text)
            }
        });
        Ok((parts.status.as_u16(), parsed))
    }
}
