# ADR-0132: Pull-evaluated 5 cm hybrid cathedral source and shared prefabs

> **Status:** accepted
> **Date:** 2026-12-26
> **Related plan(s):** [Plan 0177](../plans/done/0177-notre-dame-5-cm-site-and-gothic-masonry.md), [Plan 0178](../plans/done/0178-notre-dame-la-foret-trusses-roof-and-fleche.md), [Plan 0179](../plans/done/0179-notre-dame-stained-glass-bespoke-sculptures-and-tour.md)

## Context

Pre-April-2019 Notre-Dame de Paris (`~130 x 48 x 96 m` cathedral inside a `~150 x 65 x 100 m` monumental envelope on Île de la Cité) at `5 cm` voxels (`World::with_voxel_size(0.05)`, `CHUNK_EDGE = 64` = `3.2 m`) spans `3,000 x 1,300 x 2,000 = 7.8 billion` voxels in the cathedral box alone, surrounded by a `1.024 x 1.024 km` (`20,480 x 20,480`-voxel) Seine island and Left/Right Bank urban basin.

`apps/castle` (`10 cm`, `1,200 x 1,200 x 740` = `1.07 billion` voxels) materializes its entire multi-model `.vox` scene into `Prefab` tiles at startup (`1.53 s` on Ryzen 9 5900HS). Scaling that startup tile materialization `7.3x` to `7.8 billion` voxels would stall `docs/nfr.md` §7's `< 3 s` time-to-first-frame target by `12–25 s` and hold gigabytes of `Prefab` bricks in RAM. Conversely, voxelizing third-party photogrammetry or heritage BIM meshes would introduce non-`MIT OR Apache-2.0` licensing restrictions, multi-hundred-MB binary assets in git, and noisy `5 cm` hollow shells.

At `5 cm`, a `32`-chunk full-detail sphere (`r_full = 32` = `102.4 m` radius; `r_lod = 32, h = 1`, `window_side = 67`) holds the entire cathedral length from Parvis to chevet in `5 cm` voxels (`150,533` chunks in ball, `215,047` reserved mirror records = `454 MB` + `~300–450 MB` surface-shell `brick_pool` `<= 3.0 GB` NFR §3 world VRAM, `~1.75 GB <= 4.0 GB` RAM), while `CLIP_LEVELS = 3` (`R_CLIP = 22`) reaches `512.0 m` (`1.024 km` across Île de la Cité and both Seine banks) inside the existing `0.72 GB` far-field VRAM budget.

## Decision

We build `apps/notre-dame` (`--source notre-dame`) as a clean-room `MIT OR Apache-2.0` pull-evaluated three-layer `WorldSource` running at `World::with_voxel_size(0.05)` over `CLIP_LEVELS = 3` (`r_full = 32` on `Floor`+, `20` on `Portable`):

1. **Pull-evaluated parametric masonry, timber and island terrain (`NotreDameSource`):** Every `chunk(coord)` and `coarse_chunk(at)` evaluates only the `64^3` voxels or coarse cells requested on stream workers via a flat integer AABB bay/zone index (Île de la Cité basin + Seine water + quays/bridges + Left/Right Bank massing; Viollet-le-Duc / Lassus measured bay and medieval asymmetry tables; *"La Forêt"* Fromont & Trentesaux oak roof trusses; batten-seamed `metallic` lead roof and `96 m` 1859 *flèche*), with zero startup whole-building voxelization and an any-solid structural `coarse_chunk` rule that keeps `10–20 cm` flying buttresses, lead roof pitches and the `96 m` spire watertight across clip levels `1..3`.
2. **Rectified CC0/public-domain stained-glass projection:** Compact in-repo radial and lancet colour grids (`< 128 KiB`, compiled from documented public-domain/CC0 pre-fire orthophotos of the West, North and South Rose Windows and lancets) project `128–256` `MaterialFlags::TRANSLUCENT` rows (`PackedClass::Wide` bricks) directly behind parametric stone bar tracery and lead cames during `chunk` evaluation.
3. **Shared rotated bespoke `.vox` sculptures and furnishings:** Figurative sculptures and liturgical furnishings that resist parametric rules (West Portal tympana, *Galerie des Rois*, `16` copper apostles/evangelists, chimera gallery statues, Cavaillé-Coll organ, choir stalls, high altar, candle-lit chandeliers) live as compact in-repo `.vox` assets (`< 5 MiB` total) stamped via [Plan 0160](../plans/done/0160-stamped-castle-far-field-and-shared-prefabs.md)'s shared `(Arc<Prefab>, Rot)` `StampedSource` wrapper.

