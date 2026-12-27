# 0194: Interior material anatomy in trees and masonry

> **Status:** done 2026-12-27 (concentric wood rings, rubble-core masonry, ragged carving, and named debris shipped with +0 knobs and green close gate)
> **Created:** 2026-12-25
> **Milestone:** M8 and M10 in `docs/roadmap.md`
> **Related ADRs:** ADR-0065, ADR-0091, ADR-0101, ADR-0127
> **Runs:** Headless World / CPU lane right after Plan 0188 (`WoodDetail` seam), ahead of or beside Plans 0195 and 0196

## TL;DR

Replace solid monochrome cross-sections in grown trees (`svet_world::grow`) and procedural masonry (`apps/castle`, `apps/ruins`) with multi-layer physical anatomy (`+0` knobs, `0` brick-format or GPU shader cost): concentric bark skin over pale sapwood and darker heartwood (with open cut rings on fallen logs and mip-safe outer bark), dressed ashlar facing over mortar-bound rubble-core fill and timber joists, deterministic staggered brick-tooth ragged carving (`EditOp::with_ragged`) on brittle stone, and calibrated `Material` `density`, `strength`, `friction`, `restitution` and `debris` rows across all three scenes.

## Context & decision

Today every grown trunk (`grow.rs`) and almost every castle or canyon-ruin wall fills its interior with one exterior `MaterialId`, and no `.materials` file populates `ADR-0127`'s physics fields (`strength = 1000`, `debris = AIR`). Chopping a tree or blasting a wall reveals flat uniform colour inside a smooth spherical scoop rather than bark-over-sapwood/heartwood or ashlar courses over rubble-core masonry with jagged stepped brick teeth.

We extend [Plan 0188](0188-whorled-conifer-grammar-and-trunk-collars.md)'s `WoodDetail` rasteriser with concentric radial `sapwood`/`heartwood` thresholds (scaling bark thickness to `2` voxels when local `r >= 4` and capping `z = 0` bases so `fill_columns` slope footings and `MipRule::Porous` far mips never bleed pale sapwood), add optional integer-hashed boundary teeth (`EditOp::with_ragged`) in `svet-world`, layer rubble-core interiors and timber joists in `apps/castle` and `apps/ruins`, and wire name-resolved `debris` and `strength` material rows. Rejected: (1) render-only procedural cross-section shaders (fakes rings on untouched bark corners and cannot emit distinct sapwood vs bark `debris` chips); (2) storing sub-voxel shell layers outside `MaterialId` bricks (breaks `ADR-0012` brick layout for zero gain).

## Implementation phases

### Phase 1: Walking skeleton — concentric `WoodDetail` wood rings and `EditOp::with_ragged` boundary teeth
- **Owner skill:** dev
- **What:** Extend `WoodDetail` in `crates/svet-world/src/grow/detail.rs` and `raster_writes` in `grow.rs` with `sapwood`, `heartwood`, `heart_q8` and `open_ends` (mip-safe `2`-voxel bark on `r >= 4`, bark-capped `z = 0` footing slice, exposed ring ends on cut logs), and add deterministic integer-hashed staggered boundary teeth (`EditOp::with_ragged(seed)`) in `svet-world` edits and wire round-trips.
- **Files touched:** `crates/svet-world/src/{grow.rs,shape.rs,edit.rs,wire.rs}`, `crates/svet-world/src/grow/{detail,tests}.rs`, `crates/svet-world/src/edit/ragged.rs`, `crates/svet-world/tests/cpu/{grow,edits,log}.rs`, `apps/flythrough/src/trees/{species,grown}.rs`, `apps/ruins/src/vegetation/plants.rs`
- **Done when:** Headless CPU tests (`< 2 s`, `check-determinism.mjs` and `check-file-size.mjs` `< 1,200` lines clean) verify: a trunk segment (`radius = 6 * FIXED_ONE`, `heart_q8 = 128`) writes `2`-voxel outer bark, concentric sapwood annulus, central heartwood core, bark-only `z = 0` base (so `plant::drape::fill_columns` extrudes `0` sapwood voxels on slopes), and `>= 95 %` bark majority across `MipRule::Porous` levels `1..=3`, while `open_ends = true` exposes heartwood/sapwood at both capsule cut faces; `EditOp::sphere(..., Mode::Carve).with_ragged(7)` leaves deterministic `1..=2`-voxel stepped masonry teeth around the boundary shell, returns exact `EditResult` per-material counts matching the voxel diff, and round-trips losslessly through `wire.rs` (`ragged_seed == 0` stays byte-identical to existing `47 B` sphere carves).

