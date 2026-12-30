# 0217: Orographic cloud seas, skirt shadows and cirrus

> **Status:** approved 2026-12-30
> **Created:** 2026-12-30
> **Milestone:** M10 in `docs/roadmap.md`
> **Related ADRs:** ADR-0026, ADR-0030, ADR-0090, ADR-0136, ADR-0142

## TL;DR

We upgrade `svet-render` volumetric clouds (`ADR-0030`) from a horizontally uniform `[1,500, 4,000 m]` continental slab into topography- and climate-coupled Clouds 2: decoupling `cloud_height_profile`'s bottom ramp to a physical `~60 m` condensation floor (`base_m` down to `0 m` so low decks wrap *in front* of `100–380 m` ridges), tapping `cloud_bsm` (`550 m..8 km`) + `sky_aerial` (`0..32 km` including downward mountain overlooks) inside `cloud_march.wgsl`, extending `far_skirt.wgsl` (`4..20.2 km`) with a `+0 B` 1-tap analytic ray-shell cloud-shadow tail past `cloud_bsm`'s `8 km` box, binding Plan 0202's existing `3.13 MiB` `skirt_rings` toroidal heightfield to drive valley-inversion cloud seas, windward ridge uplift and leeward Foehn dissolution, and replacing swirly domain-warped cirrus with `20:1` wind-sheared fibrous ice streaks + per-scene marine/alpine cloud presets (`cloud cover = 0` clearing cirrus automatically), first observable in headless `gpu_clouds` lavapipe tests and on `--source nepal|mountains|beach`.

## Context & decision

Four concrete artifacts surfaced after Plans 0187 (`ADR-0030`) and 0202–0203 (`ADR-0142`) landed (`docs/nfr.md` §§2, 3). First, `cloud_height_profile` ramps `bot = smoothstep(0.0, 0.14, h)` over `14%` of `thickness_m = 2,500 m` (`350 m` dead zone!) while `Clouds::sanitize` clamps `base_m >= 100 m`, leaving `mountains` ridges cutting like flat walls in front of low clouds. Second, `cloud_march.wgsl` stops its 5-step sun march at `~1.58 km` without reading `cloud_bsm` for `550 m..8 km` cloud-on-cloud sunset shadows, gates off distance haze on downward views (`up_gate` at `d.z < -0.08`) instead of sampling `sky_aerial`, and leaves `far_skirt.wgsl` unshadowed past `cloud_bsm`'s `±4 km` border (`4..20.2 km`). Third, clouds ignore mountain/island relief even though `skirt_rings` (`4 x 320^2 Rg32Uint`, `3.125 MiB`) is already resident on GPU. Fourth, every scene shares one continental `1,500..4,000 m` preset (`--source beach` lacks low `650 m` trade-wind *cumulus humilis* + island uplift; `cloud cover = 0` leaves swirly domain-warped `10 km` cirrus visible).

We fix the bottom condensation ramp to `clamp(60 m / span_m, 0.015, 0.12)` with `base_m` allowed down to `0 m` and coarse-mip fringe damping (`0.065 m^-1` core extinction); bind `cloud_bsm`, `sky_aerial` and `skirt_rings` (`1x1` sentinel when `far_skirt` is off; `11` total bindings in `P_CLOUD_MARCH`, well under `25`) so `cloud_march.wgsl` evaluates smoothed LCL valley pooling, windward uplift (`dot(wind_xy, grad_h) > 0`), leeward Foehn drying (`< 0`), terrain sun self-shadowing and slope-weighted multi-scatter rim glow **without** subtracting `h_ground` from 3D Worley `uvw.z`; blend `far_skirt.wgsl` smoothly into a 1-tap analytic ray-shell `cloud_weather` direct-sun shadow (`4..20.2 km`, `+0 B` VRAM); and ship anisotropic wind-sheared fibrous cirrus + climate presets. Rejected: widening `cloud_bsm` from `8 km` to `40 km` at `2048^2` (`+64 MiB` VRAM and `5x` texel loss near the camera); subtracting `h_ground` from Worley `uvw.z` (`Realmdive 07` faceted vertical slope curtains); inline neural MLP multiple-scattering residuals (adds matrix register pressure when analytic `slope * blurred_T` rim scatter hits the same cue cleanly).

