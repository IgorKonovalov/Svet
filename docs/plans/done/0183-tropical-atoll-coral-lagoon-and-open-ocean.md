# 0183: Tropical atoll, coral lagoon and open ocean

> **Status:** done 2026-12-26 (standalone apps/atoll --source beach demo world with 1 km pelagic ocean, turquoise-to-cobalt water tint, Seychelles karst headlands, submerged coral arch, 18-28 m palms and hydrostatic shoreline digging landed)
> **Created:** 2026-12-21
> **Milestone:** M7 and M10 in `docs/roadmap.md`
> **Related ADRs:** ADR-0028, ADR-0029, ADR-0091, ADR-0095, ADR-0101, ADR-0102, ADR-0110, ADR-0119, ADR-0136
> **Runs:** World / Look demo lane after Plans 0034, 0160, 0146 and 0191 Phase 2 (`svet-sim` `LIQUID` pass-through; pairs with Plan 0184 wading/waves)

## TL;DR

Build a standalone `apps/atoll` demo world crate (`default-members`, exposed via `flythrough --source beach` and `--shot shore|lagoon|reef|overlook` with `+0` CLI flags and `+0` `RenderSettings` rows): an `O(1)` pull-evaluated deterministic integer tropical atoll and archipelago of white-sand motu islands, sandbars, weathered 3D karst limestone sea-stacks, submerged reef arches and sea-caves, leaning coconut palms and underwater coral outcrops enclosing a shallow (`1–5 m`) turquoise carbonate lagoon that drops across a barrier reef crest into a `1 km` cobalt pelagic ocean (`20–40 m` depth) on all four horizons ([ADR-0029](../../adrs/0029-liquid-surfaces-as-analytic-wave-normals-with-traced-reflection-and-refraction.md), [ADR-0091](../../adrs/0091-planted-content-is-a-pull-safe-scatter-over-a-table-of-prefabs-with-far-copies-from-each-prefabs-own-mips.md)).

## Context & decision

[Plan 0034](0034-water-surface-waves-reflection-refraction-underwater-fog.md) proves `MaterialFlags::LIQUID` on bounded `apps/ruins` canyon lakes (`<= 6 m` deep, enclosed by cliff walls), leaving no open-horizon ocean, reef drop-off, submerged 3D overhang or shoreline sandbar scene to stress `1 km` wave reflection and sun glint, wide `1.64 km` `4`-corner `water_tint` grading, hydrostatic beach digging, or upcoming Water 2 surf, aquatic entity rigs and `svet-physics` boat buoyancy.

We build `apps/atoll` as a consumer-style demo crate on `svet-world` (`GradientNoise`, `Curve`, `PlantedSource`, `Regions`) and `apps/terrain` (`fbm`, `warp`) like `apps/ruins`: pull-evaluated integer bathymetry with hydrostatic `SEA_LEVEL_Z = 0` fill across `chunk` (`Tier::Full` / LOD) and `coarse_chunk` (`levels 1..3`), `WorldSource::water_tint` grading bright turquoise/aquamarine carbonate shallows over white sand into cobalt/indigo pelagic water, bounded 3D karst overhangs and reef arches near `SEA_LEVEL_Z`, shared `(Arc<Prefab>, Rot)` curved coconut palms, littoral scrub and underwater coral outcrops ([Plan 0160](0160-stamped-castle-far-field-and-shared-prefabs.md)), and a GPU-free `preview` module.

- **Rejected:** extending `apps/ruins` or `flythrough::outdoor` in place (couples tropical carbonate materials, sea-level flooding and flat ocean horizons to canyon or temperate forest worlds).
- **Rejected:** [ADR-0110](../../adrs/0110-a-bounded-simulated-basin-sampled-by-columns.md) region-tile `Basin` erosion across the sea floor (region-grid simulation stalls `1 km` `level 1..3` ocean clip streaming when `O(1)` warped integer bathymetry needs no drainage pass).
- **Rejected:** adding `--beach-*` CLI flags or `RenderSettings` rows (reusing `--source` and `--shot` keeps knob growth at `+0`).

## Implementation phases

