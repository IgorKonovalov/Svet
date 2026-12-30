//! Standing reusable worker pool for the bake queue's synchronous multi-chunk batch steps
//! (`list.rs`, `open.rs`, `digs.rs`; Plan 0168 Phase 3).
//!
//! Spawns its worker threads once at queue init (`bake list <k>`) and parks them on a condvar
//! between batches so every opening, dig, and census reuses the same OS threads instead of
//! spawning and joining `std::thread::scope` threads per batch.

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::JoinHandle;

type Task = Box<dyn FnOnce() + Send + 'static>;

struct PoolInner {
    queue: VecDeque<Task>,
    remaining: usize,
    panic: Option<Box<dyn std::any::Any + Send>>,
    shutdown: bool,
}

struct PoolState {
    inner: Mutex<PoolInner>,
    work_cv: Condvar,
    done_cv: Condvar,
}

/// Drops only after every worker dispatched for the current batch has finished, ensuring no
/// worker can outlive the borrowed stack slice or closure of [`BatchPool::par_map`].
struct WaitGuard<'a> {
    state: &'a PoolState,
    disarmed: bool,
}

impl WaitGuard<'_> {
    fn wait(&mut self) -> Option<Box<dyn std::any::Any + Send>> {
        let mut guard = self
            .state
            .inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        while guard.remaining > 0 {
            guard = self
                .state
                .done_cv
                .wait(guard)
                .unwrap_or_else(PoisonError::into_inner);
        }
        self.disarmed = true;
        guard.panic.take()
    }
}

impl Drop for WaitGuard<'_> {
    fn drop(&mut self) {
        if !self.disarmed {
            let _ = self.wait();
        }
    }
}

/// Standing worker pool owned by [`super::BakeQueue`].
///
/// The caller thread executes the first chunk of each batch while up to `workers` standing
/// threads run the rest in parallel, preserving the input slice's exact output order.
pub(in crate::bake) struct BatchPool {
    state: Arc<PoolState>,
    run_lock: Mutex<()>,
    workers: Vec<JoinHandle<()>>,
    batches: AtomicU64,
}

impl BatchPool {
    /// Default background worker count for this machine: up to 7 standing threads (8 parallel
    /// lanes including the caller thread), capped by `logical_cpus() - 1`.
    pub(in crate::bake) fn default_workers() -> usize {
        crate::threads::logical_cpus().clamp(1, 8).saturating_sub(1)
    }

    /// Starts `workers` standing `bake list <k>` threads once.
    pub(in crate::bake) fn new(workers: usize) -> Self {
        let state = Arc::new(PoolState {
            inner: Mutex::new(PoolInner {
                queue: VecDeque::new(),
                remaining: 0,
                panic: None,
                shutdown: false,
            }),
            work_cv: Condvar::new(),
            done_cv: Condvar::new(),
        });
        let mut handles = Vec::with_capacity(workers);
        for k in 0..workers {
            let shared = Arc::clone(&state);
            if let Ok(handle) = crate::threads::spawn_named(format!("bake list {k}"), move || {
                worker_loop(&shared);
            }) {
                handles.push(handle);
            }
        }
        Self {
            state,
            run_lock: Mutex::new(()),
            workers: handles,
            batches: AtomicU64::new(0),
        }
    }

    /// Number of standing OS worker threads spawned by this pool at init.
    #[cfg(any(test, feature = "test-support"))]
    pub(in crate::bake) fn threads_spawned(&self) -> usize {
        self.workers.len()
    }

    /// Number of multi-item batches dispatched onto this pool since init.
    #[cfg(any(test, feature = "test-support"))]
    pub(in crate::bake) fn batches_run(&self) -> u64 {
        self.batches.load(Ordering::Relaxed)
    }

