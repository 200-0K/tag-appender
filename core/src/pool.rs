//! Threads for long work, such as sorting a million files or reading something of each.

use rayon::{ThreadPool, ThreadPoolBuilder};
use std::sync::Mutex;

/// Runs this with threads of its own, for all that is parallel in it. Threads that are shared finish one thing before
/// they begin with another, so what a key press needs would have to wait for it, and so would other long work.
pub fn apart<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    static IDLE: Mutex<Vec<ThreadPool>> = Mutex::new(vec![]);
    let idle = IDLE.lock().unwrap().pop();
    let threads = idle.unwrap_or_else(|| ThreadPoolBuilder::new().build().expect("threads for long work"));
    let result = threads.install(work);
    IDLE.lock().unwrap().push(threads);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use rayon::prelude::*;
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    #[test]
    fn long_work_does_not_wait_for_other_long_work() {
        let (end, ended) = mpsc::channel::<()>();
        let ended = Mutex::new(ended);
        let first = thread::spawn(move || {
            // Every thread is busy until the other work is done.
            let wait = |_| ended.lock().unwrap().recv_timeout(Duration::from_secs(20)).is_ok();
            apart(|| (0..rayon::current_num_threads()).into_par_iter().filter(|n| wait(*n)).count())
        });
        assert_eq!(apart(|| (0..1000).into_par_iter().sum::<usize>()), 499_500);
        for _ in 0..rayon::current_num_threads() {
            end.send(()).unwrap();
        }
        assert_eq!(first.join().unwrap(), rayon::current_num_threads());
    }
}
