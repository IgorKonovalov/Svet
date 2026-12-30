# ADR-0129: Near-camera sub-voxel vegetation is a cosmetic toroidal GPU sub-brick pool marched with ray-shear wind

> **Status:** accepted (2026-12-29)
> **Date:** 2026-12-19
> **Related plan(s):** [Plan 0127](../plans/done/0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md), [Plan 0174](../plans/done/0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md). **Supersedes:** [ADR-0063](0063-surface-detail-is-a-procedural-shell-marched-at-the-hit-described-per-material-on-the-render-side.md) (proposed, never accepted; Plan 0081 dropped 2026-12-03).

## Context

At Svet's `10 cm` world voxel scale, `1`-voxel grass blades, wildflower stalks, leaf fringes and moss strands read as thick columns and block `svet-sim` character sweeps unless `svet-world` introduces a passable collision class across queries, `WalkableMap` and `svet-audio`. Shrinking `svet-world` globally to `5 cm` or `2.5 cm` multiplies world RAM, mirror VRAM and edit cost by `8x` to `64x` for detail that is sub-pixel past `20 m`. Conversely, Plan 0081's face-local procedural shell ([ADR-0063](0063-surface-detail-is-a-procedural-shell-marched-at-the-hit-described-per-material-on-the-render-side.md)) evaluated blades only above a ray's hit face, clipping tops at every step riser, dug pit edge and horizon crest.