    /// Maps `items` with `f` in parallel across the caller thread and standing workers, returning
    /// outputs in `items`'s exact order. Runs inline with zero locking when `items.len() <= 1` or
    /// the pool holds no background workers.
    pub(in crate::bake) fn par_map<I, O, F>(&self, items: &[I], f: F) -> Vec<O>
    where
        I: Sync,
        O: Send,
        F: Fn(&I) -> O + Sync,
    {
        if items.len() <= 1 || self.workers.is_empty() {
            return items.iter().map(f).collect();
        }
        self.batches.fetch_add(1, Ordering::Relaxed);
        let _serial = self.run_lock.lock().unwrap_or_else(PoisonError::into_inner);
        let lanes = items.len().min(self.workers.len() + 1);
        let per = items.len().div_ceil(lanes);
        let chunks: Vec<&[I]> = items.chunks(per).collect();
        let slots: Vec<Mutex<Vec<O>>> = (0..chunks.len()).map(|_| Mutex::new(Vec::new())).collect();
        let dispatched = chunks.len() - 1;
        let mut guard = WaitGuard {
            state: &self.state,
            disarmed: false,
        };
        if dispatched > 0 {
            let mut inner = self
                .state
                .inner
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            inner.remaining = 0;
            inner.panic = None;
            let f_ref = &f;
            for (part, slot) in chunks[1..].iter().copied().zip(&slots[1..]) {
                let job: Box<dyn FnOnce() + Send + '_> = Box::new(move || {
                    let out: Vec<O> = part.iter().map(f_ref).collect();
                    *slot.lock().unwrap_or_else(PoisonError::into_inner) = out;
                });
                // SAFETY: `guard` blocks in `wait()` (and in `Drop` on unwind) until every
                // pushed job completes (`inner.remaining == 0`), so no worker can access
                // `part`, `f_ref`, or `slot` after this stack frame ends.
                let erased: Task =
                    unsafe { std::mem::transmute::<Box<dyn FnOnce() + Send + '_>, Task>(job) };
                inner.queue.push_back(erased);
                inner.remaining += 1;
            }
            drop(inner);
            if dispatched >= self.workers.len() {
                self.state.work_cv.notify_all();
            } else {
                for _ in 0..dispatched {
                    self.state.work_cv.notify_one();
                }
            }
        }
        let first: Vec<O> = chunks[0].iter().map(&f).collect();
        *slots[0].lock().unwrap_or_else(PoisonError::into_inner) = first;
        if let Some(payload) = guard.wait() {
            resume_unwind(payload);
        }
        let mut out = Vec::with_capacity(items.len());
        for slot in slots {
            out.extend(slot.into_inner().unwrap_or_else(PoisonError::into_inner));
        }
        out
    }
}

fn worker_loop(state: &PoolState) {
    loop {
        let task = {
            let mut inner = state.inner.lock().unwrap_or_else(PoisonError::into_inner);
            loop {
                if let Some(task) = inner.queue.pop_front() {
                    break task;
                }
                if inner.shutdown {
                    return;
                }
                inner = state
                    .work_cv
                    .wait(inner)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        };
        let result = catch_unwind(AssertUnwindSafe(task));
        let mut inner = state.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if let Err(payload) = result
            && inner.panic.is_none()
        {
            inner.panic = Some(payload);
        }
        inner.remaining -= 1;
        if inner.remaining == 0 {
            state.done_cv.notify_one();
        }
    }
}

impl Drop for BatchPool {
    fn drop(&mut self) {
        {
            let mut inner = self
                .state
                .inner
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            inner.shutdown = true;
        }
        self.state.work_cv.notify_all();
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::BatchPool;

    #[test]
    fn par_map_preserves_order_and_reuses_threads() {
        let pool = BatchPool::new(4);
        assert_eq!(pool.threads_spawned(), 4);
        assert_eq!(pool.batches_run(), 0);
        for round in 0..32usize {
            let input: Vec<usize> = (0..100).map(|i| round * 100 + i).collect();
            let got = pool.par_map(&input, |&x| x * 3 + 1);
            let want: Vec<usize> = input.iter().map(|&x| x * 3 + 1).collect();
            assert_eq!(got, want);
        }
        assert_eq!(pool.threads_spawned(), 4);
        assert_eq!(pool.batches_run(), 32);
    }

    #[test]
    fn par_map_propagates_worker_panic_cleanly() {
        let pool = BatchPool::new(2);
        let input = [1, 2, 3, 4];
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            pool.par_map(&input, |&x| {
                assert_ne!(x, 3, "boom");
                x
            })
        }));
        assert!(res.is_err());
        // Pool remains usable after a caught worker panic.
        assert_eq!(pool.par_map(&[10, 20, 30], |&x| x + 1), vec![11, 21, 31]);
    }
}
