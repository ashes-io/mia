use std::{
    mem,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

/// Lets another thread stop a job. All clones stand for the same job.
#[derive(Clone, Default)]
pub struct Cancel(Arc<Mutex<State>>);

#[derive(Default)]
struct State {
    canceled: bool,
    hooks: Vec<Box<dyn FnOnce() + Send>>,
}

impl Cancel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        let mut state = self.state();
        state.canceled = true;
        let hooks = mem::take(&mut state.hooks);
        drop(state);
        hooks.into_iter().for_each(|hook| hook());
    }

    pub fn is_canceled(&self) -> bool {
        self.state().canceled
    }

    /// Runs `hook` when the job is canceled, at once if it already is. This is how whoever does
    /// the job interrupts what it is waiting for.
    pub fn on_cancel(&self, hook: impl FnOnce() + Send + 'static) {
        let mut state = self.state();
        if state.canceled {
            drop(state);
            hook();
        } else {
            state.hooks.push(Box::new(hook));
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn everyone_who_waits_is_told_once_however_late_they_come() {
        let job = Cancel::new();
        let (sender, told) = mpsc::channel();
        let tell = |name| {
            let sender = sender.clone();
            move || sender.send(name).unwrap()
        };
        job.on_cancel(tell("early"));
        assert!(!job.is_canceled());
        assert!(told.try_recv().is_err());

        job.clone().cancel();
        assert!(job.is_canceled());
        job.on_cancel(tell("late"));
        job.cancel();
        assert_eq!(told.try_iter().collect::<Vec<_>>(), ["early", "late"]);
    }
}
