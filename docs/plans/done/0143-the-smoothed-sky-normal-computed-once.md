# 0143: The smoothed sky normal, computed once

> **Status:** done, 2026-12-18 (closed — zero blocking findings)
> **Created:** 2026-12-15
> **Milestone:** M10: Outdoors in [`docs/roadmap.md`](../../roadmap.md)
> **Related ADRs:** ADR-0070, ADR-0082, ADR-0112; none new unless the spike picks the store
> **Runs:** Wave 2 start, after Plans 0145, 0147 and 0148 merge; ahead of Audit Unit D on the GPU lock.

## TL;DR

Outdoors the temporal pass is the largest GPU scope, and `hit` also pays an eager `gradient27_normal` tax it immediately discards. `--sky-normal face` takes `gpu:temporal` from 1.76 to 0.54 ms in the forest and from 2.94 to 0.81 ms in the ruins at Floor on the RTX, while [`2026-12-17-deep-audit.md`](../../reviews/2026-12-17-deep-audit.md) (Unit C) showed `hit.wgsl` evaluates `surface_normal` (`gradient27_normal`) eagerly before `window_term_normal` overwrites it (also double-blending `mix(n, s, w)` instead of `mix(nf, s, w)` for `0 < w < 1`), `gradient27_normal`'s mask path runs a 27-iteration float loop instead of 6 `countOneBits` bitmask counts, and `temporal` links `WALK_WGSL` (`var<private> walk: Walk`, 23 scalars/lane) and unused `ENTITY_WGSL`. Phase 1 lands the lazy `window_term_normal` and `countOneBits` stencil; Phase 2 runs the `--light-hooks` spike to pick carrier C1 (13-bit gradient in `hit`) or C2 (cross-brick border masks in `gradient27_normal`); Phase 3 builds the picked carrier and drops `Walk` and `ENTITY_WGSL` from `temporal`. The first thing seen is `gpu_walk` proving bit-identical normals across all 512 brick-local coordinates with `countOneBits` and `gpu:hit` dropping on high-altitude views.

## Context & decision

On the RTX at Floor (1920 x 1080, loaded, [`2026-12-15-performance.md`](../../reviews/2026-12-15-performance.md) section 2), the smoothed sky term accounts for 1.25 ms of `gpu:temporal` in the forest and 2.1 ms in the ruins (`docs/nfr.md` section 2 budgets Denoise at 2.0 ms, missed at 3.3 to 3.4 ms; RENOIR reads 21.8 to 32.4 ms). On `main` (with `chore-sky-fold` and Plan 0131 merged), `sky_baked_term` (`store_read.wgsl:390`) and `surface_normal` (`walk.wgsl:961`) both call `gradient27_normal` (`walk.wgsl:904`), which only uses brick masks at local `1..=6` (216 of 512 positions) and runs 26 `occupancy` descents on the 296 border positions; `hit.wgsl:262` calls `surface_normal` eagerly even where `window_term_normal` (`:301-328`) overwrites it from `near_store` or `level 1`, and `frame/pipelines.rs:110-125` links `WALK_WGSL` and `ENTITY_WGSL` into `temporal`.

We first eliminate the wasted `hit` work and rewrite `gradient27_normal`'s mask stencil with 6 `countOneBits` ops (Phase 1), then measure the remaining `sky_baked_term` split with two temporary `--light-hooks` switches (Phase 2) to pick between **C1** (`hit` carries the three `-9..=9` integer sums in 13 bits) and **C2** (`gradient27_normal` reads neighbour bricks' mask words across borders, helping `hit`, `bake` and `sky_light.wgsl` alike), and drop `WALK_WGSL`'s stateful `Walk` DDA and `ENTITY_WGSL` from `temporal` (Phase 3). Any phase whose timed scope sum misses the allowance is reverted; the plan stops for the architect if direction reads cost more than the gradient; and the close review may start before the RENOIR night batch.

