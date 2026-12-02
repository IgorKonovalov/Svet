//! The process's threads in one place: the stream workers, the bake's listing pool, the
//! render thread and the bake thread, and the start-up's pipeline builders. One function hands
//! out the workers' default and the listers' count for the workers chosen, so the two fill the
//! logical CPUs exactly at the default and the sum says by how much a chosen count runs over.
//! A consumer builds its thread plan once from its worker count and hands it to the frame
//! ([`crate::Frame::with_threads`]), which lists on its listers.

use std::fmt;

/// The busy threads a run starts on a machine of `logical` CPUs ([`ThreadPlan::for_logical`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThreadPlan {
    /// The logical CPUs the threads fill.
    pub logical: usize,
    /// The stream workers: the chosen count, or half the logical CPUs and at least 1. Half is a
    /// proxy for the physical cores on an SMT machine: workers on both siblings of a core
    /// starve the render thread and the light bake that share them, and the frame tail grows.
    pub workers: usize,
    /// The bake's listing threads: what the workers and the render and bake threads leave, at
    /// least 1.
    pub listers: usize,
    /// The threads the start-up pipelines are created on ([`crate::Frame::with_threads`]): 2,
    /// the listing pool's on eight logical CPUs (the listers are idle while the start-up
    /// builds, so the sum holds), or 4 on 16 and more. The drivers compile in parallel: on the
    /// RTX 3080 Laptop and the RENOIR (16 logical CPUs) 4 threads cut the cold pipeline span by
    /// 43 % and 38 % against 1, and read faster than 2 on both. Not counted in
    /// [`ThreadPlan::total`]: they end before the pools start work.
    pub pipelines: usize,
}

/// The render thread and the bake thread, counted beside the pools.
const FIXED: usize = 2;

impl ThreadPlan {
    /// The threads on `logical` CPUs with `workers` stream workers chosen (`None`: the default).
    pub fn for_logical(logical: usize, workers: Option<usize>) -> Self {
        let workers = workers.unwrap_or((logical / 2).max(1));
        let listers = logical.saturating_sub(workers).saturating_sub(FIXED).max(1);
        let pipelines = if logical >= 16 { 4 } else { 2 };
        Self {
            logical,
            workers,
            listers,
            pipelines,
        }
    }

    /// The threads on this machine's logical CPUs ([`logical_cpus`]).
    pub fn here(workers: Option<usize>) -> Self {
        Self::for_logical(logical_cpus(), workers)
    }

    /// The busy threads: the workers, the listers, the render and the bake threads.
    pub fn total(&self) -> usize {
        self.workers + self.listers + FIXED
    }

    /// By how many busy threads the sum runs over the logical CPUs (0: it fits).
    pub fn over(&self) -> usize {
        self.total().saturating_sub(self.logical)
    }
}

/// `threads: 8 workers + 6 listers + render + bake = 16 of 16 logical CPUs`, with
/// ` (over by N)` when the sum runs over.
impl fmt::Display for ThreadPlan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "threads: {} workers + {} listers + render + bake = {} of {} logical CPUs",
            self.workers,
            self.listers,
            self.total(),
            self.logical
        )?;
        match self.over() {
            0 => Ok(()),
            n => write!(f, " (over by {n})"),
        }
    }
}

/// This machine's logical CPUs, 1 when the count cannot be read.
pub fn logical_cpus() -> usize {
    std::thread::available_parallelism().map_or(1, std::num::NonZero::get)
}

/// Spawns a thread named `name` that registers the name with the frame profiler's collector
/// before it runs `f`: the OS's name (what a debugger, `top` and Tracy's fallback read; Linux
/// keeps its first 15 bytes) and, under the fly-through's `profiler-tracy` build, Tracy's own
/// list through `profiling::register_thread!`, so a thread that has ended still reads by its
/// name. An unnamed thread would show the name of the thread that spawned it (Linux copies it),
/// which is how a capture came to list eight threads named `main`. Under `profiler-tracy` the
/// client must be running before the first call (the fly-through starts it first).
pub fn spawn_named<F, T>(
    name: impl Into<String>,
    f: F,
) -> std::io::Result<std::thread::JoinHandle<T>>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            profiling::register_thread!();
            f()
        })
}

/// [`spawn_named`] inside `scope`; panics where [`std::thread::Scope::spawn`] would, when the
/// OS refuses a thread.
pub fn spawn_scoped_named<'scope, 'env, F, T>(
    scope: &'scope std::thread::Scope<'scope, 'env>,
    name: impl Into<String>,
    f: F,
) -> std::thread::ScopedJoinHandle<'scope, T>
where
    F: FnOnce() -> T + Send + 'scope,
    T: Send + 'scope,
{
    std::thread::Builder::new()
        .name(name.into())
        .spawn_scoped(scope, move || {
            profiling::register_thread!();
            f()
        })
        .expect("the OS starts a thread")
}

#[cfg(test)]
mod tests {
    use super::{ThreadPlan, spawn_named, spawn_scoped_named};

    /// The defaults fill the logical CPUs exactly where the floors allow, a chosen count runs
    /// over by what it takes past them, and the defaults are the two formulas the fly-through
    /// and the listing pool held before (half the CPUs, at least 1; the CPUs less that half and
    /// the render and bake threads, at least 1) on every count from 1 to 64.
    #[test]
    fn the_thread_plan_fills_the_floor_exactly() {
        let p = ThreadPlan::for_logical(8, None);
        assert_eq!((p.workers, p.listers, p.total(), p.over()), (4, 2, 8, 0));
        let p = ThreadPlan::for_logical(16, None);
        assert_eq!((p.workers, p.listers, p.total(), p.over()), (8, 6, 16, 0));
        let p = ThreadPlan::for_logical(4, None);
        assert_eq!((p.workers, p.listers, p.total(), p.over()), (2, 1, 5, 1));
        let p = ThreadPlan::for_logical(8, Some(6));
        assert_eq!((p.workers, p.listers, p.total(), p.over()), (6, 1, 9, 1));
        for logical in 1..=64usize {
            let p = ThreadPlan::for_logical(logical, None);
            assert_eq!(p.workers, (logical / 2).max(1), "workers on {logical}");
            let old_listers = logical.saturating_sub(logical / 2).saturating_sub(2).max(1);
            assert_eq!(p.listers, old_listers, "listers on {logical}");
        }
    }

    /// The start-up's pipeline threads are 2 below 16 logical CPUs and 4 from 16 on, whatever
    /// the workers chosen, and stay out of the busy threads' sum.
    #[test]
    fn the_pipeline_threads_follow_the_logical_cpus_alone() {
        for (logical, pipelines) in [(1, 2), (4, 2), (8, 2), (15, 2), (16, 4), (32, 4)] {
            for workers in [None, Some(1), Some(12)] {
                let p = ThreadPlan::for_logical(logical, workers);
                assert_eq!(
                    p.pipelines, pipelines,
                    "{logical} CPUs, {workers:?} workers"
                );
                assert_eq!(p.total(), p.workers + p.listers + 2);
            }
        }
    }

    /// A named thread, scoped or not, runs under its name.
    #[test]
    fn a_named_thread_reads_its_name() {
        let h = spawn_named("svet test", || {
            std::thread::current().name().map(str::to_owned)
        });
        assert_eq!(
            h.expect("spawns").join().unwrap().as_deref(),
            Some("svet test")
        );
        let got = std::thread::scope(|s| {
            spawn_scoped_named(s, "svet scoped", || {
                std::thread::current().name().map(str::to_owned)
            })
            .join()
            .unwrap()
        });
        assert_eq!(got.as_deref(), Some("svet scoped"));
    }
}
