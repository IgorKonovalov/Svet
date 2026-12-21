# 0161: View-ordered streaming and atomic parent-hold

> **Status:** done, 2026-12-21 (PASS)
> **Created:** 2026-12-19
> **Milestone:** M1 and M10 in `docs/roadmap.md`
> **Related ADRs:** ADR-0003, ADR-0028, ADR-0095, ADR-0116, ADR-0119
> **Runs:** Streaming & Far-Field track, after Plan 0156 merges

## TL;DR

Eliminate moving sky/cross-section holes during fast `30 m/s` flight and cut post-jump fill latency by serving `Tier::Full` chunks in view-cone and surface-sibling priority order (`svet-world`), narrowing post-jump coarsest far-ground fill to the camera's exact frustum before filling the turn margin, holding level-1 far-raster stand-in geometry inside `switch_t[0]` until covering near chunks are mirrored (`atomic parent-hold`), and coalescing unchanged `far columns` tile writes.

## Context & decision

During fast flight (`0145-ruins-4-moving-holes.jpg`) and 2 km jumps (`docs/plans/logs/0139.md` Phase 6), three streaming gaps compound: `Tier::Full`'s `15,900` chunks stream radially without view-cone or surface-adjacency priority (`35–41 s` post-jump vs `25 s` bar); `far_raster.wgsl` unconditionally discards level-1 quads inside `switch_t[0]` even when the covering level-0 chunk is still deferred/unmirrored (exposing flat internal rock cross-sections and sky holes); and post-jump coarsest fill generates the `10`-degree turn margin (`14,600` chunks vs `7,900` in frame) ahead of first sight while `mirror sync: far columns` re-writes tiles whose heights did not move. Fixing order in `svet-world` and parent-hold in `svet-render` closes all six streaming/fill backlog items together.

- **Rejected:** raising `--sync-ms` above `6.0 ms` to mask deferred near chunks (stalls main-thread frame pacing).
- **Rejected:** blocking the render thread on missing level-0 chunks (violates non-blocking streaming; holding resident level-1 raster cells until the 2x2x2 child block mirrors is glitch-free and `O(1)` per fragment).

## Implementation phases

### Phase 1: Frame-first jump cone and view- plus sibling-prioritized `Tier::Full` queue
- **Owner skill:** dev
- **What:** Order `Streamer`'s `Tier::Full` queue in `svet-world` by in-frustum view score plus a priority boost for chunks adjacent to known non-uniform surface chunks (ahead of pure air/deep rock), and serve the exact camera frustum on coarsest clip jumps before the turn margin.
- **Files touched:** `crates/svet-world/src/stream/residency.rs`, `crates/svet-world/src/stream/workers.rs`, `crates/svet-world/src/stream/clip.rs`, `crates/svet-world/tests/streaming.rs`, `crates/svet-runtime/src/far.rs`
- **Done when:** In `crates/svet-world/tests/streaming.rs` (`< 2 s`), after a 2 km focus jump, `100 %` of coarsest clip chunks inside the camera frustum are popped before margin chunks, and in-frustum surface-adjacent `Tier::Full` chunks drain ahead of behind-camera and deep-underground chunks while final resident sets remain identical.

### Phase 2: Atomic level-1 parent-hold for unmirrored near chunks inside `switch_t[0]`
- **Owner skill:** dev
- **What:** Track level-0 chunk-mirror presence in `GpuWorld` so `far_raster.wgsl` retains level-1 (or coarsest available) stand-in quads inside `switch_t[0]` wherever a ray's covering level-0 chunk is not yet mirrored, retiring the stand-in atomically once the level-0 chunk uploads.
- **Files touched:** `crates/svet-render/src/gpu_world/far/`, `crates/svet-render/src/frame/far_field.rs`, `crates/svet-render/src/shaders/far_raster.wgsl`, `crates/svet-render/src/shaders/walk.wgsl`, `apps/flythrough/tests/gpu_far_field/clip.rs`, `apps/flythrough/tests/gpu_load_light.rs`
- **Done when:** In `gpu_far_field` (`< 8 s` on lavapipe), withholding a near level-0 terrain chunk inside `switch_t[0]` while level 1 is mirrored renders continuous level-1 terrain across the gap with `0` sky-hole or internal cross-section pixels, and switches cleanly to level-0 voxels on the frame the near chunk mirrors.

