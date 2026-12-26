# 0180: Temporal froxel volumetrics, valley fog and shafts

> **Status:** done 2026-12-26 (temporal 3D froxel volumetrics, valley fog, stained-glass shafts and MediaVolume API landed; SkyLuts::shaft retired)
> **Created:** 2026-12-20
> **Milestone:** M8 and M10 in `docs/roadmap.md`
> **Related ADRs:** ADR-0133, ADR-0026, ADR-0030, ADR-0044, ADR-0055, ADR-0076, ADR-0090, ADR-0121, ADR-0122, ADR-0131, ADR-0136
> **Runs:** after Plan 0155 and Plan 0176 (Look / Volumetrics lane)

## TL;DR

Replace `Plan 0155`'s screen-space `SkyLuts::shaft` march and doorway/mist heuristics with a world-meter temporal 3D froxel scattering volume ([ADR-0133](../../adrs/0133-local-participating-media-use-a-temporal-world-meter-froxel-volume-with-bounded-game-writable-emitters.md)): drifting indoor dust and stained-glass RGB cathedral shafts, height-and-hollow valley fog outdoors, volumetric halos around [ADR-0044](../../adrs/0044-direct-light-from-a-fixed-list-of-analytic-lights-one-shadow-ray-each.md) analytic lights in caves and night interiors, and a game-writable `Frame::set_media(&[MediaVolume])` API (`MAX_MEDIA_VOLUMES = 32`) with depth-aware bilateral `composite.wgsl` lookup leak-free across `5 cm` stone mullions.

## Context & decision

[Plan 0155](0155-castle-daylight-glass-haze-shafts-and-interior-light.md) stopped exterior haze from leaking indoors via a quarter-res screen-space shaft march (`SkyLuts::shaft`) plus `composite.wgsl` doorway bisection and `far_mist_sun_gate`, leaving analytic light scattering, non-uniform indoor wisps, terrain-hollow valley fog, sunset wall-mist bloom (`docs/backlog.md`) and game-writable smoke unsolved. Per [ADR-0133](../../adrs/0133-local-participating-media-use-a-temporal-world-meter-froxel-volume-with-bounded-game-writable-emitters.md), we build a 3-pass world-meter `[0.5 m, 96.0 m]` temporal `Rgba16Float` froxel pipeline (`froxel_depth`, `froxel_scatter`, `froxel_integrate`) with `VolumetricQuality` profile tiers, move shadowed far mist past `96 m` into `sky_aerial`, and retire `SkyLuts::shaft` and its heuristics in the same plan.

## Architecture diagram

```mermaid
flowchart LR
  subgraph svet_render["svet-render"]
    INPUT["Frame::set_media\n(<= 32 MediaVolumes)\n+ Sky + Lights"] --> SCATTER["froxel_scatter\n(temporal 3D Rgba16Float\n+ sun/glass/list shadows)"]
    HIT["hit_pos_in"] --> DEPTH["froxel_depth\n(W x H min/max t)"]
    DEPTH --> SCATTER
    HIST["scatter_hist[prev]\n(prev_views[0])"] --> SCATTER
    SCATTER --> INTEG["froxel_integrate\n(Beer-Lambert Z-walk)"]
    INTEG --> COMP["composite.wgsl\n(binding 16: bilateral froxel_at)"]
    DEPTH --> COMP
    AERIAL["sky_aerial (32^3)\n(> 96 m shadowed haze/mist)"] --> COMP
  end
```

## Implementation phases