We rejected carrying the normal in the baked store's cell record by default (cells span 4 or 8 voxels, blurring stairs or growing the store format; reconsidered with an ADR only if C1 and C2 both miss). We rejected reprojecting the normal from light history (stale on edits and missing on disocclusions, causing 1-frame flicker).

## Implementation phases

Each phase is one dev brief and one commit. Timing is read as interleaved ABBA pairs on the RTX under the exclusive lock with `--profiler-dump`, judged on the named scope's self p50. **The allowance** A of a timing bar is `max(0.1 ms, 5 % of base scope)`. Readings go in `docs/plans/logs/0143.md`.

### Phase 1: Lazy `hit` `surface_normal` and `countOneBits` `gradient27_normal`
- **Owner skill:** dev
- **What:** Make `window_term_normal` in `hit.wgsl` evaluate `term_handoff` and the near-map store normal before calling `surface_normal` (fixing `0 < w < 1` to `mix(nf, s, w)` and skipping `gradient27_normal` where overwritten), and replace `gradient27_normal`'s 27-iteration float loop in `walk.wgsl` with six `countOneBits` bitmask counts.
- **Files touched:** `crates/svet-render/src/shaders/hit.wgsl`, `crates/svet-render/src/shaders/walk.wgsl`, `crates/svet-render/tests/gpu_walk.rs`.
- **Done when:**
  - Exact: `gpu_walk`'s `the_mask_path_equals_the_lookup_path` holds bit-for-bit across all 216 interior coordinates (`1..=6` on each axis) with the 6-`countOneBits` mask arithmetic (~4 s on lavapipe).
  - Exact: in `hit.wgsl`, `surface_normal` (`gradient27_normal`) is not called when `normal_mode() == NORMAL_FACE`, `h.axis >= 0`, and either `term_handoff(h.t) >= 1.0` or (`w > 0.0`, `LIGHTING2_HOOK_FAR_WINDOW_UP == 0`, and `found && top - p.z <= f32(COLUMN_CELL)`), where `0 < w < 1` blends `normalize(mix(nf, s, w))` per `hit.wgsl:299`; `gpu_walk`, `gpu_bake`, `gpu_far_field`, `gpu_look` and `gpu_outdoor_golden` pass (if fixing the `0 < w < 1` `mix(n, s, w)` double-blend moves an outdoor golden strictly inside the `1..2 px` near-map transition band, log the pixel diff and SSIM >= 0.999).
  - Reading: two ABBA pairs on RTX Floor forest and 300 m high-altitude hills logging `gpu:hit` and `gpu:temporal` self p50 in `docs/plans/logs/0143.md`.

### Phase 2: The spike: where the remaining sky term's time goes
- **Owner skill:** dev
- **What:** Add two temporary reading hooks on `--light-hooks` (`skygradoff` and `skydirsoff`), run one RTX Floor batch across forest and ruins after Phase 1's cuts to split the remaining `sky_baked_term` cost between the gradient and direction reads, and pick carrier C1 or C2.
- **Files touched:** `crates/svet-render/src/frame/settings/hooks.rs`, `crates/svet-render/src/shaders/store_read.wgsl`, `apps/flythrough/src/` (the `--light-hooks` names), `docs/flythrough.md`, `docs/plans/logs/0143.md`.
- **Done when:** Exploration (no timing bars): `docs/plans/logs/0143.md` records, for forest and ruins at Floor (`--settle-far`, one base beside each arm), `gpu:temporal` and `gpu:hit` under base, `--sky-normal face`, `skygradoff` (`G = base - skygradoff`), `skydirsoff` (`D = base - skydirsoff`), and `--look gradient27` (`H = gpu:hit` rise when `hit` computes `gradient27_normal` on every near hit); plus the share of forest and ruins hit voxels on the `1..=6` mask path, every caller of `sky_baked_term` and `gradient27_normal` by pass, and the free bits of `hit_info` (`8` free flag bits on near world hits). Each hook shows in the lighting HUD row. The log names the pick with allowance `A` of `gpu:temporal`:
  - `G < A` and `D < A`: stop; the cost is elsewhere, the architect re-reads.
  - `D > G`: stop for the architect; the direction reads dominate, not the normal.
  - `G - H >= A` and `G - H > 0.5 * G`: **C1**.
  - otherwise: **C2**.

