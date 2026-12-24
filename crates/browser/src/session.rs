use std::{collections::HashMap, path::PathBuf, sync::Mutex};

use mia_domain::{PermissionMode, Permit, SessionId};
use serde_json::Value;

use crate::{Refusal, address::private_host, events::lock};

/// What the pages and the agent of a session may do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rules {
    /// The folder the session works in. Only files from there can be uploaded.
    pub folder: PathBuf,
    pub permissions: PermissionMode,
    /// Pages are opened in the browser's lasting profile, where logins stay. Otherwise the
    /// session has cookies and storage of its own.
    pub lasting_logins: bool,
    /// What the user has allowed. With full access nothing needs to be.
    pub permits: Vec<Permit>,
}

/// The rules of all sessions, and their cookies while no browser runs.
#[derive(Default)]
pub struct Sessions {
    rules: Mutex<HashMap<SessionId, Rules>>,
    cookies: Mutex<HashMap<Profile, Value>>,
}

/// Whose cookies and storage a page uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Profile {
    /// The one that outlives the program.
    Lasting,
    Of(SessionId),
}

impl Sessions {
    /// A session without rules of its own has the strictest.
    pub fn rules(&self, session: SessionId) -> Rules {
        lock(&self.rules).get(&session).cloned().unwrap_or_default()
    }

    pub fn set_rules(&self, session: SessionId, rules: Rules) {
        lock(&self.rules).insert(session, rules);
    }

    pub fn forget(&self, session: SessionId) {
        lock(&self.rules).remove(&session);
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
            Some(host) => self.check(session, Permit::Host { host }),
            None => Ok(()),
        }
    }

    /// Whether the user has to be asked first.
    pub fn check(&self, session: SessionId, permit: Permit) -> Result<(), Refusal> {
        let rules = self.rules(session);
        if rules.permissions == PermissionMode::FullAccess || rules.permits.contains(&permit) {
            Ok(())
        } else {
            Err(Refusal::NeedsPermit(permit))
        }
    }
}
