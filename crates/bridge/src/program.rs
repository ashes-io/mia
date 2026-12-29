//! The other end of the socket: what `mia mcp` and `mia hook` do inside an agent.

use std::{
    env,
    io::{self, BufRead, BufReader, Read, Write},
    net::Shutdown,
    path::PathBuf,
    process::ExitCode,
    sync::{Arc, Mutex, PoisonError, mpsc},
    thread,
    time::Duration,
};

use crate::{
    HookInput, HookOutput,
    debugging::Debugger,
    mcp::serve,
    wire::{Hello, Lines, Purpose, SOCKET, Sender, Stream, TOKEN, Welcome},
};

/// How long an agent is held up at most when mia does not answer.
const LIMIT: Duration = Duration::from_secs(2);

/// Runs `mia mcp`: an MCP server on standard input and output.
///
/// Started by an agent in a session of mia, it has the tools of that session. The server itself is
/// in mia, and this only passes on what is said, until either side leaves. For anyone else it is
/// as [`debug`] with these folders.
pub fn mcp(folders: impl Fn() -> Vec<PathBuf> + Send + Sync + 'static) -> ExitCode {
    if env::var_os(SOCKET).is_none() {
        return debug(folders);
    }
    mcp_with(&env_access(), io::stdin(), io::stdout(), io::stderr())
}

/// Runs an MCP connection to [`Bridge`](crate::Bridge) over `input` and `output` using the
/// variables from [`Bridge::grant`](crate::Bridge::grant).
pub fn mcp_with(
    access: &[(&str, String)],
    input: impl Read + Send + 'static,
    output: impl Write,
    mut stderr: impl Write,
) -> ExitCode {
    let Some(lines) = greet(access, || Purpose::Mcp) else {
        let _ = writeln!(
            stderr,
            "Mia is not running, or this is not one of its sessions"
        );
        let _ = stderr.flush();
        return ExitCode::FAILURE;
    };
    relay(lines.into_rest(), input, output)
}

/// Runs the debug MCP server over `input` and `output` against any Mia listening in `folders`.
pub fn debug_with(
    folders: impl Fn() -> Vec<PathBuf> + Send + Sync + 'static,
    input: impl Read + Send + 'static,
    output: impl Write,
) -> ExitCode {
    let Ok((client, server)) = stream_pair() else {
        return ExitCode::FAILURE;
    };
    thread::spawn(move || {
        let debugger = Debugger::new(folders);
        let sender = Arc::new(Sender::new(server.try_clone()?));
        serve(&debugger, &sender, &mut Lines::new(server));
        debugger.finish();
        sender.close();
        io::Result::Ok(())
    });
    relay(BufReader::new(client), input, output)
}

/// Runs a session hook over `input`, `stdout` and `stderr` using the variables from
/// [`Bridge::grant`](crate::Bridge::grant).
pub fn hook_with(
    access: &[(&str, String)],
    event: &str,
    wait: bool,
    input: impl Read + Send + 'static,
    mut stdout: impl Write,
    mut stderr: impl Write,
) -> ExitCode {
    let event = event.to_owned();
    let output = if wait {
        greet(access, move || {
            Purpose::WaitingHook(read_input(event, input))
        })
        .and_then(|mut lines| lines.receive())
    } else {
        call_hook(access, event, input)
    };
    let HookOutput {
        stdout: out,
        stderr: err,
        code,
    } = output.unwrap_or_default();
    let _ = stdout.write_all(out.as_bytes());
    let _ = stdout.flush();
    let _ = stderr.write_all(err.as_bytes());
    let _ = stderr.flush();
    ExitCode::from(code)
}

/// An MCP server on standard input and output, with the tools that show and operate the mia that
/// can be debugged and listens in one of the folders.
pub fn debug(folders: impl Fn() -> Vec<PathBuf> + Send + Sync + 'static) -> ExitCode {
    debug_with(folders, io::stdin(), io::stdout())
}

/// Passes on what the client and the server say, until either of them leaves.
fn relay(
    mut server: BufReader<Stream>,
    input: impl Read + Send + 'static,
    output: impl Write,
) -> ExitCode {
    let Ok(mut to_server) = server.get_ref().try_clone() else {
        return ExitCode::FAILURE;
    };
    thread::spawn(move || {
        let _ = pass_on(BufReader::new(input), &mut to_server);
        // The client has left. The server hangs up once it has said everything.
        let _ = to_server.shutdown(Shutdown::Write);
    });
    let _ = pass_on(&mut server, output);
    let _ = server.get_ref().shutdown(Shutdown::Both);
    ExitCode::SUCCESS
}

/// Copies whatever is there at once. `io::copy` may let the kernel do it, which holds small
/// messages back until there are more.
fn pass_on(mut from: impl BufRead, mut to: impl Write) -> io::Result<()> {
    loop {
        let chunk = from.fill_buf()?;
        if chunk.is_empty() {
            return Ok(());
        }
        to.write_all(chunk)?;
        to.flush()?;
        let length = chunk.len();
        from.consume(length);
    }
}

