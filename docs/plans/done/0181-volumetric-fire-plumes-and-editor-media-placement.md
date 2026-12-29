# 0181: Volumetric fire plumes and editor media placement

> **Status:** done 2026-12-29 (5 cm voxel flames, rising embers, dark drifting froxel smoke, ThermalEmitter and live editor media placement; +0 knobs, +0 B buffers)
> **Created:** 2026-12-20
> **Milestone:** M7 and M8 in `docs/roadmap.md`
> **Related ADRs:** ADR-0133, ADR-0044, ADR-0107, ADR-0115, ADR-0124, ADR-0125, ADR-0136
> **Runs:** after Plan 0180 and Plan 0189 (`apps/editor/src/app.rs` split)

## TL;DR

Layer physically based volumetric fire and rising smoke plumes onto [Plan 0180](0180-temporal-froxel-volumetrics-valley-fog-and-shafts.md)'s temporal froxel pipeline ([ADR-0133](../../adrs/0133-local-participating-media-use-a-temporal-world-meter-froxel-volume-with-bounded-game-writable-emitters.md); visual reference: Archreon Labs Devlog 1 `https://www.youtube.com/watch?v=O-r5DVO7_iE`): Planck blackbody flame emission (`1200–3500 K`), self-attenuating dark rising smoke with `solid_at` ceiling deflection, a generic `svet-runtime` coupled flickering light helper for braziers and vents, and live `svet-editor` / `flythrough` media placement and Inspector editing (`+0` knobs).

## Context & decision

[Plan 0180](0180-temporal-froxel-volumetrics-valley-fog-and-shafts.md) delivers the temporal 3D froxel volume and `MediaVolume` slab (`params: [f32; 3]` reserved for thermal curves), while [Plan 0170](0170-live-vox-import-and-3d-ghost-placement.md) and [Plan 0198](0198-unified-creative-belt-asset-palette-and-chrome.md) establish `svet-editor`'s 9-slot creative belt, contextual placement strip and protocol-driven scene editing. Per [ADR-0133](../../adrs/0133-local-participating-media-use-a-temporal-world-meter-froxel-volume-with-bounded-game-writable-emitters.md), this second 2-day slice turns `MediaVolume::SHAPE_PLUME` into full blackbody volumetric fire and rising self-shadowed smoke (zero new textures, zero gameplay nouns in `crates/`), adds a deterministic `svet-runtime::media` coupled thermal-light helper, upgrades castle braziers/torches and cave vents, and exposes live media placement and tuning in `svet-editor`.

## Implementation phases

### Phase 1: Planck blackbody fire emission, rising smoke advection and ceiling deflection
- **Owner skill:** dev
- **What:** Implement `SHAPE_PLUME | THERMAL_BLACKBODY` in `froxel.wgsl`: buoyant upward curl-turbulence temperature field (`peak_temp_k` white-yellow core -> orange flame tongues -> `< 900 K` dark soot smoke), rational Planck RGB curve, 3-tap analytic self-extinction toward sun and flame core (`Rich`/`Floor`), and `solid_at` ceiling deflection so smoke spreads under arches instead of piercing roofs.
- **Files touched:** `crates/svet-render/src/media.rs`, `crates/svet-render/src/frame/media.rs`, `crates/svet-render/src/shaders/froxel.wgsl` (kept `< 1,200` lines), `crates/svet-render/tests/gpu_media.rs`
- **Done when:** CPU unit tests in `crates/svet-render/src/media.rs` (`< 1 s`) verify `MediaVolume::thermal_plume` parameter clamping (`peak_temp_k`, `smoke_ratio`, `buoyancy_m_s`) and exact `bytemuck` packing; in `gpu_media` (`< 9 s` on lavapipe; RTX per-phase), a `3000 K` plume renders an incandescent base (`R > G > B` and luminance `> 4x` upper column), darkens a white back wall behind its upper smoke column (`T < 0.75`), and under a `2 m`-high stone ceiling produces `0` smoke emission or extinction (`delta < 1/255`) in the closed room above the ceiling.

