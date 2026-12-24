//! Shared by the labs.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

/// `f(0)`, `f(1)`, ... `f(n - 1)`, worked out on all cores and returned in that order. Games depend
/// only on their seed, so the results are the same however many cores there are.
/// `THREADS=1` runs them one by one.
pub fn on_all_cores<T: Send + Sync>(n: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let cores = std::env::var("THREADS").ok().and_then(|t| t.parse().ok());
    let cores = cores.unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |c| c.get()));
    let out: Vec<OnceLock<T>> = (0..n).map(|_| OnceLock::new()).collect();
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..cores.clamp(1, n.max(1)) {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(slot) = out.get(i) else { break };
                let _ = slot.set(f(i));
            });
        }
    });
    out.into_iter().map(|x| x.into_inner().expect("every slot was filled")).collect()
}
