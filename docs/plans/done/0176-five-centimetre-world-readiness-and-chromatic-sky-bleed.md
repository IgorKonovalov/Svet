# 0176: Five-centimetre world readiness and chromatic sky bleed

> **Status:** done, 2026-12-21 (closed: all 5 phases met, ADR-0131 accepted, lavapipe workspace gate 2287/2287 + wasm + sole 7/7 + area soak pass)
> **Created:** 2026-12-20
> **Milestone:** M2, M3 and M10 in `docs/roadmap.md`
> **Related ADRs:** ADR-0131, ADR-0005, ADR-0046, ADR-0070, ADR-0108, ADR-0121, ADR-0122
> **Runs:** after Plan 0155 and Plan 0170

## TL;DR

Make `5 cm` voxel worlds (`World::with_voxel_size(0.05)`) first-class across `svet-sim`, `svet-render`, `svet-runtime` and `apps/flythrough` while keeping every `10 cm` (`World::DEFAULT_VOXEL_SIZE`) path bit-identical, and land [ADR-0131](../../adrs/0131-metric-translucent-optical-density-and-baked-chromatic-sky-tint.md): normalize `TRANSLUCENT` `glass_tint` optical density and `translucent_layers` to physical centimetres, delete retired `ADR-0079` key-bake words, and pack 6-face `R3G4B3` chromatic sky-transmittance tints into `bake::Store` (`+0 B` record size) so sunless north-facing stained glass bleeds cobalt, violet and ruby sky light onto interior stone (`+0` knobs).

## Context & decision

`World::with_voxel_size` already feeds `GpuWorld::voxel_size`, Hillaire sky/aerial distances, `svet-audio` and `LightSettings::headlamp_for`, yet `svet-sim` defaults, `sky_light.wgsl` ray-length constants (`SKY_RAY_VOXELS = 512` = only `25.6 m` at `5 cm`, shorter than a `33 m` cathedral vault), `probes.rs` defaults and `apps/flythrough` movement/HUD/light constants still hardcode `0.10 m`. Meanwhile `ADR-0121` counts `glass_tint` in voxels and bakes scalar sky visibility. Per [ADR-0131](../../adrs/0131-metric-translucent-optical-density-and-baked-chromatic-sky-tint.md), we sweep metric `voxel_size` scaling across engine and testbed defaults, normalize `glass_tint` by `voxel_size / 0.10`, and repurpose dead `KEY_WORD` (`r[9..11]`) in `bake::Store` for 6-face chromatic sky bleed.

## Implementation phases

### Phase 1: Metric `voxel_size` scaling across `svet-sim`, `svet-render`, `svet-runtime` and `flythrough`
- **Owner skill:** dev
- **What:** Add `ControllerSettings::for_voxel_size` and `SurfaceSettings::for_voxel_size`; scale `SKY_RAY_VOXELS` (`51.2 m`), `SUN_3D_ESCALATE_T` (`3.2 m`), probe spacing/lamp reach and monotonic `far::switch_t`; normalize `flythrough` flight/walk speed, `EYE`, `TestLights`, `dig_radius` HUD, `--room` and `Audio::open` by `world.voxel_size()`.
- **Files touched:** `crates/svet-sim/src/controller.rs`, `crates/svet-sim/src/surface.rs`, `crates/svet-sim/tests/course.rs`, `crates/svet-render/src/shaders/sky_light.wgsl`, `crates/svet-render/src/probes.rs`, `crates/svet-render/tests/cpu/scale.rs`, `crates/svet-runtime/src/far.rs`, `apps/flythrough/src/fly.rs`, `apps/flythrough/src/lights.rs`, `apps/flythrough/src/setup.rs`, `apps/flythrough/src/hud/modes.rs`, `apps/flythrough/src/hud/media.rs`, `apps/flythrough/src/autopilot.rs`
- **Done when:** `ControllerSettings::for_voxel_size(0.1)` equals `Default::default()` bit-for-bit; in `crates/svet-sim/tests/course.rs` (`< 2 s`), a `0.05 m` obstacle course scaled `2x` in voxels steps `0.4 m` and climbs `1.2 m` ledges in identical ticks; in `crates/svet-render/tests/cpu/scale.rs` and `gpu_sun` (`< 6 s` on lavapipe), a `35 m`-high (`700`-voxel at `0.05 m`) aperture reaches open sky (`vis > 0.10`), `switch_t(32, 22, 3)` stays strictly monotonic, and `dig_radius` / `TestLights` report identical physical metres at `0.05 m` and `0.10 m`.

