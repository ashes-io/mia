//! Codex's own interface, which shares the server with mia.

use std::{collections::HashSet, sync::Arc, thread, time::Duration};

use mia_domain::PermissionMode;
use mia_terminal::{Event, State, Status, Terminal};
use serde_json::{Value, json};

use super::{permission, server::request, wire};

/// How long it may take to end once it is asked to.
const GRACE: Duration = Duration::from_secs(5);

pub struct Interface {
    terminal: Arc<Terminal>,
    /// What the model of a new thread is told.
    instructions: String,
    /// Those of the thread it shows.
    settings: wire::Settings,
    permission: PermissionMode,
    /// The threads that the user has not begun: those of subagents, and one that finds a title.
    hidden: HashSet<String>,
}

impl Interface {
    pub fn new(terminal: Arc<Terminal>, instructions: String, permission: PermissionMode) -> Self {
        Self {
            terminal,
            instructions,
            settings: wire::Settings::default(),
            permission,
            hidden: HashSet::new(),
        }
    }

    /// Says when it is ready for the user, and when it has ended.
    pub fn follow(
        &self,
        ready: impl FnOnce() + Send + 'static,
        ended: impl FnOnce() + Send + 'static,
    ) {
        let terminal = self.terminal.clone();
        let events = terminal.subscribe();
        thread::spawn(move || {
            let is_idle = |status: &Option<Status>| {
                let state = status.as_ref().map(|status| status.state);
                state == Some(State::Idle)
            };
            let mut is_ready = is_idle(&terminal.status());
            while !is_ready
                && terminal.exit().is_none()
                && let Some(event) = events.next_blocking()
            {
                is_ready = matches!(&event, Event::Status(status) if is_idle(status));
            }
            if is_ready {
                ready();
            }
            terminal.wait();
            ended();
        });
    }

    /// Ends it and waits for that.
    pub fn end(&self) {
        self.terminal.stop(GRACE);
        self.terminal.wait();
    }

    /// Takes note of the settings, and returns the permission mode if it has changed.
    pub fn set(&mut self, settings: wire::Settings) -> Option<PermissionMode> {
        let new = permission(&settings);
        self.settings = settings;
        (std::mem::replace(&mut self.permission, new) != new).then_some(new)
    }

    /// Whether the user goes on in this new thread.
    pub fn shows(&mut self, new: &wire::Thread) -> bool {
        let is_hidden = new.ephemeral || new.parent_thread_id.is_some();
        if is_hidden {
            self.hidden.insert(new.id.clone());
        }
        !is_hidden
    }

    pub fn is_hidden(&self, thread: &str) -> bool {
        self.hidden.contains(thread)
    }

    /// What has to be asked of the server so that a new thread goes on like the last one.
    pub fn prepare(&self, new: &wire::Thread) -> Vec<Value> {
        if new.forked_from_id.is_some() {
            return Vec::new();
        }
        let settings = &self.settings;
        let mut changes = json!({
            "threadId": new.id,
            "approvalPolicy": settings.approval_policy,
            "collaborationMode": settings.collaboration_mode,
            "serviceTier": settings.service_tier,
        });
        if let Some(profile) = &settings.active_permission_profile {
            changes["permissions"] = json!(profile.id);
        }
        vec![
            request("thread/settings/update", changes),
            request("thread/inject_items", told(&new.id, &self.instructions)),
        ]
    }
}

/// Tells the model something, without anyone having said it. A new thread has to be told something
/// before it can be opened a second time.
pub fn told(thread: &str, instructions: &str) -> Value {
    let words = match instructions {
        "" => "The user follows this conversation in Codex's own interface.",
        words => words,
    };
    let content = [json!({"type": "input_text", "text": words})];
    let item = json!({"type": "message", "role": "developer", "content": content});
    json!({"threadId": thread, "items": [item]})
}
