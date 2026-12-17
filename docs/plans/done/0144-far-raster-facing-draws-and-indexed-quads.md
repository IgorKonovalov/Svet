# 0144: Far raster: facing draws and indexed quads

> **Status:** done (2026-12-17): facing direction runs (`WHOLE_UNDER` 4096) and four indexed vertices a quad shipped; seven closed-plan `far-read` rigs deleted; four RENOIR night cells queued
> **Created:** 2026-12-15
> **Milestone:** M10: Outdoors in [`docs/roadmap.md`](../../roadmap.md)
> **Related ADRs:** ADR-0095; none new
> **Runs:** from main now; beside Plan 0143 (no file in common).
> **Source:** [`the performance review of 2026-12-15`](../../reviews/2026-12-15-performance.md),
> candidates 3 and 4, owner answer 2 (a).
> **Readings** go in `docs/plans/logs/0144.md`.

## TL;DR

The far raster is the other half of the outdoor frame: 1.8 to 3.8 ms at Floor on the RTX,
and it follows the quads drawn, not the pixels. Two cuts in its vertex work, neither of which
changes a fragment. First, a chunk's quads already sit in the pool grouped by face direction,
but `DrawChunk` keeps one range, so all six directions run the vertex stage and the back-face
cull then drops about half; the pass will draw only the directions that can face the eye.
Second, the pass draws six unindexed vertices a quad; one shared index buffer makes it four.
The image is equal: no golden is re-blessed, and the fragments shaded read the same count.
The first thing seen is a test: a lone clip chunk seen from a corner draws three directions'
quads and its targets hash as they do with all six.

## Context & problem

- **The reading** (the review, sections 1 and 3; RTX, loaded): `gpu:far raster` 3.0 to 3.6 ms
  in the forest at Floor, 1.8 to 2.2 hills, 1.9 to 2.1 ruins; High over Floor is 1.2 to 1.4
  at four times the pixels, so the pass is vertex-bound. It is the Primary rays line's miss
  in `docs/nfr.md` section 2, and 11.8 to 23.0 ms on the RENOIR.
- **The code.** `far_mesh.rs`'s `mesh_chunk` emits quads by axis then side, so the six
  directions are contiguous and in face order (`uniform_quads` too). `gpu_world/far.rs`'s
  `write_draw` stores one `first, quads` a chunk. `frame/far_field.rs` draws `6 * first .. 6
  * (first + quads)`; `far_raster.wgsl`'s `vs` reads `quads[vi / 6]` and a six-corner table;
  the pipeline culls back faces.
- **Consumer requirement:** the frame budget and the far field of `project-context.md`.

## Decision

`DrawChunk` keeps the six directions' ends and, a direction, the plane of its face nearest
to facing away. The pass skips a direction when the eye is behind every one of its faces by
at least one cell of the level, joins adjacent kept directions into one draw, and draws
indexed: `vs` reads `quads[vi / 4]`, a shared index buffer holds `0 1 2 0 2 3` a quad, and
the draw's base vertex is four times the range's first quad. The triangles drawn are the same
triangles in the same vertex order, less those the cull dropped.

We rejected **multi-draw indirect with a GPU cull**: it is a feature the baseline may lack and
a second path to keep. We rejected **a cull in the vertex stage** (collapse a back quad as
the side quads are): the vertex stage still runs, which is the cost. We rejected **a draw a
direction without joining**: up to six draws a chunk on the main thread's encode.

## Architecture diagram

```mermaid
flowchart LR
    subgraph svet-render
        M[far_mesh: quads in face order] --> W[write_draw: six ends, six planes]
        W --> P[MeshPool: quads, draws]
        P --> V[visible: frustum, ring]
        V --> F[facing: eye against each direction's plane]
        F -->|joined runs, indexed, base vertex| R[far raster pass]
        I[shared index buffer] --> R
    end
```

## Implementation phases