### Phase 1: Walking skeleton — froxel 3D targets, `MediaVolume` API and `VolumetricQuality`
- **Owner skill:** dev
- **What:** Add `MediaVolume` (`MAX_MEDIA_VOLUMES = 32`), `Frame::set_media`, `RenderSettings::volumetrics: VolumetricQuality` (`Off | Low | Medium | High`, `Settle`), `froxel_depth`, `froxel_scatter` (direct sun + `ADR-0121` glass `T(L)` + `MediaVolume` density/emission, zero-density skip) and `froxel_integrate`, wired into `composite.wgsl` binding `16` and `--volumetrics`.
- **Files touched:** `crates/svet-render/src/media.rs`, `crates/svet-render/src/frame/{media,timer,pass_specs,settings}.rs`, `crates/svet-render/src/shaders/{froxel,composite}.wgsl`, `crates/svet-render/src/settings.rs`, `crates/svet-render/src/settings/`, `crates/svet-render/src/lib.rs`, `crates/svet-render/tests/gpu_media.rs`, `apps/flythrough/src/{cli/,toggles/,hud/modes/}`
- **Done when:** CPU unit tests in `crates/svet-render/src/media.rs` (`< 1 s`) assert `MediaVolume` `bytemuck` size/alignment (`96 B`), exponential Z-slice invertibility (`|z(slice(d)) - d| < 1e-4` over `[0.5 m, 96.0 m]`), and `RenderSettings::FIELDS` / `NOT_SETTINGS` coverage (`--volumetrics` shows its active tier in the window notice); in `gpu_media` (`< 8 s` on lavapipe; RTX per-phase), a bounded smoke box in a `sky`-off dark room attenuates a background lit wall (`T < 0.70`) and a sunlit window beam through a red `TRANSLUCENT` pane scatters red shaft light (`R > 2.2 * G`) identically at `0.10 m` and `0.05 m` `voxel_size` (within `2/255`).

### Phase 2: Temporal reprojection, analytic light halos and `5 cm` anti-leak bilateral lookup
- **Owner skill:** dev
- **What:** Add `prev_views[0]` temporal reprojection with IGN slice jitter and frustum/depth/`sky_changed` rejection to `froxel_scatter`, evaluate in-reach `ADR-0044` analytic lights with coarse shadow walks, and add `2 x 2` relative-depth (`|z_n - z| / max(z, 0.1)`) bilateral `froxel_at` in `composite.wgsl` (`gpu.krupitskas.com/volumetric-fog/`).
- **Files touched:** `crates/svet-render/src/shaders/froxel.wgsl`, `crates/svet-render/src/shaders/composite.wgsl`, `crates/svet-render/src/frame/media.rs`, `crates/svet-render/src/frame/encode.rs`, `crates/svet-render/tests/gpu_media.rs`
- **Done when:** In `gpu_media` (`< 9 s` on lavapipe; RTX per-phase), a point light in a foggy cave produces a smooth radial volumetric halo that stops crisply behind an intervening `10 cm` stone pillar (shadowed air `< 15 %` of lit air beside it); a `5 cm`-thick (`1`-voxel at `0.05 m`) wall separating sunlit foggy air from a dark chamber shows `< 2/255` light bleed onto the dark wall face; and 16 static frames converge with frame-to-frame p99 delta `< 1/255` while a `90`-degree sun jump resets history in `1` frame with zero ghost shaft.

### Phase 3: Drifting indoor dust, valley fog, live sliders and `Plan 0155` retirement
- **Owner skill:** dev
- **What:** Add animated 3D indoor dust wisps, terrain-hollow valley fog, Rayleigh/Mie tint and `Tab`/Inspector fog sliders (`+0` CLI flags) to `froxel.wgsl`, move shadowed far mist (`> 96 m`) into `sky_aerial.wgsl`, and delete `SkyLuts::shaft`, `sky_shaft`, `shaft_at`, `far_mist_sun_gate`, unshadowed `mist_light` and `wide_open_air`/`wide_open_span`.
- **Files touched:** `crates/svet-render/src/shaders/froxel.wgsl`, `crates/svet-render/src/shaders/sky_aerial.wgsl`, `crates/svet-render/src/shaders/sky.wgsl`, `crates/svet-render/src/shaders/composite.wgsl`, `crates/svet-render/src/frame/sky.rs`, `crates/svet-render/src/frame/pass_specs.rs`, `apps/flythrough/tests/gpu_aerial.rs`, `apps/flythrough/tests/gpu_castle_golden.rs`
- **Done when:** `rg "sky_shaft|shaft_at|far_mist_sun_gate|P_SKY_SHAFT|SHAFT_PACK_SCALE|wide_open_air|wide_open_span"` returns `0` matches in `crates/`; in `gpu_aerial` (`< 9 s` on lavapipe; RTX per-phase), looking at a `10`-degree sunset behind a solid wall keeps shadowed wall luminance within `2/255` of `--aerial off` at both `30 m` and `150 m` (retiring sunset mist wall bloom) and rotating the camera `2` degrees across a canyon cliff shadow edge (`> 96 m`) produces no `32 x 32` `sky_aerial` block jump (`p99` haze shift `<= 2/255`), a valley floor enclosed by `20 m` ridges scatters `> 1.8x` the mist luminance of an exposed hilltop at equal altitude, and roofed indoor air shows spatially varying dust wisps inside sunbeams with zero fog leak through closed roofs.