### Phase 3: Carrier C2 (cross-brick border masks) and dropping `Walk` from `temporal`
- **Owner skill:** dev
- **What:** Implement C2: assemble the 27-bit stencil across `1..=8` bricks in stateless `gradient27_normal` (in `mirror.wgsl`, reading neighbour brick mask words or uniform occupancy directly and falling back on LOD chunks; update `bake/pipeline.rs` `LOD_ORIGIN` target). Move `same_thing` to `hitrec.wgsl` and `prev_world` to `pair.wgsl`, dropping `WALK_WGSL` and `ENTITY_WGSL` from `temporal`.
- **Files touched:** `crates/svet-render/src/frame/pipelines.rs`, `crates/svet-render/src/bake/pipeline.rs`, `crates/svet-render/src/shaders/mirror.wgsl`, `crates/svet-render/src/shaders/walk.wgsl`, `crates/svet-render/src/shaders/hitrec.wgsl`, `crates/svet-render/src/shaders/pair.wgsl`, `crates/svet-render/tests/gpu_walk.rs`.
- **Done when:**
  - Exact: `PASSES[P_TEMPORAL]` and `PASSES[P_TEMPORAL_COUNTING]` include neither `ENTITY_WGSL` nor `WALK_WGSL` (`COLUMN_CELL`, `COLUMN_CELLS`, `column_top`, `above_column`, `far_normal_weight`, `lod_level` and stateless `gradient27_normal` live in `mirror.wgsl` without `var<private> walk: Walk`; `same_thing` lives in `hitrec.wgsl` and `prev_world`/`entity_moved` in `pair.wgsl`; `the_bake_module_reads_the_entrys_job` and `shader_sources` validation pass).
  - Exact: `gpu_walk`'s `the_mask_path_equals_the_lookup_path` (plus border cases beside a full brick, a uniform opaque/air/translucent brick, a LOD chunk and the window edge) holds bit-for-bit across all 512 local coordinates; no golden file changes across `gpu_walk`, `gpu_bake`, `gpu_frame`, `gpu_outdoor_golden`, `gpu_look` and `gpu_far_field`.
  - Noisy, the stop: forest and ruins at Floor, two ABBA pairs each against Phase 1's commit (`3832f586`). `gpu:temporal + gpu:hit` falls by more than the allowance `A` (`0.100 ms`) of `gpu:temporal` in every pair (else the C2 border path is reverted while keeping the `Walk`/`ENTITY_WGSL` split if that alone meets `>= 0`). Cave (no sky term) is logged as control.

### Phase 4: Removals and the docs
- **Owner skill:** dev
- **What:** Remove the two temporary `--light-hooks` names (`skygradoff` and `skydirsoff`) and their doc rows, update shader headers and `docs/flythrough.md`, and verify knob counts and net line delta against the plan's base.
- **Files touched:** `crates/svet-render/src/frame/settings/hooks.rs`, `crates/svet-render/src/shaders/store_read.wgsl`, `crates/svet-render/src/shaders/walk.wgsl`, `apps/flythrough/src/`, `docs/flythrough.md`.
- **Done when:** `--light-hooks skygradoff` is refused; `node scripts/check-budgets.mjs` matches the plan's base counts; Phase 3's GPU tests pass; `node scripts/loc.mjs` net delta against base is logged in `docs/plans/logs/0143.md`.

### Phase 5: The tip's readings
- **Owner skill:** dev
- **What:** Record one RTX batch against `docs/nfr.md` section 2's Denoise and Primary rays lines and one RENOIR night batch (Portable and Floor, forest and ruins, tip and `--sky-normal face`) for the Portable default question.
- **Files touched:** `docs/nfr.md`, `docs/nfr/02-frame-budget.md`, `docs/plans/logs/0143.md`.
- **Done when:** RTX: Floor forest, hills, ruins and cave, plus High forest, `gpu:temporal`, `gpu:hit`, `a-trous` and GPU sum (`--settle-far`), recorded beside section 2's Denoise and Primary rays lines with machine and commit. RENOIR night batch (may run post-close-review start): Portable and Floor, forest and ruins (`--settle-far`, one still each), comparing tip and `--sky-normal face`, with no bar and no High/Rich cell.

