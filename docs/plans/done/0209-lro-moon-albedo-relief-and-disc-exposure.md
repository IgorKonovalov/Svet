# 0209: LRO moon albedo, crater relief and disc exposure

> **Status:** done 2026-12-29 (shipped 5-mip 256x256 NASA LRO and procedural MoonMap in night_data, LOLA terminator crater relief, decoupled Night::moon_disc radiance and NightTint disc mask; +0 bindings, +0 knobs)
> **Created:** 2026-12-28
> **Milestone:** M10 in `docs/roadmap.md`
> **Related ADRs:** ADR-0148, ADR-0032
> **Runs:** beside or after Plan 0207 (disjoint in `night/`, touches 3 lines in `composite.wgsl` and `liquid.wgsl`)

## TL;DR

Replace Svet's `75x`-clipped `#FFFFFF` gyroid moon sticker with a 5-mip `256 x 256` orthographic lunar `(albedo_u8, height_u8)` hemisphere packed into `night_data` (`MoonMap::earth()` from US-public-domain NASA LRO WAC albedo + LOLA elevation, plus `MoonMap::generate(seed)` and `MoonMap::from_orthographic` for non-Earth worlds), decoupled eye-adapted `Night::moon_disc` surface radiance, celestial-north orientation, LOLA height-gradient terminator crater relief, and a moon-disc mask on Purkinje `NightTint` — reproducing both high-contrast full-moon Maria/Tycho rays and off-full terminator crater shadows with `+0` new GPU bindings and `+0` knob growth.

## Context & decision

Coupling moon-disc radiance to `sky.moon_e / Omega` blows the lit disc to `43..170` linear post-exposure HDR under artistic night exposure, clipping every lit pixel to `#FFFFFF` over a 3-sine gyroid with smooth sphere normals and blue `NightTint` bleed. We pack a mipmapped orthographic `(albedo, height)` `MoonMap` into `@group(2) @binding(17)` `night_data`, move lit-disc shading with LOLA terminator normals and optional `Night::moon_disc` radiance into `night.wgsl`, and mask `apply_night_tint` across the moon disc per [ADR-0148](../../adrs/0148-mipmapped-orthographic-moon-hemisphere-in-night-data-and-decoupled-disc-radiance.md).

## Implementation phases

### Phase 1: Packed LRO and procedural `MoonMap`, mip chain and terminator-relief shader
- **Owner skill:** dev
- **What:** Add `scripts/pack-moon-lro.mjs`, embed US-public-domain NASA LRO WAC/LOLA `moon_lro_256.bin` behind `MoonMap::{earth, generate, from_orthographic}` and `Frame::set_moon_map`, append its 5-mip `(albedo_u8, height_u8)` pyramid into `night_data`, and move `disc_of_lit` into `night.wgsl` with celestial-north orientation, height-gradient terminator normals, opposition-surge damping and optional `Night::moon_disc` radiance while retiring `sky.wgsl::lunar_maria`.
- **Files touched:** `scripts/pack-moon-lro.mjs`, `scripts/check-surface.mjs`, `crates/svet-render/assets/moon_lro_256.bin`, `crates/svet-render/src/night/mod.rs`, `crates/svet-render/src/night/moon.rs`, `crates/svet-render/src/frame/night.rs`, `crates/svet-render/src/{lib,settings,layout_tests}.rs`, `crates/svet-render/src/shaders/{sky,night,liquid}.wgsl`, `crates/svet-render/tests/cpu/surface.rs`, `crates/svet-render/tests/gpu_night.rs`, `dist/README-TESTER.txt`
- **Done when:**
  1. `MoonMap::earth()` decodes the embedded `256 x 256` LRO near-side hemisphere (`131,088 B` max with header + FNV-1a32 check, `5` mips `256..16` = `43,648` `u32` words / `174,592 B` VRAM; `+0 B` when `set_moon_map(None)`), `MoonMap::generate(seed)` is deterministic across calls and distinct across seeds, and `MoonMap::from_orthographic` rejects non-power-of-two, `< 16`, `> 512`, or mismatched-length inputs with typed `MoonMapError`.
  2. With `Night::moon_disc: None` and `maria: 0.0`, `gpu_night::lit_moon_matches_flat_at_full_phase_and_splits_at_quarter_with_finite_new_moon` holds full-phase flux parity vs `BodyLook::Flat` within `1e-5`.
  3. In `gpu_night::lro_moon_albedo_relief_and_fsr2_stability`: (a) at full moon (`alpha = 0`) with `MoonMap::earth()` and `Night::moon_disc: Some([0.056, 0.053, 0.049])`, interior disc (`r <= 0.85 R`) linear luminance `p90 / p10` is `>= 1.9x` and peak post-exposure (`ex = 16`) luminance lies in `[0.85, 1.45]`; (b) at quarter moon (`alpha = PI / 2`), terminator-band (`0.03 <= mu_l <= 0.28`) high-pass luminance RMS with `relief = 1.0` is `>= 1.45x` a same-batch `relief = 0.0` control while staying `<= 1.06x` at `alpha = 0`; (c) rotating `celestial_to_world` around the sightline rotates disc quadrant luminances without east-west mirroring, and across `16` FSR 2 `RenderScale::Two` jitter phases integrated moon-disc flux spread `(max - min) / mean` is `<= 4.0 %` (`0` `NaN`/`Inf`).

