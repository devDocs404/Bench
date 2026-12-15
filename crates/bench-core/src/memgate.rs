//! Caps how much file data heavy jobs hold in memory at once.
//!
//! Analysis, wall-thickness maps and slicer parsing all load a whole file and build
//! structures several times its size. Running them on every core at once with big
//! files could take gigabytes, so each job reserves its file size from a shared budget
//! first and waits while the budget is used up. A file larger than the whole budget
//! still runs, but only on its own, so nothing can wait forever.

use std::sync::{Condvar, Mutex};

/// Bytes of input file that may be in flight at once. Peak RAM is roughly 5× this.
pub const BUDGET: u64 = 160 * 1024 * 1024;

struct Gate {
    used: Mutex<u64>,
    freed: Condvar,
}

static GATE: Gate = Gate { used: Mutex::new(0), freed: Condvar::new() };

/// A reservation; gives its bytes back when dropped (also on panic or early return).
pub struct Permit(u64);

/// Waits until `bytes` fit in the budget, then reserves them.
pub fn acquire(bytes: u64) -> Permit {
    let want = bytes.clamp(1, BUDGET);
    let mut used = GATE.used.lock().unwrap_or_else(|e| e.into_inner());
    // Over-budget files (want == BUDGET) wait until nothing else runs.
    while *used + want > BUDGET {
        used = GATE.freed.wait(used).unwrap_or_else(|e| e.into_inner());
    }
    *used += want;
    Permit(want)
}

impl Drop for Permit {
    fn drop(&mut self) {
        let mut used = GATE.used.lock().unwrap_or_else(|e| e.into_inner());
        *used = used.saturating_sub(self.0);
        GATE.freed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Arc;

    #[test]
    fn never_exceeds_budget_and_huge_files_still_run() {
        let peak = Arc::new(AtomicU64::new(0));
        let live = Arc::new(AtomicU64::new(0));
        let sizes = [BUDGET / 3, BUDGET / 2, BUDGET * 4, 10, BUDGET / 3, BUDGET, 0];
        let handles: Vec<_> = sizes
            .iter()
            .map(|&s| {
                let (peak, live) = (peak.clone(), live.clone());
                std::thread::spawn(move || {
                    let p = acquire(s);
                    let now = live.fetch_add(p.0, Ordering::SeqCst) + p.0;
                    peak.fetch_max(now, Ordering::SeqCst);
                    std::thread::sleep(std::time::Duration::from_millis(5));
                    live.fetch_sub(p.0, Ordering::SeqCst);
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        assert!(peak.load(Ordering::SeqCst) <= BUDGET);
    }
}
