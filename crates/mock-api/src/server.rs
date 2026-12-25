use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    io,
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    sync::{Arc, Condvar, Mutex, MutexGuard},
    thread::{self, JoinHandle},
    time::Duration,
};

use serde_json::json;

use crate::{
    Answer, Failure, HttpRequest, Model, Received, Reply, Request, Usage, http,
    protocol::{self, Protocol},
    reply::Step,
};

/// How long a test waits for requests before it fails. Far more than any agent takes, even on a
/// busy machine.
const PATIENCE: Duration = Duration::from_secs(120);

/// The beginning of a JSON document that never ends.
const MALFORMED: &str = "{\"oops";

/// A running server on the loopback address. It stops when dropped.
pub struct MockApi {
    /// Replies to requests that offer tools, which is how an agent asks its model for the next move.
    /// With nothing scripted, such a request fails with a message that says so.
    pub agent: Script,
    /// Replies to requests that offer no tools: what a CLI asks on the side, such as a title for the
    /// session, and mia's own calls. With nothing scripted, the answer is "ok".
    pub plain: Script,
    shared: Arc<Shared>,
    address: SocketAddr,
    listening: Option<JoinHandle<()>>,
}

impl MockApi {
    /// Starts a server on a free port.
    pub fn start() -> Self {
        Self::start_on(0).expect("a free port on the loopback address")
    }

    /// Starts a server on the given port.
    pub fn start_on(port: u16) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
        let address = listener.local_addr()?;
        let shared = Arc::new(Shared::default());
        let listening = thread::spawn({
            let shared = shared.clone();
            move || shared.accept(&listener)
        });
        Ok(Self {
            agent: Script {
                shared: shared.clone(),
                kind: Kind::Agent,
            },
            plain: Script {
                shared: shared.clone(),
                kind: Kind::Plain,
            },
            shared,
            address,
            listening: Some(listening),
        })
    }

    /// The address to give to a CLI, without a path.
    pub fn url(&self) -> String {
        format!("http://{}", self.address)
    }

    /// Lets every answer go on that waits, or will wait, at [`Answer::hold`] with this name.
    pub fn release(&self, name: impl Into<String>) {
        self.shared
            .change(|state| state.released.insert(name.into()));
    }

    /// Says which models there are, in place of any it offered before.
    pub fn offer(&self, models: impl IntoIterator<Item = Model>) {
        let models = models.into_iter().collect();
        self.shared.change(|state| state.models = Some(models));
    }

    /// Waits until the server has received `count` requests of any kind, and returns all it has.
    /// If they do not come, the test fails.
    #[track_caller]
    pub fn wait_for(&self, count: usize) -> Vec<Received> {
        self.shared
            .wait_for(count, PATIENCE, |received| Some(received))
    }

    /// Waits for the requests that come after the first `seen`, however long that takes.
    pub fn after(&self, seen: usize) -> Vec<Received> {
        let state = self
            .shared
            .changed
            .wait_while(self.shared.state(), |state| state.received.len() <= seen)
            .expect("no thread panics while it holds the state");
        state.received[seen..].to_vec()
    }
}

impl Drop for MockApi {
    fn drop(&mut self) {
        self.shared.change(|state| state.closed = true);
        // A last connection wakes the listening thread, which then ends and frees the port.
        if let (Ok(_), Some(listening)) = (TcpStream::connect(self.address), self.listening.take())
        {
            let _ = listening.join();
        }
    }
}

/// The replies to one kind of request, and the requests that got them.
pub struct Script {
    shared: Arc<Shared>,
    kind: Kind,
}

impl Script {
    /// Adds a reply. Requests take the replies in order, one each, and a CLI that tries again takes
    /// the next one.
    pub fn push(&self, reply: impl Into<Reply>) {
        self.add(None, reply.into());
    }

    /// Adds a reply that waits for a request whose conversation [mentions](Request::mentions)
    /// these words, and lets others pass. So agents that work side by side each get their own.
    pub fn push_for(&self, words: impl Into<String>, reply: impl Into<Reply>) {
        self.add(Some(words.into()), reply.into());
    }

    fn add(&self, words: Option<String>, reply: Reply) {
        self.shared
            .change(|state| state.queue(self.kind).next.push_back((words, reply)));
    }

