# 0222: Notre-Dame facade relief, ashlar and site

> **Status:** in-progress
> **Created:** 2026-12-30
> **Milestone:** M10 in `docs/roadmap.md`
> **Related ADRs:** ADR-0132, ADR-0141
> **Runs:** parallel on the CPU World track ahead of Plans 0223 and 0224

## TL;DR

We upgrade `apps/notre-dame`'s exterior masonry and Île de la Cité context to pre-April-2019 architectural fidelity ([`2026-12-30-notre-dame-pre-fire-audit.md`](../../reviews/2026-12-30-notre-dame-pre-fire-audit.md) Gaps 1, 3–12, Reference Photos `01`, `02`, `04`, `05`): add deterministic `5 cm` running-bond Lutetian limestone ashlar coursing and sheltered soffit patina, close the gaping black tower voids at *Grande Galerie* level with twin trefoil-cusped double-lancet open colonnades and continuous quatrefoil balustrades, size the West Rose to its historical `9.60 m` diameter (`13.10 m` Transept Roses) behind the *Balustrade of the Virgin* and overarching tower blind-arches, deepen belfry louvers to `4`-order stepped colonnette splays with corner *tourelle* caps, carve the Nave/Transept roof-gable quatrefoil oculi + apex statues, turn Saint Thomas `180 deg` back toward Viollet-le-Duc's *flèche*, and build the pre-2019 Neo-Gothic Sacristy, Square Jean-XXIII parterre hedges + *Fontaine de la Vierge*, *Mémorial* prow + Ste-Geneviève pylon, Parvis Charlemagne monument and Haussmannian balcony/mansard facades (`+0` knobs).

## Context & decision

Compared against Reference Photos `01`, `02`, `04` and `05`, `docs/images/notre-dame.webp` currently exposes four exterior defects in `apps/notre-dame` ([ADR-0132](../../adrs/0132-pull-evaluated-5-cm-hybrid-cathedral-source-and-shared-prefabs.md)): (1) uniform `nd-ashlar` walls lack `30–35 cm` (`6–7`-voxel) Lutetian stone courses and sheltered soffit soot patina; (2) `facade.rs:466-500` omits the West Front wall across both towers in `z = 652..896`, leaving giant empty black holes exposing the rectangular North Tower stair box; (3) `tracery.rs:10` uses `12.90 m` for the `9.60 m` West Rose while omitting overarching side blind-arches, spandrel roundels, *Balustrade of the Virgin*, Virgin portal gable, `4`-order `36`-voxel belfry archivolts, corner *tourelles*, gable quatrefoil oculi and St. Thomas's inward *flèche* pose; and (4) `island.rs` omits Viollet-le-Duc's 1850 south-choir Sacristy, Square Jean-XXIII boxwood parterres / *Fontaine de la Vierge* / autumn horse-chestnuts, the *Mémorial* prow + Ste-Geneviève pylon, Parvis *Point Zéro* / Charlemagne statue, and Haussmannian wrought-iron balconies, mansard dormers and chimney pots.

