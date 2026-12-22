//! What the GUI's network jobs share: a way to start a job on a thread of its own, a way to report back to the UI
//! thread, and [`job`], so a job that panics or never starts still ends with its one report. The thread and the post are injected,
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

/// A job for a [`Spawn`] that ends with exactly one report: that of `run`, or `failed` when `run` panics or the job
/// is dropped without having run because no thread could be started.
pub fn job<T: 'static>(
    post: Post<T>,
    failed: impl FnOnce() -> T + Send + 'static,
    run: impl FnOnce() -> T + Send + 'static,
) -> Box<dyn FnOnce() + Send> {
    let mut report = Report {
        post,
        failed: Some(failed),
    };
    Box::new(move || {
        // After a panic the report is still armed, and posts `failed` as it is dropped.
        if let Ok(done) = catch_unwind(AssertUnwindSafe(run)) {
            report.failed = None;
            (report.post)(done);
        }
    })
}

/// Posts `failed` when dropped with it still there.
struct Report<T, F: FnOnce() -> T> {
    post: Post<T>,
    failed: Option<F>,
}

impl<T, F: FnOnce() -> T> Drop for Report<T, F> {
    fn drop(&mut self) {
        if let Some(failed) = self.failed.take() {
            log::error!("a worker job did not finish");
            (self.post)(failed());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    #[test]
    fn a_job_reports_once_whether_it_ends_panics_or_never_runs() {
        let said = Arc::new(Mutex::new(Vec::new()));
        let log = said.clone();
        let post: Post<&str> = Arc::new(move |m| log.lock().unwrap().push(m));
        job(post.clone(), || "failed", || "done")();
        job(post.clone(), || "panicked", || panic!("a test"))();
        drop(job(post, || "never ran", || "done"));
        assert_eq!(*said.lock().unwrap(), ["done", "panicked", "never ran"]);
    }
}
