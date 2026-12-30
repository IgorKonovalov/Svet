//! Consolidated CPU integration tests for `svet-world`.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct AllocTotals {
    pub(crate) alloc_count: u64,
    pub(crate) alloc_bytes: u64,
}

impl AllocTotals {
    pub(crate) fn since(self, before: Self) -> Self {
        Self {
            alloc_count: self.alloc_count.wrapping_sub(before.alloc_count),
            alloc_bytes: self.alloc_bytes.wrapping_sub(before.alloc_bytes),
        }
    }
}

thread_local! {
    static THREAD_ALLOCS: Cell<AllocTotals> = const {
        Cell::new(AllocTotals {
            alloc_count: 0,
            alloc_bytes: 0,
        })
    };
}

struct CountingAlloc;

#[inline]
fn record_thread_alloc(bytes: usize) {
    let _ = THREAD_ALLOCS.try_with(|cell| {
        let cur = cell.get();
        cell.set(AllocTotals {
            alloc_count: cur.alloc_count.wrapping_add(1),
            alloc_bytes: cur.alloc_bytes.wrapping_add(bytes as u64),
        });
    });
}

// SAFETY: every operation delegates directly to `std::alloc::System`; per-thread counters live
// in a const-initialized TLS `Cell` accessed via `try_with`, avoiding recursion or teardown panics.
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record_thread_alloc(layout.size());
        // SAFETY: caller upholds `GlobalAlloc::alloc` contract, forwarded to `System`.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record_thread_alloc(layout.size());
        // SAFETY: caller upholds `GlobalAlloc::alloc_zeroed` contract, forwarded to `System`.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: `ptr` and `layout` came from `System` via `CountingAlloc`.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record_thread_alloc(new_size);
        // SAFETY: `ptr`/`layout` came from `System` and caller upholds `realloc` preconditions.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

pub(crate) fn thread_allocs() -> AllocTotals {
    THREAD_ALLOCS.try_with(Cell::get).unwrap_or_default()
}

mod support;

#[path = "cpu/bricks.rs"]
mod bricks;
#[path = "cpu/census.rs"]
mod census;
#[path = "cpu/clip.rs"]
mod clip;
#[path = "cpu/clip_edits.rs"]
mod clip_edits;
#[path = "cpu/clip_stream.rs"]
mod clip_stream;
#[path = "cpu/coarse.rs"]
mod coarse;
#[path = "cpu/collapse.rs"]
mod collapse;
#[path = "cpu/decorate.rs"]
mod decorate;
#[path = "cpu/decorate_vectors.rs"]
mod decorate_vectors;
#[path = "cpu/edits.rs"]
mod edits;
#[path = "cpu/errors.rs"]
mod errors;
#[path = "cpu/feed.rs"]
mod feed;
#[path = "cpu/grow.rs"]
mod grow;
#[path = "cpu/load_graph.rs"]
mod load_graph;
#[path = "cpu/log.rs"]
mod log;
#[path = "cpu/mip_vectors.rs"]
mod mip_vectors;
#[path = "cpu/mips.rs"]
mod mips;
#[path = "cpu/persist.rs"]
mod persist;
#[path = "cpu/prefab_build.rs"]
mod prefab_build;
#[path = "cpu/queries.rs"]
mod queries;
#[path = "cpu/shapes.rs"]
mod shapes;
#[path = "cpu/stamp.rs"]
mod stamp;
#[path = "cpu/stream.rs"]
mod stream;
#[path = "cpu/stress.rs"]
mod stress;
#[path = "cpu/walkable.rs"]
mod walkable;