### Phase 2: `svet-runtime` coupled thermal light driver and castle/cave showcase integration
- **Owner skill:** dev
- **What:** Add `svet_runtime::media::ThermalEmitter` (game-agnostic coupled `MediaVolume` + synchronized flickering `svet_render::Light` slot driven by explicit time `t_s` and seed) and wire it into `apps/castle` braziers/torches and `apps/flythrough` cave/outdoor thermal demo presets.
- **Files touched:** `crates/svet-runtime/src/media.rs`, `crates/svet-runtime/src/lib.rs`, `crates/svet-runtime/tests/media.rs`, `apps/castle/src/dressing.rs`, `apps/castle/src/lib.rs`, `apps/flythrough/src/lights.rs`, `apps/flythrough/src/run/{frame_prepare,tables}.rs`, `apps/flythrough/tests/gpu_castle_golden.rs`
- **Done when:** In `crates/svet-runtime/tests/media.rs` (`< 1 s`), `ThermalEmitter::sample(t_s)` is deterministic for identical `(seed, t_s)`, modulates light intensity smoothly within bounded `[0.75, 1.25]` (zero `NaN` or negative radiance), respects `MAX_LIGHTS` prioritization by distance to the camera, and keeps static fog/smoke emitters strictly constant at rest (`ADR-0076`); in `apps/flythrough/tests/gpu_castle_golden.rs` (`< 9 s` on lavapipe), dusk castle courtyard braziers show bright warm fire cores, rising smoke plumes and warm stone bounce on adjacent masonry.

