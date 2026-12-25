use std::{
    collections::BTreeMap,
    sync::mpsc,
    time::{Duration, Instant},
};

use jiff::{Timestamp, fmt::rfc2822};
use mia_domain::{OptionValue, Secret};
use serde_json::Value;

use crate::{
    CallError, Cancel, Keys, Model, Provider,
    http::{Connection, Reply},
    model::{Piece, merge},
    protocol::{self, Api, End, Refusal},
};

/// What a model is asked.
#[derive(Clone, Copy, Debug)]
pub struct Prompt<'a> {
    /// What it is to do. May be empty.
    pub instructions: &'a str,
    /// What it is to do that with.
    pub input: &'a str,
}

/// What a model answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Completion {
    pub text: String,
    pub usage: Usage,
}

/// What a call sends to a provider, apart from the headers.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub url: String,
    pub body: Value,
}

/// Tokens a call has used, where the provider says so.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    /// Everything the model read, from a cache or not.
    pub input: Option<u64>,
    /// Everything it wrote, including its reasoning.
    pub output: Option<u64>,
}

/// All of these but [`request`](Provider::request) block until the answer is there, and before
/// that until the user has unlocked the keyring, so they belong on a thread of their own. A
/// cancelled call hangs up at once, or within ten seconds if it is still connecting.
impl Provider {
    /// What [`ask`](Self::ask) would send, to show it. Nothing is sent, and no key is looked up.
    pub fn request(
        &self,
        model: &Model,
        chosen: &BTreeMap<String, OptionValue>,
        prompt: &Prompt,
    ) -> Result<Request, CallError> {
        let api = protocol::api(self.protocol);
        Ok(Request {
            url: format!("{}{}", self.address()?, api.path(&model.id)),
            body: body(api, model, &model.pieces(chosen)?, prompt),
        })
    }

    /// Asks a model of this provider. `chosen` are values for the model's options; the defaults
    /// of the others apply.
    pub fn ask(
        &self,
        model: &Model,
        chosen: &BTreeMap<String, OptionValue>,
        prompt: &Prompt,
        keys: &dyn Keys,
        cancel: &Cancel,
    ) -> Result<Completion, CallError> {
        Call::new(self, keys, cancel)?.ask(model, chosen, prompt, self.retries)
    }

    /// Makes one short call to find out whether it works, and says how long the answer took.
    /// It is not tried again, so that the error is the one the user would run into.
    pub fn test(
        &self,
        model: &Model,
        chosen: &BTreeMap<String, OptionValue>,
        keys: &dyn Keys,
        cancel: &Cancel,
    ) -> Result<Duration, CallError> {
        let call = Call::new(self, keys, cancel)?;
        let prompt = Prompt {
            instructions: "",
            input: "Reply with the word ok.",
        };
        let start = Instant::now();
        call.ask(model, chosen, &prompt, 0)?;
        Ok(start.elapsed())
    }

    /// The models the provider says it has, with all it says about them.
    pub fn list_models(&self, keys: &dyn Keys, cancel: &Cancel) -> Result<Vec<Model>, CallError> {
        let call = Call::new(self, keys, cancel)?;
        let mut models = Vec::new();
        let mut page = None;
        loop {
            let path = call.api.list_path(page.as_deref());
            let response = call.send(&path, None, &[], self.retries)?;
            let list = call.api.list(&response).ok_or(CallError::WrongProtocol)?;
            models.extend(list.models);
            if list.next.is_none() || list.next == page {
                return Ok(models);
            }
            page = list.next;
        }
    }
}

struct Call<'a> {
    api: &'static dyn Api,
    connection: Connection,
    key: Option<Secret>,
    /// The longest a server can ask us to wait.
    patience: Duration,
    cancel: &'a Cancel,
}

impl<'a> Call<'a> {
    fn new(provider: &Provider, keys: &dyn Keys, cancel: &'a Cancel) -> Result<Self, CallError> {
        if let Some(problem) = provider.problems().into_iter().next() {
            return Err(problem);
        }
        let api = protocol::api(provider.protocol);
        let key = provider.find_key(keys)?;
        Ok(Self {
            connection: Connection::new(provider, api, key.as_ref().map(Secret::expose), cancel)?,
            api,
            key,
            patience: Duration::from_secs(provider.timeout.get().into()),
            cancel,
        })
    }

    fn ask(
        &self,
        model: &Model,
        chosen: &BTreeMap<String, OptionValue>,
        prompt: &Prompt,
        retries: u8,
    ) -> Result<Completion, CallError> {
        let pieces = model.pieces(chosen)?;
        let request = body(self.api, model, &pieces, prompt);
        let path = self.api.path(&model.id);
        let response = self.send(&path, Some(&request), &pieces, retries);
        let response = response.map_err(|error| self.wrong_model(error))?;

        let answer = self.api.answer(&response);
        let answer = answer.ok_or(CallError::WrongProtocol)?;
        match answer.end {
            End::OutputLimit => Err(CallError::OutputLimit),
            End::Other(reason) => Err(CallError::NoText(self.without_key(&reason))),
            End::Done if answer.text.trim().is_empty() => {
                Err(CallError::NoText("it is empty".into()))
            }
            End::Done => Ok(Completion {
                text: answer.text,
                usage: answer.usage,
            }),
        }
    }