### Phase 3: Coalesced `far columns` sync writes, per-level fill lines and flight readings
- **Owner skill:** dev
- **What:** Coalesce per-sync arrivals into at most one `level_columns` tile write per dirty column, skip GPU writes when column top texels are unchanged, emit per-level fill timestamps beside `far field: filled`, and record 2 km jump and `30 m/s` flight NFR §5/§7 readings.
- **Files touched:** `crates/svet-render/src/gpu_world/columns.rs`, `crates/svet-render/src/gpu_world/far/flush.rs`, `crates/svet-runtime/src/far.rs`, `apps/flythrough/src/run/far.rs`, `docs/nfr.md`, `docs/nfr/05-streaming.md`, `docs/nfr/07-startup-and-build.md`, `docs/plans/logs/0161.md`
- **Done when:** Unit tests verify unchanged column arrivals issue `0` redundant tile uploads; `flythrough` logs per-level fill ms (`L1`, `L2`, `L3`); RTX 3080 ABBA jump and `--glide 300` runs on `outdoor` and `ruins` cut `mirror sync: far columns` by `>= 40 %` and meet Plan 0139's `3 s` coarsest / `25 s` full-view jump lines; and one live Linux `30 m/s` flight check is logged.

### Phase 4: Owner `30 m/s` fast-flight and 2 km jump window
- **Owner skill:** human
- **What:** Fly `--source ruins` and `--source outdoor` at `--glide 300` (`30 m/s`) and trigger 2 km jumps in a live Linux window to verify load-hole elimination and fill responsiveness.
- **Files touched:** `docs/plans/logs/0161.md`
- **Done when:** The owner confirms fast `30 m/s` flight shows continuous ground with no moving sky holes or exposed chunk cross-sections.

## Data shapes

```rust
// illustrative: per-level fill completion timestamps in svet_runtime::far
pub struct FarFillTimes {
    pub level_ms: [Option<u64>; 3],
}
```

## Budgets

- **`docs/nfr.md` §2 Streaming CPU, §5 `30 m/s` flight & §7 Post-jump fill (`<= 3 s` coarsest, `<= 25 s` all in-view levels on RTX):** Measured by interleaved ABBA `--glide 300` and 2 km jump runs on RTX 3080 Laptop (`outdoor` and `ruins`) and one RADV RENOIR `Portable` close check.

## Risks & open questions

- **Z-fighting between held level-1 quads and adjacent mirrored level-0 bricks:** Gate `far_raster.wgsl`'s parent-hold strictly by the `64^3` chunk grid coordinate of the fragment's world position (`!near_chunk_mirrored(chunk_of(world_p))`) so mirrored level-0 chunks and held level-1 chunks partition space disjointly.

## What this plan does NOT do

- Does not generate `Tier::LodOnly` mips from `coarse_chunk` (kept separate unless post-0150/0161 residency metrics still show `load_lod` bottlenecking).

## What this removes

- Removes unconditional `k == 1` interior discard holes over unmirrored level-0 chunks in `far_raster.wgsl` and duplicate per-chunk column-tile uploads during far-field fill.

