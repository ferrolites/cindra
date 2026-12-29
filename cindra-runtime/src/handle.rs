//! Changing the app from other threads.
//!
//! A [`Handle`] queues changes and wakes the window. The window's thread takes them
//! from [`Jobs`] and runs them, so the app itself never leaves that thread.

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// One change to the app.
pub type Job<S> = Box<dyn FnOnce(&mut S) + Send>;

/// Tells the window there are jobs to run.
type Wake = Box<dyn Fn() + Send>;

struct Queue<S> {
    waiting: Vec<Job<S>>,
    /// `None` until the window's loop is ready.
    wake: Option<Wake>,
    /// Set once nothing will run jobs any more.
    closed: bool,
}

type Shared<S> = Arc<Mutex<Queue<S>>>;

/// A thread that panicked while holding the lock leaves the queue usable, since no
/// change to it can be half done.
fn lock<S>(shared: &Shared<S>) -> MutexGuard<'_, Queue<S>> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Changes the app from any thread. Cloning it is cheap, and every clone reaches the
/// same app.
///
/// Keep one in the app's struct, marked `#[ui(skip)]`, and give a clone to each
/// thread that has something to report.
pub struct Handle<S>(Shared<S>);

impl<S> Handle<S> {
    /// Queues `change` to run on the window's thread, after which the screen shows
    /// what it changed. Returns at once, without waiting for it to run.
    ///
    /// Changes run in the order they were queued. Keep slow work on your own thread
    /// and only the result in `change`, since the window is stuck while it runs.
    ///
    /// Returns false once the window has closed, which is when to stop working.
    pub fn update(&self, change: impl FnOnce(&mut S) + Send + 'static) -> bool {
        let mut queue = lock(&self.0);
        if queue.closed {
            return false;
        }
        queue.waiting.push(Box::new(change));
        // The window takes everything waiting at once, so the first is enough.
        if queue.waiting.len() == 1
            && let Some(wake) = &queue.wake
        {
            wake();
        }
        true
    }
}

impl<S> Clone for Handle<S> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<S> fmt::Debug for Handle<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Handle")
    }
}

/// The changes waiting to run, for whoever owns the view. Dropping it closes the
/// queue, and the handles then return false.
pub struct Jobs<S>(Shared<S>);

impl<S> Jobs<S> {
    /// A queue, and the first handle to it.
    pub fn new() -> (Handle<S>, Self) {
        let shared = Arc::new(Mutex::new(Queue {
            waiting: Vec::new(),
            wake: None,
            closed: false,
        }));
        (Handle(Arc::clone(&shared)), Self(shared))
    }

    /// Sets what is called when there is something to take, at once if there already
    /// is. It is called from any thread, and must not use a [`Handle`] itself.
    pub(crate) fn on_waiting(&self, wake: impl Fn() + Send + 'static) {
        let mut queue = lock(&self.0);
        if !queue.waiting.is_empty() {
            wake();
        }
        queue.wake = Some(Box::new(wake));
    }

    /// Takes what is waiting now. A job queued while these run waits for the next
    /// call, so a busy thread cannot keep the window from its other events.
    pub(crate) fn take(&self) -> Vec<Job<S>> {
        std::mem::take(&mut lock(&self.0).waiting)
    }
}

impl<S> Drop for Jobs<S> {
    fn drop(&mut self) {
        let mut queue = lock(&self.0);
        queue.closed = true;
        let dropped = (std::mem::take(&mut queue.waiting), queue.wake.take());
        // Unlocked first: what a job holds may use a handle as it is dropped.
        drop(queue);
        drop(dropped);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread;

    use super::*;

    fn run(jobs: &Jobs<Vec<u32>>, state: &mut Vec<u32>) {
        for job in jobs.take() {
            job(state);
        }
    }

    /// Counts the wakes.
    fn counted(jobs: &Jobs<Vec<u32>>) -> Arc<AtomicUsize> {
        let wakes = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&wakes);
        jobs.on_waiting(move || {
            count.fetch_add(1, Ordering::SeqCst);
        });
        wakes
    }

    #[test]
    fn a_burst_wakes_once_and_runs_in_order() {
        let (handle, jobs) = Jobs::new();
        let wakes = counted(&jobs);
        let worker = thread::spawn(move || {
            for n in 0..100 {
                assert!(handle.update(move |list: &mut Vec<u32>| list.push(n)));
            }
            handle
        });
        let handle = worker.join().expect("worker");
        assert_eq!(wakes.load(Ordering::SeqCst), 1);

        let mut list = Vec::new();
        run(&jobs, &mut list);
        assert_eq!(list, (0..100).collect::<Vec<_>>());

        handle.update(|list| list.clear());
        assert_eq!(wakes.load(Ordering::SeqCst), 2, "a later one wakes again");
    }

    #[test]
    fn a_job_queued_before_the_window_opens_is_not_lost() {
        let (handle, jobs) = Jobs::new();
        handle.update(|list: &mut Vec<u32>| list.push(7));
        let wakes = counted(&jobs);
        assert_eq!(wakes.load(Ordering::SeqCst), 1);
        let mut list = Vec::new();
        run(&jobs, &mut list);
        assert_eq!(list, [7]);
    }

    #[test]
    fn a_job_may_queue_another_which_waits_its_turn() {
        let (handle, jobs) = Jobs::new();
        let again = handle.clone();
        handle.update(move |list: &mut Vec<u32>| {
            list.push(1);
            again.update(|list| list.push(2));
        });
        let mut list = Vec::new();
        run(&jobs, &mut list);
        assert_eq!(list, [1]);
        run(&jobs, &mut list);
        assert_eq!(list, [1, 2]);
    }

    #[test]
    fn a_closed_window_says_so_and_drops_what_was_waiting() {
        /// Uses the handle as it is dropped.
        struct Late(Handle<Vec<u32>>);
        impl Drop for Late {
            fn drop(&mut self) {
                assert!(!self.0.update(|_| {}));
            }
        }

        let (handle, jobs) = Jobs::new();
        let late = Late(handle.clone());
        assert!(handle.update(move |_| drop(late)));
        drop(jobs);
        assert!(!handle.update(|_| {}));
    }
}
