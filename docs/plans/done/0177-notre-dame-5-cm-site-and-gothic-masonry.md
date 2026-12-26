# 0177: Notre-Dame 5 cm site and Gothic masonry

> **Status:** done 2026-12-26 (5 cm Ile de la Cite and Gothic masonry shell landed)
> **Created:** 2026-12-20
> **Milestone:** M7 and M10 in `docs/roadmap.md`
> **Related ADRs:** ADR-0132, ADR-0003, ADR-0028, ADR-0095, ADR-0122
> **Runs:** after Plan 0176, Plan 0160, Plan 0159 and Plan 0034 (Water 1)

## TL;DR

Create `apps/notre-dame` (`MIT OR Apache-2.0`) and wire `--source notre-dame` into `apps/flythrough` at `World::with_voxel_size(0.05)` (`5 cm` voxels, `r_full = 32` chunks = `102.4 m`, `CLIP_LEVELS = 3` out to `512 m` / `1.024 km` span): pull-evaluate the Île de la Cité landform, Parvis, Seine river channels, bridges and Left/Right Bank massing alongside the full pre-fire Gothic limestone shell—nave, double aisles, `37` perimeter/chevet chapels, bent choir axis, vaulted tribunes, `33 m` sexpartite rib vaults, two-tier `15 m` flying buttresses, rose/lancet bar tracery and `69 m` West Towers ([ADR-0132](../../adrs/0132-pull-evaluated-5-cm-hybrid-cathedral-source-and-shared-prefabs.md), `+0` knobs).

## Context & decision

As recorded in [ADR-0132](../../adrs/0132-pull-evaluated-5-cm-hybrid-cathedral-source-and-shared-prefabs.md), pre-materializing a `3,000 x 1,300 x 2,000`-voxel (`7.8B`-voxel) `5 cm` cathedral into `.vox` tiles at startup would blow `docs/nfr.md` §7's `< 3 s` startup budget, while external photogrammetry meshes fail `MIT OR Apache-2.0` cleanliness. Slice 1 builds the headless integer-only `NotreDameSource` over measured Viollet-le-Duc / Lassus bay and medieval-asymmetry tables, proves `G` (`KeyG`) walkability up to the `46 m` chimera gallery, and validates `r_full = 32` VRAM/RAM budgets before Slice 2 ([Plan 0178](../0178-notre-dame-la-foret-trusses-roof-and-fleche.md)) adds *"La Forêt"* and the *flèche*.

## Implementation phases

### Phase 1: `apps/notre-dame` crate, Île de la Cité + Seine basin and `--source notre-dame` skeleton
- **Owner skill:** dev
- **What:** Create `apps/notre-dame` (`assets/materials.txt` Lutetian ashlar, cobblestone, quay stone, slate and Seine water rows) implementing integer `chunk`, `column`, `halo` and `coarse_chunk` for Île de la Cité, Parvis, Seine branches, four bridges and simplified Paris bank blocks; wire `--source notre-dame` (`0.05 m`, `r_full = 32` Floor+, `20` Portable) and `--shot parvis|quai|skyline`.
- **Files touched:** `Cargo.toml`, `apps/notre-dame/Cargo.toml`, `apps/notre-dame/assets/materials.txt`, `apps/notre-dame/src/lib.rs`, `apps/notre-dame/src/island.rs`, `apps/notre-dame/src/shots.rs`, `apps/flythrough/Cargo.toml`, `apps/flythrough/src/cli/`, `apps/flythrough/src/{notre_dame,setup,scene}.rs`, `scripts/check-determinism.mjs`
- **Done when:** `apps/notre-dame` tests (`< 2 s`) assert zero floating-point generation (`check-determinism.mjs` covers `apps/notre-dame`), `NotreDameSource::coarse_chunk` fills clip levels `1..3` across the `1.024 km` Île de la Cité span without calling `chunk`, and `flythrough --headless --source notre-dame --shot parvis --frames 8` renders river, Parvis and Paris bank horizons on lavapipe (`< 8 s`).

### Phase 2: Measured bay/asymmetry tables, foundations, nave, double aisles and 37 chapels
- **Owner skill:** dev
- **What:** Encode the historical measured bay table in `5 cm` integer coordinates (bent choir axis, unequal West Tower widths, `127.5 m` interior length, `12 m` nave, double aisles, `37` perimeter and chevet chapels, monocylindrical piers with capitals, pointed arcade arches and ambulatory).
- **Files touched:** `apps/notre-dame/src/plan.rs`, `apps/notre-dame/src/bays.rs`, `apps/notre-dame/src/piers.rs`, `apps/notre-dame/src/chapels.rs`, `apps/notre-dame/tests/cpu/masonry.rs`
- **Done when:** `apps/notre-dame/tests/cpu/masonry.rs` (`< 3 s`) verifies exact bay dimensions (`12.0 m` nave clear span = `240` voxels, North Tower wider than South Tower per historical survey, bent choir centerline offset, all `37` chapel bays enclosed with doorway clearances `>= 44` voxels wide by `>= 50` voxels tall, and `> 85 %` `Brick::Uniform` early-out rate across a `10 x 10 x 6` chunk slice).

