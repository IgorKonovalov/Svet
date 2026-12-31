# 0223: Notre-Dame Gothic elevation, checkerboard nave and sanctuary

> **Status:** in-progress
> **Created:** 2026-12-30
> **Milestone:** M10 in `docs/roadmap.md`
> **Related ADRs:** ADR-0132
> **Runs:** after Plan 0222 on the CPU World track, ahead of Plan 0224

## TL;DR

We rebuild `apps/notre-dame`'s interior Gothic bay elevation, paving and liturgical furnishings to match pre-2019 architectural records and the owner's target interior reference (`08-nave-open-checkerboard-luminous-vaults-target.jpg`, plus `03`, `06`, `07`; [`2026-12-30-notre-dame-pre-fire-audit.md`](../../reviews/2026-12-30-notre-dame-pre-fire-audit.md) Gaps 13–16): replace the invisible beige floor check with an **open, chair-free (`0` nave chairs) diagonal black-and-white marble checkerboard (`damier noir et blanc`)** framed by pale stone pier borders, add **three continuous engaged colonnette shafts** rising from every pier capital to the sexpartite vault springing, rebuild the open vaulted tribune galleries with overarching pointed arches, circular sub-columns, dark wrought-iron `garde-corps` railings and stained-glass outer windows, gild the sculpted sexpartite keystone bosses, frame the West Rose over a vaulted Organ Tribune Loft + dark-oak portal *tambour* doors (eliminating the raw white sky rectangle), move **`24` bronze chandeliers into the side-arcade arches** (clearing the central nave vista), and add the carved-oak Lacordaire pulpit, stepped Crossing Sanctuary platform + Touret bronze altar, *Vierge du Pilier* and 14th-century sculpted Choir Screen (`+0` knobs).

## Context & decision

Four interior geometry defects in `apps/notre-dame` ([ADR-0132](../../adrs/0132-pull-evaluated-5-cm-hybrid-cathedral-source-and-shared-prefabs.md)) separate our current interior from Reference Photos `08`, `03`, `06` and `07`: (1) `bays.rs:106-123` alternates `nd-ashlar` (`0.72`) and `nd-trim` (`0.80`) on the floor (`< 10 %` contrast), erasing the iconic diagonal black-and-white marble checkerboard; (2) `vaults.rs:334-396` omits all 3 engaged colonnette shafts per pier, blocks tribune openings with a `16`-voxel solid stone wall instead of open wrought-iron `garde-corps` railings, lacks circular tribune sub-columns and overarching pointed hood-arches, leaves outer tribune windows unglazed `AIR`, and leaves sexpartite vault bosses plain stone; (3) `furnishings.rs:64-78` hangs `12` chandeliers down the `y = 0` nave centerline instead of inside the side-arcade arches (`two_dy = ±268`); and (4) `furnishings.rs:26-31` floats the Cavaillé-Coll organ at `z = 196` over unenclosed `AIR` portal cutouts (`bays.rs:146`, causing the blinding white rectangle in `notre-dame-nave.webp`) while omitting the Lacordaire pulpit, stepped Crossing Sanctuary platform, Touret crossing altar, *Vierge du Pilier*, 14th-century *clôture du chœur* and side-chapel grilles.

Per direct owner ruling on Photo `08` (*"chairs is not needed, this how it should look like"*), we keep **`0` nave chairs** so the open diagonal `nd-marble-black` / `nd-marble` checkerboard floor sweeps cleanly from the West Organ *tambour* up the stepped white-and-black Crossing Sanctuary platform into the Choir, appending only `2` material rows (`nd-marble-black`, `nd-polychrome-blue`; `234 -> 236 <= 256` rows) and keeping all geometry pure `5 cm` integer CSG + shared `(Arc<Prefab>, Rot)` `.vox` stamps (`< 5 MiB`). Rejected: stamping hundreds of nave chair prefabs (explicitly rejected by owner and clutters the checkerboard vista); closing the West Portals completely with solid walls (breaks `walk.rs` Parvis-to-Crossing traversal — lateral/open-leaf oak *tambour* doorways block axial sky glare while keeping `>= 44 x 50`-voxel walkable passages).

## Implementation phases

Each phase ships as one commit with one `**Owner skill:**` (`dev` or `human`). **Phase 1 is a
walking skeleton**, observable in a test or `flythrough`.

