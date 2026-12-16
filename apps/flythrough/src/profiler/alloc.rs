//! Allocation counting per frame (feature `profiler`): [`Counting`] wraps `System` as the
//! fly-through binary's `#[global_allocator]` and adds every allocation, on any thread, to two
//! relaxed atomic totals (count and bytes; a `realloc` counts as one allocation of its new
//! size), and to the allocating thread's own pair. The frame loop calls [`frame`] once a
//! frame, which keeps the totals' change since the previous call as the last frame's
//! [`Allocs`]: the HUD's `allocs/frame` row reads it ([`last`]) and the collector files it on
//! the frame it closes. Without the feature there is no allocator, [`frame`] does nothing and
//! [`last`] reads `None`.
//!
//! The totals are the process's, so a reading between two [`totals`] calls holds every
//! thread's allocations in between, a test harness's own threads among them. An exact count
//! of one thread's work reads that thread's pair: [`thread_totals`], and [`thread_last`], the
//! calling thread's change between its last two [`frame`] calls.

use std::fmt;

/// One frame's allocations: how many, and their bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Allocs {
    pub count: u64,
    pub bytes: u64,
}

impl Allocs {
    /// The allocations from `before` to `self`, two readings of [`totals`].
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

/// Every allocation counted since the process started; zeros without the feature.
pub fn totals() -> Allocs {
    #[cfg(feature = "profiler")]
    {
        counting::totals()
    }
    #[cfg(not(feature = "profiler"))]
    {
        Allocs::default()
    }
}

/// Every allocation the calling thread has made since it started; zeros without the feature.
pub fn thread_totals() -> Allocs {
    #[cfg(feature = "profiler")]
    {
        counting::thread_totals()
    }
    #[cfg(not(feature = "profiler"))]
    {
        Allocs::default()
    }
}

/// Closes the frame's count: the totals' change since the previous call becomes [`last`].
/// The frame loop calls it once a frame, before the profiler's frame closes. It allocates
/// nothing.
pub fn frame() {
    #[cfg(feature = "profiler")]
    counting::frame();
}

/// The last frame's allocations ([`frame`]), every thread's; `None` without the feature.
pub fn last() -> Option<Allocs> {
    #[cfg(feature = "profiler")]
    {
        Some(counting::last())
    }
    #[cfg(not(feature = "profiler"))]
    {
        None
    }
}

/// The calling thread's own allocations between its last two [`frame`] calls; `None` without
/// the feature.
pub fn thread_last() -> Option<Allocs> {
    #[cfg(feature = "profiler")]
    {
        Some(counting::thread_last())
    }
    #[cfg(not(feature = "profiler"))]
    {
        None
    }
}

#[cfg(feature = "profiler")]
pub use counting::Counting;

#[cfg(feature = "profiler")]
mod counting {
    use super::Allocs;
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNT: AtomicU64 = AtomicU64::new(0);
    static BYTES: AtomicU64 = AtomicU64::new(0);
    /// The totals at the last [`frame`], and the frame they closed.
    static MARK_COUNT: AtomicU64 = AtomicU64::new(0);
    static MARK_BYTES: AtomicU64 = AtomicU64::new(0);
    static LAST_COUNT: AtomicU64 = AtomicU64::new(0);
    static LAST_BYTES: AtomicU64 = AtomicU64::new(0);

    const ZERO: Allocs = Allocs { count: 0, bytes: 0 };

    thread_local! {
        /// This thread's allocations, and its totals and change at its last [`frame`]. Const
        /// initialised and without a destructor, so reaching them never allocates.
        static THREAD: Cell<Allocs> = const { Cell::new(ZERO) };
        static THREAD_MARK: Cell<Allocs> = const { Cell::new(ZERO) };
        static THREAD_LAST: Cell<Allocs> = const { Cell::new(ZERO) };
    }

    /// The system allocator, counting each allocation and its bytes. Install it with
    /// `#[global_allocator] static A: Counting = Counting;` (the fly-through binary does, under
    /// the feature); a binary that does not reads zeros.
    pub struct Counting;

    fn count(bytes: usize) {
        COUNT.fetch_add(1, Ordering::Relaxed);
        BYTES.fetch_add(bytes as u64, Ordering::Relaxed);
        // `try_with` fails only while the thread's locals are torn down; that count is lost.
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

    pub(super) fn totals() -> Allocs {
        Allocs {
            count: COUNT.load(Ordering::Relaxed),
            bytes: BYTES.load(Ordering::Relaxed),
        }
    }

    pub(super) fn thread_totals() -> Allocs {
        THREAD.try_with(Cell::get).unwrap_or(ZERO)
    }

    pub(super) fn frame() {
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

    pub(super) fn thread_last() -> Allocs {
        THREAD_LAST.try_with(Cell::get).unwrap_or(ZERO)
    }

    pub(super) fn last() -> Allocs {
        Allocs {
            count: LAST_COUNT.load(Ordering::Relaxed),
            bytes: LAST_BYTES.load(Ordering::Relaxed),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Allocs;

    #[test]
    fn the_row_names_the_count_and_the_bytes() {
        let a = Allocs {
            count: 12,
            bytes: 3456,
        };
        assert_eq!(a.to_string(), "allocs/frame 12 (3456 B)");
        let b = Allocs {
            count: 15,
            bytes: 4000,
        };
        assert_eq!(
            b.since(a),
            Allocs {
                count: 3,
                bytes: 544
            }
        );
    }
}
