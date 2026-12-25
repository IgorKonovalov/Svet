# ADR-0129: Near-camera sub-voxel vegetation is a cosmetic toroidal GPU sub-brick pool marched with ray-shear wind

> **Status:** proposed
> **Date:** 2026-12-19
> **Related plan(s):** [Plan 0127](../plans/0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md), [Plan 0174](../plans/0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md). **Supersedes:** [ADR-0063](0063-surface-detail-is-a-procedural-shell-marched-at-the-hit-described-per-material-on-the-render-side.md) (proposed, never accepted; Plan 0081 dropped 2026-12-03).

## Context

At Svet's `10 cm` world voxel scale, `1`-voxel grass blades, wildflower stalks, leaf fringes and moss strands read as thick columns and block `svet-sim` character sweeps unless `svet-world` introduces a passable collision class across queries, `WalkableMap` and `svet-audio`. Shrinking `svet-world` globally to `5 cm` or `2.5 cm` multiplies world RAM, mirror VRAM and edit cost by `8x` to `64x` for detail that is sub-pixel past `20 m`. Conversely, Plan 0081's face-local procedural shell ([ADR-0063](0063-surface-detail-is-a-procedural-shell-marched-at-the-hit-described-per-material-on-the-render-side.md)) evaluated blades only above a ray's hit face, clipping tops at every step riser, dug pit edge and horizon crest.

Peer micro-voxel engines (Archreon, John Lin's sandbox, *The Far Lands*) show that fine vegetation reads cleanly when blades, flowers, leaf clusters and vine strands are genuine volumetric sub-voxels (`5 cm` or `2.5 cm`) inside a near-camera ring, swayed coherently by wind and pushed aside by moving creatures, while fading smoothly into the underlying `10 cm` material palette before sub-pixel distance aliasing begins.

## Decision

We represent fine near-camera vegetation solely in `svet-render` as a cosmetic, toroidal sparse sub-brick pool (`<= 24 MiB` reserved up front under [ADR-0013](0013-mirror-reserves-its-vram-budget-up-front.md)), completely invisible to `svet-world`, `svet-sim`, `svet-audio` and `svet-net`:

1. **Toroidal brick directory and lazy GPU fill:** A camera-centered `64^3`-brick (`51.2 m` at `0.8 m`/brick) toroidal `u32` directory (`1 MiB`) maps world bricks inside radius `R` (`16..24 m`) to slots in a fixed-capacity sub-brick pool. Each slot stores a 64-bit `4^3` macro-occupancy mask plus packed 2-bit material-variant/hue cells at the sub-voxel grain picked by [Plan 0127](../plans/0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md)'s window spike (`2x` = `5 cm` `16^3` cells, or `4x` = `2.5 cm` `32^3` cells). An incremental GPU compute pass populates or clears directory bricks from deterministic world-coordinate integer hashes only when the ring shifts by a brick, `GpuWorld::sync` uploads a dirty/dug brick, or vegetation settings change (`0` CPU generation overhead).
2. **Inline bitmask DDA, distance taper and wind/entity ray shear:** During `hit.wgsl` (and `Profile::Rich` near sun-shadow walks in [Plan 0174](../plans/0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md)), rays entering a brick with a non-zero directory entry step its `4^3` macro-mask and fine cells before continuing the `10 cm` world march. Across `[R - 2 m, R]`, sub-voxel height/reach tapers monotonically to `0` ([ADR-0076](0076-light-stability-rules-world-history-per-source-a-fade-per-transition-and-a-ratcheted-pop-counter.md) rule 3: a fade, never a step). Stateless world-space `settings::Wind` gusts plus a decaying camera-centered `2D` entity-footprint push texture shear the local ray proportionally to distance from the anchor face (`0` displacement at `strength = 0` and empty push field) and supply previous-frame world positions so FSR 2 reprojects swaying blades without ghosting.
3. **Two-stage roll-out:** [Plan 0127](../plans/0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md) builds the ring, settles `5 cm` vs `2.5 cm`, and ships meadow grass, wildflowers, wind and entity bending; [Plan 0174](../plans/0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md) reuses the same pool and `Wind` field for 3D tree-crown leaf fringes, hanging vines/moss and canopy wind sway.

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

_(Added only at acceptance if implementation falsified something above. Dated. Never rewrite the body.)_
