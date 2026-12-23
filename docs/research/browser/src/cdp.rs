//! The DevTools protocol over a pair of pipes, so no port is open to other programs.

use std::{
    collections::HashMap,
    io::{BufRead, BufReader, PipeReader, PipeWriter, Write},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::{broadcast, oneshot};

#[derive(Debug, Clone, thiserror::Error)]
pub enum CdpError {
    #[error("the browser process has ended")]
    Gone,
    #[error("{method} got no answer within {after:?}")]
    Timeout { method: String, after: Duration },
    #[error("{method} was refused: {message}")]
    Refused { method: String, message: String },
}

#[derive(Debug, Deserialize)]
pub struct Event {
    #[serde(rename = "sessionId", default)]
    pub session: String,
    pub method: String,
    pub params: Value,
    #[serde(skip, default = "Instant::now")]
    pub at: Instant,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Incoming {
    Reply {
        id: u64,
        result: Option<Value>,
        error: Option<Refusal>,
    },
    Event(Event),
}

#[derive(Deserialize)]
struct Refusal {
    message: String,
}

type Pending = HashMap<u64, oneshot::Sender<Result<Value, String>>>;

pub struct Cdp {
    writer: Mutex<PipeWriter>,
    /// `None` once the browser has closed its end.
    pending: Mutex<Option<Pending>>,
    next_id: AtomicU64,
    events: broadcast::Sender<Arc<Event>>,
}

impl Cdp {
    /// `on_event` runs on the reading thread, in protocol order, before subscribers see the event.
    pub fn start(
        writer: PipeWriter,
        reader: PipeReader,
        on_event: impl Fn(&Arc<Cdp>, &Event) + Send + 'static,
    ) -> Arc<Self> {
        let cdp = Arc::new(Self {
            writer: Mutex::new(writer),
            pending: Mutex::new(Some(HashMap::new())),
            next_id: AtomicU64::new(1),
            events: broadcast::channel(4096).0,
        });
        let reading = cdp.clone();
        std::thread::spawn(move || {
            let mut reader = BufReader::with_capacity(1 << 20, reader);
            let mut message = Vec::new();
            while matches!(reader.read_until(0, &mut message), Ok(n) if n > 0) {
                message.pop();
                reading.receive(&message, &on_event);
                message.clear();
            }
            reading.pending.lock().unwrap().take();
        });
        cdp
    }

    fn receive(self: &Arc<Self>, message: &[u8], on_event: &impl Fn(&Arc<Cdp>, &Event)) {
        match serde_json::from_slice(message) {
            Ok(Incoming::Reply { id, result, error }) => {
                let waiting = self
                    .pending
                    .lock()
                    .unwrap()
                    .as_mut()
                    .and_then(|p| p.remove(&id));
                if let Some(waiting) = waiting {
                    let _ = waiting.send(match error {
                        Some(error) => Err(error.message),
                        None => Ok(result.unwrap_or_default()),
                    });
                }
            }
            Ok(Incoming::Event(event)) => {
                on_event(self, &event);
                let _ = self.events.send(Arc::new(event));
            }
            Err(error) => eprintln!("unreadable message from the browser: {error}"),
        }
    }

    pub fn events(&self) -> broadcast::Receiver<Arc<Event>> {
        self.events.subscribe()
    }

    pub fn is_open(&self) -> bool {
        self.pending.lock().unwrap().is_some()
    }

    /// Writes the command before returning; the future only waits for its answer.
    pub fn send(
        &self,
        session: &str,
        method: &str,
        params: Value,
    ) -> impl Future<Output = Result<Value, CdpError>> + Send + use<> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (answer, waiting) = oneshot::channel();
        let written = match self.pending.lock().unwrap().as_mut() {
            Some(pending) => {
                pending.insert(id, answer);
                let mut message = json!({ "id": id, "method": method, "params": params });
                if !session.is_empty() {
                    message["sessionId"] = session.into();
                }
                let mut bytes = message.to_string().into_bytes();
                bytes.push(0);
                self.writer.lock().unwrap().write_all(&bytes).is_ok()
            }
            None => false,
        };
        let method = method.to_owned();
        async move {
            if !written {
                return Err(CdpError::Gone);
            }
            match waiting.await {
                Ok(Ok(result)) => Ok(result),
                Ok(Err(message)) => Err(CdpError::Refused { method, message }),
                Err(_) => Err(CdpError::Gone),
            }
        }
    }

    pub async fn call(
        &self,
        session: &str,
        method: &str,
        params: Value,
        after: Duration,
    ) -> Result<Value, CdpError> {
        tokio::time::timeout(after, self.send(session, method, params))
            .await
            .unwrap_or_else(|_| {
                Err(CdpError::Timeout {
                    method: method.to_owned(),
                    after,
                })
            })
    }
}
