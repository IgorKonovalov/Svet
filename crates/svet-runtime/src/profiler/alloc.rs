//! Process-wide and per-thread allocation counting (ADR-0077): [`Allocs`] carries one frame's
//! allocation totals in every build, while [`Counting`] wraps `std::alloc::System` under
//! `feature = "profiler"` with two relaxed atomics plus a const-initialized thread-local `Cell`.

use std::fmt;

/// One frame's or interval's allocations: count and bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Allocs {
    /// Number of allocations (a `realloc` counts as one allocation of its new size).
    pub count: u64,
    /// Sum of requested allocation sizes, in bytes.
    pub bytes: u64,
}

impl Allocs {
    /// Delta from `before` to `self`, two readings of total allocations.
    pub fn since(self, before: Self) -> Self {
        Self {
            count: self.count.wrapping_sub(before.count),
            bytes: self.bytes.wrapping_sub(before.bytes),
        }
    }
}

/// The HUD row: `allocs/frame <n> (<bytes> B)`.
impl fmt::Display for Allocs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "allocs/frame {} ({} B)", self.count, self.bytes)
    }
}

#[cfg(feature = "profiler")]
mod live {
    use super::Allocs;
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNT: AtomicU64 = AtomicU64::new(0);
    static BYTES: AtomicU64 = AtomicU64::new(0);
    static MARK_COUNT: AtomicU64 = AtomicU64::new(0);
    static MARK_BYTES: AtomicU64 = AtomicU64::new(0);
    static LAST_COUNT: AtomicU64 = AtomicU64::new(0);
    static LAST_BYTES: AtomicU64 = AtomicU64::new(0);

    const ZERO: Allocs = Allocs { count: 0, bytes: 0 };

    thread_local! {
        static THREAD: Cell<Allocs> = const { Cell::new(ZERO) };
        static THREAD_MARK: Cell<Allocs> = const { Cell::new(ZERO) };
        static THREAD_LAST: Cell<Allocs> = const { Cell::new(ZERO) };
    }

    /// System allocator wrapper that counts each allocation and its requested bytes.
    ///
    /// Install with `#[global_allocator] static ALLOC: Counting = Counting;`.
    pub struct Counting;

    fn count(bytes: usize) {
        COUNT.fetch_add(1, Ordering::Relaxed);
        BYTES.fetch_add(bytes as u64, Ordering::Relaxed);
        let _ = THREAD.try_with(|t| {
            let a = t.get();
            t.set(Allocs {
                count: a.count.wrapping_add(1),
                bytes: a.bytes.wrapping_add(bytes as u64),
            });
        });
    }

    // SAFETY: every call forwards to `System` unchanged; the count is two relaxed atomic adds
    // and a const-initialised thread-local `Cell`, none of which allocates.
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            count(layout.size());
            // SAFETY: the caller upholds `alloc`'s contract, which `System` shares.
            unsafe { System.alloc(layout) }
        }

        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            count(layout.size());
            // SAFETY: as `alloc`.
            unsafe { System.alloc_zeroed(layout) }
        }

        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            // SAFETY: `ptr` came from `System` through this allocator with `layout`.
            unsafe { System.dealloc(ptr, layout) }
        }

        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
            count(new_size);
            // SAFETY: as `dealloc`, and the caller upholds `realloc`'s size contract.
            unsafe { System.realloc(ptr, layout, new_size) }
        }
    }

    /// Process-wide allocations counted since start.
    pub fn totals() -> Allocs {
        Allocs {
            count: COUNT.load(Ordering::Relaxed),
            bytes: BYTES.load(Ordering::Relaxed),
        }
    }

    /// Calling thread's allocations counted since start.
    pub fn thread_totals() -> Allocs {
        THREAD.try_with(Cell::get).unwrap_or(ZERO)
    }

    /// Closes one frame's allocation count, recording the delta since the previous call in
    /// [`last`] and [`thread_last`]. Allocates nothing.
    pub fn frame() {
        let mine = thread_totals();
        let _ = THREAD_MARK.try_with(|m| {
            let _ = THREAD_LAST.try_with(|l| l.set(mine.since(m.replace(mine))));
        });
        let now = totals();
        let before = Allocs {
            count: MARK_COUNT.swap(now.count, Ordering::Relaxed),
            bytes: MARK_BYTES.swap(now.bytes, Ordering::Relaxed),
        };
        let d = now.since(before);
        LAST_COUNT.store(d.count, Ordering::Relaxed);
        LAST_BYTES.store(d.bytes, Ordering::Relaxed);
    }

    /// Process-wide allocations recorded by the last [`frame`] call.
    pub fn last() -> Option<Allocs> {
        Some(Allocs {
            count: LAST_COUNT.load(Ordering::Relaxed),
            bytes: LAST_BYTES.load(Ordering::Relaxed),
        })
    }

    /// Calling thread's allocations recorded by its last [`frame`] call.
    pub fn thread_last() -> Option<Allocs> {
        Some(THREAD_LAST.try_with(Cell::get).unwrap_or(ZERO))
    }
}

#[cfg(feature = "profiler")]
pub use live::{Counting, frame, last, thread_last, thread_totals, totals};