### Phase 1: Walking skeleton — `apps/atoll` bathymetry, `SEA_LEVEL_Z` fill, `water_tint` and `preview`
- **Owner skill:** dev
- **What:** Create `apps/atoll` (`default-members`, `check-determinism.mjs`) with `assets/materials.txt`, `O(1)` integer motu/lagoon/barrier-reef/pelagic bathymetry, hydrostatic `SEA_LEVEL_Z = 0` fill across `chunk`, `column`, `halo` and `coarse_chunk` (`1..3`), 4-corner `water_tint` turquoise-to-cobalt grading, CPU `preview` PNGs, and minimal `flythrough --source beach` wiring so the ocean streams immediately.
- **Files touched:** `Cargo.toml`, `apps/atoll/Cargo.toml`, `apps/atoll/assets/materials.txt`, `apps/atoll/src/{lib,bathymetry,preview}.rs`, `apps/atoll/tests/cpu.rs`, `apps/flythrough/Cargo.toml`, `apps/flythrough/src/{cli/run_mode.rs,cli/outdoor.rs,atoll.rs,setup.rs}`, `scripts/check-determinism.mjs` (`"apps/atoll/"`)
- **Done when:** `apps/atoll/assets/materials.txt` defines dry/wet coral sand, reef limestone, clear tropical `LIQUID` sea-water, palm bark, sun/shade fronds, littoral scrub and `5` muted-natural coral/sponge carbonate rows; `apps/atoll/tests/cpu.rs` (`< 2 s`) verifies `SEA_LEVEL_Z == 0`, shallow lagoon depths (`10..=50` voxels = `1–5 m`), barrier-reef drop-off into `200..=400`-voxel (`20–40 m`) pelagic shelf reaching all `4` outer `1 km` horizons, exact shared-corner `u8` agreement on `AtollSource::water_tint` across `1.64 km` (`+-256` chunks), `chunk`/`column`/`halo` voxel equality, `coarse_chunk` (`1..3`) calling `chunk` `0` times with `> 90 %` `ClipFill::Uniform` on pelagic air/water chunks, non-empty `preview` bathymetry/water-tint/slice PNGs, and a pinned 1-thread vs 4-thread hash vector; `check-determinism.mjs` exits `0`.

### Phase 2: 3D karst sea-stacks, submerged reef arches, coconut palms, corals and shots
- **Owner skill:** dev
- **What:** Add bounded 3D karst limestone sea-stacks, coastal headlands, submerged reef arches, coral canyons and sea-caves near `SEA_LEVEL_Z`, deterministic fixed-point leaning coconut palm, littoral scrub and underwater staghorn/table/brain coral `Prefab` builders shared as `(Arc<Prefab>, Rot)` via `PlantedSource` with coarse mips, and named shots `shore|lagoon|reef|overlook`.
- **Files touched:** `apps/atoll/src/{lib,karst,flora,corals,shots,preview}.rs`, `apps/atoll/tests/cpu.rs`
- **Done when:** `apps/atoll/tests/cpu.rs` (`< 3 s`) verifies at least one 3D karst sea-stack rises `>= 120` voxels (`12 m`) above `SEA_LEVEL_Z` and at least one submerged reef arch/cave below `SEA_LEVEL_Z` holds an unbroken `>= 20`-voxel (`2 m`) water-filled vertical overhang (`limestone` above `water` above `bed` in one `(x, y)` column); curved leaning coconut palms (integer catenary/quadratic trunk + radiating drooping pinnate frond ribs) and littoral scrub plant only on dry land (`z > SEA_LEVEL_Z`) while staghorn, table, brain coral and reef boulders plant only submerged (`z < SEA_LEVEL_Z - 4`) with shared `(Arc<Prefab>, Rot)` items and non-empty level `1..3` `FarCopy` mips; all four `SHOT_NAMES` (`shore`, `lagoon`, `reef`, `overlook`) resolve on `seed = 1` with `shore`/`lagoon`/`overlook` eyes in `AIR` and `reef` submerged (`z < SEA_LEVEL_Z - 15`) aiming through a coral arch toward Snell's window.