### Recommended choices taken (for owner morning review)
- **Macro multi-scatter rim model:** take the fast analytic `(slope = -grad_rho, cover, exp(-k * tau))` dual-lobe + rim scatter term (`+0` textures, minimal VGPR pressure) rather than a `mat4`-packed MLP inside `cloud_march.wgsl`.
- **`cloud cover = 0` cirrus coupling:** add `cirrus_explicit: bool` on `svet_render::Clouds` (default `false`); while `false`, `effective_cirrus = cirrus_coverage * smoothstep(0.0, 0.12, coverage)` so dialing `cloud cover -> 0.00` clears the whole sky, while touching `cirrus cover` in `Tab` / Inspector flips `cirrus_explicit = true` for pure-cirrus skies.
- **Knobs:** `+0` counted budget items (`Clouds` lives on `Frame::set_clouds`, adding `orographic: f32` and `cirrus_explicit: bool` on `svet_render::Clouds` plus one `orographic` slider in `hud/modes/clouds.rs`; `0` new CLI flags or `RenderSettings` rows).

## Implementation phases

Each phase ships as one commit with one `**Owner skill:**` (`dev` or `human`). **Phase 1 is a
walking skeleton**, observable in a test or `flythrough`.

### Phase 1: Physical condensation ramp, `0..8 km` `base_m` and `cloud_bsm` + `sky_aerial` march
- **Owner skill:** dev
- **What:** Widen `Clouds::base_m` to `0..=8000 m`, decouple `cloud_height_profile`'s bottom ramp to a physical `~60 m` condensation band with coarse-mip fringe damping, and bind `cloud_bsm` (`550 m..8 km` far sun tail) plus `sky_aerial` (`0..32 km`, including downward mountain views) into `cloud_march.wgsl`.
- **Files touched:** `crates/svet-render/src/clouds.rs`, `crates/svet-render/src/frame/clouds.rs`, `crates/svet-render/src/frame/pass_specs.rs`, `crates/svet-render/src/shaders/clouds_common.wgsl`, `crates/svet-render/src/shaders/cloud_march.wgsl`, `apps/flythrough/src/hud/modes/clouds.rs`, `crates/svet-render/tests/gpu_clouds.rs`.
- **Done when:** In `gpu_clouds` on lavapipe: (a) with `base_m = 80.0` and `top_m = 2580.0`, cloud optical density at `z = 140 m` in front of a `260 m` ridge occludes the ridge (`transmittance < 0.35` vs `> 0.98` before); (b) at low sun (`8 deg` elevation), distant `1..4 km` updraft cloud banks cast measurable `cloud_bsm` self-shadow onto downwind decks (`shadowed_luma < 0.72 * unshadowed_control`); (c) downward camera rays (`pitch -18 deg`) from `z = 1800 m` over a `z = 400 m` deck blend `sky_aerial` in-scattering smoothly without an `up_gate` horizon seam.

### Phase 2: Analytic `> 4 km` `far_skirt` cloud-shadow tail out to `20.2 km`
- **Owner skill:** dev
- **What:** Extend `far_skirt.wgsl` where `cloud_bsm`'s `8 km` orthographic `border_w < 1.0` with a 1-tap analytic ray-shell `cloud_weather` macro shadow tail out to `20.2 km` (`+0 B` BSM VRAM), dimming direct `e_sun` only so `E_sky` keeps distant mountain and ocean shadows naturally cool blue.
- **Files touched:** `crates/svet-render/src/shaders/clouds_common.wgsl`, `crates/svet-render/src/shaders/far_skirt.wgsl`, `crates/svet-render/src/frame/far_skirt.rs`, `crates/svet-render/tests/gpu_far_skirt.rs`.
- **Done when:** In `gpu_far_skirt` on lavapipe (`4..20 km` sunlit mountain/ocean skirt), enabling `coverage = 0.65` casts structured cool-blue cloud shadows across `6..18 km` skirt pixels (`shadowed / lit` direct luma ratio `< 0.55` while blue/red chromaticity ratio rises `> 1.12x` lit ground, and `coverage = 0.0` matches baseline bit-for-bit within `1e-4`), with `+0 B` VRAM change.

### Phase 3: `skirt_rings`-coupled valley cloud seas, windward uplift and Foehn dissolution
- **Owner skill:** dev
- **What:** Bind existing `3.13 MiB` `skirt_rings` (`1x1` sentinel when absent) into `P_CLOUD_MARCH`, driving pre-smoothed LCL valley-inversion pooling, windward ridge/island convective uplift (`dot(wind_xy, grad_h) > 0`), leeward Foehn dissolution, terrain sun self-shadowing and slope-weighted multi-scatter rim glow without warping 3D Worley `uvw.z`.
- **Files touched:** `crates/svet-render/src/clouds.rs`, `crates/svet-render/src/frame/clouds.rs`, `crates/svet-render/src/frame/pass_specs.rs`, `crates/svet-render/src/gpu_world/far/skirt.rs`, `crates/svet-render/src/shaders/clouds_common.wgsl`, `crates/svet-render/src/shaders/cloud_march.wgsl`, `crates/svet-render/src/shaders/cloud_bsm.wgsl`, `apps/flythrough/src/hud/modes/clouds.rs`, `crates/svet-render/tests/gpu_clouds.rs`.
- **Done when:** In `gpu_clouds` over a synthetic ridge-and-valley `skirt_rings` heightfield (`orographic = 1.0`, `wind = +X`): windward slope (`dot(wind_xy, grad_h) > 0`) integrated column optical depth exceeds leeward Foehn rain-shadow optical depth by `>= 2.2x`, low-sun ridge shadow dims valley cloud-top direct scatter behind the massif (`< 0.60x` unoccluded valley), `orographic = 0.0` or absent `skirt_rings` reproduces flat-world output, and steep `65 deg` slopes show zero vertical Worley curtain striping.

