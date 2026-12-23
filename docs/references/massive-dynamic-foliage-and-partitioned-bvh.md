# Massive dynamic foliage and partitioned BVHs: external sources

An annotated reading note collected 2026-12-23 from NVIDIA's HPG 2026 foliage path-tracing
pipeline, mapping its vendor-agnostic algorithmic ideas onto Svet's compute ray-marched voxel
engine (`ADR-0001`), `EntityMirror` rigid-body scaling and `ADR-0129` sub-voxel vegetation.
Numbers reported from the paper are the source's own on their hardware; `docs/nfr.md` holds
ours.

## HPG 2026: real-time path tracing of massive dynamic foliage

- **van Antwerpen, Gautron, Biddulph, Kubisch, Schmid & Stich (NVIDIA), "Real-time Path
  Tracing of Massive Dynamic Foliage", *Proceedings of the ACM on Computer Graphics and
  Interactive Techniques* (HPG 2026), DOI `10.1145/3820021`.** Open-source reference samples:
  `nvpro-samples/vk_forest_ray_tracing` and `nvpro-samples/dx12_forest_ray_tracing`.
  Path-traces a 25 km^2 forest of 60 million independently wind-animated plants in roughly
  6 GB VRAM (~8x less than naive instancing) using three RTX Mega Geometry mechanisms:
  1. **Partitioned Top-Level Acceleration Structures (PTLAS):** splits the world into a 2D
     quadtree of spatial partitions and incrementally rebuilds only partitions whose instances
     moved under wind (~25 % frame-time reduction in their benchmark).
  2. **Cluster Acceleration Structures (CLAS):** splits plant LOD-1 geometry per bone into
     reusable clusters shared across intermediate LODs, dropping to 3-triangle AABB proxies at
     far distance.
  3. **Opacity Micromaps (OMMs):** bakes 1-bit opacity grids onto simplified geometry so ray
     traversal resolves fine needles and leaf cutouts without divergent `any-hit` shaders,
     preserving optical density and light transmittance across LOD transitions, paired with
     adaptive LOD budgets and distance-attenuated wind-LOD influence.

## What we do not take

- **Hardware ray-tracing extensions** (`VK_NV_partitioned_acceleration_structure`, RTX Mega
  Geometry CLAS, `VK_EXT_opacity_micromap`, DXR equivalents). Svet renders in portable `wgpu`
  + WGSL compute shaders with no backend or vendor branching (`ADR-0001`) and targets non-RT
  GPUs (`docs/nfr.md` §1).
- **Per-frame mesh/BVH vertex-wind refits for grass and leaves.** Svet avoids triangle RT's
  "vertex shader problem" because `ADR-0129` (Plans 0127 and 0174) evaluates wind via stateless
  local ray shear inside a `<= 26 MiB` toroidal GPU sub-brick bitmask pool with zero
  acceleration-structure rebuilds.

## What we take for Svet

1. **Dirty-sector and static-vs-awake partitioned entity BVH (PTLAS analog):** In
   `EntityMirror` (`docs/backlog/performance-and-frame.md`, `300+ rigid-body / entity scaling`),
   partition the top-level entity BVH into spatial sectors (and/or separate sleeping `Prop`s
   from awake moving bodies) so only sectors containing awake or moving bodies rebuild on CPU
   and upload each frame, paired with binned SAH leaves and swept sun-shadow caster culling.
2. **Distance-graded wind LOD and transmittance-matched far proxies (OMM + proxy LOD analog):**
   `ADR-0129`'s 64-bit `4^3` macro-occupancy mask plus sub-brick bitmask DDA already acts as a
   3D volumetric OMM in compute. Taper wind-shear amplitude smoothly to `0` ahead of the outer
   ring edge `R` (curbing FSR 2 reprojection churn), match optical transmittance
   (`exp(-absorb_tau)`) across `2.5–5 cm` sub-voxels (`Plan 0174`) -> `10 cm` crowns -> far
   clipmap levels so distant forests do not darken or turn solid at the transition, and
   consider opacity-matched coarse canopy proxies past clip level 1 if porous far-raster cost
   binds on RADV RENOIR (`docs/backlog/performance-and-frame.md`).
3. **Shared sub-component foliage clusters (CLAS analog):** `Plan 0160` showed shared rotated
   `Arc<Prefab>` placements hold 1,000 copies under `< 2 MiB`, whereas `Plan 0159`'s 80-item
   grown tree library takes `~90 MB` RAM (`docs/nfr.md` §3). When expanding flora archetypes
   (conifer/pine grammar, woodland undergrowth, giant mushrooms in
   `docs/backlog/world-and-streaming.md`), share reusable rotated `8^3`/`16^3` bough and
   foliage-cluster bricks across tree variants instead of duplicating full-crown bricks.
4. **Profile-adaptive LOD and wind budgets:** Scale `ADR-0129` ring radius `R` and far porous
   transition distance by `svet_render::Profile` (`Portable` vs `Floor`/`Rich`) to bound frame
   time on wide forest horizons without changing world voxels or determinism.