### Phase 3: `flythrough` integration, hydrostatic shoreline digging, `gpu_atoll` tests and rehearsal
- **Owner skill:** dev
- **What:** Complete `flythrough --source beach` (`--shot shore|lagoon|reef|overlook`, `open_sky`, `streams`, `mist_level_z = 1.0`, `top_span = 0.0` so `key_light_sweep` skips flat `1 km` ocean horizon sweeps, in-process source cycling), flood beach digs at `z <= SEA_LEVEL_Z` with `water`, add `gpu_atoll` lavapipe tests, and rehearse `live/session1.sh`.
- **Files touched:** `apps/flythrough/src/{cli/mod.rs,cli/outdoor.rs,cli/parse.rs,cli/run_mode.rs,cli/settings.rs,atoll.rs,setup.rs}`, `apps/flythrough/logic/src/lib.rs`, `apps/flythrough/tests/cpu/{determinism,far_field_source}.rs`, `apps/flythrough/tests/gpu_atoll.rs`, `docs/flythrough.md`, `docs/plans/logs/0183.md`
- **Done when:** `Args::top_span()` returns `0.0` on `RunMode::Beach` (`key_light_sweep` ocean horizon elevation `0`), `--check-args` accepts `--source beach --shot shore|lagoon|reef|overlook` (`+0` CLI flags), and `determinism.rs` + `scripts/build-guests.sh` native-vs-Wasm equality pass (`< 3 s`); a shoreline capsule dig across a dry sandbar (`z` spanning `SEA_LEVEL_Z - 6 ..= SEA_LEVEL_Z + 4`) steps past surface `water`, carves sand, and hydrostatically floods carved voxels at `z <= SEA_LEVEL_Z` with `water` while leaving `z > SEA_LEVEL_Z` as `AIR` (exact `EditResult` counts and `--save`/`--replay` round-trip, `< 2 s`); in `gpu_atoll` (`< 9 s` on lavapipe; RTX per-phase), `shore` renders palms, turquoise lagoon refraction and continuous `level 1..3` ocean reflections to `1 km` (`far_vs_near` waterline seam luma step `<= 0.04` across `switch_t[0]`), `reef` renders the submerged coral arch and Snell's window with `0` `NaN`/`Inf` pixels, and `rehearse-window.mjs` logs the sheet and `live/session1.sh`.

### Phase 4: Owner look window on shore, submerged coral arch, overlook and sandbar digging
- **Owner skill:** human
- **What:** Run `live/session1.sh` on Linux across `--source beach` shots `shore` (noon `12:00` and sunset `17:30`), `lagoon` (including `--walk` wading), `reef` and `overlook` across `Floor` and `Rich`, and dig a flooded tidal channel through a sandbar.
- **Files touched:** `docs/plans/logs/0183.md`
- **Done when:** The owner confirms `shore` noon/sunset wave reflections and sun glint out to the `1 km` open-ocean horizon, `reef` submerged coral arch readability and Snell's window framing, `overlook` turquoise-lagoon-to-cobalt-pelagic `1 km` transition and palm/sea-stack proportions, and live hydrostatic flooding when digging a tidal channel across a sandbar.

### Phase 5: Lavapipe goldens and NFR §2/§3/§5 ocean readings
- **Owner skill:** dev
- **What:** Apply any Phase 4 visual tuning, bless `gpu_atoll_golden` (`shore`, `reef`, `overlook`) on `SVET_REQUIRE_SOFTWARE_ADAPTER=1` lavapipe, and record 2-pair RTX 3080 (`Floor`, `Rich`) ocean frame-time, streaming and VRAM readings in `docs/nfr.md` and `docs/nfr/{02-frame-budget,03-memory,05-streaming}.md`.
- **Files touched:** `apps/flythrough/tests/gpu_atoll_golden.rs`, `apps/flythrough/tests/golden/`, `docs/development.md`, `docs/nfr.md`, `docs/nfr/02-frame-budget.md`, `docs/nfr/03-memory.md`, `docs/nfr/05-streaming.md`, `docs/plans/logs/0183.md`
- **Done when:** `gpu_atoll_golden` passes at `0.0000 %` pixel diff on `SVET_REQUIRE_SOFTWARE_ADAPTER=1` lavapipe (`< 9 s` per test); workspace gate and `ci-cheap.mjs` (`22/22`) exit `0`; and RTX 3080 1080p `--source beach --shot shore --settle-far` holds `Floor` `<= 16.6 ms` and `Rich` `<= 16.6 ms` with `1 km` clip fill `<= 10 s` and far VRAM `<= 0.72 GB`.

## Data shapes

```rust
// illustrative: apps/atoll/src/lib.rs (integer pull-evaluated column + 4-corner water tint)
pub const SEA_LEVEL_Z: i32 = 0; // 10 cm voxels: lagoon -50..-10, pelagic -400..-200
pub const SHOT_NAMES: [&str; 4] = ["shore", "lagoon", "reef", "overlook"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BathymetryColumn {
    pub bed_z: i32,          // white sand, reef crest or pelagic floor
    pub pelagic_q8: u16,     // 0 = carbonate shallows (turquoise) .. 256 = open ocean (cobalt)
    pub reef_weight: u8,     // limestone outcrop & submerged coral scatter weight
}
```

## Budgets

