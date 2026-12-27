# 0184: Water buoyancy, hydrodynamic drag and shallow-water waves

> **Status:** done 2026-12-27 (Fixed-point C_b Archimedes buoyancy, anisotropic drag, 32-slot radial wave-packet coupling, svet-sim wading/swimming and lazy 6.00 MiB toroidal GPU shallow-water waves verified with +0 knobs, 0.033–0.034 ms GPU and 1.116 ms 64-body CPU)
> **Created:** 2026-12-21
> **Milestone:** M8 and M10 in `docs/roadmap.md`
> **Related ADRs:** ADR-0135, ADR-0029, ADR-0127, ADR-0005, ADR-0007, ADR-0076, ADR-0136
> **Runs:** Physics / Look lane after Plans 0172, 0034 and 0191 Phase 2 (`svet-sim` `LIQUID` pass-through; verified on `ruins --shot lake` and Plan 0183 `--source beach`)

## TL;DR

Couple [Plan 0172](0172-fixed-point-rigid-body-solver-and-sparse-body-pool.md)'s fixed-point rigid bodies and `svet-sim` characters to [Plan 0034](0034-water-surface-waves-reflection-refraction-underwater-fog.md)'s `MaterialFlags::LIQUID` water ([ADR-0135](../../adrs/0135-fixed-point-sub-box-buoyancy-and-toroidal-shallow-water-waves.md)): compute deterministic sub-octant Archimedes buoyancy at the submerged centroid `C_b` (`(C_b - C_m) x F_b` hydrostatic righting/capsizing torque), face-projected linear and quadratic hydrodynamic drag, rotational added-mass damping and hydrostatic equilibrium sleeping in `svet-physics`, emit non-authoritative `WaterImpulse` splash/wake events (`+0` wire bytes), and drive a lazy `512 x 512` (`0.15 m` texel, `6.00 MiB`, `+0 B` on dry worlds) toroidal GPU 2D shallow-water wave heightfield (`water_wave.wgsl`) whose depth-shoaling rounds and wakes slow over shallow sandbars, reflect off canyon cliffs and piers, and perturb `hit.wgsl`/`liquid.wgsl` surface normals with `+0` CLI flags and `+0` `RenderSettings` rows.

## Context & decision

Without continuum hydrodynamics and interactive surface waves, `svet-physics` bodies drop straight through `0034` lakes at vacuum free-fall speed (or treat `LIQUID` as solid rock in `svet-sim`), wooden crates never float or self-right, and `liquid.wgsl` shows zero splash rounds, wakes or cliff reflections. Per [ADR-0135](../../adrs/0135-fixed-point-sub-box-buoyancy-and-toroidal-shallow-water-waves.md), `svet-physics` solves deterministic `i64`/`i128` sub-octant Archimedes buoyancy at `C_b` plus Morison quadratic drag while `svet-render` steps a lazy toroidal `Rg32Float` 2D shallow-water PDE heightfield coupled into `hit.wgsl` bindings `10` and `11` (draft guesses: `512 x 512` at `0.15 m` = `76.8 m` span, `MAX_WATER_IMPULSES = 64`, default water `density = 1000 kg/m^3`).

```mermaid
flowchart LR
  subgraph svet_world["svet-world"]
    LIQ["MaterialFlags::LIQUID\ndensity (kg/m^3)"]
  end
  subgraph cpu_sim["svet-physics + svet-sim"]
    HYDRO["Sub-octant V_sub & C_b\nArchimedes F_b + (C_b - C_m) x F_b\nQuadratic drag + hydro sleep"]
    WADE["Character wading drag\n& swim lift"]
    IMP["WaterImpulse sink\n(+0 wire B)"]
  end
  subgraph svet_render["svet-render"]
    SWE["water_wave.wgsl\n512x512 Rg32Float toroidal SWE\nc = sqrt(g*H) + Neumann shore"]
    HIT["hit.wgsl -> liquid_rec -> liquid.wgsl\nGerstner + grad(eta) normal,\nSnell, Fresnel & glint"]
  end
  LIQ --> HYDRO
  LIQ --> WADE
  HYDRO --> IMP
  WADE --> IMP
  IMP --> SWE
  LIQ --> SWE
  SWE --> HIT
```

