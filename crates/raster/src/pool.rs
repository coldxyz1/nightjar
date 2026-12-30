//! A few threads that wait to help with drawing. They cost nothing while they wait.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;

/// Points to the work of the current `run`. It's only used while that call waits.
#[derive(Clone, Copy)]
struct Work(*const (dyn Fn() + Sync));
// SAFETY: what it points to is `Sync`, and `run` keeps it alive until every thread is done with it.
unsafe impl Send for Work {}

#[derive(Default)]
struct State {
    work: Option<Work>,
    /// Counts the calls of `run`, so that no thread takes the same work twice.
    round: u64,
    busy: usize,
    failed: bool,
    quit: bool,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    start: Condvar,
    done: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub struct Pool {
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
}

impl Pool {
    pub fn new(threads: usize) -> Self {
        let shared = Arc::new(Shared::default());
        let threads = (0..threads)
            .filter_map(|i| {
                let s = shared.clone();
                std::thread::Builder::new().name(format!("draw {i}")).stack_size(256 << 10).spawn(move || help(&s)).ok()
            })
            .collect();
        Self { shared, threads }
    }

    pub fn len(&self) -> usize {
        self.threads.len()
    }

    /// Runs `work` on every thread and on this one, and returns when all of them are done.
    pub fn run(&self, work: &(dyn Fn() + Sync)) {
        /// Waits for the others even if `work` panics here.
        struct Wait<'a>(&'a Shared);
        impl Drop for Wait<'_> {
            fn drop(&mut self) {
                let mut s = self.0.lock();
                while s.busy > 0 {
                    s = self.0.done.wait(s).unwrap_or_else(PoisonError::into_inner);
                }
                s.work = None;
            }
        }
        // SAFETY: this only forgets how long `work` lives. The threads use it between here and the
        // end of this function, and `Wait` doesn't let the function end before they're done.
        let forgotten = Work(unsafe { std::mem::transmute::<*const (dyn Fn() + Sync), *const (dyn Fn() + Sync + 'static)>(work) });
        {
            let mut s = self.shared.lock();
            s.work = Some(forgotten);
            s.round += 1;
            s.busy = self.threads.len();
            self.shared.start.notify_all();
        }
        let wait = Wait(&self.shared);
        work();
        drop(wait);
        if std::mem::take(&mut self.shared.lock().failed) {
            panic!("drawing failed on another thread");
        }
    }
}

fn help(shared: &Shared) {
    let mut seen = 0;
    loop {
        let work = {
            let mut s = shared.lock();
            loop {
                if s.quit {
                    return;
                }
                match s.work {
                    Some(w) if s.round != seen => {
                        seen = s.round;
                        break w;
                    }
                    _ => s = shared.start.wait(s).unwrap_or_else(PoisonError::into_inner),
                }
            }
        };
        // SAFETY: `run` waits until `busy` is 0, which is after this, so the work still exists.
        let result = catch_unwind(AssertUnwindSafe(|| unsafe { (*work.0)() }));
        let mut s = shared.lock();
        s.failed |= result.is_err();
        s.busy -= 1;
        if s.busy == 0 {
            shared.done.notify_all();
        }
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        self.shared.lock().quit = true;
        self.shared.start.notify_all();
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn everyone_works_every_time() {
        let pool = Pool::new(3);
        for _ in 0..2000 {
            let n = AtomicUsize::new(0);
            pool.run(&|| {
                n.fetch_add(1, Ordering::Relaxed);
            });
            assert_eq!(n.into_inner(), 4);
        }
    }

    #[test]
    fn a_panic_is_passed_on_and_the_pool_survives() {
        let pool = Pool::new(2);
        let me = std::thread::current().id();
        let r = catch_unwind(AssertUnwindSafe(|| pool.run(&|| assert_eq!(std::thread::current().id(), me))));
        assert!(r.is_err());
        pool.run(&|| ());
    }
}