    /// Gives this reply to every request that finds none in the queue.
    pub fn always(&self, reply: impl Into<Reply>) {
        self.shared
            .change(|state| state.queue(self.kind).always = reply.into());
    }

    /// Answers each request from what it asks, before looking into the queue. Returning `None`
    /// leaves the request to the queue as usual.
    pub fn respond(&self, responder: impl Fn(&Request) -> Option<Reply> + Send + Sync + 'static) {
        self.shared
            .change(|state| state.queue(self.kind).responder = Some(Arc::new(responder)));
    }

    /// The requests received so far.
    pub fn requests(&self) -> Vec<Request> {
        self.wait_for(0)
    }

    /// Waits until there have been `count` requests, and returns all there are. If they do not
    /// come, the test fails.
    #[track_caller]
    pub fn wait_for(&self, count: usize) -> Vec<Request> {
        self.shared
            .wait_for(count, PATIENCE, |received| match (self.kind, received) {
                (Kind::Agent, Received::Agent(request))
                | (Kind::Plain, Received::Plain(request)) => Some(request),
                _ => None,
            })
    }
}

#[derive(Clone, Copy)]
enum Kind {
    Agent,
    Plain,
}

type Responder = Arc<dyn Fn(&Request) -> Option<Reply> + Send + Sync>;

struct Queue {
    responder: Option<Responder>,
    /// With the words that a request has to mention to get the reply.
    next: VecDeque<(Option<String>, Reply)>,
    always: Reply,
}

impl Queue {
    fn take(&mut self, request: &Request) -> Reply {
        if let Some(reply) = self.responder.as_ref().and_then(|respond| respond(request)) {
            return reply;
        }
        let fits = |(words, _): &(Option<String>, Reply)| {
            words.as_ref().is_none_or(|words| request.mentions(words))
        };
        let next = self.next.iter().position(fits);
        let next = next.and_then(|next| self.next.remove(next));
        next.map_or_else(|| self.always.clone(), |(_, reply)| reply)
    }
}

struct State {
    agent: Queue,
    plain: Queue,
    /// `None` when the server has no list of models.
    models: Option<Vec<Model>>,
    received: Vec<Received>,
    released: BTreeSet<String>,
    closed: bool,
}

impl State {
    fn queue(&mut self, kind: Kind) -> &mut Queue {
        match kind {
            Kind::Agent => &mut self.agent,
            Kind::Plain => &mut self.plain,
        }
    }
}

impl Default for State {
    fn default() -> Self {
        let queue = |always| Queue {
            responder: None,
            next: VecDeque::new(),
            always,
        };
        // Clients take most statuses as a reason to ask again in another way, but not this one.
        let none_left = Failure::new(451, "The mock API has no reply left for this request");
        Self {
            agent: queue(none_left.into()),
            plain: queue(Answer::new().text("ok").into()),
            models: None,
            received: Vec::new(),
            released: BTreeSet::new(),
            closed: false,
        }
    }
}