We implement all exterior and site upgrades in pure `5 cm` integer pull evaluation (`0` floats, `0` wall clock) inside `apps/notre-dame`, restricting per-block ashlar coursing to outer `2`-voxel masonry skins so buried wall cores preserve `> 85 %` `Brick::Uniform` early-outs, and appending `8` material rows at the end of `assets/materials.txt` (`226 -> 234 <= 256` rows). Rejected: runtime float triplanar stone shaders in `svet-render` (adds WGSL ALU on every scene when `5 cm` voxels natively resolve `30 cm` courses and `5 cm` mortar beds); mega-prefab `.vox` exports for the Sacristy or Haussmann blocks (violates `ADR-0132`'s `< 5 MiB` repo budget).

## Implementation phases

Each phase ships as one commit with one `**Owner skill:**` (`dev` or `human`). **Phase 1 is a
walking skeleton**, observable in a test or `flythrough`.

### Phase 1: Coursed Lutetian ashlar, `9.6 m` West Rose, tower *Grande Galerie* colonnades and `4`-order belfries
- **Owner skill:** dev
- **What:** Add `5 cm` running-bond ashlar coursing and soffit patina on outer stone skins, build the North/South Tower *Grande Galerie* double-lancet trefoil colonnades and continuous quatrefoil balustrades, separate `9.60 m` West Rose from `13.10 m` Transept Roses with overarching side blind-arches, add the Virgin portal gable + trumeaux, and deepen `4`-order belfry splays + corner *tourelles*.
- **Files touched:** `apps/notre-dame/assets/materials.txt`, `apps/notre-dame/src/lib.rs`, `apps/notre-dame/src/bays.rs`, `apps/notre-dame/src/facade.rs`, `apps/notre-dame/src/tracery.rs`, `apps/notre-dame/src/glass.rs`, `apps/notre-dame/tests/cpu/masonry.rs`, `apps/notre-dame/tests/cpu/glass.rs`, `apps/notre-dame/tests/cpu/determinism.rs`.
- **Done when:** `tests/cpu/masonry.rs` proves: (a) both South (`y in [-340, -148)`) and North (`y in [148, 372)`) tower bays across `z in [668, 864)` contain open twin double-lancet stone colonnade shafts + trefoil heads (`0` open unobstructed `40`-voxel voids exposing `north_tower_stair_at`); (b) West Rose clear aperture diameter is `192` voxels (`9.60 m`) while North/South Transept Roses measure `262` voxels (`13.10 m`), all passing glazed petal ray checks; (c) outer facade skins sample `>= 4` distinct Lutetian ashlar/patina rows across `7`-voxel courses while the `600`-chunk slice retains `> 85.00 %` `Brick::Uniform` early-outs; and (d) belfry splays step across `>= 36` voxels (`4` orders) with capped corner *tourelles* above `z = 1380`.

### Phase 2: Gable quatrefoil oculi, ridge statues, St. Thomas *flèche* turn, buttress tabernacles and gargoyles
- **Owner skill:** dev
- **What:** Carve stone-framed quatrefoil oculi and place apex statues on the Nave West Gable and Transept gables, mount *Galerie des Chimères* statues (*Le Stryge* at the North Tower angle) on stepped foliate pedestals, turn Saint Thomas `180 deg` toward the *flèche*, and add flying-buttress pinnacle tabernacles, `40`-voxel gargoyle waterspouts and *Porte Rouge*.
- **Files touched:** `apps/notre-dame/src/roof.rs`, `apps/notre-dame/src/fleche.rs`, `apps/notre-dame/src/buttresses.rs`, `apps/notre-dame/src/chapels.rs`, `apps/notre-dame/src/facade.rs`, `apps/notre-dame/src/sculptures.rs`, `apps/notre-dame/src/shots.rs`, `apps/notre-dame/tests/cpu/carpentry.rs`, `apps/notre-dame/tests/cpu/sculptures.rs`, `apps/notre-dame/tests/cpu/determinism.rs`.
- **Done when:** `tests/cpu/{carpentry,sculptures}.rs` verify: (a) the West Nave Gable (`x in [156, 166)`) carries a recessed quatrefoil oculus and a stone statue crowning its ridge apex (`z > ROOF_RIDGE_Z`) without breaking attic roof watertightness; (b) the top SE *flèche* Apostle (`(sx, sy) = (1, -1)`, `z = 938`, St. Thomas) is rotated `180 deg` inward relative to the two lower SE Apostles; (c) *Le Stryge* stands on a moulded stone pedestal at the North Tower gallery corner framed by `--shot chimera-roof` in `AIR`; and (d) flying-buttress uprights carry open pinnacle tabernacle arches and `>= 36`-voxel projecting gargoyle spouts preserved cleanly at `pad == 0` while `L1..L3` flyers stay unbroken.

### Phase 3: Pre-2019 Neo-Gothic Sacristy, Square Jean-XXIII parterres, Île-de-la-Cité prow, Parvis and Haussmann facades
- **Owner skill:** dev
- **What:** Build Viollet-le-Duc's 1850 south-choir Neo-Gothic Sacristy, add Square Jean-XXIII `nd-boxwood` parterre hedges, *Fontaine de la Vierge* spire and russet-autumn horse-chestnut crowns, carve the *Mémorial* prow slit + *Pont de la Tournelle* Ste-Geneviève pylon, add Parvis *Point Zéro* / Charlemagne monument / *Crypte* stairs, and articulate Haussmannian wrought-iron balconies, mansard dormers and chimney pots.
- **Files touched:** `apps/notre-dame/assets/materials.txt`, `apps/notre-dame/assets/prefabs/`, `apps/notre-dame/src/lib.rs`, `apps/notre-dame/src/bays.rs`, `apps/notre-dame/src/island.rs`, `apps/notre-dame/src/sculptures.rs`, `apps/notre-dame/src/shots.rs`, `apps/notre-dame/tests/cpu/masonry.rs`, `apps/notre-dame/tests/cpu/walk.rs`, `apps/notre-dame/tests/cpu/determinism.rs`.
- **Done when:** CPU tests prove: (a) the south-choir Neo-Gothic Sacristy (`x in [1600, 2060), y in [-860, -488)`) encloses vaulted rooms, a central courtyard and `55 deg` pitched roofs with exact `chunk == column == halo` parity; (b) Square Jean-XXIII contains `nd-boxwood` parterre hedges, the octagonal *Fontaine de la Vierge* spire, and both green and `nd-autumn-1..2` tree crowns, with the sunken *Mémorial* prow slit and Ste-Geneviève pylon visible along `--shot east-apse`; (c) Parvis holds *Point Zéro* at `[-560, 0, PARVIS_Z - 1]` and the bronze Charlemagne equestrian monument on its south pedestal without obstructing `walk.rs`; (d) Haussmannian blocks carry `nd-iron` balcony rails, mansard dormers and chimney pots; and (e) `determinism.rs` `1`-thread == `4`-thread hashes match bit-for-bit (`<= 234` total rows, `< 5 MiB` `.vox` assets).

### Phase 4: Owner exterior and site architectural check
- **Owner skill:** human
- **What:** Inspect `--source notre-dame --shot parvis|colonnade|chimera-roof|east-apse|fleche|quai` on Linux RTX (`Rich` 1080p, `--time 10:30` and `16:30`) directly side-by-side against Reference Photos `01`, `02`, `04` and `05`.
- **Files touched:** `docs/plans/logs/0222.md`.
- **Done when:** Owner signs off on the coursed Lutetian limestone relief, closed tower *Grande Galerie* double-lancet arcades, `9.6 m` West Rose + overarching side blind-arches, `4`-order belfry louvers, gable quatrefoil oculus + *Le Stryge* view (`04`), St. Thomas on the *flèche*, south-choir Sacristy, Square Jean-XXIII / Ste-Geneviève prow vista (`02`), and Haussmannian Parvis flanks (`05`).

## Data shapes

```rust
// illustrative: apps/notre-dame/src/bays.rs (5 cm running-bond Lutetian ashlar skin helper)
#[inline]
pub fn ashlar_skin_at(x: i32, y: i32, z: i32, skin_d: i32, sheltered: bool, rows: &Rows) -> MaterialId {
    if skin_d > 2 {
        return rows.ashlar; // buried wall core stays uniform for Brick::Uniform early-out
    }
    if sheltered {
        return rows.soffit_patina;
    }
    let course = z.div_euclid(7); // 35 cm stone course height
    let stagger = (course & 1) * 7;
    let block = (x + y + stagger).div_euclid(14); // 70 cm running-bond block length
    if z.rem_euclid(7) == 0 && skin_d == 0 {
        return rows.ashlar_weathered; // horizontal mortar bed joint tone
    }
    match mix_ashlar(block, course) & 7 {
        0 | 1 => rows.ashlar_warm,
        2 | 3 => rows.ashlar_pale,
        4 => rows.ashlar_weathered,
        _ => rows.ashlar,
    }
}
```

## Budgets

- **Chunk generation & early-out rate (`docs/nfr.md` §§2, 5):** Restricting `ashlar_skin_at` to `skin_d <= 2` (`10 cm` outer skin) keeps buried masonry bricks `Brick::Uniform(rows.ashlar)` and air bricks `Brick::Uniform(AIR)`, holding the `600`-chunk cathedral slice `early_out_bricks > 85.00 %` and `--path notre-dame` flight sync p99 within `nfr.md` §5.
- **Material & asset caps (`docs/nfr.md` §3, `ADR-0132`):** Appends `8` rows (`226 -> 234 <= 256` standalone rows); any new `.vox` prefab (Charlemagne equestrian statue) keeps total committed `apps/notre-dame/assets/prefabs/*.vox` strictly `< 5 MiB` and runtime `Prefab` RAM `< 16 MiB`.

## Risks & open questions

- **Maintaining `cathedral_z_bands_for_xy_box` soundness with the south-choir Sacristy and `1,422`-voxel corner *tourelles*:** Extend `CATHEDRAL_MIN[1]` to `-880`, raise the tower band ceiling from `TOWER_TOP_Z` (`1,380`) to `TOURELLE_TOP_Z` (`1,424`), and include the Sacristy footprint `[1600..2060, -860..-488]` in `cathedral_z_bands_for_xy_box` + `site_z_band`, proven by the `chunk == src.material(p)` soundness sweep in `masonry.rs`.
- **Remapping `west_rose.rle` (`258 x 258`) onto `WEST_ROSE_RADIUS = 96` (`192`-voxel diameter):** Scale `(du, dv)` in `rose_glass_at(RoseKind::West, ...)` by `(du * 129) / 96` in pure integer math so the existing `NDG1` plate maps losslessly onto the historical `9.60 m` circular aperture without regenerating binary `.rle` assets.

## What this plan does NOT do

- Does not modify interior nave paving, engaged colonnettes, tribune `garde-corps`, organ *tambours*, side-arcade chandeliers or choir screens (owned by [Plan 0223](0223-notre-dame-gothic-elevation-checkerboard-nave-and-sanctuary.md)).
- Does not change `hit.wgsl` exterior stained-glass reflection shaders, `store_read.wgsl`, `ProbeVolume` reach or `2050 K` architectural uplight emitters (owned by [Plan 0224](0224-notre-dame-glass-optics-day-bounce-and-uplights.md)).

## What this removes

- Removes the unclosed western tower chamber voids (`facade.rs:485-500`), oversized `12.90 m` West Rose radius on the West Front, flat `10`-voxel belfry cutouts, blank solid West/Transept roof gables, outward-facing St. Thomas placement, and featureless smooth-prism Haussmann roofs.

**Knob growth:** none (`+0` `flythrough` flags, `+0` `RenderSettings` rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Coursed Lutetian ashlar, `9.6 m` West Rose, tower *Grande Galerie* colonnades and `4`-order belfries | dev | done (deviations: split `src/ashlar.rs` & `src/towers.rs` to keep all `src/*.rs` `<= 925` lines; added `TOURELLE_TOP_Z` in `src/plan.rs`; stepped `tests/cpu/walk.rs` through trumeau door leaves) |
| 2: Gable quatrefoil oculi, ridge statues, St. Thomas *flèche* turn, buttress tabernacles and gargoyles | dev | done (deviations: updated `src/plan.rs`, `src/bays.rs` and `src/towers.rs` z-bands/envelope & chimera pedestals for exact chunk/point parity) |
| 3: Pre-2019 Neo-Gothic Sacristy, Square Jean-XXIII parterres, Île-de-la-Cité prow, Parvis and Haussmann facades | dev | done (deviations: split `src/sacristy.rs` & `src/landmarks.rs` to keep all `src/*.rs` `<= 900` lines; extended `CATHEDRAL_MIN[1]` in `src/plan.rs` & checked `tests/cpu/sculptures.rs` `<= 234` rows) |
| 4: Owner exterior and site architectural check | human | done (2026-12-31, `live/session1.sh` signed off) |

### Notes

- Phase 1: Extracted `apps/notre-dame/src/ashlar.rs` (`ROW_NAMES`, `Rows`, `ashlar_skin_at`) and `apps/notre-dame/src/towers.rs` (stairwell, `4`-order `36`-voxel belfry splays, corner *tourelles*, re-exported from `lib.rs`/`facade.rs`) so every `src/*.rs` file stays `<= 925` lines (`lib.rs` `1,019 -> 878`, `facade.rs` `765`, `bays.rs` `874`); defined `TOURELLE_TOP_Z = 1422` in `src/plan.rs`; updated `tests/cpu/walk.rs` to walk through the `>= 44`-voxel portal door leaves flanking the new central trumeau piers.
- Phase 2: Updated `CATHEDRAL_MAX` in `src/plan.rs`, `cathedral_z_bands_for_xy_box` in `src/bays.rs`, and `chimera_pedestal_at` in `src/towers.rs` alongside `roof.rs`, `fleche.rs`, `buttresses.rs`, `chapels.rs`, `facade.rs`, `sculptures.rs`, and `shots.rs` (`colonnade`, `chimera-roof`) so `40`-voxel buttress gargoyles, gable-apex statues, *Porte Rouge* and North Tower gallery pedestals preserve exact `chunk == src.material(p)` parity.
- Phase 3: Extracted `apps/notre-dame/src/sacristy.rs` (`585` lines: 1850 south-choir Neo-Gothic Sacristy) and `apps/notre-dame/src/landmarks.rs` (`840` lines: Square Jean-XXIII `nd-boxwood` parterres, *Fontaine de la Vierge*, `nd-autumn-1..2` horse-chestnuts, *Mémorial* prow slit, *Pont de la Tournelle* `15 m` Ste-Geneviève pylon, Parvis *Point Zéro* / *Crypte* / Charlemagne pedestal, and Haussmann balcony/dormer/chimney helpers) so every `apps/notre-dame/src/*.rs` file stays `<= 900` lines; extended `CATHEDRAL_MIN[1]` to `-880` in `src/plan.rs` and added `charlemagne_statue.vox` (`118,832 B`) + `--shot east-apse`.

### Close triggers

- **Public API changed:** new `notre_dame::SHOT_NAMES` entries (`colonnade`, `chimera-roof`, `east-apse`), 8 appended material rows in `notre_dame::ROW_NAMES` / `Rows`, new `notre_dame::{ashlar, towers, sacristy, landmarks}` submodules, and `charlemagne_statue.vox` in `RAW_PREFAB_ASSETS` / `PrefabLibrary` / `SculptureManifest` (`+0` `flythrough` or engine knobs)
- **Budget readings:** `masonry.rs` `600`-chunk `Brick::Uniform` early-out `86.56 %` (`265,942 / 307,200 > 85.00 %`), `234` standalone material rows (`<= 234 <= 256`), `2,315,060 B` (`2.21 MiB < 5.00 MiB`) committed `.vox` bytes, and `393,452 B` (`0.38 MiB < 16.00 MiB`) runtime `Prefab` RAM in `docs/plans/logs/0222.md`
- **Tip check:** `scripts/lane.sh tip` exit 0 at `bee68eb00` (`live/tip-gate.log`)
- **Outstanding `human` phases:** none (Phase 4 signed off 2026-12-31 via combined `live/session1.sh`)

## Followups
