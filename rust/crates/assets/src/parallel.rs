//! Cooperative thread budget and deterministic ordered parallel map helpers
//! for multi-threaded 104319 runtime derivation (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]

use std::{
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    thread,
};

/// Explicit thread override set by CLI (`--threads <N>`), `0` = auto/env.
static EXPLICIT_THREADS: AtomicUsize = AtomicUsize::new(0);
/// Number of currently borrowed extra worker threads across the whole process.
static ACTIVE_WORKERS: AtomicUsize = AtomicUsize::new(0);

/// Override the derivation thread count (clamped to `>= 1`).
pub fn set_threads(count: usize) {
    EXPLICIT_THREADS.store(count.max(1), Ordering::Relaxed);
}

/// Configured total thread budget for runtime derivation:
/// `--threads` override -> `ORPHEUS_DERIVE_THREADS` env -> `available_parallelism()` -> `4`.
pub fn configured_threads() -> usize {
    let explicit = EXPLICIT_THREADS.load(Ordering::Relaxed);
    if explicit > 0 {
        return explicit;
    }
    std::env::var("ORPHEUS_DERIVE_THREADS")
        .ok()
        .and_then(|raw| raw.trim().parse::<usize>().ok())
        .filter(|&n| n > 0)
        .unwrap_or_else(|| {
            thread::available_parallelism()
                .map(usize::from)
                .unwrap_or(4)
        })
        .max(1)
}

/// RAII lease representing `extra` borrowed worker threads against the global budget.
pub struct WorkerLease {
    extra: usize,
}

impl WorkerLease {
    /// Number of extra spawned threads granted (excluding the calling thread).
    pub fn extra(&self) -> usize {
        self.extra
    }

    /// Total threads available to this parallel region (calling thread + `extra`).
    pub fn total(&self) -> usize {
        self.extra + 1
    }
}

impl Drop for WorkerLease {
    fn drop(&mut self) {
        if self.extra > 0 {
            ACTIVE_WORKERS.fetch_sub(self.extra, Ordering::Release);
        }
    }
}

/// Atomically borrow up to `desired` extra worker threads from the shared budget.
/// Always leaves the calling thread free to make forward progress (never deadlocks).
pub fn borrow_workers(desired: usize) -> WorkerLease {
    if desired == 0 {
        return WorkerLease { extra: 0 };
    }
    let max_extra = configured_threads().saturating_sub(1);
    if max_extra == 0 {
        return WorkerLease { extra: 0 };
    }
    let mut current = ACTIVE_WORKERS.load(Ordering::Acquire);
    loop {
        let free = max_extra.saturating_sub(current);
        let grant = desired.min(free);
        if grant == 0 {
            return WorkerLease { extra: 0 };
        }
        match ACTIVE_WORKERS.compare_exchange_weak(
            current,
            current + grant,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => return WorkerLease { extra: grant },
            Err(observed) => current = observed,
        }
    }
}

/// Map `f(index, item)` over `items` using the shared thread budget, returning
/// outputs in exact input index order.
pub fn parallel_map_ordered<T, R, F>(items: &[T], f: F) -> Vec<R>
where
    T: Sync,
    R: Send,
    F: Fn(usize, &T) -> R + Sync,
{
    if items.is_empty() {
        return Vec::new();
    }
    if items.len() == 1 {
        return vec![f(0, &items[0])];
    }
    let lease = borrow_workers(items.len() - 1);
    if lease.extra() == 0 {
        return items
            .iter()
            .enumerate()
            .map(|(idx, item)| f(idx, item))
            .collect();
    }

    let next = AtomicUsize::new(0);
    let extra = lease.extra();
    let buckets: Vec<Vec<(usize, R)>> = thread::scope(|scope| {
        let mut handles = Vec::with_capacity(extra);
        for _ in 0..extra {
            let next_ref = &next;
            let f_ref = &f;
            handles.push(scope.spawn(move || {
                let mut local = Vec::new();
                loop {
                    let idx = next_ref.fetch_add(1, Ordering::Relaxed);
                    let Some(item) = items.get(idx) else {
                        break;
                    };
                    local.push((idx, f_ref(idx, item)));
                }
                local
            }));
        }
        let mut main_local = Vec::new();
        loop {
            let idx = next.fetch_add(1, Ordering::Relaxed);
            let Some(item) = items.get(idx) else {
                break;
            };
            main_local.push((idx, f(idx, item)));
        }
        let mut all = Vec::with_capacity(extra + 1);
        all.push(main_local);
        for handle in handles {
            all.push(handle.join().expect("parallel_map_ordered worker panicked"));
        }
        all
    });

    let mut slots: Vec<Option<R>> = (0..items.len()).map(|_| None).collect();
    for bucket in buckets {
        for (idx, value) in bucket {
            slots[idx] = Some(value);
        }
    }
    slots
        .into_iter()
        .map(|slot| slot.expect("every parallel_map_ordered slot populated"))
        .collect()
}