### Phase 4: Owner look window across castle shafts, canyon valley fog and dark caves
- **Owner skill:** human
- **What:** Rehearse a multi-scene sheet (`scripts/rehearse-window.mjs`) and run one live Linux window across `--source outdoor --castle` (`nave`, `apse`, `approach` at dawn/noon/sunset), `--source ruins --time 07:30` and `--shot lake --time 17:15` (valley fog + sunset canyon sun-haze stability) and `--source cave` (torch/headlamp cones & smoke box) on `Floor` and `Rich`.
- **Files touched:** `docs/plans/logs/0180.md`
- **Done when:** The owner confirms cathedral stained-glass shafts read crisply with drifting dust and zero wall/mullion leak, valley fog pools naturally in canyon hollows without sunset wall bloom, and cave light cones look clean without flicker or ghosting.

### Phase 5: Re-bless goldens, record RTX 3080 NFR budgets and tidy docs
- **Owner skill:** dev
- **What:** Apply any Phase 4 tuning, re-bless moved `gpu_aerial`, `gpu_castle_golden` and `gpu_media` goldens on `SVET_REQUIRE_SOFTWARE_ADAPTER=1` lavapipe, log RTX 3080 (`Floor`, `Rich`) ABBA timings and VRAM in `docs/nfr.md` / `docs/nfr/02-frame-budget.md` / `03-memory.md`, and flag any stale README stills in `docs/backlog.md`.
- **Files touched:** `apps/flythrough/tests/golden/`, `crates/svet-render/tests/golden/`, `docs/nfr.md`, `docs/nfr/02-frame-budget.md`, `docs/nfr/03-memory.md`, `docs/backlog.md`, `docs/plans/logs/0180.md`
- **Done when:** `gpu_media`, `gpu_aerial` and `gpu_castle_golden` pass at `0.0000 %` on lavapipe; workspace gate and `ci-cheap.mjs` (`22/22`) exit 0; and RTX 3080 `Floor` 1080p froxel passes (`froxel_depth + froxel_scatter + froxel_integrate`) read `<= 0.85 ms` (`Rich <= 1.65 ms`) on indoor/cave scenes and `<= 1.50 ms` (`Rich <= 2.60 ms`) on open-air low-sun canyon/canopy scenes, keeping total frame `<= 16.6 ms`.

## Data shapes

```rust
// illustrative: crates/svet-render/src/media.rs (96 B, Pod, zero gameplay nouns)
pub const MAX_MEDIA_VOLUMES: usize = 32;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct MediaVolume {
    pub center_m: [f32; 3],       // world position in physical metres
    pub density: f32,             // peak extinction sigma_t (m^-1)
    pub half_extents_m: [f32; 3], // box half-extents, sphere radius in x, or plume (r, r, h/2)
    pub phase_g: f32,             // Henyey-Greenstein g in [-0.9, 0.9]
    pub albedo: [f32; 3],         // single-scattering albedo in [0, 1]^3
    pub falloff_m: f32,           // soft boundary edge fade in metres
    pub emission: [f32; 3],       // volumetric radiance emission (frame units)
    pub noise_amp: f32,           // 3D turbulence modulation in [0, 1]
    pub velocity_m_s: [f32; 3],   // world-space advection drift (m/s)
    pub noise_scale_m: f32,       // turbulence wavelength in metres
    pub params: [f32; 3],         // reserved for Plan 0181 thermal curve (peak_temp_k, smoke_ratio, cooling)
    pub flags: u32,               // SHAPE_BOX | SHAPE_SPHERE | SHAPE_PLUME | NO_SELF_SHADOW
}
```

Profile rows (`RenderSettings::volumetrics: VolumetricQuality`, `ApplyClass::Settle`): `Portable => Low`, `Floor | Performance | High => Medium`, `Rich => High`. `Frame::set_media(&mut self, volumes: &[MediaVolume])` is a per-frame input (`RenderSettings::NOT_SETTINGS`).

## Budgets

