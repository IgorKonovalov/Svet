//! The engine's testbed (milestone 1 in `docs/roadmap.md`): a window showing the ray-marched
//! cave lit by a headlamp. Fly, dig, and read the per-material counts each edit returns.
//!
//! The flags and keys are documented on `flythrough::cli`; the run lives in the library.

/// Under the frame profiler's feature, every allocation is counted for `allocs/frame`
/// (`flythrough::profiler::alloc`); the tester's build, without it, keeps `System`.
#[cfg(feature = "profiler")]
#[global_allocator]
static ALLOC: flythrough::profiler::alloc::Counting = flythrough::profiler::alloc::Counting;

fn main() {
    flythrough::app::main_as("flythrough", flythrough::app::run);
}