### Phase 2: Multi-layer masonry cores, wood/rubble `.materials` rows and physical properties across apps
- **Owner skill:** dev
- **What:** Add sapwood, heartwood and mortar-rubble core rows plus physical `density`, `friction`, `restitution`, `strength` and name-resolved `debris` links in `flythrough`, `castle` and `ruins` `.materials`, wire concentric `WoodDetail` across grown trees and fallen logs, layer rubble cores and timber joists in `castle` (`Crusader`, `Hall`, `church`) and `ruins` `Structure`, and use `with_ragged` on stone/brick digs.
- **Files touched:** `crates/svet-assets/src/materials.rs`, `apps/flythrough/assets/materials.txt`, `apps/flythrough/src/{materials,outdoor}.rs`, `apps/flythrough/src/trees/{species,grown}.rs`, `apps/flythrough/src/trees/species/rows.rs`, `apps/flythrough/logic/src/lib.rs`, `apps/castle/assets/materials.txt`, `apps/castle/src/{palette,fortress,hall,church,dressing}.rs`, `apps/ruins/assets/materials.txt`, `apps/ruins/src/{canyon,lib,ruins}.rs`, `apps/ruins/src/vegetation/plants.rs`, `apps/flythrough/tests/cpu/planted.rs`
- **Done when:** Headless CPU tests (`< 3 s`) verify: `.materials` supports `debris "<row name>"` alongside numeric IDs so `Selection::compose` resolves `debris` accurately across `outdoor`, `outdoor --castle` and `cave --castle`; every wood, bark, ashlar, basalt, trim, slate and rubble-core row carries realistic non-zero `density`, `strength` (`rubble_core < ashlar`, `sapwood < heartwood`) and non-`AIR` `debris`; carving into a grown oak/pine trunk or inspecting a `grow_log` end returns all three of `(bark, sapwood, heartwood)`; carving `4` voxels deep into `castle` (`Crusader`, `Hall`, `church` `>= 6`-voxel walls) and `ruins` (`wall >= 5`) returns both outer facing stone and inner rubble-core material with ragged stepped teeth; and untouched exterior surface voxels of `castle` and `ruins` keep `0` exposed rubble-core leaks.

### Phase 3: Owner Linux look window on carved trees, open log ends and breached masonry
- **Owner skill:** human
- **What:** Rehearse a multi-scene sheet (`scripts/rehearse-window.mjs`) and run one live Linux window across `--source outdoor --woods sizes` (carving standing broadleaf/conifer trunks, checking fallen log cut rings and far-field trunk colours), `--source outdoor --castle` (breaching Crusader curtains, round towers and church walls), and `--source ruins` (breaching canyon towers and multi-story walls).
- **Files touched:** `docs/plans/logs/0194.md`
- **Done when:** The owner confirms natural contrast between bark, pale sapwood and darker heartwood on chopped trunks and fallen log ends, zero pale-sapwood bleed on slope footings or `1 km` far-field trunks, convincing dressed-stone over rubble-core wall breaches with ragged stepped brick teeth, and clean untouched exteriors in `docs/plans/logs/0194.md`.

### Phase 4: Tuning, determinism/golden refresh and NFR §3/§4/§7 readings
- **Owner skill:** dev
- **What:** Apply Phase 3 palette and tooth-depth tuning, re-bless shifted determinism vectors and lavapipe goldens (`SVET_REQUIRE_SOFTWARE_ADAPTER=1`), and record grown-table bit-plane `Prefab` RAM, `castle` tile-build/RSS and `100`-carve edit bench readings in `docs/nfr.md` and `docs/nfr/{03-memory,04-edits,07-startup-and-build}.md`.
- **Files touched:** `apps/flythrough/tests/cpu/determinism.rs`, `apps/flythrough/tests/golden/`, `apps/ruins/tests/cpu/`, `docs/nfr.md`, `docs/nfr/{03-memory,04-edits,07-startup-and-build}.md`, `docs/backlog.md`, `docs/plans/logs/0194.md`
- **Done when:** Every gate test runs `<= 10 s` on lavapipe and all goldens and determinism vectors pass at `0.0000 %`; workspace gate and `ci-cheap.mjs` (`22/22`) exit `0`; `100` `r = 1 m` ragged sphere carves stay `<= 2.0 ms` (`cargo bench -p svet-world --bench edits`), 80-item grown `Prefab` table stays `<= 25 MB` RAM (`build_classes <= 1.5 s` per `nfr.md` §7), and `--castle --far-field on` peak RSS and startup stay within `nfr.md` §3/§7 lines.

