//! Silent: a scoped spawn carrying the marker, whose test exists.

pub fn generate(n: usize) -> usize {
    // Each thread fills its own chunks.
    // determinism: results independent of thread order, asserted by
    // tests/gen.rs::thread_count_does_not_change_the_hash
    std::thread::scope(|s| {
        s.spawn(|| n);
    });
    n
}