### Phase 2: Testbed warm-regolith moon wiring, `NightTint` disc mask, water reflection and goldens
- **Owner skill:** dev
- **What:** Upload `MoonMap::earth()` in `flythrough::night::configure_night_frame` with warm-buff `Night::moon_disc` radiance, attenuate `apply_night_tint` across moon-disc coverage in `composite.wgsl` so Purkinje blue tint never dyes lunar regolith, tune `Clock::default().moon_radius` to `2.0 deg` (`--moon-radius` unchanged), refresh `night_moon_quarter.png`, and add `night_moon_full_golden` in `gpu_night_golden`.
- **Files touched:** `crates/svet-render/src/shaders/{night,composite}.wgsl`, `crates/svet-render/tests/gpu_night.rs`, `apps/flythrough/src/daylight.rs`, `apps/flythrough/src/night.rs`, `apps/flythrough/src/cli/tests.rs`, `apps/flythrough/tests/gpu_night_golden.rs`, `apps/flythrough/tests/golden/night_moon_quarter.png`, `apps/flythrough/tests/golden/night_moon_full.png`, `docs/nfr.md`, `docs/nfr/02-frame-budget.md`, `docs/nfr/03-memory.md`
- **Done when:**
  1. `gpu_night::night_tint_preserves_warm_moon_disc_chromaticity`: under default `NightTint` (`strength = 0.42`, `hue = [0.68, 0.92, 1.48]`) and warm `Night::moon_disc` (`R > B`), lit interior moon-disc pixels preserve `R >= B * 0.98` after `composite` while dim background sky pixels shift cool (`B > R * 1.25`), and calm water (`sigma_wave == 0`) reflects the unclipped LRO disc with `0` `NaN`/`Inf`.
  2. `gpu_night_golden` (`night_moon_full_golden` + `night_moon_quarter_golden` + existing 2 goldens) passes on lavapipe in `<= 10 s` total; across lit interior pixels of `night_moon_full_golden`, `< 15 %` exceed `sRGB 248` and `sRGB` luma standard deviation is `>= 18.0`.
  3. Exclusive RTX 3080 Laptop 1080p ABBA reading on `ruins --shot lake --time 00:00` (`Floor` & `Rich`) logs `composite` delta `<= +0.05 ms` and settled `gpu frame <= 16.6 ms`, with `frame targets` reading `+0.17 MiB` active `MoonMap` (`~0.34 MiB` total `NightState`, `+0 B` in `cave` and `12:00`).

### Phase 3: Full-moon and twilight-gibbous live window check
- **Owner skill:** human
- **What:** Inspect the LRO full moon (`00:00`, `--moon-phase 0`) and twilight gibbous/quarter moon (`18:35` / `20:30`, `--moon-phase 35` and `90`) over `ruins --shot lake` and `notre-dame` in a live `1080p` window against the two reference photos for Maria contrast, Tycho rays, terminator crater relief, warm-vs-silver hue and default angular size.
- **Files touched:** `docs/plans/0209-lro-moon-albedo-relief-and-disc-exposure.md`, `docs/plans/logs/0209.md`
- **Done when:** Owner confirms in-window that full moon shows crisp unclipped Maria and Tycho ejecta rays, off-full / twilight phases show 3D terminator crater relief and natural warm-silver regolith against the blue night sky without blue `NightTint` bleed or FSR 2 shimmer, and the `2.0 deg` default radius feels balanced in flight.