## Consequences

### Positive
- Zero whole-cathedral startup pre-generation (`< 2 s` warm time-to-first-frame), deterministic cross-platform integer generation (`svet-world` §6), and pure `MIT OR Apache-2.0` / `CC0` repository provenance with `< 5 MiB` committed assets.
- Full `102.4 m` `5 cm` radius (`r_full = 32`) plus `1.024 km` 3-level far field fits comfortably inside `docs/nfr.md` §3 (`~0.8–0.9 GB` near mirror `<= 3.0 GB`, `~0.66 GB` far field `<= 0.72 GB`, `~1.75 GB` RAM `<= 4.0 GB`) with zero `CLIP_LEVELS` shader or `hit_info` format changes.
- Exercises every major engine track together in one flagship scene: `5 cm` scale, `ADR-0121`/`0131` sunlit + north-sky stained glass, `Plan 0155` attic/nave shafts, `Plan 0173` metallic lead/copper, `Plan 0159` grown quay trees, `Plan 0160` shared prefabs and `Plan 0034` Seine water.

### Negative
- Evaluating 3D Gothic vaults, flyers and oak truss lattices per chunk on stream workers costs more CPU per non-empty cathedral chunk than bare terrain; mitigated by per-bay AABB culling so `> 85 %` air, river and subsurface limestone bricks early-out in `O(1)` as `Brick::Uniform`.
- With `CLIP_LEVELS = 3` at `5 cm`, distant Paris beyond `512 m` dissolves into `ADR-0116` `far_haze` rather than rendering multi-kilometre landmarks from the `69 m` West Towers (left to the pixel-footprint `CLIP_LEVELS > 3` track after [Plan 0166](../plans/done/0166-mountains-with-kilometre-relief.md)).

## Alternatives considered

### Alternative A: Pre-build the full cathedral as `256^3` `.vox` prefab tiles at startup
Follow `apps/castle` by evaluating the `3,000 x 1,300 x 2,000` cathedral box into ~`465` `.vox` models at launch and stamping them via `StampedSource`. Rejected because evaluating `7.8 billion` voxels up front blows `docs/nfr.md` §7's `< 3 s` startup budget by an order of magnitude and retains gigabytes of off-focus bricks in RAM.

### Alternative B: Offline mesh voxelization of external heritage 3D scans
Import external photogrammetry or CAD meshes of Notre-Dame into static `.vox` chunks. Rejected because public heritage scans carry `CC-BY-NC` or custom academic terms incompatible with `MIT OR Apache-2.0`, bloat the git repository by hundreds of megabytes, and lack clean semantic material separation for `TRANSLUCENT` stained glass, `metallic` lead/copper and oak trusses.

### Alternative C: Require `CLIP_LEVELS = 4` (`1.024 km` radius at `5 cm`) as a hard prerequisite
Widen `CLIP_LEVELS` (`3 -> 4`), `hit_info` level bits and `far.switch_t` before building `apps/notre-dame`. Rejected because `3` levels (`512 m` radius = `1.024 km` span) already hold Île de la Cité, four bridges and both Seine riverbanks inside `0.72 GB` far VRAM, whereas adding a 4th level at `R_CLIP = 22` exceeds `0.72 GB` unless paired with pixel-footprint `r_clip` resizing after Plan `0166`.

## Outcome

Accepted 2026-12-26 at [Plan 0177](../plans/done/0177-notre-dame-5-cm-site-and-gothic-masonry.md) close (Slice 1: `5 cm` Île de la Cité basin and Gothic limestone shell, commit `f8e04275` / [`docs/plans/logs/0177.md`](../plans/done/logs/0177.md); Slices 2 and 3 continue in [Plan 0178](../plans/done/0178-notre-dame-la-foret-trusses-roof-and-fleche.md) and [Plan 0179](../plans/done/0179-notre-dame-stained-glass-bespoke-sculptures-and-tour.md)):

