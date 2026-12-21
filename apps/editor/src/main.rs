//! `svet-editor [FLYTHROUGH FLAGS]`: the fly-through's run in one window with the editor's
//! panels around it (ADR-0115). It takes the fly-through's flags and adds none; supports both
//! `--features profiler` (puffin + in-editor scope tree) and `--features profiler-tracy`
//! (external Tracy streaming, ADR-0126).

#[cfg(all(feature = "profiler", feature = "profiler-tracy"))]
compile_error!("the features `profiler` and `profiler-tracy` exclude each other");

/// Under the frame profiler's feature, every allocation is counted for `allocs/frame`, as in
/// the fly-through's binary.
#[cfg(feature = "profiler")]
#[global_allocator]
static ALLOC: svet_runtime::profiler::Counting = svet_runtime::profiler::Counting;

fn main() {
    flythrough::app::main_as("svet-editor", |mut fly| {
        fly.set_default_pace(svet_app::Pacing::Compositor);
        flythrough::app::run_as(fly, "svet-editor", |fly| {
            #[cfg(feature = "profiler")]
            {
                let mut editor = svet_editor::app::Editor::new(fly);
                if std::env::var_os("SVET_EDITOR_PROFILER").is_some() {
                    editor.set_profiler_active(true);
                    editor.set_profiler_recording(true);
                }
                editor
            }
            #[cfg(not(feature = "profiler"))]
            {
                svet_editor::app::Editor::new(fly)
            }
        })
    });
}