## Data shapes

```rust
// illustrative (ADR-0148)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoonMap {
    base_res: u32,        // power-of-two in 16..=512 (256 for MoonMap::earth)
    packed_mips: Vec<u32>, // 2 texels/u32: u16 LE (albedo_u8 | (height_u8 << 8)) from base_res..16
}

impl MoonMap {
    pub fn earth() -> Self;
    pub fn generate(seed: u32) -> Self;
    pub fn from_orthographic(res: u32, texels: &[[u8; 2]]) -> Result<Self, MoonMapError>;
}

// Added to Night (crates/svet-render/src/night/mod.rs):
//   pub moon_disc: Option<[f32; 3]>, // None = physical E * T / Omega
//   pub moon_relief: f32,            // LOLA terminator normal strength (default 1.0)
```

## Budgets

- **`docs/nfr.md` §2 (`Upscale, tone map, post` -> `composite` / `liquid`):** expected `< +0.01 ms` on RTX 3080 Laptop 1080p (`Floor` & `Rich`, evaluated only inside `cover > 0` moon-disc pixels; `+0.00 ms` daylight/cave), read via exclusive ABBA `--headless --source ruins --shot lake --time 00:00 --render 1920x1080 --adapter NVIDIA --profile floor|rich`.
- **`docs/nfr.md` §3 (`Everything else in VRAM`):** `+174,608 B` (`+0.17 MiB`: `174,592 B` `MoonMap` mips in `night_data` + `16 B` `NightUniform` growth `112 -> 128 B`; `+0 B` when `Night` and `MoonMap` are `None`), read via `frame targets` on `ruins` `00:00` vs `cave`.
- **Bindings & portability:** `STORAGE_BUFFERS_NEEDED == 13` and `SAMPLED_TEXTURES_NEEDED == 25` unchanged; `gpu_shader_portability` MSL 2.4 validation passes.

## Risks & open questions

