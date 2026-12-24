use std::{
    collections::HashMap,
    fs::{self, DirBuilder, Permissions},
    io,
    os::unix::{
        fs::{DirBuilderExt as _, PermissionsExt as _},
        net::{UnixListener, UnixStream},
    },
    path::Path,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use mia_domain::{Role, SessionId};
use uuid::Uuid;

use crate::{
    Ask, HookOutput, Request, Responder, mcp, tools,
    wire::{Hello, Lines, Purpose, SOCKET, Sender, TOKEN, Welcome},
};

/// How long a program may take to say who it is, and to take what it is sent.
const LIMIT: Duration = Duration::from_secs(2);

/// Listens for the agents of all sessions. Dropping it hangs up on them.
pub struct Bridge {
    shared: Arc<Shared>,
    socket: String,
}

struct Shared {
    engine: Box<dyn Fn(Request) + Send + Sync>,
    sessions: Mutex<HashMap<SessionId, Entry>>,
    closed: AtomicBool,
}

struct Entry {
    token: String,
    role: Role,
    /// Whether it has the tools of the browser too.
    browser: bool,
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
        let folder = std::path::absolute(folder)?;
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&folder)?;
        fs::set_permissions(&folder, Permissions::from_mode(0o700))?;
        let socket = folder
            .join("mia.sock")
            .into_os_string()
            .into_string()
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidFilename))?;

        if UnixStream::connect(&socket).is_ok() {
            return Err(io::ErrorKind::AddrInUse.into());
        }
        if let Err(error) = fs::remove_file(&socket)
            && error.kind() != io::ErrorKind::NotFound
        {
            return Err(error);
        }
        let listener = UnixListener::bind(&socket)?;
        fs::set_permissions(&socket, Permissions::from_mode(0o600))?;

        let shared = Arc::new(Shared {
            engine: Box::new(engine),
            sessions: Mutex::default(),
            closed: AtomicBool::new(false),
        });
        thread::Builder::new().name("bridge".into()).spawn({
            let shared = shared.clone();
            move || shared.accept(&listener)
        })?;
        Ok(Self { shared, socket })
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
            browser: false,
            connections: Vec::new(),
            listeners: Vec::new(),
        };
        self.shared.sessions().insert(session, entry);
        [(SOCKET, self.socket.clone()), (TOKEN, token)]
    }

    /// Gives a session the tools of another role, and tells its agent.
    pub fn change_role(&self, session: SessionId, role: Role) {
        self.change_tools(session, |entry| entry.role = role);
    }

    /// Lets a session use the browser from now on, or not any more, and tells its agent.
    pub fn offer_browser(&self, session: SessionId, offered: bool) {
        self.change_tools(session, |entry| entry.browser = offered);
    }

    fn change_tools(&self, session: SessionId, change: impl FnOnce(&mut Entry)) {
        let listeners = match self.shared.sessions().get_mut(&session) {
            Some(entry) => {
                let before = (entry.role, entry.browser);
                change(entry);
                if before == (entry.role, entry.browser) {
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
        self.shared.closed.store(true, Ordering::Release);
        // Wakes the listening thread, which then sees that it is over.
        let _ = UnixStream::connect(&self.socket);
        let _ = fs::remove_file(&self.socket);
        for (_, entry) in self.shared.sessions().drain() {
            entry.connections.iter().for_each(|sender| sender.close());
        }
    }
}

impl Shared {
    fn sessions(&self) -> MutexGuard<'_, HashMap<SessionId, Entry>> {
        self.sessions.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn accept(self: Arc<Self>, listener: &UnixListener) {
        for stream in listener.incoming() {
            if self.closed.load(Ordering::Acquire) {
                return;
            }
            let shared = self.clone();
            let served = stream.and_then(|stream| {
                thread::Builder::new()
                    .name("agent".into())
                    .spawn(move || shared.serve(stream))
            });
            if served.is_err() {
                // Out of files or threads. Trying again at once would only spin.
                thread::sleep(Duration::from_millis(100));
            }
        }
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
            Purpose::Mcp => mcp::serve(&connection, &mut lines),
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
    pub sender: Arc<Sender>,
}

impl Connection<'_> {
    /// The names of the tools it has now, or `None` once the session has ended.
    pub fn tools(&self) -> Option<Vec<&'static str>> {
        let sessions = self.shared.sessions();
        let entry = sessions.get(&self.session)?;
        Some(tools::names(entry.role, entry.browser))
    }

    pub fn ask(&self, ask: Ask) {
        (self.shared.engine)(Request {
            session: self.session,
            ask,
        });
    }

    /// From now on the program is told when the tools of its session change.
    pub fn listen(&self) {
        if let Some(entry) = self.shared.sessions().get_mut(&self.session) {
            entry.listeners.push(self.sender.clone());
        }
    }

    fn hook_responder(&self) -> Responder<HookOutput> {
        let sender = self.sender.clone();
        Responder::new(move |output| sender.send(&output.unwrap_or_default()))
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