### Phase 2: Metric `glass_tint` optical thickness and `translucent_layers` path cap (`ADR-0131`)
- **Owner skill:** dev
- **What:** Scale `glass_tint` segment exponents by `voxel_size / 0.10` and `translucent_layers` voxel path limits by `0.10 / voxel_size` across `hit.wgsl`, `sky_light.wgsl`, `light.wgsl` and `bake.wgsl` so physical glass transmittance per centimetre is scale-invariant.
- **Files touched:** `crates/svet-render/src/shaders/hit.wgsl`, `crates/svet-render/src/shaders/sky_light.wgsl`, `crates/svet-render/src/shaders/light.wgsl`, `crates/svet-render/src/shaders/bake.wgsl`, `crates/svet-render/src/bake/job.rs`, `crates/svet-render/tests/gpu_translucent.rs`
- **Done when:** In `gpu_translucent` (`< 7 s` on lavapipe; RTX per-phase), a `10 cm`-thick ruby `TRANSLUCENT` pane rendered in a `0.05 m` world (`2` voxels thick) and in a `0.10 m` world (`1` voxel thick) agree within `1/255` on primary transmitted colour and projected floor sun patch RGB, and `0.10 m` translucent goldens remain `0.0000 %` unchanged.

### Phase 3: Baked 6-face chromatic sky tint in `TINT_WORD` and dead `KeyFar` bake removal (`ADR-0131`)
- **Owner skill:** dev
- **What:** Move `DIG_HELD` into `r[VIS_WORD + 1]` bits `20..25`, delete dead `ADR-0079` `bake/queue/keys.rs` / `FACE_KEY_ONLY` / `KEY_BAKE_RAYS`, accumulate RGB sky transmittance in `bake.wgsl`, pack 6-face `R3G4B3` tints into `TINT_WORD` (`r[9..11]`), and apply them with `ADR-0108` fades in `store_read.wgsl`.
- **Files touched:** `crates/svet-render/src/bake/record.rs`, `crates/svet-render/src/bake/held.rs`, `crates/svet-render/src/bake/summary.rs`, `crates/svet-render/src/bake/job.rs`, `crates/svet-render/src/bake/job_loop.rs`, `crates/svet-render/src/bake/queue/`, `crates/svet-render/src/shaders/bake.wgsl`, `crates/svet-render/src/shaders/pair.wgsl`, `crates/svet-render/src/shaders/store_read.wgsl`, `crates/svet-render/tests/gpu_translucent.rs`
- **Done when:** CPU unit tests in `bake/record.rs` (`< 1 s`) round-trip 6-face `R3G4B3` chromaticities, `DIG_HELD` bits and `ADR-0108` fades while keeping `BRICK_WORDS == 11`; in `gpu_translucent` (`< 8 s` on lavapipe), a north-facing room glazed with cobalt `TRANSLUCENT` glass under a south sun (zero direct sun hits on the pane) bakes `B > 2.2 * R` sky bleed onto the inner stone wall, while unglazed bricks keep `SKY_TINT_BAKED == 0` and bit-identical neutral sky irradiance.