## Data shapes

```wgsl
// illustrative, Phase 1: 6 countOneBits ops over packed 27-bit brick neighborhood mask
// bit index = (dx + 1) + 3 * (dy + 1) + 9 * (dz + 1), in 0..27
let gx = i32(countOneBits(m & 0x04924924u)) - i32(countOneBits(m & 0x01249249u));
let gy = i32(countOneBits(m & 0x071c71c0u)) - i32(countOneBits(m & 0x00038e38u));
let gz = i32(countOneBits(m & 0x07fc0000u)) - i32(countOneBits(m & 0x000001ffu));

// illustrative, C1: gradient sums in -9..=9 packed in 13 bits (19^3 = 6859)
fn gradient_code(g: vec3<i32>) -> u32 {
    let b = vec3<u32>(g + 9);
    return b.x + 19u * (b.y + 19u * b.z);
}
```

## Budgets

- `docs/nfr.md` section 2, **Denoise** at Floor (`2.0 ms`; currently `3.31–3.43 ms` outdoors on RTX, `21.8–32.4 ms` `temporal` on RENOIR) and **Primary rays** (`3.0 ms`):
  - Expected: `gpu:hit` drops on far/high-altitude views from skipping overwritten `surface_normal` calls; `gpu:temporal` drops outdoors on RTX from `countOneBits` + C1/C2 and improves occupancy on 64-wide RENOIR wavefronts after dropping 23-scalar `var<private> walk: Walk`. Measured in Phase 5.
- `docs/nfr.md` section 3, **Memory**: C2 adds 0 B; C1 fits in free `hit_info` flag bits if 8+5 bits pack cleanly or else uses a fifth target only if within `wgpu::Limits` (verified in Phase 2).

## Risks & open questions

- **C1 interaction with Phase 1's lazy `hit` normal:** Under C1, computing `gradient27_normal` on every near world hit in `hit.wgsl` would undo Phase 1's skip on near-map terrain hits; Phase 2's `H` measurement quantifies that exact `gpu:hit` trade-off so C1 wins only when `G - H` beats C2 cleanly.
- **Fixing `0 < w < 1` `mix(nf, s, w)` in `hit.wgsl`:** `hit.wgsl:321` previously computed `mix(n, s, w)` where `n` had already blended `nf` toward `g` by `w`, contradicting `:299`. Replacing `n` with `nf` fixes the double-blend and avoids calling `surface_normal` across the entire near-map domain (`w > 0`).
- **C2 and non-full neighbour bricks:** Uniform, absent or LOD neighbour bricks carry no full-detail mask words; C2 answers whole-brick occupancy (`0` or `0x1ff` per face/layer) for uniform solid/air bricks and falls back to `occupancy` lookups only for LOD records.
- **File-size caps:** `temporal.wgsl` (`790` lines), `store_read.wgsl` (`567`), `walk.wgsl` (`988`), `hit.wgsl` (`329`), and `frame/pipelines.rs` (`1,158` — keep edits there net-neutral!) all sit under the 1,200-line cap.
- **Determinism & threading:** `svet-render` WGSL only; no CPU simulation or threading changes.

## What this plan does NOT do

- Change any profile's default `sky_normal` (`smoothed` stays default; Portable's `--sky-normal face` question waits on Phase 5's RENOIR night reading).
- Cut `temporal.wgsl`'s `!rec.found` sky early-out, lazy `store_key_visibility` / `column_estimate`, duplicate `store` SSBO walks, `composite` `open_cam`, `mirror.wgsl` shard multiply-high, or `atrous`/`bloom`/`fsr2` passes (all assigned to Audit Unit D immediately after this plan on the GPU lock).

## What this removes