/// Runs `mia hook`: tells mia what the agent's hook says, and the agent what mia answers.
///
/// With `wait` it stays until mia has something to say. When mia is gone, slow or does not know
/// the session, it soon ends in silence and with success: agents take anything else for an
/// objection.
pub fn hook(event: &str, wait: bool) -> ExitCode {
    hook_with(
        &env_access(),
        event,
        wait,
        io::stdin(),
        io::stdout(),
        io::stderr(),
    )
}

fn read_input(event: String, mut stream: impl Read) -> HookInput {
    let mut input = Vec::new();
    let _ = stream.read_to_end(&mut input);
    HookInput {
        event,
        input: String::from_utf8_lossy(&input).into_owned(),
    }
}

/// Greets mia within [`LIMIT`], closing any half-open socket if time runs out.
fn greet(
    access: &[(&str, String)],
    purpose: impl FnOnce() -> Purpose + Send + 'static,
) -> Option<Lines> {
    let (socket, token) = access_pair(access)?;
    let opened = Arc::new(Mutex::new(None));
    let slot = opened.clone();
    let result = within(LIMIT, move || say_to(&socket, token, purpose(), &slot));
    if result.is_none() {
        close_opened(&opened);
    }
    result.flatten()
}

fn call_hook(
    access: &[(&str, String)],
    event: String,
    input: impl Read + Send + 'static,
) -> Option<HookOutput> {
    let (socket, token) = access_pair(access)?;
    let opened = Arc::new(Mutex::new(None));
    let slot = opened.clone();
    let result = within(LIMIT, move || {
        say_to(
            &socket,
            token,
            Purpose::Hook(read_input(event, input)),
            &slot,
        )?
        .receive()
    });
    if result.is_none() {
        close_opened(&opened);
    }
    result.flatten()
}

fn close_opened(opened: &Mutex<Option<Stream>>) {
    let guard = opened.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(stream) = guard.as_ref() {
        let _ = stream.shutdown(Shutdown::Both);
    }
}

fn say_to(
    socket: &str,
    token: String,
    purpose: Purpose,
    opened: &Mutex<Option<Stream>>,
) -> Option<Lines> {
    let stream = connect_socket(socket)?;
    *opened.lock().unwrap_or_else(PoisonError::into_inner) = stream.try_clone().ok();
    let mut lines = Lines::new(stream.try_clone().ok()?);
    Sender::new(stream).send(&Hello { token, purpose });
    lines.receive::<Welcome>()?;
    Some(lines)
}

#[cfg(unix)]
fn stream_pair() -> io::Result<(Stream, Stream)> {
    std::os::unix::net::UnixStream::pair()
}

#[cfg(windows)]
fn stream_pair() -> io::Result<(Stream, Stream)> {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    let address = listener.local_addr()?;
    let client = std::net::TcpStream::connect(address)?;
    let (server, peer) = listener.accept()?;
    if peer != client.local_addr()? {
        return Err(io::ErrorKind::ConnectionAborted.into());
    }
    client.set_nodelay(true)?;
    server.set_nodelay(true)?;
    Ok((client, server))
}

#[cfg(unix)]
fn connect_socket(socket: &str) -> Option<Stream> {
    std::os::unix::net::UnixStream::connect(socket).ok()
}

#[cfg(windows)]
fn connect_socket(socket: &str) -> Option<Stream> {
    const CONNECT: Duration = Duration::from_millis(200);
    let address: std::net::SocketAddr = match socket.parse() {
        Ok(address) => address,
        Err(_) => std::fs::read_to_string(socket)
            .ok()?
            .split_whitespace()
            .next()?
            .parse()
            .ok()?,
    };
    let stream = std::net::TcpStream::connect_timeout(&address, CONNECT).ok()?;
    let _ = stream.set_nodelay(true);
    Some(stream)
}

fn env_access() -> Vec<(&'static str, String)> {
    let mut access = Vec::with_capacity(2);
    if let Ok(socket) = env::var(SOCKET) {
        access.push((SOCKET, socket));
    }
    if let Ok(token) = env::var(TOKEN) {
        access.push((TOKEN, token));
    }
    access
}

fn access_pair(access: &[(&str, String)]) -> Option<(String, String)> {
    let find = |name| {
        access
            .iter()
            .find_map(|(key, value)| (*key == name).then(|| value.clone()))
    };
    Some((find(SOCKET)?, find(TOKEN)?))
}

/// Does `work` on a thread of its own, and no longer waits for it after `limit`.
fn within<T: Send + 'static>(
    limit: Duration,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (done, result) = mpsc::channel();
    thread::spawn(move || done.send(work()));
    result.recv_timeout(limit).ok()
}