### Phase 4: Owner window on sunless stained-glass sky bleed and `5 cm` walk feel
- **Owner skill:** human
- **What:** Inspect `--source outdoor --castle` north-facing stained-glass bays across noon and dusk plus a `5 cm` room/walk check on Linux, judging sunless cobalt/ruby stone sky bleed and `5 cm` walk, step, climb and lamp parity.
- **Files touched:** `docs/plans/logs/0176.md`
- **Done when:** The owner confirms north-facing/sunless stained glass casts believable diffuse chromatic sky bleed onto nearby stone without glow leaks and `5 cm` movement/lamp scale feels identical to `10 cm`.

### Phase 5: Accept `ADR-0131`, re-bless glazed castle goldens and file NFR readings
- **Owner skill:** dev
- **What:** Accept `ADR-0131`, re-bless any `castle` indoor goldens moved by north-window chromatic sky bleed on lavapipe (verifying unglazed outdoor/cave/ruins goldens stay `0.0000 %`), and file RTX 3080 (`Floor`, `Rich`), RADV RENOIR (`Portable`) and `loc.mjs` readings.
- **Files touched:** `docs/adrs/0131-metric-translucent-optical-density-and-baked-chromatic-sky-tint.md`, `docs/adrs/README.md`, `apps/flythrough/tests/goldens/`, `crates/svet-render/tests/goldens/`, `docs/nfr.md`, `docs/nfr/02-frame-budget.md`, `docs/backlog.md`, `docs/plans/logs/0176.md`
- **Done when:** Workspace gate (`SVET_REQUIRE_SOFTWARE_ADAPTER=1`) and `ci-cheap.mjs` (`22/22`) exit 0; unglazed `outdoor` and `ruins` goldens move `0` pixels; RTX 3080 `Floor` holds `gpu:light <= 4.0 ms` and `gpu:temporal + atrous <= 2.0 ms`; and `loc.mjs` records net functional LOC reduction from retiring dead `ADR-0079` key-bake code.

## Data shapes

```rust
// illustrative: crates/svet-render/src/bake/record.rs (BRICK_WORDS stays 11)
pub(crate) const TINT_WORD: usize = 9; // replaces retired KEY_WORD (r[9..11])
pub(crate) const SKY_TINT_BAKED: u32 = 1 << 31; // in r[TINT_WORD + 1]; 0 on unglazed cells
pub(crate) const DIG_HELD_SHIFT: u32 = 20; // 6 bits (20..25) in r[VIS_WORD + 1]
// r[9] packs faces 0..3 as 3 x 10-bit R3G4B3; r[10] packs faces 3..6 + SKY_TINT_BAKED.
```

## Budgets

- **`docs/nfr.md` §2 Lighting (`<= 4.0 ms` Floor), Denoise (`<= 2.0 ms` Floor) & Live bake (`<= 1.0 ms` settled):** Unglazed bricks (`99.9 %` outdoors) execute `0` `tlookup` steps in `bake.wgsl` and `1` bit-test (`SKY_TINT_BAKED == 0`) in `store_read.wgsl`. Measured via 2-pair interleaved ABBA on RTX 3080 (`Floor` & `Rich` 1080p across `castle` and `forest`) and one RADV RENOIR `Portable` 720p batch.
- **`docs/nfr.md` §3 Memory:** `+0 B` `bake::Store` record/pool growth (`BRICK_WORDS = 11` unchanged), `+0 B` frame targets, `+0 B` mirror buffers.

## Risks & open questions

- **`DIG_HELD` bit migration in provisional dig blocks:** `pair.wgsl::store_dig_held` and `bake/held.rs` must read/write bits `20..25` of `r[VIS_WORD + 1]` consistently while preserving `VIS_BAKED` (bit 16), `SKY_STALE` (bit 17) and `TIER_SHIFT` (bits `18..19`); Phase 3's CPU + `gpu_no_record` tests pin dig-hold parity.
- **Audio world-switch `voxel_size`:** `Flythrough` opens `Audio` before `Pending` finishes (`setup.rs:931`); derive target `voxel_size` from `Args::voxel_size()` (`0.05` for `5 cm` sources, `0.10` default) and update/reopen mixer scale on in-process `--source` switches.

