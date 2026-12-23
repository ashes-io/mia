use std::{
    mem,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

/// Lets another thread stop a job. All clones stand for the same job.
#[derive(Clone, Default)]
pub struct Cancel(Arc<Shared>);

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    cancelled: bool,
    hooks: Vec<Box<dyn FnOnce() + Send>>,
}

impl Cancel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        let mut state = self.state();
        state.cancelled = true;
        let hooks = mem::take(&mut state.hooks);
        drop(state);
        self.0.changed.notify_all();
        hooks.into_iter().for_each(|hook| hook());
    }

    pub fn is_cancelled(&self) -> bool {
        self.state().cancelled
    }

    /// Runs `hook` when the job is cancelled, at once if it already is. This is how whoever does
    /// the job interrupts what it is waiting for.
    pub fn on_cancel(&self, hook: impl FnOnce() + Send + 'static) {
        let mut state = self.state();
        if state.cancelled {
            drop(state);
            hook();
        } else {
            state.hooks.push(Box::new(hook));
        }
    }

    /// Sleeps, unless the job is cancelled before the time is over.
    pub(crate) fn sleep(&self, time: Duration) {
        let state = self.state();
        let sleep = self
            .0
            .changed
            .wait_timeout_while(state, time, |state| !state.cancelled);
        drop(sleep.unwrap_or_else(PoisonError::into_inner));
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
