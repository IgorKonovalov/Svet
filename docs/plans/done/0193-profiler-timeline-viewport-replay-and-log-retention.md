# 0193: Profiler timeline viewport replay and log retention

> **Status:** done 2026-12-25 (2-tier 60 s 256x144 RGB8 timeline replay, Jump viewport to frame, atomic live/profiles/latest/ spike bundle, [Purge old] chip, entities sim clock and dropdown fix shipped; 0 B / +0.0 ms idle, 96.3 MiB <= 110 MiB, gpu:thumb 0.004-0.006 ms, +0 knobs)
> **Created:** 2026-12-25
> **Milestone:** M7 in `docs/roadmap.md`
> **Related ADRs:** ADR-0115, ADR-0124, ADR-0126
> **Runs:** after Plans 0189, 0190 and 0186 (touches `crates/svet-runtime/`, `crates/svet-render/`, `apps/flythrough/`, `apps/editor/`)

## TL;DR

Let `svet-editor`'s `Profiler` tab roll the 3D picture back in time as you scrub or step across a recorded session — pairing a non-blocking `320x180` GPU thumbnail ring (`480` frames in RAM, `0` disk IO while recording) with a `3,600`-frame `FramePose` ring and a **`Jump viewport to frame`** button that snaps the live 3D camera and time of day to any spike — while moving profiler dumps out of `.` into `live/profiles/`, auto-updating a single overwritten `live/profiles/latest/` spike bundle (`trace.json`, `tree.txt`, `frame.png`, `pose.json`) for zero-click agent inspection, and showing a non-intrusive `Profiles: X MB — [Purge old]` toolbar chip whenever exports exceed `500 MB` or `7` days.

## Context & decision

Scrubbing a frozen `Profiler` session ([ADR-0126](../../adrs/0126-svet-editor-hosts-an-in-process-frame-profiler-tab-beside-profiler-tracy.md), [Plan 0171](0171-in-editor-performance-profiler-tab-and-tracy-support.md)) currently shows CPU/GPU scopes without showing what was on screen during a spike, and `Export trace.json` (`apps/flythrough/src/profiler/freeze.rs:180`) writes `./profile-<secs>/` straight into the working directory with no retention cap.

We combine both halves of [`docs/backlog/tooling-and-process.md`](../../backlog/tooling-and-process.md)'s replay entry: (1) a triple-buffered `wgpu::Buffer::map_async` thumbnail tap captures `320x180` RGBA8 frames into a fixed `480`-slot RAM ring (`~108 MiB`, active only while `Record` or `Arm` is capturing) so transient streaming pops, exposure lag or dig debris appear pixel-for-pixel while scrubbing; and (2) a `3,600`-slot `FramePose` ring (`< 256 KiB`) backs **`Jump viewport to frame`**, moving the live full-resolution viewport to the spike's exact pose and time of day so you can orbit or toggle `F9` debug views live. To prevent disk clutter without modal popups, exports move under `live/profiles/`, armed spike freezes overwrite one fixed `live/profiles/latest/` bundle (`~10–20 MB` ceiling), and a toolbar chip offers 1-click purge (keeping `latest/` + newest 3 manual dumps) above `500 MB` or `7` days. Rejected: pose-only replay (misses transient streaming/exposure defects on settled worlds), blocking `read_rgba8` capture (stalls the frame loop), and silent deletion of manual exports without notice.

## Implementation phases

### Phase 1: `live/profiles/` layout, overwritten `latest/` spike bundle, `dump-profile` verb & toolbar purge chip
- **Owner skill:** dev
- **What:** Move default profiler exports from `./profile-<secs>` to `live/profiles/profile-<secs>/`; write a self-contained bundle (`trace.json`, `tree.txt`, `frame.png`, `pose.json` with exact CLI reproduction flags) to `live/profiles/latest/` atomically whenever `Arm` auto-freezes, `Export` runs or `svet-inspect` receives `dump-profile`; show a `Profiles: X MB — [Purge old]` toolbar chip above `500 MB` or `7` days.
- **Files touched:** `crates/svet-runtime/src/profiler/`, `apps/flythrough/src/profiler/freeze.rs`, `apps/flythrough/src/profiler/mod.rs`, `apps/flythrough/src/inspect/`, `apps/editor/src/ui/profiler/mod.rs`, `apps/editor/tests/cpu/profiler.rs`, `docs/profiling.md`
- **Done when:** Default export writes under `live/profiles/profile-<secs>/` (`0` `profile-*` dirs in `.`), repeated armed spike freezes overwrite `live/profiles/latest/{trace.json,tree.txt,frame.png,pose.json}` without adding sibling directories, `dump-profile` over `svet-inspect` refreshes `live/profiles/latest/` headlessly, and `editor::cpu` (`< 5 s`) proves the `[Purge old]` chip appears above threshold and prunes older unpinned `profile-*` directories while keeping `latest/` and the newest 3 exports.