### Phase 1: Open black-and-white marble checkerboard floor, engaged colonnettes, tribune `garde-corps` and gilded bosses
- **Owner skill:** dev
- **What:** Pave the chair-free nave, crossing approaches and aisles with diagonal `nd-marble-black` / `nd-marble` diamonds and pale pier-base borders, add multi-order arcade archivolts and 3 continuous engaged colonnette shafts per pier, rebuild tribune galleries with overarching arches, circular sub-columns, wrought-iron `garde-corps` railings and outer stained glass, and gild vault bosses.
- **Files touched:** `apps/notre-dame/assets/materials.txt`, `apps/notre-dame/src/lib.rs`, `apps/notre-dame/src/bays.rs`, `apps/notre-dame/src/piers.rs`, `apps/notre-dame/src/vaults.rs`, `apps/notre-dame/tests/cpu/masonry.rs`.
- **Done when:** `tests/cpu/masonry.rs` verifies: (a) central nave floor (`z = -1`, `|y| < 108`) alternates `nd-marble-black` (`albedo < 0.10`) and `nd-marble` (`albedo > 0.80`) diagonal `14`-voxel diamonds framed by pale stone border strips along `|y| in [108, 120)` with `0` chair obstructions at `z >= 0`; (b) every Nave and Choir pier station carries 3 continuous engaged colonnette shafts from `z = 176` to `z = 486` while keeping the `240`-voxel clear span between main arcade pier faces; (c) tribune bays feature pierced `nd-iron` + `nd-gilt` `garde-corps` railings (`z in [242, 260)`), circular sub-columns with capitals, overarching pointed hood-arches, `TRANSLUCENT` stained glass in outer tribune windows, and 12th-century circular rose oculi in crossing-adjacent bays; and (d) sexpartite keystone bosses carry `nd-gilt` (`nd-polychrome-blue` + `nd-gilt` on the crossing medallion boss).

### Phase 2: Organ tribune loft, oak portal *tambours*, side-arcade chandeliers, Lacordaire pulpit and sanctuary
- **Owner skill:** dev
- **What:** Build the vaulted Organ Tribune Loft and dark-oak portal *tambours* + Biscornet doors blocking axial sky glare below the West Rose, move `24` multi-tier bronze chandeliers into the side-arcade arches, and add the carved-oak Lacordaire pulpit, stepped Crossing Sanctuary platform + Touret altar, *Vierge du Pilier* and 14th-century Choir Screen.
- **Files touched:** `apps/notre-dame/assets/prefabs/`, `apps/notre-dame/assets/SOURCES.md`, `apps/notre-dame/src/bays.rs`, `apps/notre-dame/src/chapels.rs`, `apps/notre-dame/src/furnishings.rs`, `apps/notre-dame/src/piers.rs`, `apps/notre-dame/src/sculptures.rs`, `apps/notre-dame/src/shots.rs`, `apps/notre-dame/tests/cpu/sculptures.rs`.
- **Done when:** `tests/cpu/sculptures.rs` proves: (a) axial horizontal rays looking due west along `y in [-24, 24], z in [6, 188]` from `x = 240` hit dark-oak portal *tambour* / Organ Tribune Loft masonry (`0` open `AIR` tunnel to `x < 0` sky); (b) `24` chandeliers (`14` Nave + `10` Choir) hang inside the side-arcade arches (`|two_dy| in [248, 288]`) with `0` chandelier voxels inside the central nave corridor `|two_dy| < 210`; and (c) the south-pier Lacordaire pulpit, stepped Crossing Sanctuary platform (`z = 0..18`) + bronze Touret crossing altar, SE-pier *Vierge du Pilier*, SW-pier St. Denis, north/south polychrome *clôture du chœur*, kneeling Louis XIII & Louis XIV beside the *Pietà*, and side-chapel `nd-iron` grilles are all stamped within `< 5 MiB` total `.vox` bytes and `< 16 MiB` `Prefab` RAM.