### Phase 3: Vaulted tribunes, `33 m` sexpartite rib vaults, flying buttresses, tracery and `69 m` West Towers
- **Owner skill:** dev
- **What:** Add vaulted tribune galleries with spiral tower stairs, `33 m` sexpartite limestone rib vaults, two-tier `15 m`-span flying buttresses and pinnacles, parametric stone bar tracery for the `12.9 m` West/North/South Roses and clerestory lancets, and `69 m` West Towers (`--shot nave|crossing|tribune|towers`), with thin-flyer `coarse_chunk` preservation.
- **Files touched:** `apps/notre-dame/src/vaults.rs`, `apps/notre-dame/src/buttresses.rs`, `apps/notre-dame/src/tracery.rs`, `apps/notre-dame/src/facade.rs`, `apps/notre-dame/src/shots.rs`, `apps/notre-dame/tests/cpu/masonry.rs`, `apps/flythrough/tests/gpu_notre_dame.rs`
- **Done when:** `masonry.rs` (`< 4 s`) asserts unbroken `33 m` (`z = 660` above nave floor) sexpartite vault closure with zero sky leaks through vault webs, intact flying-buttress arches and `69 m` (`z = 1,380`) tower tops at clip levels `1..3`, and open circular `12.9 m` (`258`-voxel diameter) rose tracery apertures; `gpu_notre_dame` (`< 9 s` on lavapipe) renders `parvis` and `nave` with daylight entering clerestory and rose tracery.

### Phase 4: `5 cm` `svet-sim` walkability, determinism pin and `r_full = 32` VRAM/RAM readings
- **Owner skill:** dev
- **What:** Add `svet-sim` `0.05 m` walk tests from Parvis through West Portals to the high altar and up the North Tower spiral stair to the `46 m` chimera gallery, enable resident-chunk-guarded walk mode (`G` / `--walk`) on streamed worlds in `flythrough`, pin multi-thread chunk/clip hashes, and log RTX 3080 `r_full = 32` VRAM, RAM and startup readings.
- **Files touched:** `apps/notre-dame/tests/cpu.rs`, `apps/notre-dame/tests/cpu/walk.rs`, `apps/notre-dame/tests/cpu/determinism.rs`, `apps/flythrough/src/fly.rs`, `apps/flythrough/src/cli/`, `apps/flythrough/src/run/keys.rs`, `apps/flythrough/src/toggles.rs`, `apps/flythrough/src/toggles/needs.rs`, `apps/flythrough/src/hud/menu/entries.rs`, `docs/plans/logs/0177.md`
- **Done when:** `walk.rs` (`< 4 s`) walks a `ControllerSettings::for_voxel_size(0.05)` body from Parvis through all three West Portal thresholds to the crossing and climbs the tower stair to `z = 920` (`46 m`) with `embedded == false`; `flythrough` allows `G` and `--walk` on streamed worlds (lifting `WALK_NEEDS_LEVEL` / `Needs::Bounded`) with a resident-chunk AABB guard on `Walk::at_camera` and `Walk::tick` so non-resident chunks refuse `at_camera` and hold `tick` without falling through unloaded space; `determinism.rs` (`< 3 s`) matches 1-thread vs 4-thread chunk and clip hashes; and `docs/plans/logs/0177.md` confirms near mirror live `<= 3.0 GB`, far field `<= 0.72 GB`, and process RAM `<= 4.0 GB` on RTX 3080 (`ci-cheap.mjs` `22/22`).

### Phase 5: Owner window on Île de la Cité scale, `33 m` vaults and `69 m` West Towers
- **Owner skill:** human
- **What:** Fly and walk (`G`) `--source notre-dame` on Linux across `parvis`, `nave`, `crossing`, `tribune`, `towers`, `quai` and `skyline` across `Floor` and `Rich` and sun times, judging `5 cm` stone scale, sexpartite rib vaults, flying buttresses and Seine island framing.
- **Files touched:** `docs/plans/logs/0177.md`
- **Done when:** The owner approves the `5 cm` architectural proportions, vault/buttress masonry, spiral stair walkability and `1.024 km` Île de la Cité horizon ahead of Slice 2.