/// Fallible version of [`parallel_map_ordered`]. Stops claiming new items once
/// an error occurs and returns the earliest-index error deterministically.
pub fn parallel_try_map_ordered<T, R, E, F>(items: &[T], f: F) -> std::result::Result<Vec<R>, E>
where
    T: Sync,
    R: Send,
    E: Send,
    F: Fn(usize, &T) -> std::result::Result<R, E> + Sync,
{
    if items.is_empty() {
        return Ok(Vec::new());
    }
    if items.len() == 1 {
        return Ok(vec![f(0, &items[0])?]);
    }
    let lease = borrow_workers(items.len() - 1);
    if lease.extra() == 0 {
        let mut out = Vec::with_capacity(items.len());
        for (idx, item) in items.iter().enumerate() {
            out.push(f(idx, item)?);
        }
        return Ok(out);
    }

    let next = AtomicUsize::new(0);
    let failed = AtomicBool::new(false);
    let extra = lease.extra();
    let buckets: Vec<Vec<(usize, std::result::Result<R, E>)>> = thread::scope(|scope| {
        let mut handles = Vec::with_capacity(extra);
        for _ in 0..extra {
            let next_ref = &next;
            let failed_ref = &failed;
            let f_ref = &f;
            handles.push(scope.spawn(move || {
                let mut local = Vec::new();
                while !failed_ref.load(Ordering::Relaxed) {
                    let idx = next_ref.fetch_add(1, Ordering::Relaxed);
                    let Some(item) = items.get(idx) else {
                        break;
                    };
                    let res = f_ref(idx, item);
                    if res.is_err() {
                        failed_ref.store(true, Ordering::Relaxed);
                    }
                    local.push((idx, res));
                }
                local
            }));
        }
        let mut main_local = Vec::new();
        while !failed.load(Ordering::Relaxed) {
            let idx = next.fetch_add(1, Ordering::Relaxed);
            let Some(item) = items.get(idx) else {
                break;
            };
            let res = f(idx, item);
            if res.is_err() {
                failed.store(true, Ordering::Relaxed);
            }
            main_local.push((idx, res));
        }
        let mut all = Vec::with_capacity(extra + 1);
        all.push(main_local);
        for handle in handles {
            all.push(
                handle
                    .join()
                    .expect("parallel_try_map_ordered worker panicked"),
            );
        }
        all
    });

    let mut slots: Vec<Option<std::result::Result<R, E>>> =
        (0..items.len()).map(|_| None).collect();
    for bucket in buckets {
        for (idx, res) in bucket {
            slots[idx] = Some(res);
        }
    }
    let mut first_err: Option<E> = None;
    let mut out = Vec::with_capacity(items.len());
    for slot in slots {
        match slot {
            Some(Ok(value)) => out.push(value),
            Some(Err(err)) if first_err.is_none() => {
                first_err = Some(err);
            }
            Some(Err(_)) | None => {}
        }
    }
    match first_err {
        Some(err) => Err(err),
        None => Ok(out),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parallel_map_preserves_exact_order() {
        let items: Vec<usize> = (0..64).collect();
        let out = parallel_map_ordered(&items, |idx, &value| {
            assert_eq!(idx, value);
            value * 3 + 1
        });
        let expected: Vec<usize> = items.iter().map(|&v| v * 3 + 1).collect();
        assert_eq!(out, expected);
    }

    #[test]
    fn parallel_try_map_returns_earliest_error() {
        let items: Vec<usize> = (0..32).collect();
        let err =
            parallel_try_map_ordered(
                &items,
                |idx, &v| {
                    if v == 7 || v == 12 { Err(idx) } else { Ok(v) }
                },
            )
            .unwrap_err();
        assert_eq!(err, 7);
    }
}
