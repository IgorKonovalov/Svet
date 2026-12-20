# 0156: Unified 3D sun walk and static normals

> **Status:** in-progress, 2026-12-19
> **Created:** 2026-12-19
> **Milestone:** M10 in `docs/roadmap.md`
> **Related ADRs:** ADR-0122, ADR-0027, ADR-0042, ADR-0079, ADR-0084, ADR-0112
> **Runs:** Phase 1 spike runs beside Plan 0155 Phase 1 after Plan 0153 closes; Phases 2–5 land before Plan 0155 Phases 2–3

## TL;DR

Replace the 2D heightfield `KeyFar::Column` horizon walk and stateful `SunTerms` tile cache (`near_store` + `level_store`) with one stateless 1-ray center-of-disc 3D hierarchical sun walk across near bricks and clip levels `1..3` ([ADR-0122](../adrs/0122-direct-sun-shadows-are-a-unified-3d-hierarchical-walk-with-sun-invariant-prefiltered-normals.md)), decoupling prefiltered far surface normals so they never invalidate with sun movement. Giant trunks under crowns, canyon arches, lake shadows and roofed stained-glass church naves receive true 3D direct sun shadows with seamless `switch_t[0]` parity, reclaiming `~80–136 MiB` VRAM and `5` `Lighting` fields.

## Context & decision

As established in [`2026-12-19-near-far-lighting-architecture.md`](../reviews/2026-12-19-near-far-lighting-architecture.md) (owner answers `1a–5a`) and [ADR-0122](../adrs/0122-direct-sun-shadows-are-a-unified-3d-hierarchical-walk-with-sun-invariant-prefiltered-normals.md), 2D column-top shadows permanently black out giant trunks beneath canopies, canyon overhangs and roofed windows while causing load lag, night `FAR_WALK` overhead, stepped-wall horizon streaks and ruins-lake shadow bands. Phase 1 runs the measured RTX 3080 and RADV RENOIR escalation spike (`16 / 32 / 64`-voxel coarse-brick handoff and `--pan 4` shimmer check) before Phases 2–3 land the unified 3D walk (plus `Portable` half-res bilateral sun visibility if needed) and retire `SunTerms`.

## Implementation phases

### Phase 1: Hierarchical 3D sun-walk timing and shimmer spike
- **Owner skill:** dev
- **What:** Prototype the 1-ray center-of-disc 3D hierarchical sun walk (`level 0 -> 1 -> 2 -> 3` over resident 1-bit clip masks) at `16 / 32 / 64`-voxel coarse-brick escalation distances, logging RTX 3080 (`Floor`, `High`) and RADV RENOIR (`Portable`) timings and `--pan 4` shimmer in `docs/plans/logs/0156.md`.
- **Files touched:** `crates/svet-render/src/shaders/sky_light.wgsl`, `crates/svet-render/src/shaders/light.wgsl`, `docs/plans/logs/0156.md`
- **Done when:** `docs/plans/logs/0156.md` records `gpu:light`, `gpu:temporal` and total GPU ms on RTX 3080 (`Floor`, `High`) and RADV RENOIR (`Portable`) across `ruins` (`canyon`, `lake`) and grown `woods` (`vista`), `--pan 4` ridge shimmer vs `level_store`, and whether `Portable` clears `<= 33.3 ms` at full res or activates the `Portable` half-res bilateral visibility path.

### Phase 2: Unified near-and-far 3D sun walk in `light.wgsl`
- **Owner skill:** dev
- **What:** Land the picked 3D hierarchical sun walk (`level 0..3`, honouring `walk.saw_translucent` and `STYLE_ABSORB` foliage, plus the `Portable`-only half-res depth/normal bilateral upsample if triggered by Phase 1) and verify true 3D shadows under crowns, arches and lake cliffs.
- **Files touched:** `crates/svet-render/src/shaders/walk.wgsl`, `crates/svet-render/src/shaders/sky_light.wgsl`, `crates/svet-render/src/shaders/light.wgsl`, `crates/svet-render/src/shaders/temporal.wgsl`, `crates/svet-render/src/frame/pipelines.rs`, `crates/svet-render/tests/gpu_sun.rs`, `apps/flythrough/tests/gpu_far_field/sun.rs`
- **Done when:** In `gpu_sun` (`< 7 s` on lavapipe), a trunk or floor beneath a solid overhang/arch receives direct slant sunlight (`>= 0.85` visibility on lit pixels, `<= 0.02` in shadow) with `< 3 %` luminance jump across `switch_t[0]`; in `gpu_far_field` (`< 9 s` on lavapipe), a level-1 arch and canyon cliff cast matching 3D shadows with zero azimuth lake-band strips.