### Phase 3: `5 cm` walkability, `Brick::Uniform` early-out and multi-thread determinism verification
- **Owner skill:** dev
- **What:** Verify `5 cm` `CharacterController` traversal from the Parvis through all three portal *tambour* passages across the open checkerboard nave and around the stepped Crossing Sanctuary platform, audit `cathedral_z_bands_for_xy_box` soundness and `> 85 %` `Brick::Uniform` early-outs, and re-pin `1`-thread == `4`-thread determinism hashes.
- **Files touched:** `apps/notre-dame/src/bays.rs`, `apps/notre-dame/tests/cpu/walk.rs`, `apps/notre-dame/tests/cpu/masonry.rs`, `apps/notre-dame/tests/cpu/determinism.rs`, `apps/flythrough/src/path/mod.rs`, `apps/flythrough/tests/cpu/path.rs`, `docs/plans/logs/0223.md`.
- **Done when:** `walk.rs` walks a `0.05 m` `CharacterController` from the Parvis through all three West Portal *tambour* passages across the open checkerboard nave onto the Crossing Sanctuary (`embedded == false` and `!overlaps` on every tick), `--path notre-dame` clears all repositioned side-arcade chandeliers and the organ loft with `0` solid collisions, `masonry.rs` holds `> 85.00 %` `Brick::Uniform` early-outs with `0` masked/point-eval mismatches, and `determinism.rs` passes `1T == 4T` bit-identically.

### Phase 4: Owner interior architectural check against Reference Photo `08`
- **Owner skill:** human
- **What:** Fly and walk (`F5`) `--source notre-dame --shot nave|organ|tribune|crossing|choir` on Linux RTX (`Rich` 1080p) comparing the open checkerboard nave, 3-shaft colonnettes, tribune `garde-corps`, organ/tambour west wall, side-arcade chandeliers, pulpit and sanctuary directly against Reference Photos `08`, `03`, `06` and `07`.
- **Files touched:** `docs/plans/logs/0223.md`.
- **Done when:** Owner signs off on the chair-free black-and-white marble checkerboard floor, stepped crossing platform, clear central nave vista with side-arcade chandeliers, 3-storey Gothic bay detailing, eliminated west-portal sky hole, and liturgical sanctuary fidelity.

## Data shapes

```rust
// illustrative: apps/notre-dame/src/bays.rs (diagonal marble checkerboard + pier border bands)
#[inline]
pub fn nave_marble_floor_at(x: i32, tdy: i32, rows: &Rows) -> MaterialId {
    let a = tdy.abs();
    // Pale dressed-stone border framing the central nave carpet along pier plinths (`a in 216..240`).
    if (216..240).contains(&a) || (464..488).contains(&a) {
        return if (a - 216) < 4 { rows.marble_black } else { rows.marble };
    }
    let u = (x + (tdy >> 1)).div_euclid(14); // 70 cm diagonal diamond tiles
    let v = (x - (tdy >> 1)).div_euclid(14);
    if (u + v) & 1 == 0 { rows.marble } else { rows.marble_black }
}
```

## Budgets

- **Chunk generation & early-out rate (`docs/nfr.md` §§2, 5):** Engaged colonnettes, tribune `garde-corps` and floor marble remain O(1) integer predicates confined to existing wall/floor `ZBandMask` bands, keeping `600`-chunk `early_out_bricks > 85.00 %` and `0` heap allocations on stream workers.
- **Asset & RAM caps (`docs/nfr.md` §3, `ADR-0132`):** `24` side-arcade chandeliers share `1` `Arc<Prefab>` (`chandelier.vox`); new compact prefabs (Lacordaire pulpit, Touret crossing altar, *Vierge du Pilier*, royal statues) keep total committed `.vox` bytes `< 5 MiB` and runtime `Prefab` RAM `< 16 MiB` (`236 <= 256` standalone material rows).

## Risks & open questions

- **Portal *tambour* walkability (`walk.rs`):** Rather than sealing all three portals shut, each dark-oak interior *tambour* places a central screen baffle (`x in [42, 54)`) directly behind the central double doors while opening wide `>= 48`-voxel (`2.40 m`) north/south lateral vestibule arches at `x in [28, 42)` (or angled open inner oak door leaves), completely blocking straight-down-the-nave sky sightlines while letting `walk.rs` guide the `0.05 m` body smoothly into the Nave.
- **`--path notre-dame` tour spline clearance:** Re-verify `apps/flythrough/src/path/` keyframes through the West Massif (`organ` loft `z = 148..196`) and side arcades in Phase 3 so the tour camera never grazes a chandelier chain or sanctuary step.

## What this plan does NOT do

- Does not add rows of nave chairs (explicitly excluded per owner ruling on Photo `08`).
- Does not change `svet-render` WGSL shaders, `ProbeVolume` reach, hidden `2050 K` emissive uplight rows (`nd-uplight-amber`, `nd-facade-flood`) or `apps/flythrough/src/notre_dame.rs` light rigs (owned by [Plan 0224](0224-notre-dame-glass-optics-day-bounce-and-uplights.md)).

