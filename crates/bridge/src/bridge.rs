use std::{
    collections::HashMap,
    io,
    os::unix::net::UnixStream,
    path::Path,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use mia_domain::{Role, SessionId};
use serde_json::Value;
use uuid::Uuid;

use crate::{
    Ask, HookOutput, Request, Responder, ToolResult,
    listener::Listener,
    mcp,
    tools::{self, InMission, Offers},
    wire::{Hello, Lines, Purpose, SOCKET, Sender, TOKEN, Welcome},
};

/// How long a program may take to say who it is, and to take what it is sent.
const LIMIT: Duration = Duration::from_secs(2);

/// Listens for the agents of all sessions. Dropping it hangs up on them.
pub struct Bridge {
    shared: Arc<Shared>,
    listener: Listener,
}

struct Shared {
    engine: Box<dyn Fn(Request) + Send + Sync>,
    sessions: Mutex<HashMap<SessionId, Entry>>,
}

struct Entry {
    token: String,
    role: Role,
    offers: Offers,
    connections: Vec<Arc<Sender>>,
    /// Those of the connections that want to know when the tools change.
    listeners: Vec<Arc<Sender>>,
}

impl Bridge {
    /// Listens in `folder`, which is created if needed and closed to other users.
    /// Fails with [`io::ErrorKind::AddrInUse`] if another mia listens there.
    ///
    /// `engine` is called on many threads and must not block: it only hands the request on.
    pub fn open(
        folder: &Path,
        engine: impl Fn(Request) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let shared = Arc::new(Shared {
            engine: Box::new(engine),
            sessions: Mutex::default(),
        });
        let listener = Listener::open(folder, "mia.sock", {
            let shared = shared.clone();
            move |stream| {
                shared.serve(stream);
            }
        })?;
        Ok(Self { shared, listener })
    }

    /// Lets the agent of `session` in, with the tools of `role` alone. Returns the environment
    /// variables that `mia mcp` and `mia hook` need. Whatever was granted to the session before
    /// is revoked.
    ///
    /// Some agents do not pass their environment on to MCP servers. Their adapters have to name
    /// the variables in the server's configuration too.
    pub fn grant(&self, session: SessionId, role: Role) -> [(&'static str, String); 2] {
        self.revoke(session);
        let token = Uuid::new_v4().simple().to_string();
        let entry = Entry {
            token: token.clone(),
            role,
            offers: Offers::default(),
            connections: Vec::new(),
            listeners: Vec::new(),
        };
        self.shared.sessions().insert(session, entry);
        [(SOCKET, self.listener.address().into()), (TOKEN, token)]
    }

    /// Gives a session the tools of another role, and tells its agent.
    pub fn change_role(&self, session: SessionId, role: Role) {
        self.change_tools(session, |entry| entry.role = role);
    }

    /// Lets a session use the browser from now on, or not any more, and tells its agent.
    pub fn offer_browser(&self, session: SessionId, offered: bool) {
        self.change_tools(session, |entry| entry.offers.browser = offered);
    }

    /// Gives a session the tools for what it does in a mission, and tells its agent.
    pub fn offer_mission(&self, session: SessionId, does: InMission) {
        self.change_tools(session, |entry| entry.offers.mission = Some(does));
    }

    /// Lets a session read and write on the board of a mission, and tells its agent.
    pub fn offer_board(&self, session: SessionId) {
        self.change_tools(session, |entry| entry.offers.board = true);
    }

    fn change_tools(&self, session: SessionId, change: impl FnOnce(&mut Entry)) {
        let listeners = match self.shared.sessions().get_mut(&session) {
            Some(entry) => {
                let tools = |entry: &Entry| tools::names(entry.role, entry.offers);
                let before = tools(entry);
                change(entry);
                if before == tools(entry) {
                    return;
                }
                entry.listeners.clone()
            }
            None => return,
        };
        for listener in listeners {
            listener.send(&mcp::tools_changed());
        }
    }

    /// The session has ended: its token is void, and its hooks and MCP servers end.
    pub fn revoke(&self, session: SessionId) {
        if let Some(entry) = self.shared.sessions().remove(&session) {
            entry.connections.iter().for_each(|sender| sender.close());
        }
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        for (_, entry) in self.shared.sessions().drain() {
            entry.connections.iter().for_each(|sender| sender.close());
        }
    }
}

impl Shared {
    fn sessions(&self) -> MutexGuard<'_, HashMap<SessionId, Entry>> {
        self.sessions.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn serve(&self, stream: UnixStream) -> Option<()> {
        stream.set_read_timeout(Some(LIMIT)).ok()?;
        stream.set_write_timeout(Some(LIMIT)).ok()?;
        let mut lines = Lines::new(stream.try_clone().ok()?);
        let Hello { token, purpose } = lines.receive()?;
        let connection = self.connect(&token, Sender::new(stream.try_clone().ok()?))?;
        stream.set_read_timeout(None).ok()?;
        connection.sender.send(&Welcome);
        match purpose {
            Purpose::Mcp => mcp::serve(&connection, &connection.sender, &mut lines),
            Purpose::Hook(input) => connection.ask(Ask::Hook(input, connection.hook_responder())),
            Purpose::WaitingHook(input) => {
                connection.ask(Ask::WaitingHook(input, connection.hook_responder()));
            }
        }
        // A hook says nothing more, but the connection is needed until it ends.
        while lines.next().is_some() {}
        Some(())
    }

    /// Finds the session that `token` stands for and ties the connection to it.
    fn connect(&self, token: &str, sender: Sender) -> Option<Connection<'_>> {
        let sender = Arc::new(sender);
        let mut sessions = self.sessions();
        let (&session, entry) = sessions
            .iter_mut()
            .find(|(_, entry)| entry.token == token)?;
        entry.connections.push(sender.clone());
        Some(Connection {
            shared: self,
            session,
            sender,
        })
    }
}

/// A program whose token was right. Dropping it hangs up.
pub struct Connection<'a> {
    shared: &'a Shared,
    session: SessionId,
    sender: Arc<Sender>,
}

impl Connection<'_> {
    fn ask(&self, ask: Ask) {
        (self.shared.engine)(Request {
            session: self.session,
            ask,
        });
    }

    fn hook_responder(&self) -> Responder<HookOutput> {
        let sender = self.sender.clone();
        Responder::new(move |output| sender.send(&output.unwrap_or_default()))
    }
}

impl mcp::Server for Connection<'_> {
    fn tools(&self) -> Option<Vec<&'static Value>> {
        let sessions = self.shared.sessions();
        let entry = sessions.get(&self.session)?;
        let names = tools::names(entry.role, entry.offers);
        Some(tools::definitions(&names))
    }

    fn call(&self, tool: &str, arguments: Value, answer: Responder<ToolResult>) {
        match tools::parse(tool, arguments) {
            Ok(call) => self.ask(Ask::Call(call, answer)),
            Err(advice) => {
                let _ = answer.send(ToolResult::error(advice));
            }
        }
    }

    fn listen(&self) {
        if let Some(entry) = self.shared.sessions().get_mut(&self.session) {
            entry.listeners.push(self.sender.clone());
        }
    }
}

impl Drop for Connection<'_> {
    fn drop(&mut self) {
        self.sender.close();
        if let Some(entry) = self.shared.sessions().get_mut(&self.session) {
            let other = |sender: &Arc<Sender>| !Arc::ptr_eq(sender, &self.sender);
            entry.connections.retain(other);
            entry.listeners.retain(other);
        }
    }
}
