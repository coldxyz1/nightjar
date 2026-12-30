//! A few worker threads for everything that waits: disk, network, decoding.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex};

type Job = Box<dyn FnOnce() + Send>;

#[derive(Clone)]
pub struct Jobs {
    shared: Arc<(Mutex<VecDeque<Job>>, Condvar)>,
    newest_first: bool,
}

impl Jobs {
    /// `newest_first` suits covers: the ones just scrolled into view matter most.
    pub fn new(name: &str, threads: usize, newest_first: bool) -> Self {
        let shared: Arc<(Mutex<VecDeque<Job>>, Condvar)> = Arc::default();
        for i in 0..threads {
            let s = shared.clone();
            std::thread::Builder::new()
                .name(format!("{name} {i}"))
                .stack_size(1 << 20)
                .spawn(move || {
                    loop {
                        let mut q = s.0.lock().unwrap();
                        let job = loop {
                            match q.pop_front() {
                                Some(j) => break j,
                                None => q = s.1.wait(q).unwrap(),
                            }
                        };
                        drop(q);
                        job();
                    }
                })
                .expect("a thread");
        }
        Self { shared, newest_first }
    }

    pub fn run(&self, job: impl FnOnce() + Send + 'static) {
        let mut q = self.shared.0.lock().unwrap();
        if self.newest_first { q.push_front(Box::new(job)) } else { q.push_back(Box::new(job)) }
        self.shared.1.notify_one();
    }
}
