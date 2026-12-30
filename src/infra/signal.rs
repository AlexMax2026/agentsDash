use std::{
    sync::{Condvar, Mutex, MutexGuard, PoisonError},
    time::Duration,
};
use tokio::sync::Notify;

/// Stops or wakes one long-running worker, on a thread or in an async runtime.
/// A wake that arrives while the worker is busy is kept for its next wait.
#[derive(Default)]
pub(crate) struct Signal {
    state: Mutex<State>,
    changed: Condvar,
    task: Notify,
}

#[derive(Default)]
struct State {
    stopped: bool,
    woken: bool,
}

impl Signal {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn stop(&self) {
        self.state().stopped = true;
        self.wake();
    }

    pub(crate) fn wake(&self) {
        self.state().woken = true;
        self.changed.notify_all();
        self.task.notify_one();
    }

    pub(crate) fn stopped(&self) -> bool {
        self.state().stopped
    }

    pub(crate) fn wait(&self, limit: Duration) {
        let mut state = self
            .changed
            .wait_timeout_while(self.state(), limit, |s| !s.stopped && !s.woken)
            .unwrap_or_else(PoisonError::into_inner)
            .0;
        state.woken = false;
    }

    pub(crate) async fn woken(&self) {
        self.task.notified().await;
    }
}