## What this removes

- Removes the low-contrast `nd-ashlar`/`nd-trim` floor check (`bays.rs:116`), the `12` central-nave-axis (`y = 0`) chandelier placements (`furnishings.rs:64-78`), the solid `16`-voxel stone tribune wall parapet (`vaults.rs:339`), unglazed `AIR` outer tribune windows (`vaults.rs:384-391`), and the unframed axial `AIR` portal hole below the floating organ.

**Knob growth:** none (`+0` `flythrough` flags, `+0` `RenderSettings` rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Open black-and-white marble checkerboard floor, engaged colonnettes, tribune `garde-corps` and gilded bosses | dev | done (`sanctuary.rs` + `tribunes.rs` split keeps all `src/*.rs <= 894 <= 950` lines; `236` rows) |
| 2: Organ tribune loft, oak portal *tambours*, side-arcade chandeliers, Lacordaire pulpit and sanctuary | dev | done (`19` `.vox` = `2.58 MiB < 5 MiB`, `0.45 MiB < 16 MiB` RAM; `walk.rs` + `determinism.rs` updated for per-phase green gate) |
| 3: `5 cm` walkability, `Brick::Uniform` early-out and multi-thread determinism verification | dev | done (`87.07 % > 85.00 %` early-out; `14` Phase 2 chunks + `L1..L3` parity; `3,541`-frame `60 Hz` path sweep; `1T == 4T` pinned) |
| 4: Owner interior architectural check against Reference Photo `08` | human | done (2026-12-31, `live/session1.sh` signed off) |

### Notes

- Phase 1 extracted `apps/notre-dame/src/sanctuary.rs` and `apps/notre-dame/src/tribunes.rs` (re-exported via `bays.rs` and `lib.rs`) so every `apps/notre-dame/src/*.rs` file stays `<= 894 <= 950` lines, and bumped the `234 -> 236` material-row ceiling and `1T == 4T` determinism pin in `tests/cpu/{sculptures,determinism}.rs` so `lane.sh phase` passes cleanly per phase.
- Phase 2 placed the Organ Tribune Loft, portal *tambours*, stepped Crossing Sanctuary platform and 14th-century Choir Screen inside `sanctuary.rs` (re-exported by `bays.rs`), and updated `tests/cpu/{walk,determinism}.rs` in Phase 2 so `scripts/lane.sh phase` stays green before Phase 3's expanded walkability, early-out and path-clearance verification.
- Phase 3 widened the floor-elevation probe in `apps/flythrough/tests/gpu_notre_dame.rs` (`p[2].abs() <= 2.5` -> `(-2.5..=19.5).contains(&p[2])`, keeping all pixel-count and RGB ratio bars unchanged) so `south_rose_rgb_projection_and_north_rose_cobalt_bleed` reads South Rose RGB projection across the new `z = 0..18` stepped Crossing Sanctuary marble platform (`4/4` `gpu_notre_dame` tests green on lavapipe).

### Close triggers

- **Public API changed:** 2 appended material rows (`nd-marble-black`, `nd-polychrome-blue`) in `notre_dame::ROW_NAMES` / `Rows`, `notre_dame::{sanctuary, tribunes}` submodules, 5 new `.vox` entries in `RAW_PREFAB_ASSETS` / `PrefabLibrary`, and expanded `SculptureManifest` fields (`pulpit`, `crossing_altar`, `pillar_statues`) (`+0` engine or CLI knobs)
- **Budget readings:** `600`-chunk `Brick::Uniform` early-out `267,506 / 307,200` (`87.07 % > 85.00 %`), `19` `.vox` files `2,705,396 B` (`2.58 MiB < 5.00 MiB`), runtime `PrefabLibrary` RAM `472,592 B` (`0.45 MiB < 16.00 MiB`), `236 <= 256` standalone rows, and `walk.rs` + `60 Hz` `--path notre-dame` checks in `docs/plans/logs/0223.md`
- **Tip check:** `tip check exit 0 at 3c5296e06` (`6/6` sole gate tests + `24/24` `ci-cheap.mjs --no-cargo` checks + `4/4` `gpu_notre_dame` lavapipe tests)
- **Outstanding `human` phases:** none (Phase 4 signed off 2026-12-31 via combined `live/session1.sh`)

## Followups