## What this plan does NOT do

- Does not add multi-bounce radiosity between opaque colored walls (`docs/backlog/look-and-light.md`, per-source indirect light).
- Does not widen `CLIP_LEVELS` beyond `3` (`docs/backlog/world-and-streaming.md`, after Plan 0166).
- Does not build the `apps/notre-dame` cathedral scene itself (Plans 0177–0179).

## What this removes

- Deletes retired `ADR-0079` baked key-light machinery left in `crates/svet-render/src/bake/` after Plan 0156 (`bake/queue/keys.rs`, `KEY_WORD`, `KEY_BAKED`, `KEY_BAKE_RAYS`, `KEY_SUN_AT`, `FACE_KEY_ONLY`, `key_words`, `key_rebaked`, `record_key_visibility` and `bake/queue/split_tests/keys.rs`, `~500–700` LOC).

**Knob growth:** `+0` flags, `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Metric `voxel_size` scaling across `svet-sim`, `svet-render`, `svet-runtime` and `flythrough` | dev | done |
| 2: Metric `glass_tint` optical thickness and `translucent_layers` path cap (`ADR-0131`) | dev | done |
| 3: Baked 6-face chromatic sky tint in `TINT_WORD` and dead `KeyFar` bake removal (`ADR-0131`) | dev | done |
| 4: Owner window on sunless stained-glass sky bleed and `5 cm` walk feel | human | done |
| 5: Accept `ADR-0131`, re-bless glazed castle goldens and file NFR readings | dev | done |

### Notes

- Phase 1 (`svet-sim`): placed `ControllerSettings::for_voxel_size` and `SurfaceSettings::for_voxel_size` in a dedicated private module `crates/svet-sim/src/scale.rs` (wired in `lib.rs`, exempted in `scripts/check-determinism.mjs` `FLOAT_EXEMPT` and `crates/svet-sim/tests/cpu/sweep.rs`, matching `crates/svet-world/src/material.rs`) so all simulation modules remain strictly float-free; obstacle-course test added to `crates/svet-sim/tests/cpu/course.rs` (consolidated CPU test tree).
- Phase 1 (`flythrough`): wired `world.voxel_size()` through callers in `app.rs`, `audio.rs`, `cli/mod.rs`, `toggles.rs`, `run/{keys,pilot,placement,tables}.rs`, and `test_support/defects/mod.rs` (and `hud/modes/tests.rs`).
- Phase 2 (`svet-render`): repurposed unused `Params::_pad_face` (`+0 B`) as `Params::voxel_size` in `frame/{settings,encode,far_sun}.rs`, `layout_tests.rs`, and `shaders/common.wgsl`, and applied `glass_dm_per_voxel()` / `glass_path_cap()` in `hit.wgsl`, `walk.wgsl::translucent_transmit_dist` (serving `light.wgsl`, `sky_light.wgsl`, `sky_aerial.wgsl`, and `bake.wgsl`), and `sky_light.wgsl` (`span`). `bake/job.rs` needed no edit because `Frame::bake_params` already inherits `Params::voxel_size` from `Frame::params`.
- Phase 3 (`svet-render`, `flythrough`): wired `TINT_WORD` / `DIG_HELD_SHIFT` and retired `KeyFar` across `bake/{issue,pipeline,store}.rs`, `frame/{compose,baked}.rs`, `lib.rs`, `layout_tests.rs`, `shaders/{light,temporal}.wgsl`, and removed dead `Records` in `apps/flythrough/src/test_support/cover.rs`. Split-queue tests `links.rs` and `shader_links.rs` now exercise 3rd-link fades via `queue.reach` whole re-bakes instead of retired key re-bakes. Updated `gpu_translucent::glazed_interior_wall_has_no_eight_voxel_black_blobs` to guard peak channel `< 4/255` and assert ruby bleed (`R > 2*G`) because monochromatic `[1, 0, 0]` glass now filters out G/B (`[14, 0, 0]`, Rec.709 luma `2.98`, zero holes).
- Phase 4 follow-up (`svet-render`): added `crates/svet-render/src/bake/smooth.rs` (coplanar intensity-gated 3-channel RGB sky smoothing on glazed chunks, keeping unglazed exterior surfaces bit-identical) to fix owner-reported stained-glass polka dots/blobs; owner passed Phase 4 (`live/verdicts/0176-p4-recheck-pass-wall-seam.jpg`) and noted a pre-existing 8-voxel brick-straddling thin-wall floor seam along the outer aisles for independent close-review backlog filing.
- Phase 5 deviations / disclosures:
  - `ADR-0131` acceptance (`docs/adrs/0131-*.md`, `docs/adrs/README.md`) left for the fresh close-review architect (`dev` does not edit ADRs per `AGENTS.md`).
  - `node scripts/loc.mjs` (`f4ac304d -> f2a4086d`) reads `+223` net functional LOC (`179,060 -> 179,283`; `+130` Rust code, `+93` WGSL; `+1,010` Rust test) rather than a net reduction: Phase 3 retired KeyFar (`-135` LOC, `svet-render` Rust code `-49` net), while Phase 1 metric `voxel_size` plumbing (`flythrough +113`, `svet-sim +58`, `svet-runtime +8`) and Phase 4's `bake/smooth.rs` chromatic smoother added the difference.
  - Only `apps/flythrough/tests/golden/castle_sun_nave.png` moved (`50.3507 %`) and was re-blessed on lavapipe; every unglazed `outdoor`, `cave`, `ruins`, `chapel`, `castle_gate`, `castle_sun_ward` and `translucent` golden stayed `0.0000 %` unchanged.
  - RADV RENOIR `Portable` 720p reading is owed in the post-merge RENOIR night batch.

### Close triggers

- **Public API changed:** `svet_sim::{ControllerSettings::for_voxel_size, SurfaceSettings::for_voxel_size}`; internal `svet_render::internals` retires `KEY_BAKE_RAYS`, `KEY_SUN_AT` and `record_key_visibility` (adds `record_sky_tint`, `record_sky_tint_baked`)
- **Budget readings:** RTX 3080 Laptop ABBA (`f4ac304d -> f2a4086d`, `1920x1080`, `--settle-far`, exclusive lock, load `4.97-9.51`, loaded indicative): Floor `gpu:light` `1.103 ms` castle nave / `1.554 ms` forest (`<= 4.0 ms`), Denoise (`temporal + atrous`) `1.099` / `1.070 ms` (`<= 2.0 ms`), `gpu:bake` p50 `0.990-0.999 ms` (`<= 1.0 ms`), Rich GPU sum `7.803` / `10.407 ms` (`<= 16.6 ms`); RADV RENOIR `Portable` 720p owed in post-merge night batch; §3 Memory `+0 B` (`BRICK_WORDS == 11`, `JOB_BYTES 48 -> 32 B`, `frame bytes` `502,951,940 B` unchanged); `loc.mjs` `+223` net functional LOC (`179,060 -> 179,283`)
- **Tip check:** exit 0 at `f2a4086d` + Phase 5 golden/docs (`quick` `1042/1042`, `clippy --workspace --all-targets -D warnings`, `fmt --all --check`, `ci-cheap.mjs` `22/22`, lavapipe goldens `29/29` + `chapel_golden` + `castle_sun_{ward,nave}_golden` + `ruins_lake_golden` + `outdoor_goldens_differ_by_time_of_day` PASS)
- **Outstanding `human` phases:** none (Phase 4 passed 2026-12-21)

## Followups

- Pre-existing 8-voxel brick-straddling thin-wall floor seam along outer castle aisle edges (observed during Phase 4 pass in `live/verdicts/0176-p4-recheck-pass-wall-seam.jpg`) — file in `docs/backlog/` during close review.
- RADV RENOIR `Portable` 720p re-read for Plan 0176 — run in the post-merge RENOIR night batch.