**Knob growth:** `+0` flags, `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Frame-first jump cone and view- plus sibling-prioritized `Tier::Full` queue | dev | done |
| 2: Atomic level-1 parent-hold for unmirrored near chunks inside `switch_t[0]` | dev | done |
| 3: Coalesced `far columns` sync writes, per-level fill lines and flight readings | dev | done |
| 4: Owner `30 m/s` fast-flight and 2 km jump window | human | done |

### Notes

- Phase 1 test path: `crates/svet-world/tests/streaming.rs` does not exist; Phase 1 streaming tests were placed in `crates/svet-world/tests/cpu/clip_stream.rs` (`after_a_2km_jump_coarsest_frustum_chunks_pop_before_margin_chunks`, `after_a_2km_jump_in_frustum_surface_full_chunks_drain_ahead_of_behind_and_deep`) and `crates/svet-world/src/stream/clip.rs` / `crates/svet-runtime/src/far.rs`.
- Phase 1 re-pinned `clip_stream::with_no_sweep_the_fill_order_is_the_views` call-order hash (`0x5621_5d54_e44c_d689` -> `0xa3fe_c48c_4718_05af`) because `Tier::Full` now orders by view cone and surface-sibling adjacency when a view is set; world/clip residency content hashes remain bit-identical.
- Phase 2 also updated `crates/svet-render/src/shaders/hit.wgsl` (adopting a closer parent-hold stand-in when `walk.first_absent_t < BIG` so rays crossing a withheld near chunk cannot expose internal cross-sections on adjacent mirrored chunks), aligned `GpuWorld`'s far upload `OrderKey` in `crates/svet-render/src/gpu_world/far/{mod,tests}.rs` with Phase 1's exact-frustum-before-margin order, and added a unit test in `crates/svet-render/src/frame/far_field_tests.rs`. `apps/flythrough/tests/gpu_load_light.rs` needed no edits.
- Phase 3 also touched `crates/svet-render/src/gpu_world/columns_tests.rs` (extracted `columns.rs` unit tests to stay under the 1200-line source cap), `crates/svet-render/src/gpu_world/far/{mod,sync,readings}.rs` and `crates/svet-render/src/gpu_world/sun_term.rs` (`LevelColumnCache` + zero-alloc `ClipSheet::Uniform`, `SunTerms::written_marked_version`, `GpuWorld::far_pending_by_level`), and `apps/flythrough/tests/gpu_far_field.rs` (`mod reading::jump_2km_fill` manual RTX 2 km jump reading).

### Close triggers

- **Public API changed:** `svet_world::StreamView::with_frustum` / `frustum_holds_clip`, `svet_render::GpuWorld::far_pending_by_level`, `svet_runtime::far::FarFillTimes` / `FarStep::{fill_times, record_fill_times}` (`check-surface.mjs` root pins unchanged)
- **Budget readings:** `docs/nfr.md` §5 and §7 (`docs/nfr/05-streaming.md`, `docs/nfr/07-startup-and-build.md`, `docs/plans/logs/0161.md`): RTX 3080 Laptop ABBA `--glide 300` (`a5a7653c`, `mirror sync: far columns` `-63.8%` `outdoor`, `-57.7%` total / `-94.9%` p50 `ruins`) and 2 km jump (`outdoor` `0.44 s` / `2.96 s`, `ruins` `2.82 s` / `18.66 s`, meeting `<= 3 s` / `<= 25 s` bars); RADV RENOIR `Portable` close check deferred to the post-merge RENOIR night batch (`docs/backlog/performance-and-frame.md`)
- **Close gate (`c65d855a`):** exit 0 (`SVET_REQUIRE_SOFTWARE_ADAPTER=1` workspace `gate` `2263/2263` in `1136.048 s`, `flythrough --features wasm` `component` `3/3` in `1.101 s`, `test-changed --profile gate --sole --since main` `7/7` in `56.808 s`, `cargo test --workspace --doc`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all --check`, `cargo deny check`, `check-budgets.mjs` `+0` knobs, `ci-cheap.mjs` `22/22`)
- **Outstanding `human` phases:** none (Phase 4 passed 2026-12-21 in `live/session1.log`)

## Followups