### Phase 2: Non-blocking `320x180` GPU thumbnail staging ring & `3,600`-frame `FramePose` ring
- **Owner skill:** dev
- **What:** Add a triple-buffered `320x180` `Rgba8UnormSrgb` downsample + `Buffer::map_async` tap in `svet-render` / `flythrough` active strictly while `Profiler` is recording or armed (`0` GPU/CPU work and `0` mapped buffers when idle), populating a `480`-frame thumbnail ring alongside a `3,600`-frame `FramePose` (`position`, `yaw`, `pitch`, `vfov`, `time_of_day`, `entity_tick`, `op_seq`) ring on `ProfilerSnapshot`.
- **Files touched:** `crates/svet-render/src/frame/`, `crates/svet-render/src/readback.rs`, `crates/svet-runtime/src/profiler/`, `apps/flythrough/src/profiler/`, `apps/flythrough/src/run/`, `crates/svet-render/tests/gpu_frame.rs`
- **Done when:** Idle/closed `Profiler` records `0` thumbnail blits and `0` extra `allocs/frame`, active capture never calls blocking `device.poll(Maintain::Wait)` on the render thread (`gpu:thumb` `< 0.06 ms` on RTX 3080), `gpu_frame` (`< 8 s` lavapipe) verifies non-black `320x180` thumbnails map into the ring by frame index and attach `frame.png` to `latest/` on spike freeze, and RAM stays bounded to `480` thumbnails (`<= 110 MiB`) across `> 1,000` recorded frames.

### Phase 3: Timeline hover/scrub thumbnail preview card & `Jump viewport to frame` in `svet-editor`
- **Owner skill:** dev
- **What:** Render the hovered or selected bar's `320x180` thumbnail (uploaded lazily into one reusable `egui::TextureHandle` when selection changes) plus its `FramePose` coordinates, time of day and spike tags inside the `Profiler` tab, and wire a **`Jump viewport to frame`** button (and `J` shortcut while frozen) snapping the live 3D camera and time of day to that frame's `FramePose`.
- **Files touched:** `apps/editor/src/ui/profiler/mod.rs`, `apps/editor/src/ui/profiler/graph.rs`, `apps/editor/src/inspect_app.rs`, `apps/editor/src/app/`, `apps/editor/tests/cpu/profiler.rs`
- **Done when:** Scrubbing or stepping (`Left`/`Right`, `Prev Spike`/`Next Spike`) across frozen frames updates the single `320x180` preview texture only on frame-index change (`0` texture re-uploads while stationary), frames older than the `480`-thumbnail window show their `FramePose` metadata with an `"outside 480-frame filmstrip — click Jump viewport to frame"` note, and clicking `Jump viewport to frame` in `editor::cpu` (`< 5 s`) applies the recorded pose and `time_of_day` to `InspectApp` while keeping the `Profiler` session frozen.

### Phase 4: Windowed timeline scrub, live spike bundle & purge check
- **Owner skill:** human
- **What:** Run `cargo run --release -p svet-editor --features profiler -- --source ruins --shot lake`, arm `Arm > 16.7 ms` (or `Record` across a rapid turn and dig), scrub the frozen timeline watching the thumbnail preview, click `Jump viewport to frame`, inspect `live/profiles/latest/`, and click `[Purge old]` if shown.
- **Files touched:** `docs/plans/logs/0193.md`
- **Done when:** The owner confirms smooth zero-stall capture, accurate thumbnail rollback when scrubbing, exact camera/sun restoration on `Jump viewport to frame`, and clean `live/profiles/latest/` output in `docs/plans/logs/0193.md`.

## Data shapes

```rust
// illustrative: crates/svet-runtime/src/profiler/mod.rs
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FramePose {
    pub position: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub vfov: f32,
    pub time_of_day_s: f32,
    pub entity_tick: u64,
    pub op_seq: u32,
}
```

## Budgets

- **`docs/nfr.md` §2 (`svet-editor` vs bare fly-through):** `Profiler` closed/idle adds `+0.0 ms` CPU/GPU and `+0 B` RAM; active recording adds `< 0.06 ms` GPU (`320x180` downsample + copy) and `< 0.10 ms` CPU `map_async` Drain, keeping live `Profiler` UI within the `< +0.3 ms` CPU / `< +0.3 ms` GPU editor budget (verified via 2-pair RTX 3080 ABBA on `ruins --shot lake`).
- **`docs/nfr.md` §3 (Memory) & Disk:** Thumbnail ring is capped at `480 * 320 * 180 * 4 = 110,592,000 B` (`105.5 MiB`, allocated lazily on first `Record`/`Arm` and freed on `Clear`); `FramePose` ring takes `3,600 * 40 B = 144 KiB`; automatic `live/profiles/latest/` overwrites a single `~10–20 MB` slot on disk.

## Risks & open questions

- **No blocking GPU waits:** If the 3-slot `map_async` staging ring has no ready slot on a frame (e.g. heavy driver latency), drop that frame's thumbnail cleanly rather than calling `device.poll(Maintain::Wait)`.
- **World edits after a recorded frame:** `Jump viewport to frame` restores camera pose and time of day on the live world without rolling back destructive `OpLog` edits; the `320x180` thumbnail preserves the exact pre-edit visual state.

## What this plan does NOT do