## Implementation phases

### Phase 1: Walking skeleton — fixed-point Archimedes buoyancy at `C_b`, hydrodynamic drag and `svet-dst` replay
- **Owner skill:** dev
- **What:** Add fixed-point sub-octant Archimedes buoyancy at submerged centroid `C_b` (`(C_b - C_m) x F_b` torque, `1000 kg/m^3` fallback when a `.materials` `LIQUID` row leaves `density == 0`), face-projected linear and quadratic drag, rotational damping, hydrostatic sleep and `WaterImpulse` events in `crates/svet-physics/src/hydro.rs`, and verify replay determinism in `svet-dst`.
- **Files touched:** `crates/svet-physics/src/{lib,island,world,hydro}.rs`, `crates/svet-physics/tests/buoyancy.rs`, `crates/svet-dst/src/{world_steps,invariants}.rs`, `crates/svet-dst/tests/physics.rs`
- **Done when:** `check-determinism.mjs` and `check-file-size.mjs` (`manifold.rs` & `world.rs` `< 1,200` lines) exit `0`; in `crates/svet-physics/tests/buoyancy.rs` (`< 3 s`), `Material::liquid` defaults `density` to `1000` (`hydro.rs` falls back to `1000` on `0`) and world SAT generates `0` solid contacts against `LIQUID`; a `10^3` wooden crate (`600 kg/m^3`) dropped `1.0 m` above `1000 kg/m^3` water decelerates on entry (and a forward-tossed crate retains progressive horizontal momentum across initial entry instead of snapping straight to vertical motion), settles to `60.0 % +- 1.5 %` submerged draft and enters hydrostatic sleep within `300` ticks (`0` active islands, waking in `1` tick on an overlapping `Mode::Carve` flood and waking/heaving/drifting radially when a nearby boulder splash triggers `BodyWorld`'s deterministic 32-slot fixed-point radial wave-packet ring); a `45 deg`-tilted `16 x 8 x 2` plank (`600 kg/m^3`) self-rights to `< 2 deg` via `(C_b - C_m) x F_b` while an upright `4 x 4 x 16` post capsizes onto its broad side; a submerged `1000 kg/m^3` body drifts `<= 4` `Fixed3` units (`1/64` voxel) over `120` ticks; a `2600 kg/m^3` stone boulder sinks at quadratic-drag terminal speed `< 35 %` of `120`-tick free-fall onto the solid bed; `drain_water_impulses` emits entry/wake impulses at `+0` wire bytes; and `crates/svet-dst/tests/physics.rs` (`< 4 s`) passes `8` seeded `128`-tick liquid runs with `0` `Desync` errors and a pinned vector hash.

### Phase 2: Lazy toroidal GPU 2D shallow-water heightfield (`water_wave.wgsl`) and surface-normal coupling
- **Owner skill:** dev
- **What:** Add a lazy `512 x 512` (`0.15 m` texel, `6.00 MiB`) toroidal `Rg32Float` 2D shallow-water heightfield and bathymetry cache in `svet-render` (`WaveImpulse` upload, `water_wave.wgsl` depth-shoaling `c = sqrt(g * H)` step, solid-shoreline Neumann reflection and border sponge, `+0 B` on dry worlds) and sample `nabla eta` in `hit.wgsl` bindings `10` and `11`.
- **Files touched:** `crates/svet-render/src/lib.rs`, `crates/svet-render/src/frame/{mod,liquid,water_wave,marcher,pass_specs,pipelines,encode,encode_binds}.rs`, `crates/svet-render/src/shaders/{water_wave,hit}.wgsl`, `crates/svet-render/tests/{gpu_water_waves,gpu_frame,gpu_shader_portability}.rs`, `scripts/surface/svet-render.txt`
- **Done when:** `check-surface.mjs` (`svet_render::WaveImpulse` distinct from `svet_physics::WaterImpulse`) and `gpu_shader_portability` (`< 1.5 s` on lavapipe, incl. MSL 2.4) pass with `SAMPLED_TEXTURES_NEEDED` and `STORAGE_BUFFERS_NEEDED` unchanged (`+0` over pre-plan `device.rs`); in `gpu_water_waves` (`< 8 s` on lavapipe; RTX per-phase), dry worlds allocate `+0 B`, run `0` `"water wave"` dispatches and keep dry goldens byte-identical; a central `WaveImpulse` on a mirror-still `3.0 m` pond radiates an isotropic circular wave crest whose radial slope `|n.xy|` at `r = 3.0 m` agrees across `+-x`/`+-y` within `5 %`, absorbs to `< 1e-4` in the outer `4.0 m` sponge with `0` wrap spikes and `0` `NaN`/`Inf` texels across `dt = 50 ms` multi-substep stress; a `3.0 m`-deep basin propagates its crest `>= 1.8x` farther than a `0.25 m` sandbar over `0.8 s`; and a solid stone pier wall reflects incident waves via Neumann boundary (`|eta| < 1e-4` behind an unbroken wall).

### Phase 3: `svet-sim` wading/swimming, `flythrough` prop archetypes, `gpu_water_waves` tests and rehearsal
- **Owner skill:** dev
- **What:** Add wading drag, submerged swim buoyancy and surface-crossing events in `svet-sim` (on top of `Plan 0191`'s `LIQUID` pass-through, or adding the `is_liquid` skip in `body.rs` if `0184` runs first), feed `Frame::push_wave_impulses` in `apps/flythrough`, add floating wooden crate/plank and sinking boulder prop drops, and rehearse `live/session1.sh`.
- **Files touched:** `crates/svet-sim/src/{body,controller}.rs`, `crates/svet-sim/tests/cpu.rs`, `crates/svet-sim/tests/cpu/liquid.rs`, `apps/flythrough/logic/src/lib.rs`, `apps/flythrough/src/{edits,entities/,hud/,run/}`, `crates/svet-render/tests/gpu_water_waves.rs`, `docs/plans/logs/0184.md`
- **Done when:** `crates/svet-sim/tests/cpu/liquid.rs` (`< 2 s`) verifies dry-world sweeps stay bit-identical while a character walking into `LIQUID` enters the water instead of walking on its top face, decelerates under deterministic wading drag, rises on submerged swim input and reports surface-crossing events; `apps/flythrough` (`+0` CLI flags, `+0` `RenderSettings` rows) cycles HUD-labelled wooden crate (`600 kg/m^3`), wooden plank (`550 kg/m^3`) and stone boulder (`2600 kg/m^3`) drops, feeds `WaveImpulse`s from rigid bodies, character wading/swimming and shoreline `Mode::Carve`/`Mode::Fill` edits, proves boulder-splash -> perturbed Fresnel reflection in `gpu_water_waves` (`<= 9 s` on lavapipe), and logs the rehearsed sheet and `live/session1.sh` in `docs/plans/logs/0184.md`.

### Phase 4: Owner window on `ruins --shot lake` (and `--source beach`) buoyancy, wakes and shore reflections
- **Owner skill:** human
- **What:** Run `live/session1.sh` on Linux in `ruins --shot lake` (and `--source beach --shot shore|lagoon` once Plan 0183 lands), drop wooden crates, tilted planks and stone boulders, wade and swim across shallows, dig flooded channels, and judge floating draft, righting motion, expanding circular rounds, wakes and cliff/pier wave reflections.
- **Files touched:** `docs/plans/logs/0184.md`
- **Done when:** The owner confirms natural progressive horizontal arc on forward-tossed water entry, floating draft and gentle bobbing on wooden crates, metacentric self-righting and drift wakes on tilted planks, unmistakable expanding circular splash wave crests that visibly wake, heave, pitch and push neighboring floating props, visible refracted sinking on stone boulders, shallow-rim wave compression and solid-cliff/pier wave reflection, and smooth (`<= 16.6 ms`) wading and swimming.

### Phase 5: Lavapipe goldens and NFR §2, §3 and §8 readings
- **Owner skill:** dev
- **What:** Apply any Phase 4 hydrodynamic or wave-damping tuning, bless lavapipe water-wave goldens (`SVET_REQUIRE_SOFTWARE_ADAPTER=1`), and record 2-pair RTX 3080 (`Floor`, `Rich`) `gpu:water wave` frame-time and lazy VRAM readings plus Ryzen 9 5900HS `64`-body buoyant step medians in `docs/nfr.md` and `docs/nfr/{02-frame-budget,03-memory,08-collision-and-coarse-grids}.md`.
- **Files touched:** `apps/flythrough/tests/gpu_ruins.rs`, `apps/flythrough/tests/golden/`, `docs/nfr.md`, `docs/nfr/02-frame-budget.md`, `docs/nfr/03-memory.md`, `docs/nfr/08-collision-and-coarse-grids.md`, `docs/plans/logs/0184.md`
- **Done when:** Lavapipe `gpu_water_waves` and `gpu_ruins` pass at `0.0000 %` diff under `SVET_REQUIRE_SOFTWARE_ADAPTER=1` (`<= 9 s` per test); workspace gate and `ci-cheap.mjs` (`22/22`) exit `0`; `cargo bench -p svet-physics --bench step` on Ryzen 9 5900HS under exclusive perf lock holds `64` active buoyant bodies `<= 1.75 ms` median and `128` hydrostatically sleeping floating bodies `< 25 us`; and 2-pair RTX 3080 ABBA (`Floor`, `Rich` 1080p `ruins --shot lake`) records `gpu:water wave` p50 `<= 0.15 ms`, total `march GPU` `<= 16.6 ms`, and lazy VRAM `+6.00 MiB` liquid / `+0 B` dry.

## Data shapes

```rust
// illustrative: crates/svet-physics/src/hydro.rs (authoritative step is 100 % i64/i128 fixed-point;
// WaterImpulse is client-only visual output outside OpLog / World::hash, +0 wire bytes)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaterImpulse {
    pub pos_xy_m: [f32; 2],   // world XY impact or bow-wake center in meters
    pub z_surf_m: f32,        // local liquid surface elevation in meters
    pub radius_m: f32,        // disturbed footprint radius in meters
    pub dv_dt_m3_s: f32,      // signed displaced volume rate (+entry splash, -exit trough)
    pub vel_xy_m_s: [f32; 2], // lateral wake velocity in m/s
}

// illustrative: crates/svet-render/src/frame/water_wave.rs (distinct root name WaveImpulse for
// check-surface.mjs; lazy on GpuWorld::has_liquid())
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct WaveImpulse {
    pub pos_xy_m: [f32; 2],
    pub z_surf_m: f32,
    pub radius_m: f32,
    pub dv_dt_m3_s: f32,
    pub vel_xy_m_s: [f32; 2],
    pub _pad: f32,
}
pub const WATER_WAVE_RES: u32 = 512;          // 512 x 512 toroidal ring
pub const WATER_WAVE_TEXEL_M: f32 = 0.15;     // 76.8 m x 76.8 m around camera XY
pub const MAX_WATER_IMPULSES: usize = 64;     // 2 KiB per-frame upload slice
// Textures (6.00 MiB total when active, +0 B on dry worlds):
//   wave_ping_pong: [Rg32Float; 2]  // (eta_m, v_z_m_s), 2 x 2.00 MiB
//   wave_bathy:     Rg32Float       // (z_surf_m, depth_H_m; H <= 0 = solid shore), 2.00 MiB
```

## Budgets

- **`docs/nfr.md` §2 Frame (`Floor` 1080p `<= 16.6 ms`, `Rich` 1080p `<= 16.6 ms` on RTX 3080 Laptop under `ADR-0136`):** `"water wave"` (`FRAME_PASSES` slot right before `"hit"`) dispatches `0` workgroups (`0.00 ms`) on dry worlds and `64 x 64` `8 x 8` workgroups (`<= 0.15 ms` target on RTX 3080 `Floor`/`Rich`) on liquid worlds; `hit.wgsl` adds `4` `Rg32Float` `textureLoad` taps only on pixels that hit a `LIQUID` surface within `38.4 m`. Measured via 2-pair RTX 3080 ABBA (`PassTimer` `gpu:water wave` and `gpu:hit`) on `ruins --shot lake`.
- **`docs/nfr.md` §3 Memory (`<= 1.5 GB` misc VRAM):** `+0 B` on dry worlds; `+6.00 MiB` (`6.29 MB`) lazy `Rg32Float` textures plus `2 KiB` impulse buffer on liquid worlds (`36.9 %` of `1.5 GB`). `SAMPLED_TEXTURES_NEEDED` and `STORAGE_BUFFERS_NEEDED` unchanged (`+0` limit raises).
- **`docs/nfr.md` §6 Determinism & §8 Collision/physics:** `64` active buoyant colliding bodies in water `<= 1.75 ms` CPU median (`+0.25 ms` over Plan 0172's `1.50 ms` dry 64-body line) and `128` hydrostatically sleeping floating bodies `< 25 us` on Ryzen 9 5900HS via `cargo bench -p svet-physics --bench step`; cross-platform replay hash pinned in `crates/svet-dst/tests/physics.rs`.

## Risks & open questions

- **Fixed-point `i64`/`i128` quadratic drag overflow or velocity reversal on high-speed impact:** `v_cb * |v_cb| * A_proj * rho_fluid` overflows `i64` at terminal fall speeds; accumulate Morison drag in `i128` and clamp the single-tick drag impulse magnitude to `<= 0.85 * M_eff * |v_cb|` so high-speed boulder entry brakes smoothly and never reverses sign.
- **Discrete-tick bobbing preventing floating sleep:** Sub-voxel `1/256`-unit buoyancy quantization around equilibrium draft could keep floating crates awake forever; add a narrow deadband around zero net hydrostatic force (`|F_b - M g| <= 2` fixed units) once `|lin_vel|` and `|ang_vel|` drop below the hydrostatic sleep floor for `SLEEP_TICKS`.
- **2D shallow-water PDE CFL blowup on slow frames (`dt >= 33 ms`) or deep pelagic ocean (`H = 40 m` in `apps/atoll`):** Clamp effective phase-speed depth `H_max = 3.0 m` (`c_max = 5.42 m/s`, matching deep-water capillary/short-gravity transition at `0.15 m` grid pitch), clamp frame `dt <= 0.05 s`, and run `1..=4` substeps (`CFL <= 0.60 < 1 / sqrt(2)`) with `NaN`-safe clamp guards.
- **Multi-elevation water crosstalk (e.g. a flooded cave beneath a lake):** `wave_bathy` stores the top liquid elevation `z_surf_m` per `(x, y)` texel, and `hit.wgsl` applies `grad(eta)` only when `|p_s.z * voxel_size - z_surf_m| < 0.35 m`.

## What this plan does NOT do

- **Multi-tick chunk-scale cellular fluid flow, waterfalls and draining basins:** Active-brick cellular fluid spreading (`Powder`, `Liquid`, `Decay`), sloped river flow vectors, waterfall risers and shoreline surf foam stay in Water 2 (`docs/backlog/look-and-light.md`) and Physics 6 ([ADR-0094](../../adrs/0094-chunk-scale-dynamics-are-a-seeded-cellular-step-over-active-bricks-one-logged-op-a-tick.md), `docs/backlog/world-and-streaming.md`).
- **GPU-to-CPU wave readback or controllable boat vehicles:** Client GPU `eta` textures are never read back to CPU (`BodyWorld` drives wave-to-body heave, pitch and push deterministically from its own fixed-point radial wave-packet ring); player-steered oars/sails and character-on-raft riding belong to Physics 4–5 (`docs/backlog/world-and-streaming.md`).
- **3D breaking-wave silhouettes, spray particles or underwater splash audio:** Surface geometry stays flat voxel faces with perturbed normals ([ADR-0029](../../adrs/0029-liquid-surfaces-as-analytic-wave-normals-with-traced-reflection-and-refraction.md)); GPU splash droplets and `svet-audio` splash foley pair with Physics 2 micro-rubble / contact audio (`docs/backlog/world-and-streaming.md`).

## What this removes

- Removes `svet-sim`'s temporary Water 1 rule treating `MaterialFlags::LIQUID` voxels as solid blocking floors (`crates/svet-sim/src/body.rs`), replacing it with liquid passability, wading drag and swim lift, and retires Water 2's placeholder `[Ring; 32]` analytic circle-sprite sketch in favor of the depth-aware 2D shallow-water heightfield.

**Knob growth:** `+0` CLI flags, `+0` `RenderSettings` rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-26 | owner | 1, 2, 3, 4 | Progressive water-entry horizontal momentum retention, bolder visible `WaveImpulse` splash/wake crests, and deterministic 32-slot fixed-point radial wave-packet coupling in `BodyWorld` (`0` GPU->CPU readback) waking and pushing neighboring floating props. |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Walking skeleton — fixed-point Archimedes buoyancy at `C_b`, hydrodynamic drag and `svet-dst` replay | dev | done (fixed-point `WaterImpulse` + `scripts/check-surface.mjs` pin update) |
| 2: Lazy toroidal GPU 2D shallow-water heightfield (`water_wave.wgsl`) and surface-normal coupling | dev | done (`compose.rs`/`layout_tests.rs`/`readings.rs`/`surface.rs`/`gpu_liquid.rs` + `scripts/check-surface.mjs` pin update) |
| 3: `svet-sim` wading/swimming, `flythrough` prop archetypes, `gpu_water_waves` tests and rehearsal | dev | done (streamed `[G]` walk enablement, lazy prop rows, `profiler/names.rs` `"gpu:water wave"`, `fields.rs` internals fix, `step.rs` bench + `gpu_ruins.rs` reading stills) |
| 4: Owner window on `ruins --shot lake` (and `--source beach`) buoyancy, wakes and shore reflections | human | done (2026-12-26; `wave1-2` Run 2: "2 all good") |
| 5: Lavapipe goldens and NFR §2, §3 and §8 readings | dev | done (2026-12-26; `water_waves_splash.png` `0.0000 %`, NFR §2/§3/§8 met, incremental bathymetry culling + plunge-gated wave packets) |

### Notes

- Phase 1: `svet_physics::WaterImpulse` keeps integer `Fixed3`/tick fields (`pos_xy`, `z_surf`, `radius`, `dv_sub`, `vel_xy`) so `crates/svet-physics/src/hydro.rs` stays 100 % float-free under `scripts/check-determinism.mjs` without adding a float exemption; `apps/flythrough` converts to metric `svet_render::WaveImpulse` at drain time. Updated `scripts/check-surface.mjs` pins (`svet_physics`: `+DEFAULT_LIQUID_DENSITY`, `+WaterImpulse`).
- Phase 2: Updated `scripts/check-surface.mjs` pins (`svet-render`: `+MAX_WATER_IMPULSES`, `+WATER_WAVE_RES`, `+WATER_WAVE_TEXEL_M`, `+WaveImpulse`; the workspace stores surface pins in `scripts/check-surface.mjs` rather than `scripts/surface/svet-render.txt`), registered `water_wave.wgsl` and its uniform layout mirrors in `crates/svet-render/src/{frame/compose.rs,layout_tests.rs}`, added debug readback helpers in `crates/svet-render/src/frame/readings.rs`, bumped `FRAME_PUB_FNS` (`66 -> 67` for `Frame::push_wave_impulses`) in `crates/svet-render/tests/cpu/surface.rs`, and updated `crates/svet-render/tests/gpu_liquid.rs` (`dry_worlds_keep_zero_liquid_frame_bytes`) for the `+6.00 MiB` lazy shallow-water heightfield on liquid worlds (`+0 B` dry).
- Phase 3: Added `svet-physics` to `crates/svet-render/Cargo.toml` `[dev-dependencies]` for the end-to-end `BodyWorld` boulder-splash Fresnel test in `crates/svet-render/tests/gpu_water_waves.rs`; extended `crates/svet-physics/benches/step.rs` with `step_64_active_buoyant` (`1.147 ms` median) and `step_128_sleeping_floating` (`2.71 ns` median) and `apps/flythrough/tests/gpu_ruins.rs` with `mod reading::lake_waves_stills_and_pass_timings` for RTX verification stills (`live/stills/lake-splash-waves.png`, `live/stills/lake-floating-props.png`) and 1080p `gpu:water wave` timings (`0.0364 ms` `Floor`, `0.0354 ms` `Rich`); enabled in-window `[G]` walk/wade/swim on streamed worlds (`apps/flythrough/src/{fly.rs,toggles.rs,toggles/needs.rs,run/keys.rs,run/menu_edit_tests.rs}`) once the camera's foot chunk is resident (keeping startup `--walk` bounded-only) so `--source ruins --shot lake` supports walking/wading/swimming directly; lazily appended the 6 density-calibrated prop material rows (`600`, `550`, `2600 kg/m^3`) in `Net::ensure_props` on first `drop_prop` so sessions without prop drops append `+0` rows to `LogFile::materials`; registered `"gpu:water wave"` in `apps/flythrough/src/profiler/names.rs`; and replaced `svet_render::internals::MAX_AGE` with `127` in `apps/flythrough/src/settings_file/fields.rs:24` to fix a pre-existing base-`main` (`ca4f0386`) violation in `the_apps_reach_no_internals_outside_their_tests`.
- Pre-close fixes: added `"buoyancy"` to `scripts/test-changed.test.mjs`, renamed `labelled` -> `labeled` in `apps/flythrough/src/entities/bodies.rs`, stamped commit SHAs on Phase 2/3 readings in `docs/plans/logs/0184.md`, and sized `DigInput::encode` capacity to `112` bytes with a `109`-byte `DropProp` round-trip test in `apps/flythrough/logic/src/lib.rs`.
- Phase 4 rework (2026-12-26): merged `main` (`v0.101.0` + `3f1ddd55`, bumping `FRAME_PUB_FNS` `67 -> 68` in `crates/svet-render/tests/cpu/surface.rs` for `main`'s `media.rs` + Plan 0184's `push_wave_impulses`), implemented anisotropic `phi^2` horizontal entry drag + `32`-slot deterministic fixed-point `WavePacketRing` in `svet-physics` (updating `svet-dst` liquid vector pin to `0x3b2b_a839_7863_941b`, dry pin `0xf84c_2b80_4653_c35f` unchanged), tuned bolder shallow-water splash/wake crests with Stokes slope saturation (`HIT_WW_MAX_SLOPE = 0.46`), and updated `apps/flythrough/tests/gpu_ruins.rs` reading still to `1920 x 1080` `live/stills/lake-splash-waves-rework.png`.
- Phase 5 (2026-12-26, `13880005`): merged `main` (`5ab3932a`), replaced the scratch `mod reading` in `apps/flythrough/tests/gpu_ruins.rs` with `water_waves_splash_golden` (`160 x 90`, `8.655 s <= 9 s` on lavapipe, `0.0000 %` diff against blessed `apps/flythrough/tests/golden/water_waves_splash.png`), preserved `WaterWave` across `Frame::set_sizes`, added `GpuWorld::chunk_xy_uploads_since` incremental bathymetry culling in `crates/svet-render/src/{gpu_world/{stage,window,mod}.rs,frame/water_wave.rs}` (cutting streaming RTX 3080 `gpu:water wave` p50 from `0.42–0.58 ms` to `0.033–0.034 ms`), and gated `WavePacketRing::record_splash` (`!wave_forced && pre_vz <= -24`) in `crates/svet-physics/src/hydro.rs` so clustered floating bodies settle into hydrostatic sleep (`svet-dst` liquid vector pin `0xb2c7_42e0_dcb0_dc1d`, dry pin unchanged; `step_128_sleeping_floating = 2.88 ns`).
- Mode 4 fix (`f6798403`, 2026-12-27): held `Option<Arc<WaterWaveTargets>>` inside `WaterWaveInner` so `WaterWaveState::prepare` drops the `6.00 MiB` wave textures immediately when `!world.has_liquid()` while preserving them across `Frame::set_sizes` on liquid worlds, clearing `gpu_liquid::dry_worlds_keep_zero_liquid_frame_bytes` (`21/21` lavapipe `gpu_liquid,gpu_water_waves,gpu_ruins`, `water_waves_splash_golden = 7.683 s <= 9 s`).

### Close triggers

- **Public API changed:** `svet_physics::{DEFAULT_LIQUID_DENSITY, WaterImpulse, BodyWorld::drain_water_impulses}`, `svet_sim` wading/swim state, `svet_render::{MAX_WATER_IMPULSES, WATER_WAVE_RES, WATER_WAVE_TEXEL_M, WaveImpulse, Frame::push_wave_impulses, FRAME_PASSES}` (`"water wave"` slot)
- **Budget readings:** `docs/nfr.md` §2 (`gpu:water wave` `0.033–0.034 ms <= 0.15 ms`, `march GPU` `9.741–9.799 ms` Floor / `11.759–11.828 ms` Rich `<= 16.6 ms` on RTX 3080 1080p `ruins --shot lake`), §3 (`+6.00 MiB` / `+6,291,456 B` lazy liquid VRAM, `+0 B` dry `cave`), §6 (`svet-dst` buoyant replay vector `0xb2c7_42e0_dcb0_dc1d`), §8 (`step_64_active_buoyant = 1.1164 ms <= 1.75 ms`, `step_128_sleeping_floating = 2.88 ns < 25 us` on Ryzen 9 5900HS) — all at `13880005`
- **Tip check:** `scripts/lane.sh tip` exit `0` at `13880005` (`7/7` sole lavapipe tests + `22/22` `ci-cheap.mjs`; plus `scripts/lane.sh phase`, lavapipe `gpu_water_waves`+`gpu_ruins` `7/7 <= 9 s`, and Wasm component `4/4`)
- **Outstanding `human` phases:** none (Phase 4 approved 2026-12-26)

## Followups

- Water 2 river flow vectors, waterfall risers and shoreline surf foam in [`docs/backlog/look-and-light.md`](../../backlog/look-and-light.md), and Physics 4 character-on-raft riding + Physics 6 [ADR-0094](../../adrs/0094-chunk-scale-dynamics-are-a-seeded-cellular-step-over-active-bricks-one-logged-op-a-tick.md) cellular fluid spreading in [`docs/backlog/world-and-streaming.md`](../../backlog/world-and-streaming.md).
