//! What the GUI's network jobs share: a way to start a job on a thread of its own, a way to report back to the UI
//! thread, and a guard so a job that panics still ends with its one report. The thread and the post are injected,
//! so tests run a job on the spot.

use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::Arc,
};

/// Starts a job. The real one is [`thread`]; tests run the job at once.
pub type Spawn = Box<dyn Fn(Box<dyn FnOnce() + Send>)>;

/// Reports a job's result; called on the worker thread, the GUI hops to its UI thread from there.
pub type Post<T> = Arc<dyn Fn(T) + Send + Sync>;

/// A spawner that runs each job on a new thread called `name`.
pub fn thread(name: &'static str) -> Spawn {
    Box::new(move |work| {
        if let Err(e) = std::thread::Builder::new().name(name.into()).spawn(work) {
            log::error!("cannot start a worker thread: {e}");
        }
    })
}

/// The result of `job`, or of `on_panic` when `job` panics.
pub fn guarded<T>(job: impl FnOnce() -> T, on_panic: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(job)).unwrap_or_else(|_| on_panic())
}