- Full backward `OpLog` world-voxel undo/replay while scrubbing (parked for editor undo in `docs/backlog/later-apps.md`).
- Video encoding of recorded profiler sessions (covered by `--take` in closed Plan 0146).

## What this removes

- Root-directory `./profile-<secs>/` clutter from `apps/flythrough/src/profiler/freeze.rs:180`.

**Knob growth:** none (`+0` flags, `+0` settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: `live/profiles/`, `latest/` spike bundle, `dump-profile` & purge chip | dev | done (new `replay.rs` + `profiler_replay.rs` for file-size caps) |
| 2: Non-blocking `320x180` GPU thumbnail ring & `3,600`-frame `FramePose` ring | dev | done (self-contained `readback_thumb.rs` for sibling disjointness; `gpu_frame` lavapipe pass `5.84 s`) |
| 3: Timeline thumbnail preview card & `Jump viewport to frame` | dev | done (`editor::cpu` 58/58, lavapipe `gpu_editor` 5/5, RTX 3080 ABBA measured) |
| 4: Windowed timeline scrub, spike bundle & purge check | human | done (approved Run 1 live session 1 + post-window 2-tier 3600-frame RGB8 thumbnails, sim clock move to `entities` tab, and dropdown widget fix) |

### Notes

- File-size & sibling-disjointness deviations (no bar/API/ADR loosened):
  - Split Phase 1/3 toolbar retention chip & replay preview card into `apps/editor/src/ui/profiler/replay.rs` (keeping `apps/editor/src/ui/profiler/mod.rs` under `1,200` lines), new CPU tests into `apps/editor/tests/cpu/profiler_replay.rs` (keeping `apps/editor/tests/cpu/profiler.rs` under `2,000` lines), and `Run` profiler control/freeze/replay helpers into `apps/flythrough/src/run/profiler_ctl.rs` (keeping `apps/flythrough/src/run/keys.rs` well under `1,200` lines).
  - Placed the self-contained `256x144` `Rgba8UnormSrgb` downsample + triple-buffered `Buffer::map_async` tap in `crates/svet-render/src/readback_thumb.rs` (re-exported via `svet_render::debug::*`), leaving `crates/svet-render/src/{device.rs, gpu_world/*, frame/*, shaders/*}` untouched for sibling disjointness with Plan 0173.
  - Added `ProfilerControl::Clear` so the editor `Clear` button frees the lazy 2-tier `3,600`-frame thumbnail ring (`96.2–96.3 MiB <= 110 MiB`), `3,600`-frame pose ring, and `ThumbnailTap` on demand per `## Budgets`.
- Post-window upgrades (Run 1 live session 1): upgraded `ThumbnailRing` to `256x144` RGB8 2-tier decimation (`1:1` newest `240` frames + `1:5` up to `3,600` frames = `96.3 MiB <= 110 MiB`, `latest_at_or_before` within `<= 4` frames across `0..3,600`); moved simulation clock controls out of the top toolbar (showing compact amber `Sim paused (tick N) [Resume]` only when paused) to the top of the `entities` Inspector tab via `Roles::sim_group` (`source::the_editors_source_names_no_entry` green); fixed `settings::widget` so multi-option choice entries (`bloom: off`, `voxel grain off`, etc.) always stay `Widget::Cycle` (`ComboBox`) instead of morphing into checkboxes.

### Close triggers

- **Public API changed:** `svet_runtime::profiler::{FramePose, FramePoseEntry, FramePoseRing, FrameThumbnail, ThumbnailRing, ProfilesUsage, PurgeReport, ProfilerControl::Clear, THUMB_RGB_BYTES, THUMB_TIER1_FRAMES, THUMB_TIER2_STRIDE, THUMB_WINDOW_FRAMES}`, `svet_runtime::inspect::{Host::dump_profile, Roles::sim_group}`, `svet_render::debug::ThumbnailTap`, `svet_editor::app::InspectApp::jump_viewport_to_pose` (zero crate-root surface additions; `check-surface.mjs` exit 0)
- **Budget readings:** Filed in `docs/nfr.md`, `docs/nfr/02-frame-budget.md`, and `docs/nfr/03-memory.md`: RTX 3080 Laptop ABBA (`ruins --shot lake`, 180 frames, `exclusive` lock, load 10.9–11.6, GPU 1410–1740 MHz): idle `0` blits; recording `gpu:thumb` `0.0041–0.0061 ms` (`< 0.06 ms`), `thumb encode+drain` `0.031–0.034 ms` (`< 0.10 ms`), `egui GPU pass` `+0.016 ms` (`+0.021 ms` incl. `gpu:thumb` `< +0.3 ms`); 2-tier `256x144` RGB8 3,600-frame ring `96.2–96.3 MiB <= 110 MiB` (`0 B` idle, freed on `Clear`).
- **Tip check:** `svet-runtime::profiler`, `svet-editor::cpu`, `flythrough` inspect tests, lavapipe `gpu_frame` + `gpu_editor`, and `ci-cheap.mjs` `22/22` exit 0
- **Outstanding `human` phases:** none

## Followups