### Phase 3: Static prefiltered far normals and `SunTerms` retirement
- **Owner skill:** dev
- **What:** Decouple footprint-filtered far normals from sun direction, delete `SunTerms` shadow invalidation, `near_store`, `FAR_WALK` hit-pipeline switching, `KeyFar::Column`/`Baked`, `KeyFarMix`, `KeyCover` and `FarSunStep`, and lower `scripts/budgets.json` caps accordingly.
- **Files touched:** `crates/svet-render/src/frame/far_sun.rs`, `crates/svet-render/src/frame/marcher.rs`, `crates/svet-render/src/frame/encode.rs`, `crates/svet-render/src/frame/settings/sky_light.rs`, `crates/svet-render/src/gpu_world/columns.rs`, `crates/svet-render/src/shaders/far_sun.wgsl`, `crates/svet-render/src/shaders/sun_term.wgsl`, `crates/svet-render/src/shaders/hit.wgsl`, `apps/flythrough/src/cli/`, `scripts/budgets.json`
- **Done when:** Moving the sun across 60 degrees triggers `0` far-normal or tile-compute dispatches (`gpu_sun`, `< 5 s` on lavapipe); `Marcher` has no `FAR_WALK` pipeline arm (eliminating night `FAR_WALK` register overhead); `GpuWorld` VRAM drops by `>= 80 MiB` on `outdoor`/`ruins`; and `check-budgets.mjs` exits 0 with lowered `Lighting` and settings caps.

### Phase 4: Owner window on grown woods, canyon arches and lake shadows
- **Owner skill:** human
- **What:** Rehearse a comparison sheet and fly one live Linux window across grown woods (`--tree-form grown --woods sizes --spawn vista`), `--source ruins` (`canyon`, `cliff`, `lake`), and `--source outdoor --castle` cycling `F4` and sun elevation.
- **Files touched:** `docs/plans/logs/0156.md`
- **Done when:** The owner confirms giant trunks under crowns receive natural dappled sun without `switch_t[0]` flips, ruins lake shadow strips and distant wall streaks are gone, and shadow edges read cleanly across all `F4` profiles without shimmer.

### Phase 5: Re-bless sun goldens, accept ADR-0122 and record NFR readings
- **Owner skill:** dev
- **What:** Accept ADR-0122, re-bless moved `gpu_sun`, `gpu_far_field` and `gpu_outdoor_golden` baselines on lavapipe, and record RTX 3080 ABBA and RADV RENOIR NFR §2 and §3 readings in `docs/nfr.md`.
- **Files touched:** `docs/adrs/0122-direct-sun-shadows-are-a-unified-3d-hierarchical-walk-with-sun-invariant-prefiltered-normals.md`, `docs/adrs/README.md`, `crates/svet-render/tests/goldens/`, `apps/flythrough/tests/goldens/`, `docs/nfr.md`, `docs/nfr/02-frame-budget.md`, `docs/nfr/03-memory.md`, `docs/plans/logs/0156.md`
- **Done when:** Workspace gate (`SVET_REQUIRE_SOFTWARE_ADAPTER=1`) and `ci-cheap.mjs` (20/20) exit 0; RTX 3080 Floor `gpu:light` meets `<= 4.0 ms` and Denoise meets `<= 2.0 ms`; RENOIR Portable meets `<= 33.3 ms` settled; and `loc.mjs` confirms net functional LOC reduction (`>= 1,000` lines removed).

## Data shapes

```wgsl
// illustrative: hierarchical 3D sun ray stepping near bricks -> coarse 8^3 -> clip levels 1..3
fn sun_visibility_3d(origin: vec3<f32>, sun_dir: vec3<f32>, pixel_fp: f32) -> vec3<f32>
```

## Budgets

