//! Allocation counting per frame (feature `profiler`): delegates to
//! `svet_runtime::profiler::alloc` under the feature so every binary (`flythrough`,
//! `svet-editor`) shares one global [`Counting`] allocator and atomic counters; no-op stubs
//! without the feature.

#[cfg(feature = "profiler")]
pub use svet_runtime::profiler::alloc::{
    Allocs, Counting, frame, last, thread_last, thread_totals, totals,
};

#[cfg(not(feature = "profiler"))]
mod disabled {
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
pub use disabled::{Allocs, frame, last, thread_last, thread_totals, totals};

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