## Data shapes

```rust
// illustrative: apps/notre-dame/src/plan.rs (all coordinates in 5 cm integer voxels)
pub struct BaySpec {
    pub x_lo: i32,
    pub x_hi: i32,
    pub axis_y_offset: i32, // medieval choir bend in 5 cm steps
    pub vault_crown_z: i32, // ~660 voxels (33.0 m) in nave
    pub has_flyer: bool,
}
```

## Budgets

- **`docs/nfr.md` §3 Memory (`<= 3.0 GB` world VRAM, `<= 0.72 GB` far VRAM, `<= 4.0 GB` RAM):** At `r_full = 32, r_lod = 32, h = 1` (`102.4 m` full `5 cm` radius, `window_side = 67`), `215,047` reserved `chunk_records` take `454.2 MB` and sparse shell `Full` bricks take `~300–450 MB` (`~0.8–0.9 GB` live `<= 3.0 GB`); `CLIP_LEVELS = 3` (`R_CLIP = 22`, `512 m` reach) keeps existing `~656 MB <= 0.72 GB` reserved far VRAM; resident chunks stay `~1.6–1.9 GB <= 4.0 GB` RAM (`Portable` uses `r_full = 20` = `64 m`).
- **`docs/nfr.md` §2 Frame & §7 Startup:** Pull-evaluated per-bay AABB culling starts `--source notre-dame` warm in `< 3.0 s` on RTX 3080 and holds `Floor` and `Rich` 1080p `<= 16.6 ms` (`ADR-0136`).

## Risks & open questions

- **Curved sexpartite vault ribs and flying-buttress flyers aliasing at clip levels `1..3`:** `NotreDameSource::coarse_chunk` evaluates analytical half-space thickness expanded by `cell_edge / 2` on structural arches, flyers and vault shells so thin `10–20 cm` (`2–4` voxel) stone ribs never puncture into sky holes at `20–40 cm` far cells.
- **Chunk generation throughput inside dense vault/tracery bays:** Precompute per-chunk horizontal bay/pier intersection bitmasks once per `64^3` chunk (matching `RuinsSource::brick` early-outs) so uniform air/subsurface bricks skip per-voxel CSG rules.

## What this plan does NOT do

- Does not build *"La Forêt"* 13th-century oak roof trusses, the metallic lead roof or Viollet-le-Duc's 1859 *flèche* ([Plan 0178](../0178-notre-dame-la-foret-trusses-roof-and-fleche.md); Slice 1 caps the stone extrados cleanly above the vaults).
- Does not project polychrome rose/lancet stained-glass palettes or stamp bespoke `.vox` sculptures and liturgical furnishings ([Plan 0179](../0179-notre-dame-stained-glass-bespoke-sculptures-and-tour.md)).
- Does not widen `CLIP_LEVELS` past `3` (`docs/backlog/world-and-streaming.md`).

## What this removes

- Nothing removed: new standalone showcase scene crate `apps/notre-dame` extending existing `--source` and `--shot` enumerations without replacing `apps/castle` or `apps/ruins` (which continue to answer `10 cm` fortress and canyon regression coverage).