### Phase 4: Scene climate regimes, `cloud cover = 0` coupling and fibrous wind-sheared cirrus
- **Owner skill:** dev
- **What:** Replace `cloud_cirrus_eval`'s closed domain-warped loops with `20:1` wind-sheared fibrous mares'-tail streaks, couple automatic cirrus clearing when `cloud cover == 0` unless explicitly overridden, assign per-scene marine/alpine/continental `Clouds` presets across `flythrough`, and record RTX 3080 ABBA timings in `docs/nfr.md` §2.
- **Files touched:** `crates/svet-render/src/clouds.rs`, `crates/svet-render/src/shaders/clouds_common.wgsl`, `apps/flythrough/src/setup.rs`, `apps/flythrough/src/hud/modes/clouds.rs`, `crates/svet-render/tests/gpu_clouds.rs`, `docs/nfr.md`, `docs/nfr/02-frame-budget.md`, `docs/plans/logs/0217.md`.
- **Done when:** Unit and `gpu_clouds` tests prove: (a) setting `coverage = 0.0` with `cirrus_explicit = false` yields `0.0` cirrus optical depth (`sky == clear_sky` to `1e-4`), whereas explicit `cirrus_coverage = 0.35, cirrus_explicit = true` renders anisotropic streaks whose along-wind correlation length is `>= 4.0x` cross-wind correlation length; (b) `--source beach` defaults to marine trade-wind LCL (`base_m ~ 650 m`), `nepal`/`mountains` to alpine orographic presets, and `outdoor`/`ruins` to temperate continental; (c) exclusive RTX 3080 Laptop 1080p `cloud_*` total stays `<= 1.10 ms` Floor / `<= 1.35 ms` Rich and `far_skirt` delta `< +0.04 ms`, keeping all settled scenes `<= 16.6 ms`.

### Phase 5: Owner look window across `nepal`, `mountains` and `beach` cloud regimes
- **Owner skill:** human
- **What:** Run a Linux RTX 1080p window session on `--source nepal`, `--source mountains` (`cloud base` `120 m` valley inversion) and `--source beach` (`cloud cover` `0.45 -> 0.00`) judging valley cloud seas, windward ridge uplift, `4–20 km` skirt cloud shadows and fibrous cirrus.
- **Files touched:** `docs/plans/logs/0217.md`.
- **Done when:** Owner signs off in-window on `nepal` / `mountains` valley cloud seas wrapping in front of peaks without slope-curtain artifacts, windward banner uplift + leeward Foehn clearing, seamless `0..20 km` cloud shadows across clipmap-to-skirt borders, tropical marine `beach` *cumulus humilis* + island uplift, fibrous wind-sheared cirrus, and clean sky clearing at `cloud cover = 0.00`.

## Data shapes

```rust
// illustrative: crates/svet-render/src/clouds.rs
pub struct Clouds {
    pub coverage: f32,
    pub density: f32,
    pub base_m: f32,            // widened to 0.0..=8_000.0
    pub top_m: f32,
    pub wind_mps: [f32; 2],
    pub cirrus_coverage: f32,
    pub cirrus_explicit: bool,  // false -> scales down to 0 as coverage -> 0
    pub orographic: f32,        // [0.0, 1.0] skirt_rings valley/uplift/Foehn coupling
    pub time_s: f32,
}
```

```wgsl
// illustrative: clouds_common.wgsl topography-coupled LCL & uplift (no Worley z-warp!)
let topo = cloud_sample_skirt_topo(p_m.xy); // smoothed h_ground_m + grad_h
let uplift = dot(wind_dir, topo.grad_h);    // > 0 windward uplift, < 0 leeward Foehn
let local_base_m = max(u_cloud.base_m, topo.valley_lcl_m - max(uplift, 0.0) * 260.0);
let foehn_dry = clamp(-uplift * 0.45, 0.0, 0.35) * u_cloud.orographic;
```

## Budgets