- Eager discarded `surface_normal` (`gradient27_normal`) evaluations in `hit.wgsl` where `window_term_normal` overwrites the normal, and the 27-iteration float stencil loop in `walk.wgsl`.
- `WALK_WGSL` (`var<private> walk: Walk`) and `ENTITY_WGSL` from `P_TEMPORAL` and `P_TEMPORAL_COUNTING` in `frame/pipelines.rs`.
- The two temporary `--light-hooks` switches (`skygradoff`, `skydirsoff`), in Phase 4.
- Under C1: `gradient27_normal` calls in `sky_baked_term`; under C2: the 26-lookup fallback for border voxels surrounded by resident full or uniform bricks.

**Knob growth:** none. The spike's two `--light-hooks` names are values of an existing flag on `LightHooks` and leave in Phase 4.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-17 | architect | 1–5 | Folded 2026-12-17 deep-audit Unit C (on the owner's audit sequence): added Phase 1 for lazy `window_term_normal` (`mix(nf, s, w)`) and 6x `countOneBits` `gradient27_normal`, dropped `WALK_WGSL`'s private `Walk` and `ENTITY_WGSL` from `temporal` in Phase 3, and refreshed `temporal.wgsl`/`store_read.wgsl` paths to current `main`. |
| 2026-12-18 | architect | 3 | Locked Phase 3 onto **C2** (stateless cross-brick border mask assembly in `mirror.wgsl` + `same_thing` in `hitrec.wgsl` + `prev_world` in `pair.wgsl`, taken on the recommendation, orchestrator, 2026-12-18): Phase 2 verified no lossless 13-bit slot exists across `hit_info` (8 free flag bits; `info.z` is full `u16` `MaterialId`), `hit_pos` or `transmit`, a 5th storage texture exceeds `wgpu::Limits::default().max_storage_textures_per_shader_stage == 4` (+4.15 MB VRAM), `--look gradient27` understated C1's `H` by skipping `window_term_normal`'s `lit_read`, and `56.6-57.9%` of near hits sit on brick borders (`0`/`7`) where C2 (0 B VRAM, 0 limit raises, avg `1.97` bricks/hit) accelerates `temporal`, `hit`, `sky_light` and `bake` alike without loosening Phase 3's timing bar. |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Lazy `hit` `surface_normal` and `countOneBits` `gradient27_normal` | dev | done (all `gpu_walk`, `gpu_bake`, `gpu_far_field`, `gpu_look`, `gpu_outdoor_golden` pass unchanged; RTX Floor ABBA logged in `docs/plans/logs/0143.md`) |
| 2: The spike: where the remaining sky term's time goes | dev | done (RTX Floor spike logged in `docs/plans/logs/0143.md`; decision rule picks C1 with `hit_info` bit-budget & `H` caveats noted for Phase 3) |
| 3: Carrier C2 (cross-brick border masks) and dropping `Walk` from `temporal` | dev | done (`P_TEMPORAL`/`P_TEMPORAL_COUNTING` drop `WALK_WGSL` & `ENTITY_WGSL`; all 512 coordinates + cross-brick neighbour kinds match lookup bit-for-bit on RTX & lavapipe; goldens unchanged; RTX Floor ABBA `temporal + hit` `-0.391..-0.616 ms` forest, `-0.713..-0.753 ms` ruins, `-0.154..-0.160 ms` cave in `docs/plans/logs/0143.md`) |
| 4: Removals and the docs | dev | done (`skygradoff`/`skydirsoff` removed and refused; shader headers & `docs/flythrough.md` updated; `check-budgets.mjs` 187/188 flags unchanged; `ci-cheap.mjs` 20/20; all 86 Phase 3 RTX GPU tests pass; `loc.mjs` delta logged in `docs/plans/logs/0143.md`) |
| 5: The tip's readings | dev | done (RTX Floor/High tip batch at merged tip `e20cd213` recorded in `docs/nfr.md` §2, `docs/nfr/02-frame-budget.md`, and `docs/plans/logs/0143.md`; 8 RADV night cells queued in `.git/svet-night-queue`) |

