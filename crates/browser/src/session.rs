use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::Mutex,
};

use mia_domain::{PermissionMode, SessionId};
use serde_json::Value;

use crate::{Approval, Refusal, address::private_host, events::lock};

/// What the pages and the agent of a session may do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rules {
    /// The folder the session works in. Only files from there can be uploaded.
    pub folder: PathBuf,
    pub permissions: PermissionMode,
    /// Pages are opened in the browser's lasting profile, where logins stay. Otherwise the
    /// session has cookies and storage of its own.
    pub lasting_logins: bool,
}

/// The rules of all sessions, what the user has allowed them beyond that, and their cookies while
/// no browser runs.
#[derive(Default)]
pub struct Sessions {
    known: Mutex<HashMap<SessionId, Session>>,
    cookies: Mutex<HashMap<Profile, Value>>,
}

/// Whose cookies and storage a page uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Profile {
    /// The one that outlives the program.
    Lasting,
    Of(SessionId),
}

#[derive(Default)]
struct Session {
    rules: Rules,
    allowed: HashSet<Approval>,
}

impl Sessions {
    /// A session without rules of its own has the strictest.
    pub fn rules(&self, session: SessionId) -> Rules {
        let sessions = lock(&self.known);
        let known = sessions.get(&session);
        known.map(|known| known.rules.clone()).unwrap_or_default()
    }

    pub fn set_rules(&self, session: SessionId, rules: Rules) {
        lock(&self.known).entry(session).or_default().rules = rules;
    }

    pub fn allow(&self, session: SessionId, approval: Approval) {
        let mut sessions = lock(&self.known);
        sessions
            .entry(session)
            .or_default()
            .allowed
            .insert(approval);
    }

    pub fn forget(&self, session: SessionId) {
        lock(&self.known).remove(&session);
        lock(&self.cookies).remove(&Profile::Of(session));
    }

    /// Where the pages of a session open.
    pub fn profile(&self, session: SessionId) -> Profile {
        if self.rules(session).lasting_logins {
            Profile::Lasting
        } else {
            Profile::Of(session)
        }
    }

    /// Keeps cookies until the program runs again. It ends with the last page, which is no reason
    /// to lose a login.
    pub fn keep_cookies(&self, profile: Profile, cookies: Value) {
        lock(&self.cookies).insert(profile, cookies);
    }

    pub fn take_cookies(&self, profile: Profile) -> Option<Value> {
        lock(&self.cookies).remove(&profile)
    }

    /// Whether a page of the session may go to this address, or the user has to be asked first.
    pub fn check_host(&self, session: SessionId, address: &str) -> Result<(), Refusal> {
        match private_host(address) {
            Some(host) => self.check(session, Approval::PrivateHost { host }),
            None => Ok(()),
        }
    }

    /// Whether the user has to be asked first.
    pub fn check(&self, session: SessionId, approval: Approval) -> Result<(), Refusal> {
        let sessions = lock(&self.known);
        let allowed = sessions.get(&session).is_some_and(|session| {
            session.rules.permissions == PermissionMode::FullAccess
                || session.allowed.contains(&approval)
        });
        if allowed {
            Ok(())
        } else {
            Err(Refusal::NeedsApproval(approval))
        }
    }
}