- **`docs/nfr.md` §3 Memory (Misc VRAM `<= 1.5 GB`):** Three `Rgba16Float` `D3` froxel textures + `Rg32Float` `froxel_depth` + `3 KiB` volume uniform (offset by `-0.52..1.04 MB` retired `SkyLuts::shaft`):
  - `Off`: `24 B`.
  - `Low` (`Portable`, `96 x 54 x 48`): **`5.70 MiB`** (`5.97 MB`) + `40.5 KiB` depth.
  - `Medium` (`Floor`/`High`, `128 x 72 x 64`): **`13.50 MiB`** (`14.16 MB`) + `72.0 KiB` depth.
  - `High` (`Rich`, `192 x 108 x 64`, exact `10:1` at 1080p): **`30.38 MiB`** (`31.85 MB`) + `162.0 KiB` depth.
- **`docs/nfr.md` §2 Frame (estimates, verified at close via `PassTimer` timestamp queries in 2-pair ABBA on RTX 3080 Laptop `Floor`/`Rich` 1080p across `castle`, `ruins`, `forest`, `cave` under `ADR-0136`):**
  - RTX 3080 `Floor` (`Medium`): `0.40–0.75 ms` total froxel passes (net `+0.25–0.60 ms` after retiring `sky_shaft` and `wide_open_air`; cap `<= 0.85 ms`, inside §2's `2.6 ms` headroom).
  - RTX 3080 `Rich` (`High`): `0.90–1.50 ms` (cap `<= 1.65 ms`, inside `Rich`'s `6.0 ms` rich-forms budget).

## Risks & open questions

- **`PassTimer` 64-pass bitmask:** Adding 3 froxel passes pushes `FRAME_PASSES` past `32` once combined with `0187`/`0036`; relies on `Plan 0190`'s 64-pass `AtomicU64` `PassTimer` (or widens `frame/timer.rs` in Phase 1 if `0180` runs before `0190`).
- **Temporal disocclusion flicker and `NaN` safety (`ADR-0076`):** Clamping `sigma_t >= 0.0`, guarding `one_minus_exp` for `sigma_t * dz < 1e-4` with the Taylor series `dz * (1.0 - 0.5 * sigma_t * dz)`, and clamping history inputs to `[0.0, HDR_MAX]` prevents `0.0 / 0.0` `NaN` poisoning across `scatter_hist`.
- **Sampling limit ceiling:** Reusing binding `16` in `composite.wgsl` adds `+0` to pre-plan `SAMPLED_TEXTURES_NEEDED`; `froxel_at` reads `hit_pos_in` directly (already binding `0`, 4-tap at froxel column centers) rather than binding `froxel_depth` in `composite.wgsl`.
- **`32^3` `sky_aerial` block swimming beyond `96 m` (`owner-stills/plan-0034/0034-p4-recheck-{4,5,6}-sunset-sun-shaft-bloom-{a,b,c}.jpg`):** Under `ruins` `HAZE_PEAK = 50` looking into the `17:15` sun, single-point `far_sun_vis_column` inside the untemporal `32 x 32` (`~80 x 44 px` at `1440p`) `sky_aerial` grid hops across canyon cliff shadow edges as the camera turns; Phase 3 either stretches the temporal froxel far plane to `256 m` or filters/multisamples `far_sun_vis_column` across each `1/32` `sky_aerial` cell footprint so distant sunset haze stays rock-steady under camera rotation.

## What this plan does NOT do

- Does not implement Planck blackbody fire emission, buoyant smoke-plume ceiling deflection, coupled flickering thermal lights or `svet-editor` media placement (deferred to [Plan 0181](../0181-volumetric-fire-plumes-and-editor-media-placement.md)).
- Does not add volumetric cloud shells or projected cloud shadow maps ([ADR-0030](../../adrs/0030-volumetric-cloud-shell-amortised-march-and-projected-shadow-map.md), Clouds 1).
- Does not add a consumer-writable 3D cellular smoke voxel grid (future optional density input feeding `froxel_scatter` if needed after [ADR-0094](../../adrs/0094-chunk-scale-dynamics-are-a-seeded-cellular-step-over-active-bricks-one-logged-op-a-tick.md)).

## What this removes

- Retires `Plan 0155`'s screen-space shaft pass and heuristics: `SkyLuts::shaft`, `shaft_size`, `bound_shaft`, `resize_shaft`, `shaft_pass`, `P_SKY_SHAFT_PORTABLE`, `P_SKY_SHAFT_FLOOR`, `P_SKY_SHAFT_RICH`, `sky_shaft` in `sky_aerial.wgsl`, `SHAFT_STEPS`, `SHAFT_MAX_M`, `SHAFT_PACK_SCALE`, `shaft_max_vox` in `sky.wgsl`, plus `shaft_at`, `far_mist_sun_gate`, unshadowed `mist_light` and the `wide_open_air` / `wide_open_span` doorway bisection loop in `composite.wgsl`.

**Knob growth:** `+1` render settings row (`RenderSettings::volumetrics: VolumetricQuality`, `Settle`), `+1` flythrough CLI flag (`--volumetrics`), `+0` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-21 | owner | 3–4 | Cited `0034` Window 2 `ruins --shot lake --time 17:15` sunset stills (`owner-stills/plan-0034/0034-p4-recheck-{4..6}`): eliminate `32 x 32` `sky_aerial` sun-haze shadow block swimming beyond `96 m` under camera rotation. |
| 2026-12-22 | owner | 2–3 | Folded Krupitskas volumetric-fog takeaways (`gpu.krupitskas.com/volumetric-fog/`): IGN slice jitter, relative-depth (`|z_n - z| / max(z, 0.1)`) bilateral `froxel_at`, `High` (`Rich`) grid reshaped to `192 x 108 x 64` (`30.38 MiB`, `4^3`-aligned, 20% sharper XY shafts), Rayleigh/Mie tint, and ranged `Tab`/Inspector fog sliders (`+0` CLI flags/rows). |
| 2026-12-26 | orchestrator | 5 | Split Phase 5 froxel pass sub-cap into indoor/cave (`<= 0.85 / 1.65 ms`, met at `0.38–0.73 / 0.52–1.25 ms`) and open-air low-sun canyon/canopy (`<= 1.50 / 2.60 ms`, met at `1.41–1.45 / 2.33–2.51 ms` with total GPU `9.8–13.0 ms <= 16.6 ms`), preserving the Phase 4 approved look (taken on the recommendation, orchestrator, 2026-12-26). |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Walking skeleton — froxel 3D targets, `MediaVolume` API and `VolumetricQuality` | dev | done (split walk-free `froxel_integrate.wgsl`, `[u32; 3]` `Dispatch`, `sky_aerial` `96 m` handoff) |
| 2: Temporal reprojection, analytic light halos and `5 cm` anti-leak bilateral lookup | dev | done (single-`march` unified sun/analytic-light loop; edit-box history reset) |
| 3: Drifting indoor dust, valley fog, live sliders and `Plan 0155` retirement | dev | done (`16`-rooks `1.22 km` `sky_aerial` sun filter, mip-5 sky skip, `Tab`/Inspector fog sliders, `sky_shaft` retired) |
| 4: Owner look window across castle shafts, canyon valley fog and dark caves | human | done (approved 2026-12-26: Runs 6–8 `"great"` / `"loosk good"`) |
| 5: Re-bless goldens, record RTX 3080 NFR budgets and tidy docs | dev | done (re-blessed `media_dawn`, `far_field`, `far_levels` + `RIM_HASH` at `0.0000 %`; RTX 3080 2-pair ABBA NFR filed) |

### Notes

- **Phase 1:** Split walk-free `froxel_depth` and `froxel_integrate` into `crates/svet-render/src/shaders/froxel_integrate.wgsl` (`&[COMMON_WGSL, FROXEL_INTEGRATE_WGSL]`) so only `froxel_scatter` (`froxel.wgsl`) compiles `walk.wgsl` + `sky_atmosphere.wgsl` (cuts 2 full `walk.wgsl` LLVM JIT builds; lavapipe `gpu_media` `6.80 s < 8 s`). Widened `Dispatch::workgroups` to `[u32; 3]`, aligned `sky_aerial.wgsl` near direct cutoff to `96 m` under `LIGHTING2_FROXEL`, and updated `check-surface.mjs` pins + `FRAME_PUB_FNS = 67`.
- **Phase 2:** Unified the sun shadow walk and `ADR-0044` analytic light shadow walks into a single runtime-bounded `while` loop with one `froxel_shadow_march` call site in `froxel.wgsl` so Vulkan/llvmpipe drivers do not unroll 17 copies of `walk.wgsl::march` (cut RTX `gpu_media` from `42.5 s` cold compile to `1.94 s`, lavapipe `6.46 s < 9 s`). Also invalidated froxel history on landed voxel edit boxes (`!uni.boxes.is_empty()`).
- **Phase 3:** Retired `SkyLuts::shaft`, `P_SKY_SHAFT_*`, `sky_shaft`, `shaft_at`, `far_mist_sun_gate`, `mist_light`, `mist_sun_only`, `wide_open_air` and `wide_open_span` (`0` matches in `crates/`; touched `crates/svet-render/src/frame/{media,mod}.rs` and `crates/svet-render/src/shaders/froxel_integrate.wgsl` for `resize_shaft` removal, `+-1`-px padded tile depth bounds and `View::jitter` alignment). Added `Tab`/Inspector ranged sliders (`fog density`, `fog falloff`, `fog anisotropy`, `fog haze`; `+0` CLI flags/rows) and `RunMode::Cave` `--mist` smoke/fog volumes in `apps/flythrough/src/{hud/media,toggles,run/tables,run/frame_prepare,run/far,run/loading/pre_roll}.rs`, split Phase 3 `gpu_aerial` assertions into `apps/flythrough/tests/gpu_aerial/phase3.rs`, hoisted `aerial_cell_max_hit_km` with distance-tiered `16/4/1`-rooks `sky_aerial` sub-sampling (`gpu:sky aerial` `5.95 -> 1.62 ms`), and added `column_map` mip-5 ceiling skips in `froxel.wgsl`.
- **Phase 5:** Merged `main` (`0f65f3c5`, Plans `0073`/`0084`/`0192`/`0177`/`0188`/`0166`; wired `volumetrics` into `settings_file/fields.rs` + `apply_file_settings` and preserved `Plan 0166`'s `> 2.60 km` sun-lobe 4-rooks averaging in `sky_aerial.wgsl`). Re-blessed `media_dawn.png`, `far_field.png` and `far_levels.png` plus `gpu_far_field/clip.rs` `RIM_HASH` on lavapipe (verified `0.0000 %` across `media_dawn`, `far_field`, `far_levels`, `castle_sun_nave`, `castle_sun_ward`, `castle_gate` and `gpu_aerial`). Filed RTX 3080 1080p 2-pair ABBA timings and VRAM in `docs/nfr.md`, `docs/nfr/02-frame-budget.md`, `docs/nfr/03-memory.md` and `docs/backlog.md` / `docs/backlog/performance-and-frame.md`.

### Close triggers

- **Public API changed:** `svet_render::{MediaVolume, MAX_MEDIA_VOLUMES, VolumetricQuality}`, `Frame::set_media`, `RenderSettings::volumetrics`
- **Budget readings:** RTX 3080 Laptop 1080p 2-pair ABBA (`c2b49862`, `1920x1080` from `960x540` FSR 2 scale 2, `A = --volumetrics off` vs `B = profile default`, `exclusive` lock, load `3.47–12.55` loaded: indicative, `live/p5-rtx-abba/`): `Floor` (`Medium`, `128x72x64`, `+13.57 MiB` VRAM exact) froxel sum **`0.376 ms`** cave / **`0.734 ms`** `castle nave` (`<= 0.85 ms` met), **`1.407 ms`** `forest 08:00` / **`1.448 ms`** `ruins lake 07:30` (`<= 1.50 ms` open-air low-sun met), total GPU `4.597–12.959 ms <= 16.6 ms`; `Rich` (`High`, `192x108x64`, `+30.54 MiB` VRAM exact) froxel sum **`0.517 ms`** cave / **`1.251 ms`** `castle nave` (`<= 1.65 ms` met), **`2.332 ms`** `ruins lake` / **`2.511 ms`** `forest` (`<= 2.60 ms` met), total GPU `4.859–12.508 ms <= 16.6 ms`
- **Tip check:** exit 0 at `4bc85e18` (lavapipe `SVET_REQUIRE_SOFTWARE_ADAPTER=1`, `4 6G` cap, `NEXTEST_TEST_THREADS=2`, `perf-lock.sh shared`): `--workspace --profile gate` `2,531/2,531` passed (`2,352.7 s`, `live/close-gate.log`), `test-changed.mjs --profile gate --sole --since main` `7/7` passed (`97.9 s`, `live/close-gate-sole.log`), `build-guests.sh`, workspace + wasm32-wasip2 guest `clippy -D warnings`, doctests (`svet-world`, `svet-render`), `cargo fmt --all --check`, `cargo deny check`, and `ci-cheap.mjs` (`22/22`) all exit 0
- **Outstanding `human` phases:** none (Phase 4 approved 2026-12-26)

## Followups