- **`docs/nfr.md` §2 Lighting (`<= 4.0 ms` RTX Floor) & Portable (`<= 33.3 ms` RENOIR):** Measured via 2-pair interleaved ABBA (`--settle-far --frames 600 --profiler-dump`) on RTX 3080 (`Floor`, `High`) and RADV RENOIR (`Portable`, `Floor`) across forest, hills and ruins.
- **`docs/nfr.md` §3 Memory:** Saves `~80–136 MiB` VRAM by retiring `near_store` and sun-dependent `Rgba32Uint` `SunTerms` layers.

## Risks & open questions

- **Sub-voxel self-shadowing across level boundaries:** Bias ray start along the geometric face normal `nf` scaled by `max(1.0, cell_size)` at each clip-level handoff so grazing sunlit slopes do not self-acne.
- **RENOIR `Portable` bandwidth:** Protected by Phase 1's `16 / 32 / 64`-voxel coarse-8^3 escalation measurement and the pre-approved `Portable` half-res bilateral visibility fallback (owner answer `4a`).

## What this plan does NOT do

- Does not add soft distance-dependent sun penumbrae (owner answer `5a`; deferred unless Phase 4 asks).
- Does not replace `LightStore` baked diffuse sky or emissive records (`ADR-0046`, `ADR-0070`).

## What this removes

- Removes `SunTerms` sun-angle shadow invalidation, `near_store`, `Marcher`'s `FAR_WALK` hit-pipeline arm, `bake::bake_key_of` baked sun-ray path, `KeyFar`, `KeyFarMix`, `KeyCover`, `FarSunStep`, and their CLI flags (`~1,800–2,500` LOC).

**Knob growth:** `-4` flags, `-5` render settings rows, `-5` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Hierarchical 3D sun-walk timing and shimmer spike | dev | done |
| 2: Unified near-and-far 3D sun walk in `light.wgsl` | dev | done |
| 3: Static prefiltered far normals and `SunTerms` retirement | dev | done |
| 4: Owner window on grown woods, canyon arches and lake shadows | human | not started |
| 5: Re-bless sun goldens, accept ADR-0122 and record NFR readings | dev | not started |

### Notes

- Phase 1 prototype touched `walk.wgsl`, `shade.wgsl` and `temporal.wgsl` in `svet-render` in addition to `sky_light.wgsl` to measure the full 3D sun walk end-to-end (`docs/plans/logs/0156.md`). Picked `32`-voxel coarse-brick escalation (`SUN_3D_ESCALATE_T = 32.0`); RADV RENOIR `Portable` missed `<= 33.3 ms` wall p50 at full res (`woods` `34.45 ms`, `lake` `35.07 ms`), activating owner answer `4a` (`Portable`-only half-res bilateral sun visibility) for Phase 2.
- Phase 2 landed the 32-voxel hierarchical 3D sun walk plus `sun_half.wgsl` + depth/normal bilateral upsample gated on `Portable` (`+0` knobs). RADV RENOIR `Portable` now clears `<= 33.3 ms` settled across `ruins canyon` (`25.47 ms`), `ruins lake` (`25.67 ms`), and `woods sizes vista` (`31.82 ms`).
- Phase 3 decoupled `level_store` (`Rgba32Uint -> Rg32Uint` with even-span `STORE_AXIS_M = 15.0` normal packing) from sun direction (`0` far-normal dispatches across 60° sun turn), deleted `near_store`, `Marcher`'s `FAR_WALK` arm, `bake::bake_key_of`, `Penumbra`, `KeyFar`, `KeyFarMix`, `KeyCover`, `Lighting::key_step` and their 4 CLI flags (`-97.81 MiB` `GpuWorld` VRAM on `outdoor`/`ruins`, `-4,242` net lines vs `main`, `scripts/budgets.json` lowered and passing).

### Close triggers

- **Public API changed:** `svet_render::settings` retired `KeyFar`, `KeyFarMix`, `KeyCover`, `FarSunStep`
- **Budget readings:** `docs/nfr.md` §2 Lighting/Denoise and §3 VRAM on RTX 3080 and RADV RENOIR
- **Tip check:** pending
- **Outstanding `human` phases:** Phase 4

## Followups
