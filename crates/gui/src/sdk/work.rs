//! Starts the blocking jobs on worker threads and reports back through a [`Post`] the UI thread listens to. The
//! thread and the post are injected, so tests run a job on the spot and read its messages from a queue.

use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use catalog::{Catalog, Installation};

use super::{
    backend::{Backend, Cancel},
    job::{self, Failure, FinalOp, Wanted},
    machine::JobId,
    throttle::Throttle,
};

/// A worker's report. Every job ends with exactly one result message, even when it panics.
#[derive(Debug)]
pub enum Msg {
    Progress {
        job: JobId,
        done: u64,
        total: u64,
    },
    Downloaded {
        job: JobId,
        provider: String,
        result: Result<Installation, Failure>,
    },
    Finalized {
        job: JobId,
        result: Result<(), Failure>,
    },
    Checked {
        manual: bool,
        result: Result<Catalog, String>,
    },
}

pub type Post = Arc<dyn Fn(Msg) + Send + Sync>;
pub type Spawn = Box<dyn Fn(Box<dyn FnOnce() + Send>)>;

pub struct Env {
    pub backend: Arc<Backend>,
    pub post: Post,
    spawn: Spawn,
    now: Box<dyn Fn() -> u64>,
}

impl Env {
    /// Real threads and the real clock.
    pub fn native(backend: Backend, post: Post) -> Self {
        Self::new(
            backend,
            post,
            Box::new(|work| {
                if let Err(e) = std::thread::Builder::new()
                    .name("sdk-job".into())
                    .spawn(work)
                {
                    log::error!("cannot start a worker thread: {e}");
                }
            }),
            Box::new(|| {
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs())
            }),
        )
    }

    pub fn new(backend: Backend, post: Post, spawn: Spawn, now: Box<dyn Fn() -> u64>) -> Self {
        Self {
            backend: Arc::new(backend),
            post,
            spawn,
            now,
        }
    }

    pub fn now(&self) -> u64 {
        (self.now)()
    }

    /// [`job::install`] on a worker. Progress goes out when the whole percent changes.
    pub fn download(&self, job: JobId, wanted: Wanted, cancel: Cancel) {
        let (backend, post) = (self.backend.clone(), self.post.clone());
        (self.spawn)(Box::new(move || {
            let provider = wanted.provider.clone();
            let mut last = u64::MAX;
            let result = guarded(|| {
                job::install(&backend, &wanted, &cancel, &mut |done, total| {
                    let pct = (done * 100).checked_div(total).unwrap_or(0);
                    if pct != last {
                        last = pct;
                        post(Msg::Progress { job, done, total });
                    }
                })
            });
            post(Msg::Downloaded {
                job,
                provider,
                result,
            });
        }));
    }

    /// [`job::finalize`] on a worker.
    pub fn finalize(&self, job: JobId, provider: String, op: FinalOp) {
        let (backend, post) = (self.backend.clone(), self.post.clone());
        (self.spawn)(Box::new(move || {
            let result = guarded(|| job::finalize(&backend, &provider, &op));
            post(Msg::Finalized { job, result });
        }));
    }

    /// The signed catalog from the network, for the update check. `manual` comes back with the answer.
    pub fn check(&self, manual: bool) {
        let (backend, post) = (self.backend.clone(), self.post.clone());
        (self.spawn)(Box::new(move || {
            let result = catch_unwind(AssertUnwindSafe(|| backend.catalogs.refresh()))
                .unwrap_or_else(|_| {
                    Err(catalog::FetchError::Network("internal error".into()).into())
                })
                .map_err(|e| e.to_string());
            post(Msg::Checked { manual, result });
        }));
    }

    /// Whether the last update check is a day old or more.
    pub fn check_due(&self) -> bool {
        Throttle::new(&self.backend.stamp_dir).due(self.now())
    }

    /// Records a check as made now.
    pub fn mark_checked(&self) {
        if let Err(e) = Throttle::new(&self.backend.stamp_dir).mark(self.now()) {
            log::warn!("cannot record the update check: {e}");
        }
    }
}

/// A panic in a job still ends it with a message, so the dialog never waits for ever.
fn guarded<T>(work: impl FnOnce() -> Result<T, Failure>) -> Result<T, Failure> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| {
        log::error!("an SDK job panicked");
        Err(Failure::Disk("an internal error stopped the job".into()))
    })
}