- **Measured `r_full = 32` budgets on RTX 3080 Laptop / Ryzen 9 5900HS (`137,065` full near chunks + `3 x 44,473` clip chunks out to `512 m` / `1.024 km`, `1920x1080` FSR 2 scale `2`):** warm `Floor` time-to-first-frame read **`1.39 s < 3.0 s`** (`1,391 ms`), settled near mirror live VRAM **`0.47–0.48 GB <= 3.0 GB`** (`467.5–484.2 MB`, `812k–916k` full bricks, pressure `0.603`), reserved far-field clipmap VRAM **`0.655 GB <= 0.72 GB`** (`654.5 MB`, `104–107 MiB` live), `World` resident store **`1.21–1.22 GB`** ladder (`1.96–2.06 GB` `cpu bytes`), and warm `Floor` process RSS **`3.09 GB <= 4.0 GB`** (`5.50 ms` `Floor` / `6.10–6.55 ms` `Rich` settled 1080p GPU frame `<= 16.6 ms`).
- **Full-ball `BakeQueue` settled RSS observation:** while `World` residency and warm `Floor` rendering stay at `3.09 GB <= 4.0 GB` RSS, listing and draining `svet-render`'s `BakeQueue` across all `12,596` unsealed surface chunks in the `r_full = 32` ball (`--settled-start`) plus NVIDIA's `light (rich)` SPIR-V compile raises settled process RSS to `6.81 GB` (`Floor`) / `8.06–8.29 GB` (`Rich`); capping or evicting `BakeQueue`'s full-ball unsealed-chunk CPU/staging footprint is tracked in [`docs/backlog/performance-and-frame.md`](../backlog/performance-and-frame.md).
- **Software-adapter storage-binding clamp:** on software/floor adapters whose `max_storage_buffer_binding_size` is `128 MiB` (`63,550` chunk records on lavapipe vs `150,533` chunks in `r_full = 32`'s ball), `Run::clamp_radii_to_mirror` clamps live `(r_full, r_lod)` from `32` to `22` (`50,965` chunks), keeping discrete `2 GiB`-binding GPUs at `r_full = 32`.

Completed 2026-12-28 across all three hybrid layers at [Plan 0179](../plans/done/0179-notre-dame-stained-glass-bespoke-sculptures-and-tour.md) Phase 5 (Slice 3: `192`-row `TRANSLUCENT` stained glass, shared `.vox` sculptures/furnishings, grown `apps/flora` quay trees and `--path notre-dame`, commit `b0e85f8c5` / [`docs/plans/logs/0179.md`](../plans/done/logs/0179.md)):

- **Repository & runtime asset budgets met:** `4` RLE stained-glass maps total **`126,500 B` (`123.5 KiB < 128 KiB`)** and `13` unique `.vox` prefabs reused across `89` `(Arc<Prefab>, Rot)` placements total **`2.09 MiB < 5 MiB`** (`226 <= 256` standalone materials; `PackedClass::Wide` stained-glass bricks stay at **`0.04–0.29 % < 3.0 %`** of cathedral full bricks).
- **Post-polish RTX 3080 Laptop / Ryzen 9 5900HS standings (`r_full = 32, r_lod = 34`, `1920x1080` FSR 2 scale `2`, after Plan 0204 active-ring `BakeQueue`):** settled GPU p50 reads **`10.73–12.39 ms`** (`Floor`) and **`13.98–15.99 ms`** (`Rich`, all `<= 16.6 ms`), near mirror live VRAM **`538.1–569.5 MB <= 3.0 GB`**, far clipmap **`110–118 MiB`** live (`654.6 MB <= 0.72 GB` reserved), frame targets **`619.7–637.7 MB <= 1.5 GB`**, settled `VmHWM` peak RSS **`3.29–3.45 GB <= 4.0 GB`** (`1.17–1.18 GiB` World ladder), and warm time-to-first-frame **`1.80–2.11 s < 3.0 s`**.