Peer micro-voxel engines (Archreon, John Lin's sandbox, *The Far Lands*) show that fine vegetation reads cleanly when blades, flowers, leaf clusters and vine strands are genuine volumetric sub-voxels (`5 cm` or `2.5 cm`) inside a near-camera ring, swayed coherently by wind and pushed aside by moving creatures, while fading smoothly into the underlying `10 cm` material palette before sub-pixel distance aliasing begins.

## Decision

We represent fine near-camera vegetation solely in `svet-render` as a cosmetic, toroidal sparse sub-brick pool (`<= 24 MiB` reserved up front under [ADR-0013](0013-mirror-reserves-its-vram-budget-up-front.md)), completely invisible to `svet-world`, `svet-sim`, `svet-audio` and `svet-net`:

1. **Toroidal brick directory and lazy GPU fill:** A camera-centered `64^3`-brick (`51.2 m` at `0.8 m`/brick) toroidal `u32` directory (`1 MiB`) maps world bricks inside radius `R` (`16..24 m`) to slots in a fixed-capacity sub-brick pool. Each slot stores a 64-bit `4^3` macro-occupancy mask plus packed 2-bit material-variant/hue cells at the sub-voxel grain picked by [Plan 0127](../plans/done/0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md)'s window spike (`2x` = `5 cm` `16^3` cells, or `4x` = `2.5 cm` `32^3` cells). An incremental GPU compute pass populates or clears directory bricks from deterministic world-coordinate integer hashes only when the ring shifts by a brick, `GpuWorld::sync` uploads a dirty/dug brick, or vegetation settings change (`0` CPU generation overhead).
2. **Inline bitmask DDA, distance taper and wind/entity ray shear:** During `hit.wgsl` (and `Profile::Rich` near sun-shadow walks in [Plan 0174](../plans/done/0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md)), rays entering a brick with a non-zero directory entry step its `4^3` macro-mask and fine cells before continuing the `10 cm` world march. Across `[R - 2 m, R]`, sub-voxel height/reach tapers monotonically to `0` ([ADR-0076](0076-light-stability-rules-world-history-per-source-a-fade-per-transition-and-a-ratcheted-pop-counter.md) rule 3: a fade, never a step). Stateless world-space `settings::Wind` gusts plus a decaying camera-centered `2D` entity-footprint push texture shear the local ray proportionally to distance from the anchor face (`0` displacement at `strength = 0` and empty push field) and supply previous-frame world positions so FSR 2 reprojects swaying blades without ghosting.
3. **Two-stage roll-out:** [Plan 0127](../plans/done/0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md) builds the ring, settles `5 cm` vs `2.5 cm`, and ships meadow grass, wildflowers, wind and entity bending; [Plan 0174](../plans/done/0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md) reuses the same pool and `Wind` field for 3D tree-crown leaf fringes, hanging vines/moss and canopy wind sway.

## Consequences

### Positive
- Eliminates Plan 0081's step-edge and silhouette clipping: sub-voxels occupy real 3D air bricks above and beside anchor faces, silhouette cleanly against sky and dug holes, and vanish immediately when their anchor voxel is carved.
- Zero `svet-world` RAM, CPU chunk-generation cost, `svet-sim` passable-flag complexity, or `svet-net` traffic; cross-platform world determinism stays untouched.
- Caching generated sub-bricks in a bitmask pool avoids per-ray procedural noise ALU during grazing meadow and canopy marches and generalizes from top-face grass (`Plan 0127`) to 6-face 3D canopy clusters and hanging strands (`Plan 0174`).

### Negative
- **VRAM reservation (`docs/nfr.md` §3):** Reserves `1 MiB` directory + `~16–24 MiB` sub-brick pool + `64 KiB` entity-push field (`<= 26 MiB` total, within §3's `1.5 GB` misc VRAM budget).
- **Hit-pass divergence (`docs/nfr.md` §2):** Grazing rays through dense meadows or vined canopies execute extra fine DDA steps inside `R`, measured on RTX 3080 (`Floor` & `Rich` under [ADR-0136](0136-discrete-gpu-frame-budget-without-an-igpu-gate-and-portable-as-a-data-preset.md)).
- **Cosmetic only:** Individual grass blades cannot be harvested or burned per blade without carving or replacing the underlying `10 cm` host voxel.

## Alternatives considered

### Alternative A: Stateless on-the-fly procedural sub-step hashing inside `hit.wgsl` (`+0 MB` VRAM)
Evaluate blade and wind hashes on every `2.5–5 cm` ray step above grass faces with no sub-brick pool. Rejected because grazing rays re-run hash and wind math dozens of times per pixel on every frame and 2.5D column functions do not generalize cleanly to 3D overhanging leaf clusters and vines.

### Alternative B: `10 cm` world-voxel columns in `svet-world` with a `PASSABLE` material flag
Grow `2–6` voxel columns in `svet-world`'s decoration pass and teach `svet-sim`, `WalkableMap` and `svet-audio` to ignore `PASSABLE` voxels. Rejected by the owner (2026-12-19) because `10 cm`-wide blades and `10 cm`-cube flowers read too blocky at arm's length and pay world generation, mirror upload and query branching costs everywhere.

### Alternative C: Instanced `EntityMirror` patches using `Part::detail = 2 | 4`
Stream sub-voxel grass and vine prefabs into `EntityMirror`. Rejected because thousands of meadow patches would contend with `Plan 0172`'s `512`-body physics pool, bloat overlapping BVH AABB traversal, and complicate per-voxel terrain slope and dig conformance.

## Outcome

Accepted `2026-12-29` ([Plan 0127](../plans/done/0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md), owner-approved at Phases 2 & 5):

- **Grain, ring & fixed pool (`<= 26 MiB`):** The Phase 2 window picked `2.5 cm` (`4x`, `32^3`/brick) over `5 cm` (`2x`, deleted in Phase 3). To reach `R = 32.0 m` (`[26.0, 32.0 m]` taper) inside `<= 26 MiB` with `overflow = 0`, the toroidal directory flattened from `64^3` to `128 x 128 x 32` (`2 MiB`, `102.4 m x 102.4 m x 25.6 m` span), each `4,400 B` slot packs `1`-bit `32^3` occupancy + `64`-word `2`-bit column variant map + `12`-word header (`5,630` slots in `23.625 MiB`), and `subvoxel_fill.wgsl` builds occupancy in workgroup shared memory before allocating so empty bricks write `SUBVOXEL_DIR_EMPTY` with `0` pool slots. Total fixed reservation is `27,099,392 B` (`25.84 MiB <= 26 MiB`, including `128 KiB` work lists and `64 KiB` entity push texture; `0 B` while `Grass::Off` or no grass materials registered).
- **Host-face lighting & shadow seam:** Anchoring `bake::Store` `+Z` lookup (`HIT_AXIS = 2`) and `colored_albedo` to the host `GRASS` floor voxel (`subvoxel_host_voxel`) eliminated the tree-shadow ring seam across `R` and reclaimed `+0.88 ms` of unbaked `gpu:atrous` cost.
- **Wind, FSR 2 & entity trails:** Locked defaults are `Grass::On` (`Floor..Rich`; `Grass::Off` on `Portable`), `Wind { direction_deg: 35.0, strength: 3.0, gust_scale_m: 14.0, gust_speed: 3.5 }` (`0` pixel delta at `strength = 0.0`) with previous-frame wind hit offset in `fsr2/input.wgsl`, and a `128 x 128` `Rg16Float` (`64 KiB`, `0.5 m`/cell, `PUSH_RECOVERY_S = 2.2 s`) entity push texture fed automatically from `EntityMirror::drawn_entity_boxes`.
- **Stage 2 hanging vines, opt-in still fringes & `Rich` shadow dapple ([Plan 0174](../plans/done/0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md), closed `2026-12-30`):** Reuses the fixed `25.84 MiB` pool (`+0 B` VRAM, `overflow = 0` across `forest`/`grove`/`ruins`, race-free `clear`-before-`fill` sphere-shell crossings) and `settings::Wind` field with zero CPU chunk-generation cost. Phase 4's owner window locked 5-arm `FoliageDetail::{Off, Vines, RichVines, Fringes, RichDapple}` (`Portable`/`Performance` = `Off`, `Floor`/`High` = `Vines` ceiling-pinned overhang vines & willow tendrils with clean `10 cm` trees and calmer `0.5x` pendulum sway + FSR 2 motion vectors, `Rich` = `RichVines` adding `4^3` macro-mask sun dapple with `0` sub-brick shadow reads on `Floor`, and opt-in strictly still `0`-wind 6-face leaf fringes via `Fringes`/`RichDapple`) and deleted all tree-crown wind shear (`SVW_DIR_CROWN_MID`, `svw_march_crown_10cm`, `crown_displacement_vox`, `svw_crown_bough_disp`, `svw_leaf_flutter`). RTX 3080 1080p ABBA (`53ddb56a8`): Floor `Vines` `gpu:hit` `1.962–2.049 ms` (`+0.059 ms`) `grove` / `1.970–2.006 ms` (`+0.026 ms`, `far+hit 2.37–2.41 ms <= 3.0 ms`) `ruins facade`; Rich `RichVines` `13.69–14.34 ms` `grove` / `15.93–16.36 ms <= 16.6 ms` `ruins facade`.
