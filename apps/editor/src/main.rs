//! `svet-editor [FLYTHROUGH FLAGS]`: the fly-through's run in one window with the editor's
//! panels around it (ADR-0115). It takes the fly-through's flags and adds none.

/// Under the frame profiler's feature, every allocation is counted for `allocs/frame`, as in
/// the fly-through's binary.
#[cfg(feature = "profiler")]
#[global_allocator]
static ALLOC: svet_runtime::profiler::Counting = svet_runtime::profiler::Counting;

fn main() {
    flythrough::app::main_as("svet-editor", |mut fly| {
        fly.set_default_pace(svet_app::Pacing::Compositor);
        flythrough::app::run_as(fly, "svet-editor", svet_editor::app::Editor::new)
    });
}