### Phase 3: Live `media` protocol verb and `svet-editor` placement & Inspector controls
- **Owner skill:** dev
- **What:** Add the `media\tadd|move|set|remove|list` inspect verb in `svet-runtime::inspect` and `apps/flythrough` (with 3D wireframe bounds preview matching `Plan 0170`/`0198`'s belt and contextual placement strip) and wire `Fog Box`, `Smoke Plume` and `Fire Plume` placement, Hierarchy selection and Inspector sliders (`density`, `albedo`, `peak_temp_k`, `buoyancy`, `radius`, `height`, `coupled_light`) in `apps/editor`.
- **Files touched:** `crates/svet-runtime/src/inspect/session.rs`, `apps/flythrough/src/inspect/{mod,session,scene,roles,verbs,tree,tests}.rs`, `apps/flythrough/src/entities/belt.rs`, `apps/flythrough/src/run/placement.rs` (split submodule if needed so all `src/` files stay `< 1,200` lines), `apps/editor/src/{app,app_viewport,chrome,line,tree}.rs`, `apps/editor/src/ui/{mod,belt,settings}.rs`, `apps/editor/tests/cpu/placement.rs`, `apps/editor/tests/gpu_editor.rs`, `docs/flythrough.md`
- **Done when:** In `apps/flythrough/src/inspect/tests.rs` (`< 2 s`), `media\tadd\tfire\t...`, `media\tset\t...`, `media\tlist` and `media\tremove\t...` mutate the live `Run`'s media list without reloading the world and refuse volumes past `MAX_MEDIA_VOLUMES`; in `apps/editor/tests/cpu/placement.rs` (`< 2 s`), selecting `Fire Plume` in the placement strip/belt and dragging Inspector temperature/density sliders emits exact `media\t...` protocol commands (keeping zero host entry literals in `apps/editor/src/` per `ADR-0115`); in `gpu_editor` (`< 25 s` on lavapipe, `#[ignore = "soak"]`; RTX per-phase), clicking in the viewport spawns a live glowing fire plume visible in `scene_texture`.

### Phase 4: Owner window on volumetric fire, smoke plumes and live editor placement
- **Owner skill:** human
- **What:** Launch `svet-editor --source outdoor --castle --time 20:30` and `--source cave` on Linux to inspect castle braziers, ceiling-deflected indoor fire/smoke plumes, and live `Fog Box` / `Smoke Plume` / `Fire Plume` placement and Inspector sliders across `Floor` and `Rich`.
- **Files touched:** `docs/plans/logs/0181.md`
- **Done when:** Owner feedback on initial froxel plumes vs Archreon `O-r5DVO7_iE` is recorded in `docs/plans/logs/0181.md`.

### Phase 5: Crisp `5 cm` voxel flames, rising ember sparks and dark wind-drifting soot smoke
- **Owner skill:** dev
- **What:** Separate `THERMAL_BLACKBODY` rendering per Archreon (`O-r5DVO7_iE`): draw crisp 3-tier animated `5 cm` voxel flames and seeded rising `2–3.5 cm` ember/ash cube particles in a stateless instanced 3D cube pass (`thermal_draw.wgsl`, `+0 B` buffers), rework `froxel.wgsl` smoke into dark (`0.04..0.07`) detached wind-drifting puffs with zero upper emission and hearth self-shadowing, and drop brazier intensity (`~160–190` warm amber).
- **Files touched:** `crates/svet-render/src/shaders/{froxel,thermal_draw}.wgsl`, `crates/svet-render/src/frame/{compose,encode,media,pass_specs,pipelines,state}.rs`, `crates/svet-render/tests/gpu_media.rs`, `crates/svet-runtime/src/media.rs`, `apps/flythrough/src/lights.rs`, `docs/plans/logs/0181.md`
- **Done when:** `scripts/lane.sh phase` passes (`+0` knobs, all `src/` files `<= 1,200` lines, `+0 B` persistent buffers); deterministic `(seed, t_s)` flame/ember cubes occlude against `hit_pos` and stop at `solid_at` ceilings; night `castle 20:30` smoke reads as dark absorbing detached puffs (`0` white-cone blowout) while catching low-sun shafts by day; and exploration stills are logged.

### Phase 6: Owner re-check window on voxel flames, ember sparks and dark drifting smoke
- **Owner skill:** human
- **What:** Re-inspect `svet-editor --source outdoor --castle --time 20:30` (and daylight/low-sun toggle) and `--source cave` on Linux to verify crisp `5 cm` voxel flames, rising ember sparks, dark wind-drifting detached smoke puffs, ceiling deflection and live media placement.
- **Files touched:** `docs/plans/logs/0181.md`
- **Done when:** The owner approves the voxel flame + ember + dark drifting smoke look and live `svet-editor` placement feel in `docs/plans/logs/0181.md`.

### Phase 7: Record `ADR-0133` outcome, bless goldens and file NFR delta readings
- **Owner skill:** dev
- **What:** Apply any Phase 6 tuning, append Plan 0181's dated `## Outcome` to accepted `ADR-0133`, re-bless `gpu_castle_golden` on `SVET_REQUIRE_SOFTWARE_ADAPTER=1` lavapipe, and file RTX 3080 (`Floor`, `Rich`) active-fire NFR readings in `docs/nfr.md` / `docs/nfr/02-frame-budget.md`.
- **Files touched:** `docs/adrs/0133-local-participating-media-use-a-temporal-world-meter-froxel-volume-with-bounded-game-writable-emitters.md`, `crates/svet-render/tests/gpu_media.rs`, `apps/flythrough/tests/gpu_castle_golden.rs`, `apps/flythrough/tests/golden/`, `docs/nfr.md`, `docs/nfr/02-frame-budget.md`, `docs/backlog.md`, `docs/plans/logs/0181.md`
- **Done when:** `gpu_media` and `gpu_castle_golden` pass at `0.0000 %` on lavapipe (`<= 10 s` per gate test), workspace gate and `ci-cheap.mjs` exit 0, and `8` simultaneous fire plumes (`froxel_scatter` + `thermal_draw`) stay within `+0.35 ms` on RTX 3080 `Floor` (`+0.55 ms` `Rich`).

## Data shapes

```rust
// illustrative: crates/svet-runtime/src/media.rs (game-agnostic thermal emitter helper)
pub struct ThermalEmitter {
    pub seed: u32,
    pub base_m: [f32; 3],
    pub radius_m: f32,
    pub height_m: f32,
    pub peak_temp_k: f32,     // e.g. 2800.0 K (orange-gold core -> dark soot above)
    pub smoke_density: f32,   // extinction m^-1 in upper cooling column
    pub buoyancy_m_s: f32,    // upward plume advection speed
    pub wind_m_s: [f32; 3],   // lateral drift
    pub light_intensity: f32, // 0.0 for uncoupled plume, > 0.0 emits synchronized Light
    pub light_bounce: bool,   // sets Light::BOUNCE when coupled
}
```

## Budgets

- **`docs/nfr.md` §3 Memory:** `+0 B` GPU textures or buffers over [Plan 0180](0180-temporal-froxel-volumetrics-valley-fog-and-shafts.md) (reuses `MediaVolume::params: [f32; 3]` and `MAX_MEDIA_VOLUMES = 32` slab).
- **`docs/nfr.md` §2 Frame (estimates, verified at close via `PassTimer` 2-pair ABBA on RTX 3080 Laptop `Floor`/`Rich` 1080p with `8` active fire plumes in `--source outdoor --castle --time 20:30` under `ADR-0136`):**
  - `froxel_scatter` with `8` active `THERMAL_BLACKBODY` plumes (culled per-froxel by AABB before evaluating curl noise or 3-tap self-extinction): estimated `+0.10–0.25 ms` RTX `Floor`, `+0.20–0.45 ms` RTX `Rich`.

## Risks & open questions

- **Flicker vs. `ADR-0076` stillness rule:** Only explicit `THERMAL_BLACKBODY` plumes and their coupled `ThermalEmitter` lights animate over `t_s`; `ThermalEmitter::sample(0.0)` with fixed seed/time produces bit-identical stills for headless lavapipe goldens and `Plan 0146` settled takes, while static fog/smoke volumes with `velocity_m_s == [0.0; 3]` stay bit-steady at rest.
- **Close-range fire sharpness:** At `1–2 m` distance, `Medium` (`128 x 72 x 64`) froxels are `~3–6 cm` wide (`~1.5–4 cm` on `Rich`). If Phase 4's owner window asks for sharper sub-2 cm glowing ember sparks around fire cores, that stays a clean follow-up riding `docs/backlog/look-and-light.md`'s client GPU particle buffer rather than adding a separate ray-marched fire pass here.

## What this plan does NOT do

- Does not run Eulerian/Navier-Stokes fluid grids or cellular fire propagation across `svet-world` wood voxels (cellular voxel combustion belongs to [ADR-0094](../../adrs/0094-chunk-scale-dynamics-are-a-seeded-cellular-step-over-active-bricks-one-logged-op-a-tick.md) physics/dynamics).
- Does not build a general-purpose stateful GPU collision particle buffer (`thermal_draw.wgsl` instances stateless deterministic 3D flame/ember cubes directly from `MediaVolume`; stateful gameplay VFX particles remain in `docs/backlog/look-and-light.md`).
- Does not serialize placed editor media volumes to a custom scene file format (deferred to `svet-editor` scene persistence / [ADR-0072](../../adrs/0072-designer-authoring-is-a-layered-text-stack-text-files-a-separate-compiler-an-optional-editor.md)).

## What this removes

- Nothing removed in `crates/` (purely populates the reserved `SHAPE_PLUME` / `params: [f32; 3]` contract introduced by [Plan 0180](0180-temporal-froxel-volumetrics-valley-fog-and-shafts.md)); in `apps/castle`, replaces static un-animated fire-voxel placeholders on courtyard braziers with live `ThermalEmitter` plumes.

**Knob growth:** `+0` flags, `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-29 | architect | 1, 2, 3, 5 | Pre-lane drift refresh against `main`: wired `run/tables.rs` (`set_media`), `svet-runtime::inspect` (`session.rs`) + `flythrough/src/inspect/{mod,session,scene,roles}.rs`, Plan 0189/0198 editor modules (`app_viewport.rs`, `chrome.rs`, `ui/belt.rs`, `tests/cpu/placement.rs` avoiding `panel.rs`'s 1,988/2,000-line cap), accepted `ADR-0133` outcome append, and `ci-cheap.mjs` exit 0. |
| 2026-12-29 | architect | 4–7 | Owner Phase 4 window rejected blurry white froxel cones against Archreon `O-r5DVO7_iE` (`archreon.com/journal/water-weather-fire-and-a-fox`): added Phase 5 stateless instanced `5 cm` 3-tier voxel flames + rising ember cubes (`thermal_draw.wgsl`), dark detached wind-drifting soot puffs in `froxel.wgsl` with hearth self-shadowing, toned-down warm brazier intensity (`~160–190`), and Phase 6 re-check window ahead of close. |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Planck blackbody fire emission, rising smoke advection and ceiling deflection | dev | done |
| 2: `svet-runtime` coupled thermal light driver and castle/cave showcase integration | dev | done |
| 3: Live `media` protocol verb and `svet-editor` placement & Inspector controls | dev | done |
| 4: Owner window on volumetric fire, smoke plumes and live editor placement | human | done (rejected blurry white froxel smoke cone vs `O-r5DVO7_iE`; requested Archreon-style voxel flames, embers & dark drifting smoke) |
| 5: Crisp `5 cm` voxel flames, rising ember sparks and dark wind-drifting soot smoke | dev | done |
| 6: Owner re-check window on voxel flames, ember sparks and dark drifting smoke | human | done (overall pass on `castle` & `cave`; Phase 7 slows flame flicker, smooths froxel smoke IGN/temporal noise, and warms coupled brazier light color toward golden-orange/red) |
| 7: Record `ADR-0133` outcome, bless goldens and file NFR delta readings | dev | done |

### Notes

- **Phase 5 deviations (same-crate wiring & rig):** Added `crates/svet-render/src/frame/thermal.rs` (kept `encode.rs` at `1,193 <= 1,200` lines), shared `RubbleState::ensure_depth` (`rubble.rs`, `1,198` lines, `+0 B` idle / `+0 B` vertex/particle buffers), registered `"thermal draw"` across `compose.rs`, `lib.rs`, `reload.rs`, `fsr2/mod.rs`, `layout_tests.rs`, `svet-runtime::profiler`, and `flythrough::profiler::names`, lowered default soot `albedo` to `[0.05, 0.05, 0.055]` (`media.rs`), and matched `off`/`on` 2-frame settle and `18:24` dusk exposure (`0.75`) in `castle_dusk_courtyard_braziers_fire_smoke_and_bounce` (keeping all assertion bars identical).
- **Phase 7 deviations (same-crate fix & palette golden):** Added `lights_history_jump` in `crates/svet-render/src/frame/{media,lights}.rs` so smooth coupled firelight flicker preserves 8-stratum IGN froxel temporal accumulation instead of resetting every frame; re-blessed `apps/flythrough/tests/golden/chooser.png` on lavapipe for Phase 3's `Fog Box` / `Smoke Plume` palette entries (all other goldens unchanged at `0.0000 %`).

### Close triggers

- **Public API changed:** `svet_render::MediaVolume::thermal_plume` / `THERMAL_BLACKBODY`, `svet_runtime::media::ThermalEmitter`
- **Budget readings:** `docs/nfr.md` §2 (`froxel_scatter + thermal_draw`: `+0.428 ms` `Floor` / `+0.709 ms` `Rich` for `14` active fire plumes in `castle 20:30` = `~+0.245 / +0.405 ms` per `8` plumes, `gpu frame` `13.89–14.18` `Floor` / `15.37–15.48 ms` `Rich`, `+0 B` vertex/particle buffers) on RTX 3080 Laptop
- **Tip check:** `scripts/lane.sh tip` exit 0 at `4fcf740d3` (`7/7` sole gate tests + `24/24` cheap gates; solo lavapipe `gpu_media` `5.531 / 6.362 s`, `castle_dusk_courtyard_braziers_fire_smoke_and_bounce` `9.183 s`, all `<= 10 s`)
- **Outstanding `human` phases:** none

## Followups
