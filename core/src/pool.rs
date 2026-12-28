//! Threads for long work, such as sorting a million files or reading something of each.

use rayon::{ThreadPool, ThreadPoolBuilder};
use std::sync::LazyLock;

/// Runs this apart from everything short, with all that is parallel in it. Otherwise, what a key press needs would have
/// to wait for it, because the usual threads finish one thing before they begin with another.
pub fn apart<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    static THREADS: LazyLock<ThreadPool> =
        LazyLock::new(|| ThreadPoolBuilder::new().thread_name(|n| format!("long-{n}")).build().expect("threads for long work"));
    THREADS.install(work)
}