    /// Status 404 can mean the address or the model. If the server has a list of models where
    /// the address says, it is the model.
    fn wrong_model(&self, error: CallError) -> CallError {
        match error {
            CallError::WrongAddress { message, .. }
                if self.send(&self.api.list_path(None), None, &[], 0).is_ok() =>
            {
                CallError::NoSuchModel(message)
            }
            error => error,
        }
    }

    /// Sends the request until there is an answer or no point in trying again.
    fn send(
        &self,
        path: &str,
        body: Option<&Value>,
        pieces: &[Piece],
        retries: u8,
    ) -> Result<Value, CallError> {
        for tries in 0.. {
            let (error, pause) = match self.connection.send(path, body) {
                Ok(reply) if matches!(reply.status, 200..300) => {
                    return serde_json::from_slice(&reply.body)
                        .map_err(|_| CallError::WrongProtocol);
                }
                Ok(reply) => self.refused(path, &reply, pieces),
                Err(error) => (error, None),
            };
            if self.cancel.is_canceled() {
                break;
            }
            let may_pass = matches!(
                error,
                CallError::Broken(_)
                    | CallError::RateLimited { .. }
                    | CallError::ServerFailed { .. }
            );
            let pause = pause.unwrap_or(Duration::from_secs(1 << tries.min(5)));
            if !may_pass || tries >= retries || pause > self.patience {
                return Err(error);
            }
            sleep(self.cancel, pause);
        }
        Err(CallError::Cancelled)
    }

    /// What the status means, and how long the server asks to be left alone.
    fn refused(
        &self,
        path: &str,
        reply: &Reply,
        pieces: &[Piece],
    ) -> (CallError, Option<Duration>) {
        let refusal = Refusal::read(&reply.body);
        let status = reply.status;
        let message = match refusal.message.as_str() {
            "" => format!("status {status}"),
            message => shorten(&self.without_key(message)),
        };
        let pause = retry_after(reply);
        let error = match status {
            300..=399 => {
                let place = reply.header("location").unwrap_or("unknown");
                CallError::Moved(self.without_key(place))
            }
            _ if refusal.is_about_the_model() => CallError::NoSuchModel(message),
            401 | 403 => CallError::KeyRefused(message),
            _ if refusal.is_about_the_key() => CallError::KeyRefused(message),
            404 => CallError::WrongAddress {
                url: self.connection.url(path),
                message,
            },
            429 => CallError::RateLimited {
                message,
                retry_after: pause,
            },
            408 | 500.. => CallError::ServerFailed { status, message },
            _ => {
                let objected = |piece: &&Piece| refusal.fields.iter().any(|path| piece.sets(path));
                let option = pieces.iter().find(objected);
                CallError::Refused {
                    status,
                    message,
                    option: option.map(|piece| piece.option.into()),
                }
            }
        };
        (error, pause)
    }

    /// Some servers repeat the key in what they say.
    fn without_key(&self, text: &str) -> String {
        match &self.key {
            Some(key) => text.replace(key.expose(), "…"),
            None => text.into(),
        }
    }
}

/// The question in the words of the protocol, with what the options add to it.
fn body(api: &dyn Api, model: &Model, pieces: &[Piece], prompt: &Prompt) -> Value {
    let mut body = api.request(model, prompt);
    for piece in pieces {
        merge(&mut body, piece.json.clone());
    }
    body
}

/// Some servers answer with a whole web page.
fn shorten(text: &str) -> String {
    const ENOUGH: usize = 500;
    if text.len() <= ENOUGH {
        text.into()
    } else {
        format!("{}…", &text[..text.floor_char_boundary(ENOUGH)])
    }
}

/// The header `retry-after`: a number of seconds or a date.
fn retry_after(reply: &Reply) -> Option<Duration> {
    let text = reply.header("retry-after")?;
    if let Ok(seconds) = text.parse() {
        return Some(Duration::from_secs(seconds));
    }
    let date = rfc2822::DateTimeParser::new().parse_timestamp(text).ok()?;
    let pause = date.duration_since(Timestamp::now());
    Some(Duration::try_from(pause).unwrap_or_default())
}

/// Sleeps, unless the job is cancelled before the time is over.
fn sleep(cancel: &Cancel, time: Duration) {
    let (wake, woken) = mpsc::channel();
    cancel.on_cancel(move || {
        let _ = wake.send(());
    });
    let _ = woken.recv_timeout(time);
}
