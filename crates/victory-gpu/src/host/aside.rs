//! Work for a list that a thread of ours does while the title records on:
//! the pass over the heap's buffer views (`crate::draw`), which took 12 to 17
//! ms of one recording thread at the frame's first list that needs it, with
//! the submission of that list, and of those behind it, waiting.
//! `VICTORY_HEAP_PASS_ASIDE=0`: done where it is needed, as before.
//!
//! What it finds are refreshes of host copies, which are steps of the list
//! for its submission, and what it makes are descriptors, which the card
//! reads when the list runs: both are there when the list is closed
//! (`HostList::close` waits), and the refreshes stand at the place in the
//! list's steps where the pass was begun.

use super::*;

/// A host copy, and the title memory of it (from, to).
pub(crate) type Refresh = (std::sync::Arc<crate::shadow::Shadow>, u64, u64);

/// What is being found, until it is.
pub(crate) struct Coming(Mutex<Option<Vec<Refresh>>>, std::sync::Condvar);

/// Since the last frame line: microseconds lists waited at their close.
pub(crate) static WAITED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Diagnostics, since the last frame line, of the thread's jobs: how many
/// ran, the microseconds they took, and the microseconds they waited for
/// the thread to begin them (the jobs ahead of them).
#[cfg(feature = "diagnostics")]
pub(crate) static BUSY: [std::sync::atomic::AtomicU64; 3] = [const { std::sync::atomic::AtomicU64::new(0) }; 3];

/// Diagnostics: a job given at `given` began at `began` and ended at
/// `ended` (microseconds on one clock), into `busy` ([`BUSY`]).
#[cfg(feature = "diagnostics")]
fn ran(busy: &[std::sync::atomic::AtomicU64; 3], given: u64, began: u64, ended: u64) {
    busy[0].fetch_add(1, Ordering::Relaxed);
    busy[1].fetch_add(ended.saturating_sub(began), Ordering::Relaxed);
    busy[2].fetch_add(began.saturating_sub(given), Ordering::Relaxed);
}

/// Diagnostics: [`BUSY`] taken, per frame over `frames`: jobs, ms busy, ms
/// waited to begin.
#[cfg(feature = "diagnostics")]
pub(crate) fn take_busy(frames: f64) -> [f64; 3] {
    taken(&BUSY, frames)
}

/// [`take_busy`] of `busy`.
#[cfg(feature = "diagnostics")]
fn taken(busy: &[std::sync::atomic::AtomicU64; 3], frames: f64) -> [f64; 3] {
    let [jobs, us, queued] = [0, 1, 2].map(|i| busy[i].swap(0, Ordering::Relaxed) as f64 / frames);
    [jobs, us / 1e3, queued / 1e3]
}

impl Coming {
    /// What was found.
    pub(crate) fn wait(&self) -> Vec<Refresh> {
        let began = std::time::Instant::now();
        let _waiting = crate::timeline::span("a list's close waits for the heap's views");
        let mut found = self.0.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if let Some(found) = found.take() {
                WAITED.fetch_add(began.elapsed().as_micros() as u64, Ordering::Relaxed);
                return found;
            }
            found = self.1.wait(found).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn found(&self, what: Vec<Refresh>) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(what);
        self.1.notify_all();
    }
}

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_HEAP_PASS_ASIDE").is_none_or(|v| v != "0"))
}

type Job = Box<dyn FnOnce() + Send>;

/// `work` begins on the thread for it, one after another; here and now if
/// there is no such thread.
pub(crate) fn begin(work: impl FnOnce() -> Vec<Refresh> + Send + 'static) -> std::sync::Arc<Coming> {
    static THREAD: OnceLock<Option<Mutex<std::sync::mpsc::Sender<Job>>>> = OnceLock::new();
    let coming = std::sync::Arc::new(Coming(Mutex::new(None), std::sync::Condvar::new()));
    let told = coming.clone();
    #[cfg(feature = "diagnostics")]
    let given = crate::copystat::now_us();
    let job: Job = Box::new(move || {
        // (However it ends, the list that waits goes on.)
        let _aside = crate::timeline::span("beside: the heap's views");
        #[cfg(feature = "diagnostics")]
        let began = crate::copystat::now_us();
        let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or_default();
        #[cfg(feature = "diagnostics")]
        ran(&BUSY, given, began, crate::copystat::now_us());
        told.found(found);
    });
    let thread = THREAD.get_or_init(|| {
        let (send, jobs) = std::sync::mpsc::channel::<Job>();
        std::thread::Builder::new()
            .name("victory-aside".into())
            .spawn(move || {
                crate::cores::keep_on_fast_cores("victory-aside");
                jobs.into_iter().for_each(|job| job())
            })
            .ok()
            .map(|_| Mutex::new(send))
    });
    match thread {
        Some(send) => {
            if let Err(job) = send.lock().unwrap_or_else(|e| e.into_inner()).send(job) {
                (job.0)();
            }
        }
        None => job(),
    }
    coming
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_found_is_waited_for_and_a_panic_lets_the_list_go_on() {
        let (go, wait) = std::sync::mpsc::channel::<()>();
        let coming = begin(move || {
            let _ = wait.recv();
            Vec::new()
        });
        assert!(coming.0.lock().unwrap().is_none());
        go.send(()).unwrap();
        assert!(coming.wait().is_empty());
        assert!(begin(|| panic!("a panic of the work")).wait().is_empty());
        assert!(begin(Vec::new).wait().is_empty());
    }

    /// A job's time and its wait to begin are summed, and taking them
    /// leaves 0.
    #[cfg(feature = "diagnostics")]
    #[test]
    fn the_jobs_time_and_wait_are_summed_and_taken() {
        let busy = [const { std::sync::atomic::AtomicU64::new(0) }; 3];
        ran(&busy, 100, 400, 1_400);
        ran(&busy, 2_000, 2_000, 2_500);
        assert_eq!(busy.each_ref().map(|b| b.load(Ordering::Relaxed)), [2, 1_500, 300]);
        // A clock read out of order counts nothing, not a wrap.
        ran(&busy, 10, 5, 1);
        assert_eq!(busy.each_ref().map(|b| b.load(Ordering::Relaxed)), [3, 1_500, 300]);
        ran(&busy, 0, 3_000, 6_000);
        assert_eq!(taken(&busy, 2.0), [2.0, 2.25, 1.65], "per frame, ms");
        assert_eq!(taken(&busy, 2.0), [0.0; 3], "taken");
    }
}