- **Frame budget (`docs/nfr.md` §2, discrete RTX 3080 Laptop 1080p):** `cloud_bsm + cloud_sky + cloud_march + cloud_reconstruct` currently reads `0.339 ms` Floor / `0.372 ms` Rich (`<= 1.10 ms` budget). Tapping `cloud_bsm`, `sky_aerial` (once at `mean_t_m`) and 2D `skirt_rings` in quarter-res 1/4-checkerboard `cloud_march` (`1/16` screen rays/frame) adds `< +0.12 ms` (`expected ~0.42–0.49 ms` Floor/Rich, well under `<= 1.10 ms`), and 1-tap analytic ray-shell cloud shadow on `far_skirt.wgsl` adds `< +0.03 ms` (`far_skirt` stays `< 0.30 ms` on `mountains`/`ruins` and `<= 0.78 ms` on `nepal`; total settled `gpu` p50 `<= 16.6 ms`). Measured via interleaved ABBA `--profiler-dump` pairs on `nepal`, `mountains`, `beach` and `ruins` under `perf-lock.sh exclusive`.
- **VRAM (`docs/nfr.md` §3):** **`+0 B`** (`cloud_bsm`, `sky_aerial` and `3.125 MiB` `skirt_rings` are already resident; `1x1` `Rg32Uint` fallback sentinel is `8 B`).
- **Binding limits:** `P_CLOUD_MARCH` grows from `7` to `11` bindings (`<= 25` discrete baseline limit).

## Risks & open questions

- **Worley slope-curtain faceting (`Realmdive 07` trap):** Subtracting `h_ground` directly from 3D Worley `uvw.z` shears noise cells into vertical faceted curtains on steep Himalayan cliffs. Keep 3D Worley `uvw` strictly in world meters and modulate only `local_base_m`, `local_top_m` and `shape_erode` from pre-smoothed `skirt_rings` height + `dot(wind_dir, grad_h)`.
- **`cloud_bsm` consistency with orographic clouds:** If `cloud_march.wgsl` modulates cloud density by `skirt_rings` while `cloud_bsm.wgsl` did not, ground shadows wouldn't match valley cloud gaps. Bind the same `skirt_rings` + `FarSkirtUniform` into `P_CLOUD_BSM` (`6 -> 8` bindings) so BSM shadows match the 3D orographic deck 1:1.
- **Clipmap-to-skirt `4 km` shadow seam:** At `border_w` (`3.2..4.0 km` from camera), `cloud_bsm` fades out. Crossfading `mix(analytic_tail_transmittance, bsm_transmittance, border_w_inside)` over `cloud_bsm`'s existing border ramp guarantees a `C1`-continuous handoff onto `far_skirt.wgsl` at matched optical scale.

## What this plan does NOT do

- Does not march the `90–320 km` 3D night aurora curtain shell (`Night Sky Part 2` in `docs/backlog/look-and-light.md`).
- Does not simulate time-stepping 3D Navier-Stokes fluid clouds or dynamic rainfall advection beyond `StormFront` (`ADR-0134`).
- Does not change `cloud_bsm` resolution (`512^2`) or extent (`8 km`).

## What this removes

- Removes `cloud_height_profile`'s `14%`-of-thickness (`350 m`) bottom dead-zone ramp, `cloud_march.wgsl`'s hardcoded `0.000032 m^-1` `up_gate` exponential haze approximation, and `cloud_cirrus_eval`'s closed swirly 2D domain-warp loops.

**Knob growth:** none (`+0` `flythrough` flags, `+0` `RenderSettings` rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields; `orographic` and `cirrus_explicit` live on `svet_render::Clouds` via `Frame::set_clouds`).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Physical condensation ramp, `0..8 km` `base_m` and `cloud_bsm` + `sky_aerial` march | dev | not started |
| 2: Analytic `> 4 km` `far_skirt` cloud-shadow tail out to `20.2 km` | dev | not started |
| 3: `skirt_rings`-coupled valley cloud seas, windward uplift and Foehn dissolution | dev | not started |
| 4: Scene climate regimes, `cloud cover = 0` coupling and fibrous wind-sheared cirrus | dev | not started |
| 5: Owner look window across `nepal`, `mountains` and `beach` cloud regimes | human | not started |

### Notes

### Close triggers

- **Public API changed:** `svet_render::Clouds::{orographic, cirrus_explicit}` fields added; `Clouds::sanitize` `base_m` range widened to `0.0..=8_000.0`
- **Budget readings:** `docs/nfr.md` §2 (`cloud_*` and `far_skirt` ABBA Floor/Rich 1080p timings across `nepal`, `mountains`, `beach`, `ruins`) and §3 (`+0 B` VRAM verification) on RTX 3080 Laptop
- **Tip check:** pending
- **Outstanding `human` phases:** Phase 5

## Followups