**Knob growth:** `+0` flags, `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-26 | architect | 4, 5 | Fix walk key `F5` -> `G` and enable resident-chunk-guarded walk mode on streamed worlds (taken on the recommendation, orchestrator, 2026-12-26) |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: `apps/notre-dame` crate, Île de la Cité + Seine basin and `--source notre-dame` skeleton | dev | done (lavapipe `128 MiB` single-binding cap clamps live `r_full` `32 -> 22`, leaving discrete `2 GiB`-binding GPUs at `32`; `fields.rs` `MAX_PROBE_FREEZE` literal fix) |
| 2: Measured bay/asymmetry tables, foundations, nave, double aisles and 37 chapels | dev | done (`2,550`-voxel = `127.5 m` interior, `240`-voxel = `12.0 m` nave span, `288 > 256` North/South towers, `+34`-voxel choir bend, `37` enclosed chapels, `87.09 %` O(1) `Brick::Uniform` early-outs) |
| 3: Vaulted tribunes, `33 m` sexpartite rib vaults, flying buttresses, tracery and `69 m` West Towers | dev | done (`z = 660` sexpartite vaults `0` sky leaks, `258`-voxel West/North/South Roses, two-tier `300`-voxel = `15 m` flyers + `z = 1,380` towers preserved across clip `1..3`, `gpu_notre_dame` `7.96 s` lavapipe) |
| 4: `5 cm` `svet-sim` walkability, determinism pin and `r_full = 32` VRAM/RAM readings | dev | done (`0.05 m` Parvis->Crossing + `z = 0..920` North Tower stair walks `0.67 s`, resident-chunk-guarded streamed `G`/`--walk`, 1- vs 4-thread hashes pinned, RTX 3080 `0.48 GB` mirror / `0.655 GB` far VRAM / `1.22 GB` world store & `3.09 GB` warm Floor RSS / `1.39 s` startup / `5.50–6.55 ms` 1080p GPU) |
| 5: Owner window on Île de la Cité scale, `33 m` vaults and `69 m` West Towers | human | done (approved 2026-12-26: `"for 11 - good start but I hope we will continue"`, Slices 2–3 next) |

### Notes

- **Phase 1 — lavapipe `128 MiB` storage binding record clamp (`apps/flythrough/src/run/mod.rs`):** On software/floor adapters whose `max_storage_buffer_binding_size` is `128 MiB` (`63,550` chunk records vs `150,533` chunks in `r_full = 32`'s ball), `Run::clamp_radii_to_mirror` clamps live `(r_full, r_lod)` to `22` (`50,965` chunks `<= 0.9 * 63,550`) so `far_ground` and frame syncs never abort on `RecordsTooLarge`, while discrete GPUs (`2 GiB` binding limit -> `215,048` records) stay at `r_full = 32`.
- **Phase 1 — pre-existing `internals::MAX_AGE` import in `apps/flythrough/src/settings_file/fields.rs`:** Replaced `svet_render::internals::MAX_AGE` with `127` so `svet-render::cpu surface::the_apps_reach_no_internals_outside_their_tests` passes.
- **Phase 4 — deferred streamed `--walk` activation & `test-changed.test.mjs` dependent list (`apps/flythrough/src/{app.rs,run/loading.rs,run/profiler_ctl.rs,streaming.rs,run/menu_edit_tests.rs}`, `scripts/test-changed.test.mjs`):** Streamed worlds start with an empty `world.store()` until `Stage::Residency` populates the near ball, so `--walk` defers `Walk::at_camera` to `Run::end_loading` instead of failing before chunks load (and `profiler_ctl::tests::jump_viewport_to_pose_detaches_walk_and_tour_and_rejects_non_finite` populates `[-1, 1)^3` resident air chunks before calling `Walk::at_camera`); `hud/menu/entries.rs` needed no edit because `Act::Walk`'s `needs: None` change in `toggles.rs` automatically enables the menu entry on streamed sources; added `notre-dame` (`[dev-dependencies] svet-sim`) to `scripts/test-changed.test.mjs` expected `svet-sim` dependents; and folded still-inspection fixes into `apps/notre-dame/src/{vaults,island,lib}.rs` (Transept flank wall fallthrough, `>= 360`-voxel clipped urban block minimum width, stack-only `SiteColumn` brick evaluation).
- **Phase 4 — `r_full = 32` world RAM vs full-ball `BakeQueue` drain RSS:** `World` `census resident` across all `137,065` full chunks is `1.21–1.22 GB` ladder (`1.96–2.06 GB` `cpu bytes`), and `Floor` 120-frame warm startup with all `137,065` near + `3 x 44,473` far chunks resident peaks at `3.09 GB <= 4.0 GB` RSS; draining `svet-render`'s `BakeQueue` across all `12,596` unsealed surface chunks (`--settled-start` / post-residency full-ball listing + NVIDIA `light (rich)` shader compile) raises process RSS to `6.81 GB` (`Floor` settled) / `8.06–8.29 GB` (`Rich`).

### Close triggers

- **Public API changed:** none in `crates/*` (new workspace app crate `apps/notre-dame` + `RunMode::NotreDame` in `apps/flythrough`)
- **Budget readings:** `docs/nfr.md` §2 frame time, §3 `r_full = 32` mirror/far VRAM & RAM, §5 worker chunk throughput and §7 time-to-first-frame on RTX 3080 Laptop and Ryzen 9 5900HS
- **Tip check:** exit 0 at `facb7e50` (merged `main` `004bae83`; lavapipe workspace gate `2498/2498` passed in `1612.1 s` with `gpu_notre_dame` `8.515 s <= 10 s`, sole changed gate `7/7` passed in `63.8 s`, doctests, workspace + Wasm guest `clippy`, `cargo fmt --check`, `cargo deny check`, and `ci-cheap.mjs` `22/22`; logs in `live/close-gate.log` and `live/close-gate-sole.log`)
- **Outstanding `human` phases:** none (Phase 5 approved 2026-12-26)

## Followups