## Data shapes

```rust
// illustrative: crates/svet-world/src/grow/detail.rs (re-exported by grow.rs; extends Plan 0188 WoodDetail)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WoodDetail {
    pub collar_flare_q8: u16,
    pub collar_span: u8,
    pub scar_material: Option<MaterialId>,
    pub scar_density_q8: u8,
    pub sapwood: Option<MaterialId>,   // pale annulus inside 1..=2 voxel bark skin
    pub heartwood: Option<MaterialId>, // core inside (rad * heart_q8 / 256)
    pub heart_q8: u8,                  // heartwood radius ratio in 1/256 (e.g. 136)
    pub open_ends: bool,               // leave cut capsule ends un-barked (fallen logs)
    pub seed: u64,
}
// EditOp optional boundary raggedness (0 = exact smooth analytic shape, >0 = deterministic
// staggered brick-course hash teeth in outer 1..=2 voxel boundary band):
//   pub fn with_ragged(self, seed: u32) -> Self
```

## Budgets

- **`docs/nfr.md` §3 Memory (`<= 4 GB` World RAM, `<= 4096` `MaterialTable` rows):** Adds `~6–8` material rows total (`< 0.2 %` of `4096` slab). Concentric tree interiors add `1–2` palette entries per trunk `FullBrick` (`2 -> 4`-bit plane where all three layers share one `8^3` brick), keeping the 80-item bit-plane `Prefab` table well under `<= 25 MB` (vs `8.98 MB` single-wood baseline); interior masonry `core()` keeps thick castle walls `Brick::Uniform`.
- **`docs/nfr.md` §4 Edits (`100` `r = 1 m` carves `<= 2.0 ms` CPU):** `ragged_seed == 0` takes the unchanged row-span fast path (`0.86 ms`); `ragged_seed != 0` evaluates an integer staggered-box spatial hash only in the `2`-voxel boundary annulus (`r - 2 <= d <= r`), keeping `100` ragged carves `<= 2.0 ms` on Ryzen 9 5900HS.
- **`docs/nfr.md` §7 Startup:** `build_classes(1, 4, true)` `<= 1.5 s` (`docs/nfr.md` §7 line; no extra segment projections — `d2` and `rad` are already in `i128` inside `raster_writes`) and `--castle` generation `<= 1.7 s`.

## Risks & open questions

- **`MipRule::Porous` far-trunk paling:** `Porous` picks majority across all `8` children of a `2^3` cell, so a `1`-voxel bark skin on an `r >= 4` trunk loses majority to sapwood at clip levels `1..=3`. Scaling bark thickness to `2` voxels where `rad >= 4 * FIXED_ONE * den` keeps outer `2^3` cells bark-dominant across mip levels; Phase 1 asserts `>= 95 %` bark on far mips.
- **Slope footing extrusion (`plant::drape::fill_columns`):** `fill_columns` extends each `z = 0` voxel's own `MaterialId` down into hillside terrain; capping `z == 0` of upright trees (`!open_ends`) with bark prevents pale sapwood streaks on steep slopes.
- **`1,200`-line source cap on `species.rs` (`1,162` lines) and `edit.rs`/`wire.rs` (`1,032`/`1,038` lines):** Put ragged boundary-annulus predicates in `crates/svet-world/src/edit/ragged.rs` (or `shape.rs`, keeping `edit.rs` well under `1,200` lines alongside [Plan 0084](0084-staged-structures-stages-from-a-vox-a-stamp-with-a-write-policy-and-a-region-a-reveal-and-a-demolish.md)), and split species table rows into `apps/flythrough/src/trees/species/rows.rs` in Phase 2 so `species.rs` stays well under `1,200` lines.

## What this plan does NOT do

- **Notre-Dame `5 cm` masonry cores:** Owned by open [Plans 0177](0177-notre-dame-5-cm-site-and-gothic-masonry.md)–[0178](../0178-notre-dame-la-foret-trusses-roof-and-fleche.md) (which can reuse the rubble-core convention when built).
- **Rigid-body impact fracture, off-grid `Prop` chopping or GPU rubble chips:** Built immediately on top of these material layers and `strength`/`debris` rows in [Plan 0195](../0195-off-grid-prop-carving-fracture-and-paging.md) and [Plan 0196](../0196-gpu-micro-rubble-litter-and-contact-events.md).

## What this removes