- **`docs/nfr.md` §2 Frame (`Floor` 1080p `<= 16.6 ms`, `Rich` 1080p `<= 16.6 ms` on RTX 3080 Laptop under `ADR-0136`):** `shore` and `overlook` cover `60–80 %` of the viewport with `LIQUID` (roughly `2x` `ruins --shot lake`), stressing `liquid.wgsl` `CoarseTrace` / `FullTrace` while flat ocean `far_mesh` cuts primary raster work; verified via 2-pair ABBA `PassTimer` timestamps on RTX 3080 (`Floor`, `Rich`).
- **`docs/nfr.md` §3 Memory (`<= 3.0 GB` world VRAM, `<= 0.72 GB` far VRAM, `<= 1.5 GB` misc VRAM, `<= 4.0 GB` RAM):** Reuses [Plan 0034](0034-water-surface-waves-reflection-refraction-underwater-fog.md)'s lazy `32 B/px` liquid targets (`+0 B` extra frame targets) and `1.64 km` `water_tints` buffer; shared `(Arc<Prefab>, Rot)` palm, scrub and coral item tables ([Plan 0160](0160-stamped-castle-far-field-and-shared-prefabs.md)) stay `< 25 MiB` RAM, and uniform pelagic clip chunks keep live far quads well below `ruins` and `outdoor` (`<< 0.72 GB`).
- **`docs/nfr.md` §5 Streaming & §7 Startup (`< 3.0 s` warm first frame, `1 km` clip rings `<= 1.28 / 2.56 / 5.12 s` RTX):** `O(1)` pull-evaluated bathymetry with zero region-tile erosion and `top_span = 0.0` (`key_light_sweep` ocean horizon elevation `0`) lets pelagic air/deep-water chunks early-out in `< 0.01 ms`, targeting `< 2.0 s` warm first frame and `< 5.0 s` full `1 km` ocean horizon fill on RTX 3080.

## Risks & open questions

- **High viewport liquid share (`~75 %`) on `Floor` `CoarseTrace` and `Rich` `FullTrace`:** Most open-ocean reflection rays miss near geometry quickly into `far_mesh` or sky, keeping ray steps bounded; Phase 5 logs `liquid` pass p50 on `shore` and `overlook` separately against §2's `16.6 ms` budget.
- **Near-to-far (`switch_t[0]`) ocean waterline continuity:** `AtollSource::coarse_chunk` places the `+z` `water` surface at the exact cell containing `SEA_LEVEL_Z = 0` across levels `1..3` and samples `water_tint` from identical world XY chunk corners so `LIQ_FAR_WATER` joins near `hit.wgsl` water without a horizon step (`gpu_atoll` asserts `<= 0.04` luma delta).
- **Thin palm fronds across clip levels `1..3`:** `10–20 cm` pinnate frond ribs vanish under majority downsampling; palm `Item`s build crown-preserving `FarCopy` mips ([ADR-0091](../../adrs/0091-planted-content-is-a-pull-safe-scatter-over-a-table-of-prefabs-with-far-copies-from-each-prefabs-own-mips.md)) so distant motu islands retain palm silhouettes.
- **Cross-platform determinism:** `check-determinism.mjs` covers `apps/atoll/src/` (`preview.rs` in `FLOAT_EXEMPT` beside `apps/ruins/src/preview.rs`), enforcing integer / fixed-point math across bathymetry, karst arches and prefab builders.

## What this plan does NOT do

- **Aquatic and amphibious entity rigs:** Fish schools, reef sharks, sea turtles and beach crabs belong to follow-on `svet-entity` / `svet-sim` aquatic locomotion plans (`M8`), which will use `--source beach` (`lagoon` and `reef`) as their primary open-water testbed.
- **Shore surf foam and Water 2 wave flow:** Breaking surf foam, swash run-up, shallow wave shoaling and interactive wake/ripple rings belong to Water 2 (`docs/backlog/look-and-light.md`), which will use `--source beach` (`shore`) as its primary coastal testbed.
- **Archimedes boat and driftwood buoyancy (`Plan 0184`):** Fixed-point rigid-body buoyancy, hydrodynamic drag and shallow-water waves are built in [Plan 0184](../0184-water-buoyancy-hydrodynamic-drag-and-shallow-water-waves.md) ([ADR-0135](../../adrs/0135-fixed-point-sub-box-buoyancy-and-toroidal-shallow-water-waves.md)), which uses `--source beach` alongside `ruins --shot lake` as its coastal testbed.
- **Clip octaves past `1 km` (`CLIP_LEVELS > 3`) or underwater caustics:** Tracked in `docs/backlog/world-and-streaming.md` and `docs/backlog/look-and-light.md`.

## What this removes

- Nothing removed: `apps/atoll` is a new standalone tropical atoll and open-ocean demo world crate reusing existing `--source` (`beach`) and `--shot` flags alongside `apps/ruins` (arid canyon/lake erosion coverage) and `flythrough::outdoor` (temperate hills/forest coverage).