/// What the server's threads and the test have in common.
#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .expect("no thread panics while it holds the state")
    }

    fn change<T>(&self, change: impl FnOnce(&mut State) -> T) -> T {
        let result = change(&mut self.state());
        self.changed.notify_all();
        result
    }

    #[track_caller]
    fn wait_for<T: Clone>(
        &self,
        count: usize,
        patience: Duration,
        pick: impl Fn(&Received) -> Option<&T>,
    ) -> Vec<T> {
        let waiting = |state: &mut State| state.received.iter().filter_map(&pick).count() < count;
        let (state, _) = self
            .changed
            .wait_timeout_while(self.state(), patience, waiting)
            .expect("no thread panics while it holds the state");
        let requests: Vec<_> = state.received.iter().filter_map(&pick).cloned().collect();
        drop(state);
        let there = requests.len();
        assert!(there >= count, "only {there} of {count} requests have come");
        requests
    }

    /// Blocks until the name is released. Returns whether the server is still running.
    fn hold(&self, name: &str) -> bool {
        let holding = |state: &mut State| !state.closed && !state.released.contains(name);
        let state = self
            .changed
            .wait_while(self.state(), holding)
            .expect("no thread panics while it holds the state");
        !state.closed
    }

    fn accept(self: &Arc<Self>, listener: &TcpListener) {
        for stream in listener.incoming() {
            if self.state().closed {
                break;
            }
            let shared = self.clone();
            // A client may hang up at any time; that ends its thread and nothing else.
            thread::spawn(move || stream.and_then(|stream| shared.serve(&stream)));
        }
    }

    fn serve(&self, stream: &TcpStream) -> io::Result<()> {
        stream.set_nodelay(true)?;
        let http = http::read(stream)?;
        let Some(protocol) = protocol::at(&http) else {
            return self.serve_other(stream, http);
        };
        let request = protocol.read(http);
        match self.take_reply(request.clone()) {
            Reply::Answer(answer) => self.answer(stream, protocol, &request, &answer),
            Reply::Failure(failure) => {
                let body = protocol.error(&failure).to_string();
                http::respond(stream, failure.status, &failure.headers, &body)
            }
        }
    }

    /// Records the request and takes its reply in one go, so that both are in the same order.
    fn take_reply(&self, request: Request) -> Reply {
        self.change(|state| {
            let (kind, received): (_, fn(Request) -> Received) = if request.tools.is_empty() {
                (Kind::Plain, Received::Plain)
            } else {
                (Kind::Agent, Received::Agent)
            };
            let reply = state.queue(kind).take(&request);
            state.received.push(received(request));
            reply
        })
    }

    fn answer(
        &self,
        stream: &TcpStream,
        protocol: &dyn Protocol,
        request: &Request,
        answer: &Answer,
    ) -> io::Result<()> {
        let mut encoder = protocol.answer(request, answer.usage);
        let send = |events: &str| {
            if request.stream {
                http::chunk(stream, events)
            } else {
                Ok(())
            }
        };
        let mut malformed = false;
        if request.stream {
            http::start(stream)?;
        }
        send(&encoder.open())?;
        for step in &answer.steps {
            match step {
                Step::Say(piece) => send(&encoder.piece(piece))?,
                Step::Malformed => {
                    malformed = true;
                    send(&format!("data: {MALFORMED}\n\n"))?;
                }
                Step::PauseMs(time) => thread::sleep(Duration::from_millis(*time)),
                Step::Hold(name) => {
                    if !self.hold(name) {
                        return Ok(());
                    }
                }
            }
        }
        if request.stream {
            if answer.cut {
                return Ok(());
            }
            send(&encoder.close())?;
            return http::end(stream);
        }
        let body = if malformed {
            MALFORMED.to_owned()
        } else {
            encoder.whole().to_string()
        };
        if answer.cut {
            http::respond_partly(stream, &body)
        } else {
            http::respond(stream, 200, &BTreeMap::new(), &body)
        }
    }

    /// Answers what needs no script.
    fn serve_other(&self, stream: &TcpStream, http: HttpRequest) -> io::Result<()> {
        let (path, query) = http.path.split_once('?').unwrap_or((&http.path, ""));
        let error = |message| json!({"error": {"message": message}}).to_string();
        let tokens = Usage::default().input;
        let (status, body) = if http.headers.contains_key("upgrade") {
            (426, error("The mock API speaks no WebSocket"))
        } else if http.method == "HEAD" {
            (200, String::new())
        } else if path.ends_with("/count_tokens") {
            (200, json!({"input_tokens": tokens}).to_string())
        } else if path.ends_with(":countTokens") {
            (200, json!({"totalTokens": tokens}).to_string())
        } else if let Some(protocol) = protocol::of_list(&http)
            && let Some(models) = &self.state().models
        {
            (200, protocol.list(models, query).to_string())
        } else {
            (404, error("The mock API does not know this path"))
        };
        self.change(|state| state.received.push(Received::Other(http)));
        http::respond(stream, status, &BTreeMap::new(), &body)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::MockApi;

    #[test]
    #[should_panic(expected = "only 0 of 1 requests have come")]
    fn a_request_that_does_not_come_fails_the_test() {
        let mock = MockApi::start();
        mock.shared
            .wait_for(1, Duration::ZERO, |received| Some(received));
    }

    // The other tests start programs, and a program that is just starting holds on to every open
    // port for a moment. This one is kept apart from them.
    #[test]
    fn a_dropped_server_has_freed_its_port() {
        for _ in 0..200 {
            let mock = MockApi::start();
            let port = mock.address.port();
            drop(mock);
            MockApi::start_on(port).expect("the port is free");
        }
    }
}