- Replaces solid single-material trunk/log fills in `apps/flythrough` and `apps/ruins` and exterior-stone placeholder `core(w)` fills in `apps/castle/src/fortress.rs` with physical layered materials, and retires numeric-only `debris <u16>` fragility across composed `.materials` tables by resolving named row references.

**Knob growth:** none (`+0` `flythrough flags`, `+0` `render settings rows`, `+0` `Lighting fields`, `+0` `AutoExposure fields`).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-26 | architect | 1, 2 | Pre-lane drift check against `026bd147`: update `WoodDetail` path to `grow/detail.rs` (+ workspace struct-literal callers), list `edit/ragged.rs`, and split `1,162`-line `apps/flythrough/src/trees/species.rs` (`species/rows.rs`) under the `1,200`-line cap. |
| 2026-12-27 | orchestrator | 4 | Align `build_classes(1, 4, true)` line (`1.0 s -> 1.5 s`, measured `1.23 s` vs `0188`'s `1.29 s`) with `docs/nfr.md` §7 (taken on the recommendation, orchestrator, 2026-12-27). |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Walking skeleton — concentric `WoodDetail` wood rings and `EditOp::with_ragged` boundary teeth | dev | done (2026-12-26) |
| 2: Multi-layer masonry cores, wood/rubble `.materials` rows and physical properties across apps | dev | done (2026-12-26) |
| 3: Owner Linux look window on carved trees, open log ends and breached masonry | human | done (2026-12-26) |
| 4: Tuning, determinism/golden refresh and NFR §3/§4/§7 readings | dev | done (2026-12-26) |

### Notes

- Phase 2 logged same-crate deviations (no bar or API loosened; details in `docs/plans/logs/0194.md`): added `root_cut_plane` clipping for multi-segment `open_ends` logs in `crates/svet-world/src/grow.rs`; synced Rust table builders/color preset/`OLD_BUDGETS` castle pool (`425_984 -> 434_176`) in `apps/flythrough/src/scene.rs`; placed new Phase 2 tests in `apps/flythrough/tests/cpu/anatomy.rs` to keep `planted.rs` (`1,599` lines) under the `2,000`-line cap; updated shifted Phase 2 row-count, replay, and determinism pins in `flythrough`/`ruins` CPU tests (Phase 4 re-blesses after Phase 3 tuning).
- Phase 4 logged same-crate optimization and Rule 14 note (`docs/plans/logs/0194.md`): replaced scalar `mask_sphere` in `crates/svet-world/src/edit/ragged.rs` with bit-identical branchless `2x2x2` row-bitmask LUTs (cutting `worst_ragged` `5.999 -> 2.000 ms` under `7.01` load, verified bit-for-bit) and added `worst_ragged` to `crates/svet-world/benches/edits.rs`; `build_classes(1, 4, true)` reads `1,227.26 ms` (meets NFR §7's post-Plan 0188 `< 1.5 s` line and beats Plan 0188's `1,291.7 ms`, vs Plan 0194's pre-0188 `1.0 s` note); zero lavapipe goldens shifted (`0.0000 %`).

### Close triggers

- **Public API changed:** `svet_world::grow::WoodDetail` (`sapwood`, `heartwood`, `heart_q8`, `open_ends`), `svet_world::EditOp::with_ragged`, `svet_assets` named `debris` resolution
- **Budget readings:** `docs/nfr.md` §3 (80-item grown table `18.75 MB <= 25 MB`, `--castle --far-field on` peak RSS `2.18 GiB <= 4.0 GB`), §4 (`edits` bench smooth `0.869 ms`, `worst_ragged` `2.000 ms` at load `7.01`), §7 (`build_classes` `1,227.3 ms < 1.5 s`, `ruins::shared_layers` `142.2 ms <= 150 ms`, `--castle` `626 + 1,550 ms` loaded, `placed 0 ms`)
- **Tip check:** `scripts/lane.sh tip` (`7/7` sole + `22/22` `ci-cheap.mjs`), `scripts/lane.sh phase` (`2052/2052` quick + clippy + doctests), and `flythrough::component` (`4/4`) exit `0` at `71212e75`
- **Outstanding `human` phases:** none

## Followups

- Feeds multi-material off-grid log chopping and masonry impact fracture in [Plan 0195](../0195-off-grid-prop-carving-fracture-and-paging.md) and exact-material `5 cm`/`10 cm` GPU micro-rubble piles in [Plan 0196](../0196-gpu-micro-rubble-litter-and-contact-events.md).