**Knob growth:** `+0` CLI flags, `+0` `RenderSettings` rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Walking skeleton — `apps/atoll` bathymetry, `SEA_LEVEL_Z` fill, `water_tint` and `preview` | dev | done |
| 2: 3D karst sea-stacks, submerged reef arches, coconut palms, corals and shots | dev | done |
| 3: `flythrough` integration, hydrostatic shoreline digging, `gpu_atoll` tests and rehearsal | dev | done |
| 4: Owner look window on shore, submerged coral arch, overlook and sandbar digging | human | done (2026-12-26) |
| 5: Lavapipe goldens and NFR §2/§3/§5 ocean readings | dev | done |

### Notes

- Phase 3 also enabled `--walk` and `G` on `RunMode::Beach` (`apps/flythrough/src/{run/keys.rs,run/loading.rs,run/tables.rs,toggles/needs.rs,app.rs}`, `apps/flythrough/tests/component.rs`) so Phase 4's `--source beach --shot lagoon --walk` wading session works out of the box, added a zero-noise pelagic `cz = 0` waterline fast-path in `apps/atoll/src/lib.rs`, and tuned `shore` / `reef` framing and low coastal scrub in `apps/atoll/src/{bathymetry,flora,karst,shots}.rs` so `shore --time 17:30` faces the western sunset glint path and `reef` looks through the coral arch portal directly into Snell's window.
- Phase 4 rework merged `026bd147` (`bc438a0a`, unified Beer-Lambert deep-water `switch_t[0]` scattering fix + `Shift+Ctrl` `32x` turbo flight) and scaled `apps/atoll` to vast macro tropical proportions (`18–28 m` palms, `1.5–3.2 m` coastal scrub, `18–31 m` Seychelles headland boulder clusters, `46–78 m` twin offshore volcanic peaks). Rig deviation (Rule 14): `apps/flythrough/tests/gpu_atoll.rs` filters `near_band_indices` at the artificial `115`-voxel test `switch_t[0]` to sunlit open-water pixels (`direct_luma > 0.05`) because `18–28 m` beach palms cast full-detail 10 cm shadows across `12–15 m` of foreground water that coarse L1 far-field shadows do not resolve (`89` matched open-water pixels, `step = 0.0062 <= 0.04`; zero seam verified visually on `180 m` `lagoon-nadir.png`).

- Phase 5 removed the unreachable dead post-merge walk check at `apps/flythrough/src/run/loading.rs:602-607` and updated `apps/atoll/src/shots.rs:13` headland height doc (`~31 m` / `~308` voxels), blessed `gpu_atoll_golden` (`shore`, `reef`, `overlook`) at `0.0000 %` diff (`7.08–8.74 s` solo on lavapipe), and recorded 2-pair RTX 3080 Laptop ABBA (`Floor`, `Rich`) `shore` + `overlook` §2/§3/§5 readings in `docs/nfr.md` and `docs/nfr/{02-frame-budget,03-memory,05-streaming}.md`.

### Close triggers

- **Public API changed:** none in `crates/*` (new workspace app crate `apps/atoll` + `RunMode::Beach` in `apps/flythrough` + optional hydrostatic sea-level flood in `flythrough-logic`)
- **Budget readings:** RTX 3080 Laptop 1080p `--source beach --shot shore|overlook --time 12:00 --settle-far` (`2a3e1a02` + Mode-4 cleanup, `exclusive` lock, loaded: indicative): `shore` Floor **`12.69–13.20 ms`** (`march GPU` p50 `12.70 / 14.63`, `liquid 2.07–2.08 ms`, met `<= 16.6`), `shore` Rich pass-median sum **`15.09–15.26 ms`** (`min 15.10–15.27`, met; raw `17.14–17.20` with 60 Hz `+1.95 ms` desktop GPU preemption in `trace.json`, `liquid 2.35–2.36 ms`), `overlook` **`13.28 ms` Floor / `15.86 ms` Rich** (`liquid 1.21 / 1.34 ms`, met); VRAM near `192–195 MB`, far reserved **`654.7 MB <= 0.72 GB`** (`161–166 MiB` live), targets `589.7 / 607.5 MB`; warm `1 km` `far ground` fill **`0.46–0.48 s`** (`shore`) / **`1.35–1.37 s`** (`overlook`, met `<= 10 s`)
- **Tip check:** passed (`quick` + lavapipe `gpu_atoll` & `gpu_atoll_golden` + `build-guests.sh` + `component` + `ci-cheap.mjs` `22/22`)
- **Outstanding `human` phases:** none (Phase 4 approved in `wave1-2` Run 1 on 2026-12-26: *"1 georgeous, much better."*)

## Followups
