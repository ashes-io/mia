//! The other end of the socket: what `mia mcp` and `mia hook` do inside an agent.

use std::{
    env,
    io::{self, BufRead, BufReader, Read as _, Write},
    net::Shutdown,
    os::unix::net::UnixStream,
    path::PathBuf,
    process::ExitCode,
    sync::{Arc, mpsc},
    thread,
    time::Duration,
};

use crate::{
    HookInput, HookOutput,
    debugging::Debugger,
    mcp::serve,
    wire::{Hello, Lines, Purpose, SOCKET, Sender, TOKEN, Welcome},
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
    let Some(lines) = within(LIMIT, || say(Purpose::Mcp)).flatten() else {
        eprintln!("mia is not running, or this is not one of its sessions");
        return ExitCode::FAILURE;
    };
    relay(lines.into_rest())
}

/// An MCP server on standard input and output, with the tools that show and operate the mia that
/// can be debugged and listens in one of the folders.
pub fn debug(folders: impl Fn() -> Vec<PathBuf> + Send + Sync + 'static) -> ExitCode {
    let Ok((client, server)) = UnixStream::pair() else {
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
    relay(BufReader::new(client))
}

/// Passes on what the client and the server say, until either of them leaves.
fn relay(server: BufReader<UnixStream>) -> ExitCode {
    let Ok(mut to_server) = server.get_ref().try_clone() else {
        return ExitCode::FAILURE;
    };
    thread::spawn(move || {
        let _ = pass_on(io::stdin().lock(), &mut to_server);
        // The client has left. The server hangs up once it has said everything.
        let _ = to_server.shutdown(Shutdown::Write);
    });
    let _ = pass_on(server, io::stdout().lock());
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
    let event = event.to_owned();
    let output = if wait {
        within(LIMIT, move || say(Purpose::WaitingHook(input(event))))
            .flatten()
            .and_then(|mut lines| lines.receive())
    } else {
        within(LIMIT, move || say(Purpose::Hook(input(event)))?.receive()).flatten()
    };
    let HookOutput {
        stdout,
        stderr,
        code,
    } = output.unwrap_or_default();
    let _ = io::stdout().write_all(stdout.as_bytes());
    let _ = io::stdout().flush();
    let _ = io::stderr().write_all(stderr.as_bytes());
    ExitCode::from(code)
}

fn input(event: String) -> HookInput {
    let mut input = Vec::new();
    let _ = io::stdin().read_to_end(&mut input);
    HookInput {
        event,
        input: String::from_utf8_lossy(&input).into_owned(),
    }
}

/// Greets mia. `None` if it is gone or does not know the session.
fn say(purpose: Purpose) -> Option<Lines> {
    let stream = UnixStream::connect(env::var_os(SOCKET)?).ok()?;
    let mut lines = Lines::new(stream.try_clone().ok()?);
    let token = env::var(TOKEN).ok()?;
    Sender::new(stream).send(&Hello { token, purpose });
    lines.receive::<Welcome>()?;
    Some(lines)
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
