use std::{
    collections::VecDeque,
    mem,
    sync::{
        Arc, Condvar, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

/// One reader of the shared state. A slow reader skips to the newest state and sessions, and never
/// holds up the others. Replies are kept in order.
pub(super) struct Client {
    outbox: Mutex<Outbox>,
    ready: Condvar,
    followed: AtomicBool,
}

#[derive(Default)]
struct Outbox {
    state: Option<String>,
    sessions: Option<String>,
    replies: VecDeque<String>,
    closed: bool,
    finished: bool,
}

impl Client {
    pub(super) fn start(mut write: impl FnMut(&str) -> bool + Send + 'static) -> Arc<Self> {
        let client = Arc::new(Self {
            outbox: Mutex::default(),
            ready: Condvar::new(),
            followed: AtomicBool::new(false),
        });
        let reader = client.clone();
        thread::spawn(move || {
            while let Some(lines) = reader.next() {
                if !lines.iter().all(|line| write(line)) {
                    break;
                }
            }
            let mut outbox = reader.outbox();
            outbox.closed = true;
            outbox.finished = true;
        });
        client
    }

    fn outbox(&self) -> MutexGuard<'_, Outbox> {
        self.outbox.lock().unwrap_or_else(PoisonError::into_inner)
    }

    // A command updates the state before it is answered, so deliver them in that order.
    fn next(&self) -> Option<Vec<String>> {
        let mut outbox = self
            .ready
            .wait_while(self.outbox(), |o| {
                o.state.is_none() && o.sessions.is_none() && o.replies.is_empty() && !o.closed
            })
            .unwrap_or_else(PoisonError::into_inner);
        let news = [outbox.state.take(), outbox.sessions.take()];
        let lines: Vec<_> = (news.into_iter().flatten())
            .chain(mem::take(&mut outbox.replies))
            .collect();
        (!lines.is_empty()).then_some(lines)
    }

    fn send(&self, add: impl FnOnce(&mut Outbox)) {
        let mut outbox = self.outbox();
        if !outbox.closed {
            add(&mut outbox);
            self.ready.notify_one();
        }
    }

    pub(super) fn show(&self, state: String) {
        self.send(|o| o.state = Some(state));
    }

    pub(super) fn show_sessions(&self, report: String) {
        self.send(|o| o.sessions = Some(report));
    }

    pub(super) fn reply(&self, line: String) {
        self.send(|o| o.replies.push_back(line));
    }

    pub(super) fn close(&self) {
        self.outbox().closed = true;
        self.ready.notify_one();
    }

    pub(super) fn finished(&self) -> bool {
        self.outbox().finished
    }

    pub(super) fn follow(&self, on: bool) {
        self.followed.store(on, Ordering::Relaxed);
    }

    #[cfg(target_os = "macos")]
    pub(super) fn followed(&self) -> bool {
        self.followed.load(Ordering::Relaxed)
    }
}
