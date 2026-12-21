//! Allocation counting per frame (feature `profiler`): delegates to
//! `svet_runtime::profiler::alloc` under the feature so every binary (`flythrough`,
//! `svet-editor`) shares one global [`Counting`] allocator and atomic counters; no-op stubs
//! without the feature.

pub use svet_runtime::profiler::alloc::Allocs;

#[cfg(feature = "profiler")]
pub use svet_runtime::profiler::alloc::{
    Counting, frame, last, thread_last, thread_totals, totals,
};

#[cfg(not(feature = "profiler"))]
mod disabled {
    use super::Allocs;

    /// Every allocation counted since the process started; zeros without the feature.
    pub fn totals() -> Allocs {
        Allocs::default()
    }

    /// Every allocation the calling thread has made since it started; zeros without the feature.
    pub fn thread_totals() -> Allocs {
        Allocs::default()
    }

    /// Closes the frame's count; no-op without the feature.
    pub fn frame() {}

    /// The last frame's allocations; `None` without the feature.
    pub fn last() -> Option<Allocs> {
        None
    }

    /// The calling thread's own allocations; `None` without the feature.
    pub fn thread_last() -> Option<Allocs> {
        None
    }
}

#[cfg(not(feature = "profiler"))]
pub use disabled::{frame, last, thread_last, thread_totals, totals};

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