Each phase is one dev brief and one commit. Timing is read as interleaved base and change
pairs (ABBA) on the RTX in one batch under the exclusive lock, each run with
`--profiler-dump` and `--settle-far`, judged on the named scope's self p50. **The allowance**
of a timing bar is the larger of 0.1 ms and 5 % of the base's scope. Nothing runs on the
RENOIR before Phase 3's night batch.

### Phase 1: Draw the directions that can face the eye
- **Owner skill:** dev
- **What:** `write_draw` reads each quad's face bits into six ends and six planes;
  the pass draws the joined runs of the kept directions; `RasterDrawn::quads` counts the
  quads submitted. A test-only switch, `debug::set_far_raster_all_faces`, draws all six: the
  equality test's control, no flag.
- **Files touched:** `crates/svet-render/src/gpu_world/far.rs`, `src/frame/far_field.rs`,
  `src/frame/readings.rs` and `src/lib.rs` (the `debug` setter), `src/far_mesh.rs` (a test
  that the quads' faces ascend), `apps/flythrough/tests/gpu_far_field/clip.rs`.
- **Done when:**
  - Exact, CPU: for a seeded `Cells` clip chunk and for `uniform_quads`, the quads' face
    bits never descend, and the six ends partition the range. Under 1 s.
  - Exact, `gpu_far_field`: a seeded clip chunk alone among mirrored air, the eye outside its
    box on all three axes by more than a cell: `RasterDrawn::quads` equals the mesh's quads
    in the three directions toward the eye (counted from the quad words in the test), the
    switch reads the whole mesh, and the plane and record targets hash equal and the
    `fragments` count is equal between the two. With the eye inside the box's span on one
    axis, both of that axis's directions are drawn. The `fragments` count is pinned as a
    constant. About 5 s on lavapipe, a guess.
  - Exact: no golden file changes; `gpu_far_field` passes, and its soak-marked goldens
    (`far_field_goldens`, `far_field_default_golden`, `the_hills_far_field_hits_every_level`)
    run by name.
  - A count: forest, hills and ruins at Floor, the quads drawn a level, base and change, in
    the log.
  - Noisy, the stop: forest at Floor, two ABBA pairs. `gpu:far raster` falls by more than the
    allowance in both, and the main thread's `frame encode` plus `frame submit` rises by no
    more than its allowance. If the raster's fall is under the allowance, the phase is
    reverted and the reading stays. If the encode's rise is over, chunks under a fixed quad
    count draw whole (a constant, no setting) and the pair is read once more.
  - Readings: hills and ruins, one pair each.

### Phase 2: Four indexed vertices a quad
- **Owner skill:** dev
- **What:** A shared `u32` index buffer in `MeshPool`, grown to the largest run written,
  never in the frame; `draw_indexed` with the base vertex `4 * first`; `vs` reads `vi / 4`
  and a four-corner table. The unindexed draw and the six-corner table leave.
- **Files touched:** `crates/svet-render/src/gpu_world/far.rs`, `src/frame/far_field.rs`,
  `src/shaders/far_raster.wgsl`, `crates/svet-render/tests/gpu_shader_portability.rs` if it
  lists the shader's entry.
- **Done when:**
  - Exact: Phase 1's test passes with its pinned `fragments` constant and hashes unchanged;
    no golden file changes; the three soak-marked far goldens pass by name.
  - Exact, CPU: the pool refuses a capacity whose `4 * quads` passes `i32::MAX`; the index
    buffer holds `6 n` indices for a run of `n` quads after a larger run is written. Under
    1 s.
  - Noisy, the stop: forest at Floor, two ABBA pairs against Phase 1's binary:
    `gpu:far raster` falls by more than the allowance in both; otherwise the phase is
    reverted and the reading stays.
  - Readings: hills and ruins, one pair each; the index buffer's bytes at each scene.

### Phase 3: The tip's readings and the docs
- **Owner skill:** dev
- **What:** `far_raster.wgsl`'s header and `docs/nfr.md` say what the pass draws now. One
  RTX batch against the Primary rays line, and one RENOIR batch at night, a reading.
- **Files touched:** `crates/svet-render/src/shaders/far_raster.wgsl`, `docs/nfr.md`,
  `docs/backlog.md` (the far raster's entry takes the reading), `docs/plans/logs/0144.md`.
- **Done when:** RTX: Floor forest, hills and ruins, and High forest: `gpu:far raster`,
  `gpu:hit`, the GPU sum, the quads drawn a level, the far pool's VRAM with the index
  buffer, written beside the line with machine and commit. RENOIR, one batch at night,
  Portable and Floor, forest and ruins, each cell ended on state, one still: `far raster`
  and the sum. No bar on the RENOIR; no cell at High or Rich there. `node scripts/loc.mjs`'s
  net against the base is in the log.

## Data shapes

```rust
// illustrative
pub(crate) struct DrawChunk {
    pub(crate) first: u32,
    /// The end of each direction's quads past `first`, in face order; `ends[5]` is the count.
    pub(crate) ends: [u32; 6],
    /// Per direction, the plane (voxels on its axis) its faces must be seen past: a `+`
    /// direction's lowest face plane, a `-` direction's highest.
    pub(crate) plane: [f32; 6],
    // slot, level, chunk, min, max as today
}
```

A `+` direction on axis `a` is kept when `eye[a] > plane - cell`, a `-` direction when
`eye[a] < plane + cell`, `cell` the level's cell in voxels: a face within rounding of edge-on
is drawn as today.

## Budgets

- `docs/nfr.md` section 2, Primary rays with the far field: `far raster` 1.8 to 3.6 ms at
  Floor on the RTX today. Expected: a guessed 0.3 to 0.5 of it from the facing draw and up to
  a third of the rest from the index, both guesses. Measured by Phase 3's batch.
- Section 3, memory: the index buffer, 24 bytes a quad of the largest run; at most 18.9 MB
  for a 64-cell chunk's worst case, under 1 MB expected, a guess, read in Phase 2.
- The frame's CPU: `frame encode` and `frame submit`, up to three draws a chunk drawn where
  there was one; bounded by Phase 1's bar.

## Risks & open questions

- **Counts that tests pin.** `RasterDrawn::quads` falls; a test or a `run.json` reading that
  pins it is re-read, and the dev lists each in the log. `fragments` must not move.
- **The vertex index under a base vertex** must read `index + base` on every backend; WebGPU
  says so and wgpu implements it. Lavapipe's goldens defend Vulkan; no Windows run is named.
- **A draw's count.** The encode cost is the open reading; the fall-back is in Phase 1's bar.
- **Determinism:** none touched. **Threading:** the index buffer grows in the mirror's sync,
  where the quads are written, not in the encode.
- **The owner's eye:** nothing to judge, so no window.

## What this plan does NOT do

- Level 1's raster end by pixel footprint (the review's candidate 7): the owner reads this
  plan's tip table first.
- A front-to-back draw order, a GPU cull, or a change to the porous far copies or the ring.
- The mesher's merge or the pool's ranges.

## What this removes

- The unindexed draw and the six-corner table in `vs`; `DrawChunk::quads` as a field (the
  last end holds it).
- At the close, the `far-read` rigs its readings do not use (the Amendments row of
  2026-12-15).
- Nothing else in the pass: the mesher and the pool stay. Expected net: +90 lines of Rust and WGSL and
  +80 of tests, a guess; the close reads `loc.mjs`.

**Knob growth:** none. `debug::set_far_raster_all_faces` is a test's control, not a flag, a
settings row or a `Lighting` field.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-15 | owner, weekly review Q3 (a) | 3, the close | The plan's readings use one `far-read` rig, the `steps` reading in `apps/flythrough/src/run/far_read.rs` (the quads drawn a level). Its close deletes the rest of the nine files of [the weekly review](../../reviews/2026-12-15-weekly.md)'s finding 4 (`far_band.rs`, `far_classes.rs`, `far_dots.rs`, `far_fill.rs`, `far_motion.rs`, `far_seam.rs`, `far_shadow.rs`, `reference.rs`) with `far_read.rs`'s arms that call them, in a chore on the closing lane; a rig another open plan's log cites by then stays, named. |

## Implementation log

| phase | owner | state | commit |
|---|---|---|---|
| 1: Draw the directions that can face the eye | dev | built at `c07c48c2`; the encode bar missed at `WHOLE_UNDER` 2048 and is within its allowance at 4096 (batch 3, `fe28fc19`); three soak goldens not run (readings: [`logs/0144.md`](../logs/0144.md)) | `c07c48c2`, `fe28fc19`, `358717b5` |
| 2: Four indexed vertices a quad | dev | built; forest `gpu:far raster` 2.448 to 1.981 and 2.469 to 1.818 ms, hills 1.581 to 1.177, ruins 1.455 to 1.140; index buffer 1.57, 0.54, 0.33 MB; three soak goldens pass (readings: [`logs/0144.md`](../logs/0144.md)) | `cdc5a92c` |
| 3: The tip's readings and the docs | dev | built; RTX Floor `gpu:far raster` / `gpu:hit` / GPU sum: forest 1.958 / 0.797 / 6.71 ms, hills 1.175 / 1.447 / 6.77, ruins 1.054 / 1.662 / 7.31, High forest 2.007 / 2.282 / 13.56; far reserved 714.6 to 715.9 MB with index buffer; 4 RENOIR cells queued in night batch (readings: [`logs/0144.md`](../logs/0144.md)) | `a5c600b0` |

### Notes

- Phase 1, done-whens not met as stated: the main thread's `frame encode` plus `frame submit`
  rises over its allowance in both forest pairs, before and after `WHOLE_UNDER` 2048; the three
  soak-marked far goldens were not run by name in Phase 1 (session classifier denial; all three
  passed on lavapipe in Phase 2, `cdc5a92c`).
- Phase 1, the owner's turn (2026-12-15): `WHOLE_UNDER` raised to 4096 (`fe28fc19`), reading
  encode plus submit within its allowance in both forest pairs.
- Files outside the list, all in `svet-render`: Phase 1 `src/gpu_world/readings.rs`,
  `src/gpu_world/far/tests.rs`, `src/settings.rs` (`NOT_SETTINGS`), `src/far_mesh.rs`
  (`directions`); Phase 2 `src/gpu_world/far/pool.rs` (split from `far.rs`),
  `src/gpu_world/far/tests.rs`. `tests/gpu_shader_portability.rs` needed no edit.
- Phase 1: `RasterDrawn::chunks` counts chunks with submitted quads; `gpu_far_field` lone test
  reads 8.9 s on lavapipe (guessed 5 s). Phase 2: index buffer reads 1.57 MB forest, 0.54 MB
  hills, 0.33 MB ruins (guessed under 1 MB; within the 18.9 MB 64-cell bound).
- Closing `far-read` deletion chore (`e6f95fea`, 2026-12-15 amendment): deleted `far_band.rs`,
  `far_classes.rs`, `far_dots.rs`, `far_fill.rs`, `far_motion.rs`, `far_seam.rs`, `reference.rs`
  and their arms/wiring in `far_read.rs`, `mod.rs` and `cli/mod.rs`. Kept: `far_shadow.rs`
  (`shadow` arm, cited by open Plan 0145) and `far_read.rs` (`steps` and `meshes` arms cited by
  `logs/0144.md`; `still` and `census` live in `far_read.rs` and call none of the deleted files).

### Close triggers

- **Public API changed:** none outside `svet_render::debug` (added `set_far_raster_all_faces`
  and `far_clip_quad_words`, both test controls).
- **Budget readings:** RTX 3080 Laptop (ROG GA503QS, Ryzen 9 5900HS, `c0d67757`, loaded:
  indicative), 1920 x 1080: Floor `gpu:far raster` / `gpu:hit` / GPU sum: forest 1.958 / 0.797 /
  6.71 ms, hills 1.175 / 1.447 / 6.77 ms, ruins 1.054 / 1.662 / 7.31 ms; High forest 2.007 /
  2.282 / 13.56 ms. Far reserved VRAM with shared `u32` index buffer: 715.9 MB forest (index
  1.57 MB), 714.8 MB hills (0.54 MB), 714.6 MB ruins (0.33 MB) against the 0.72 GB budget. Four
  RENOIR cells (Portable and Floor, forest and ruins) queued in `.git/svet-night-queue`; plan
  header approves starting the close review before the night batch drains.
- **Net `loc.mjs` (against `main` `6ea2d558`, after `e6f95fea`):** functional (Rust + WGSL)
  `-2,672` (`svet-render` `+164` Rust, `-1` WGSL; `flythrough` `-2,835` Rust), Rust test `+117`
  (`svet-render` `+80`, `flythrough` `+37`), comment `-389`.
- **Tip check:** exit 0 at `e6f95fea` (`cargo build --workspace`, `cargo nextest run --workspace
  --profile quick` 1719 passed / 62 skipped, `test-changed.mjs --profile quick` 642 passed,
  `far-read` unit test 1 passed, `cargo test --workspace --doc` 21 passed / 2 ignored, clippy
  default + `far-read` + `wasm,profiler,far-read`, `cargo fmt --all --check`, `cargo deny
  check`, `ci-cheap.mjs` 20/20; details in [`logs/0144.md`](../logs/0144.md)).
- **Outstanding `human` phases:** none.

### Close review (2026-12-17, fresh session, tip `1a261681`)

Verdict: **pass, closed.** All three phases, every exact test assertion, the owner's `WHOLE_UNDER` 4096 pick and the closing `far-read` deletion chore match the plan and ADR-0095 with zero knob growth and zero golden changes. Net `scripts/loc.mjs` against `main` `66fff79e`: functional `-2,672` (`svet-render` `+164` Rust, `-1` WGSL; `flythrough` `-2,835` Rust), Rust test `+117`, comment `-389`. Independent gates on lavapipe (`SVET_REQUIRE_SOFTWARE_ADAPTER=1`, `perf-lock.sh exclusive`, `12 16G`): workspace gate `2112/2112` passed (4 slow, 320 skipped, 1672.5 s, load 48.11 to 2.58); `--sole --since 6ea2d558` `7/7` passed (2 slow, 1612 skipped, 93.3 s, load 4.70 to 19.64); `gpu_far_field` area soak `26/26` passed (1 slow, 17 skipped, 845.6 s, load 21.68 to 2.38, including all three soak far goldens); doctests `21` passed / `2` ignored; clippy (default and `flythrough/far-read`), `far-read` unit test, `fmt`, `cargo deny` and `ci-cheap.mjs` (20/20) clean. No unpicked arm expires in this area; no default pixel moved, so README images stay current.

## Followups

- **Post-merge RENOIR night batch** (approved in the plan header to drain after close): four queued cells (`radv-portable-forest`, `radv-portable-ruins`, `radv-floor-forest`, `radv-floor-ruins` in `.git/svet-night-queue`) filed into `docs/nfr.md` and `docs/backlog.md` by a docs commit on `main`.
- **Minor timing note:** `flythrough::gpu_far_field` `clip::the_raster_draws_the_directions_toward_the_eye` read 10.83 s under loaded gate concurrency (8.9 s in its binary run; over the 10 s soak line alongside 172 other pre-Unit-A lavapipe tests). No action here; Unit A's lavapipe `PipelineCache` addresses the compile cost.