- **East-west / north-south handedness on sky dome:** Looking south at northern mid-latitudes, selenographic north (`+v`) is up-left/up-right by parallactic angle, Mare Crisium (`+u` east) sits on the upper-right limb, Oceanus Procellarum (`-u` west) on the left, and Tycho (`-v` south) near the bottom; Phase 1 locks quadrant luminance ordering with an explicit directional unit/GPU test.
- **FSR 2 jitter shimmer on fine Tycho rays:** Mitigated by the precomputed `256 -> 16` mip chain trilinearly selected from pixel angular footprint `pix / sin(radius)` and verified across `16` jitter frames in Phase 1.
- **Daylight / `Clock::sky`-only golden invariance:** `Clock::default().moon_radius` changing from `3.0 deg` to `2.0 deg` affects night tests using `Clock::default()`; verify `gpu_outdoor_golden` (`sky_empty_night`, `outdoor_night`) and keep explicit `3.0 deg` only in any pre-Plan-0037 `Clock::sky`-only test whose claim specifically fixed `3.0 deg`.
- **Shader file-size cap (`check-file-size.mjs <= 1,200` lines):** `liquid.wgsl` (`1,196` lines on `main` ahead of Plan 0207's split) and `composite.wgsl` (`1,188` lines) sit right under `1,200` lines; keep lit-disc and `apply_night_tint` moon-coverage masking helpers in `night.wgsl` (`763` lines) so `liquid.wgsl` and `composite.wgsl` change in place by `<= 3` lines.

## What this plan does NOT do

- Optical lunar libration (`+/- 6..8 deg` monthly/diurnal sub-Earth wobble) or solar-eclipse coronal rendering.
- Night Sky Part 2's 3D marched aurora curtain shell (`docs/backlog/look-and-light.md`).

## What this removes

- Retires `sky.wgsl::lunar_maria` (the 3-sine gyroid procedural fallback) and removes `body_disc_lit` / `disc_of_lit` from `sky.wgsl` so the nine non-night compute passes compiling `SKY_WGSL` drop lit-disc dead code (`night.wgsl` owns lit celestial discs; when no `MoonMap` is uploaded, `BodyLook::Lit` shades a clean Lommel-Seeliger sphere with `earthshine`).

**Knob growth:** none (`+0` `flythrough` flags, `+0` `RenderSettings` rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-29 | architect | 1, 2 | Pre-lane drift refresh against `main` (`2e28b648c`): fix `gpu_night::lit_moon_matches_flat_at_full_phase_and_splits_at_quarter_with_finite_new_moon` test name, add surface-pin files (`scripts/check-surface.mjs`, `tests/cpu/surface.rs`, `settings.rs`), update `SAMPLED_TEXTURES_NEEDED == 25`, and note `liquid.wgsl` (`1,196`) / `composite.wgsl` (`1,188`) `<= 1,200`-line headroom (`night.wgsl` holds helper logic). |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Packed LRO and procedural `MoonMap`, mip chain and terminator-relief shader | dev | done |
| 2: Testbed warm-regolith moon wiring, `NightTint` disc mask, water reflection and goldens | dev | done |
| 3: Full-moon and twilight-gibbous live window check | human | done (approved in Session 1: full-moon Maria/Tycho contrast, lake reflection, twilight terminator relief & 2.0 deg radius) |

### Notes

- Phase 1 touched two unlisted files inside the already-named `svet-render` crate: `crates/svet-render/src/frame/compose.rs` (exposed `NIGHT_MOON_DISC` in `PRELUDE`) and `crates/svet-render/tests/gpu_frame.rs` (added `..Night::default()` to an existing `Night` struct literal).
- Phase 2 updated the `--moon-radius` CLI help default tag `[3] -> [2]` in `apps/flythrough/src/cli/outdoor.rs` (same crate `flythrough`) and tuned crater-relief gradient gain from `4.8` to `1.85` with a `0.55` slope cap in `night.wgsl` after visual inspection of `night_moon_quarter.png` (keeping quarter terminator RMS at `7.504x >= 1.45x` without sunlit-half black blotches).
- `gpu_night_golden` now runs `5` tests (`night_moon_full_golden`, `night_moon_quarter_golden`, plus the `3` pre-existing goldens `night_stars_golden`, `dusk_comet_golden`, `ruins_lake_night_golden`); each individual test runs in `5.2–6.0 s` (`<= 10 s` per-test gate line) on lavapipe under 4-lane CPU cap (`4 6G`), with 5-test wall time `17.0 s` across 3 waves of `lavapipe max-threads = 2` (and `47.9 s` under load 15+).
- `gpu_outdoor_golden` (`sky_empty_noon_golden`, `sky_empty_sunset_and_night_goldens`, and `soak-one` `outdoor_goldens_differ_by_time_of_day` incl. `outdoor_night.png`) passed untouched on lavapipe.
- Mode 4 small fixes: guarded `disc_of_lit` `u_raw` against degenerate/NaN `celestial_to_world` columns and gated `apply_night_tint_sky` moon-disc mask on lit moon radiance (`night.wgsl`), split `lro_moon_fsr2_16_phase_jitter_stability` and `calm_water_reflects_unclipped_lro_moon_disc` (1-chunk pool) so all 24 lavapipe `gpu_night`/`gpu_night_golden`/`gpu_shader_portability` tests run `<= 8.3 s` (`0` over `10 s`), refreshed stale doc comments (`night/mod.rs`, `frame/night.rs`, `gpu_night_golden.rs`), and stamped `b764a93a2` in `docs/nfr*`.

### Close triggers

- **Public API changed:** `svet_render::{MoonMap, MoonMapError}`, `Frame::set_moon_map`, `Night::{moon_disc, moon_relief}`
- **Budget readings:** RTX 3080 Laptop 1080p exclusive 2-pair ABBA on `ruins --shot lake --time 00:00` (`P0 1755 MHz`, loaded: indicative, `live/p2-abba/`): `composite` delta **`+0.0045 ms`** Floor (`0.312/0.310 -> 0.316/0.315 ms`) and **`+0.0095 ms`** Rich (`0.306/0.313 -> 0.318/0.320 ms`, **met** `<= +0.05 ms`); settled `gpu frame` **`12.453 / 12.364 ms`** Floor and **`14.448 / 14.476 ms`** Rich (**met** `<= 16.6 ms`); `frame targets` **`+174,608 B` (`+0.17 MiB`)** active `MoonMap` (`~0.33 MiB` total `NightState` vs `12:00`, **`+0 B`** exact in `cave` and `12:00`).
- **Tip check:** `scripts/lane.sh tip` exit 0 at `b764a93a2` (`7/7` `--sole` lavapipe tests + `24/24` `node scripts/ci-cheap.mjs`; `live/tip-check.log`)
- **Outstanding `human` phases:** none

## Followups
