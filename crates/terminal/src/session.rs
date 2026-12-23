use std::{fs, os::fd::OwnedFd, time::Instant};

use rustix::{
    event::{PollFd, PollFlags, poll},
    io::Errno,
    process::{Pid, PidfdFlags, Signal, pidfd_open, pidfd_send_signal},
    time::Timespec,
};

/// Everything a program started, as far as it still belongs to the program: processes on its
/// terminal, and processes below it that went into a session of their own.
///
/// Valid only while the program's process id is reserved, so until it has been reaped.
#[derive(Clone, Copy)]
pub(crate) struct Session {
    leader: Pid,
}

/// A process that cannot be mistaken for a later one with the same id.
pub(crate) struct Process {
    handle: OwnedFd,
    ignores_term: bool,
}

struct Entry {
    id: i32,
    parent: i32,
    session: i32,
    /// When it started, which tells it from another process with the same id.
    started: u64,
    ended: bool,
    ignores_term: bool,
}

impl Session {
    pub fn new(leader: Pid) -> Self {
        Self { leader }
    }

    /// The processes that are still running, with the program itself among them.
    pub fn processes(&self) -> Vec<Process> {
        let leader = self.leader.as_raw_nonzero().get();
        let entries: Vec<_> = fs::read_dir("/proc")
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| Entry::read(entry.file_name().to_str()?.parse().ok()?))
            .collect();
        let mut members = vec![leader];
        loop {
            let known = members.len();
            for entry in &entries {
                if !members.contains(&entry.id)
                    && (entry.session == leader || members.contains(&entry.parent))
                {
                    members.push(entry.id);
                }
            }
            if members.len() == known {
                break;
            }
        }
        entries
            .into_iter()
            .filter(|entry| members.contains(&entry.id) && !entry.ended)
            .filter_map(Process::open)
            .collect()
    }
}

impl Entry {
    fn read(id: i32) -> Option<Self> {
        // The name before the last parenthesis may hold anything, spaces and digits included.
        let stat = fs::read_to_string(format!("/proc/{id}/stat")).ok()?;
        let mut fields = stat.rsplit_once(')')?.1.split_whitespace();
        let state = fields.next()?;
        let parent = fields.next()?.parse().ok()?;
        let session = fields.nth(1)?.parse().ok()?;
        let started = fields.nth(15)?.parse().ok()?;
        let ignored: u32 = fields.nth(10)?.parse().ok()?;
        Some(Self {
            id,
            parent,
            session,
            started,
            ended: matches!(state, "Z" | "X"),
            ignores_term: ignored >> (Signal::TERM.as_raw() - 1) & 1 == 1,
        })
    }
}

impl Process {
    fn open(entry: Entry) -> Option<Self> {
        let handle = pidfd_open(Pid::from_raw(entry.id)?, PidfdFlags::empty()).ok()?;
        // The id may have passed to another process since the entry was read.
        let same = Entry::read(entry.id)?.started == entry.started;
        same.then_some(Self {
            handle,
            ignores_term: entry.ignores_term,
        })
    }

    /// Waits until `deadline` at most, and returns whether the process has ended.
    pub fn ends_by(&self, deadline: Instant) -> bool {
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let mut process = [PollFd::new(&self.handle, PollFlags::IN)];
            match poll(&mut process, Timespec::try_from(left).ok().as_ref()) {
                Err(Errno::INTR) => {}
                ended => return ended.is_ok_and(|ended| ended > 0),
            }
        }
    }

    /// Interactive shells ignore the usual request and only leave when their terminal does.
    /// Sending both would cut short a program that is still tidying up after the first.
    pub fn ask_to_end(&self) {
        self.send(if self.ignores_term {
            Signal::HUP
        } else {
            Signal::TERM
        });
        // A suspended process notices neither.
        self.send(Signal::CONT);
    }

    pub fn kill(&self) {
        self.send(Signal::KILL);
    }

    fn send(&self, signal: Signal) {
        // Fails if the process has ended, which is what was wanted.
        let _ = pidfd_send_signal(&self.handle, signal);
    }
}