### Notes

- **Phase 3 deviations (same crate `svet-render`, no bar/API/ADR change):**
  - Moved `entity_data` (group 0 binding 15), `override ENTITIES`, `ENTITY_SLOT_MASK`, `ENTITY_RECORD_BITS`, `entity_f`/`entity_row`/`entity_xform`, `entity_moved`, `prev_world`, and `same_thing` from `crates/svet-render/src/shaders/entity.wgsl` into `hitrec.wgsl` (and pointed `crates/svet-render/src/entities/mod.rs`'s `the_shader_reads_the_slot_bits_the_mirror_packs` at `hitrec.wgsl`) instead of duplicating `prev_world`/`entity_moved` in `pair.wgsl`, because `no_wgsl_function_is_defined_in_two_shader_files` (`frame/compose.rs`) forbids defining any WGSL function in two files and `shade.wgsl`/`fsr2/input.wgsl` call `entity_moved`/`prev_world` without `pair.wgsl`; `far_sun` leaves binding 15 unreferenced (`gpu_far_field` passes).
  - Used `floor_div(..., 8)` / `floor_div(..., 64)` in `mirror.wgsl` (NVIDIA Vulkan 615.78.08 `_nv002nvvm` SIGSEGVed on `vec3<i32> >> vec3<u32>(3u)`) and merged `surface_normal`'s two `gradient27_normal` call sites into one in `walk.wgsl`.
  - Added `temporal_links_neither_walk_nor_entity` in `crates/svet-render/src/frame/compose.rs` (outside `Files touched`, same crate).

### Close triggers

- **Public API changed:** none
- **Budget readings:** `docs/nfr.md` section 2 (Denoise and Primary rays on RTX 3080 Laptop at `e20cd213`: Floor Denoise 1.237 forest, 1.304 hills, 1.349 ruins, 0.482 cave; High forest 3.606; 8 RADV Portable/Floor cells queued in `.git/svet-night-queue`)
- **Tip check:** exit 0 at `e20cd213` (narrowed `lane.sh phase`, workspace clippy with CI features, `cargo fmt --all --check`, `cargo deny check`, `ci-cheap.mjs` 20/20)
- **Outstanding `human` phases:** none

### Close review (2026-12-18, fresh session)

- **Verdict:** CLOSED — zero blocking findings, zero major findings, zero knob growth (`check-budgets.mjs`: `187/188` flags, `84/84` settings rows, `31/31` Lighting, `11/11` AutoExposure).
- **Gates (merged tip `8997d6fb`, lavapipe unless noted):** `--profile gate` `2156/2156` passed (`329` skipped, `1986.2 s`); `--profile gate --sole --since main` `7/7` passed; `--doc` `21/21` passed (`2` ignored); `svet-render` area soak (`gpu_walk` + `gpu_sun`) `10/10` passed; RTX `gpu_walk` + `gpu_shader_portability` `11/11` passed (`12.6 s`); `clippy --workspace --all-targets --features flythrough/wasm,flythrough/profiler,flythrough/far-read -- -D warnings`, `fmt --check`, `cargo deny check`, and `ci-cheap.mjs` `20/20` passed.
- **Line delta (`main..HEAD` under `crates/` + `apps/`):** 14 files, `+561 / -248` (`+313` net: `+178` test lines, `+135` shader/Rust/comment lines); `loc.mjs` workspace functional `166,357` (`svet-render`: `44,467` Rust code, `20,754` Rust test, `8,633` WGSL).
- **Post-merge batch:** 8 RADV RENOIR cells (`radv-{portable,floor}-{forest,ruins}-{tip,face}`) queued in `.git/svet-night-queue` on `live/bin/flythrough-p5` (`e20cd213`).

## Followups

- Audit Unit D (`temporal.wgsl` `!rec.found` sky early-out, lazy `store_key_visibility` and `column_estimate`, shared 2x2 store directory reads, `composite`/`fsr2`/`atrous`/`bloom`/`far_raster` lossless cuts).
