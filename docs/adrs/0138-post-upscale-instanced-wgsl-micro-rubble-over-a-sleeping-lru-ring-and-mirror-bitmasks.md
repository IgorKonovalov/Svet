# ADR-0138: Tier 3 micro-rubble steps a sleeping GPU LRU ring against mirror bitmasks and draws instanced 3D boxes post-FSR 2

> **Status:** proposed
> **Date:** 2026-12-25
> **Related plan(s):** [Plan 0196](../plans/0196-gpu-micro-rubble-litter-and-contact-events.md), [Plan 0195](../plans/done/0195-off-grid-prop-carving-fracture-and-paging.md). **Extends:** [ADR-0127](0127-engine-physics-is-a-three-tier-fixed-point-solver-with-compound-manifolds-two-body-lifecycles-and-gpu-micro-rubble.md), [ADR-0012](0012-mask-first-brick-with-per-brick-palette-planes.md), [ADR-0086](0086-fsr-2-is-the-only-upscaler-the-upscaler-of-our-own-is-removed.md), [ADR-0136](0136-discrete-gpu-frame-budget-without-an-igpu-gate-and-portable-as-a-data-preset.md).

## Context

[ADR-0127](0127-engine-physics-is-a-three-tier-fixed-point-solver-with-compound-manifolds-two-body-lifecycles-and-gpu-micro-rubble.md) defines Tier 3 as client-only `f32` WGSL micro-rubble colliding against `mirror.wgsl` brick masks, and owner review (`2026-12-25`) set a dual bar: destruction aftermath must look **viscerally dense and persistent** (hundreds of mixed ashlar, rubble-core and wood chips scattering across floors and staying there as ground litter, alongside larger Tier 2 `Debris` chunks) while remaining **physically accurate** (exact material IDs and volume conserved from carved/fractured voxels, true 3D box self-occlusion, world shadow/GI parity, and steady `<= 16.6 ms` frame times without CPU physics hitches).

Three rendering and simulation constraints govern how Tier 3 micro-rubble integrates into `svet-render`:

- **FSR 2 temporal ghosting on fast `5–10 cm` chips:** Every shipped `Profile` runs FSR 2 (`RenderScale::Two` on `Floor`, `Rich` and `Portable`). Splatting thousands of fast-tumbling 1–4 pixel chips into `Fsr2::color()` at `540p` internal resolution without per-chip motion vectors produces temporal trails or blurs resting chip edges, while writing heavy reactive-mask patches degrades underlying terrain anti-aliasing.
- **Self-occlusion in dense floor piles and `AutoExposure` stability:** In dense brick piles (`10,000+` resting chips), instanced draws without a hardware z-buffer scramble depth order in ring-index sequence, and bright/dark bursts drawn before `exposure` metering can pump scene exposure ([ADR-0076](0076-light-stability-rules-world-history-per-source-a-fade-per-transition-and-a-ratcheted-pop-counter.md)).
- **Compute cost of persistent ground litter:** Stepping `65,536` resting chips through `mirror.wgsl` 3D brick-mask lookups every frame wastes memory bandwidth once chips come to rest, yet chips resting on a bridge or floor must wake and fall immediately if a later carve removes the voxel beneath them.

## Decision

We implement Tier 3 micro-rubble in `svet-render` as a lazy sleeping GPU storage ring stepped in compute before `"composite"` and rendered as depth-buffered instanced 3D oriented boxes post-FSR 2:

1. **Exact-material lazy LRU ring (`64 B` per chip, `+0` knobs):** `Frame` allocates the GPU chip ring lazily on the first `GpuRubbleSpawn` upload (`+0 B` on unedited worlds), sizing capacity from `Profile` (`65,536` chips = `4.00 MiB` on `Floor`, `Performance`, `High` and `Rich`; `16,384` chips = `1.00 MiB` on `Portable`). Tool carves (`EditOp::Carve` / `Op::CarveBody`) spawn `5 cm` half-voxel chips/sawdust from the exact removed `MaterialId` counts along the carved shell, while `svet-physics` impact fractures and `<= 4`-voxel crumbs ([ADR-0137](0137-off-grid-body-carving-wit-body-raycast-seeded-fracture-and-sidecar-prop-paging.md)) spawn `10 cm` full-voxel tumbled bricks; mega-blasts exceeding the per-frame spawn slice (`4,096` chips) subsample proportionally by material count.
2. **Bitmask collision and GPU floor sleep (`"rubble step"`):** `rubble_step.wgsl` integrates awake chips (`f32` ballistic gravity, `Q` spin, air drag) and tests `mirror_solid_at` against `mirror.wgsl`'s 64-byte brick occupancy bitmasks, deriving bounce normals from the `3x3x3` mask gradient and applying material `restitution` and Coulomb `friction`. Chips whose linear speed drops below threshold while supported enter `CHIP_SLEEPING` (`0` brick-mask reads on subsequent frames), persisting indefinitely as ground litter until overwritten by the ring cursor or woken by a per-frame dirty-edit AABB list (`<= 16` boxes uploaded from `GpuWorld` edits).
3. **Post-FSR 2 depth-buffered instanced 3D boxes (`"rubble draw"`):** Slotted after `"fsr2 tone"` and immediately before `"exposure"`, `rubble_draw.wgsl` renders live chips as instanced 12-triangle oriented 3D boxes directly onto `targets.output` (`Rgba8Unorm`) bound with a lazy output-sized `Depth16Unorm` z-buffer (`3.96 MiB` at 1080p, `+0 B` idle). The vertex/fragment stages cull off-frustum chips, discard fragments occluded behind `hit_pos[cur].w` (`2x2` conservative depth tap), and shade each cube face in linear HDR using the chip's `MaterialTable` albedo/emission, `column_map` / 3D sun shadow visibility, and `bake::Store` sky/emissive irradiance before applying `exposure_now()` and display encoding (never touching `tiles` exposure metering).

## Consequences

### Positive
- Delivers persistent, razor-sharp 1080p 3D brick and wood-chip piles with true brick-on-brick hardware z-occlusion, zero FSR 2 temporal ghosting, zero `AutoExposure` pumping, and exact world material/lighting parity.
- `CHIP_SLEEPING` keeps `65,536` resting floor chips under `~0.10–0.15 ms` GPU on RTX 3080 `Floor` 1080p while still collapsing naturally into newly dug craters when undermined.
- Lazy allocation keeps unedited showcase tours at `+0 B` VRAM and `0` GPU dispatches, and profile-derived sizing adds `+0` CLI flags and `+0` `RenderSettings` rows.

### Negative
- Once active at 1080p, reserves `4.00 MiB` (`Portable`: `1.00 MiB`) for the chip ring plus `3.96 MiB` (`Portable` 720p: `1.76 MiB`) for the lazy `Depth16Unorm` attachment (`~7.96 MiB` total, `0.5 %` of `docs/nfr.md` §3's `1.5 GB` misc VRAM budget).
- Because `"rubble draw"` runs post-FSR 2 on `targets.output`, micro-rubble chips are not reflected in secondary `liquid.wgsl` water reflection rays or blurred by `bloom` (acceptable for `5–10 cm` matte stone/wood debris).

## Alternatives considered

### Alternative A: Pre-FSR 2 internal-resolution pass writing into `Fsr2::color()` and reactive mask
Draw chips at `960 x 540` internal resolution before `fsr2 input` and flag covered pixels in `layer.a`. Rejected because fast airborne `5 cm` chips without per-pixel motion vectors either leave temporal streaks or force broad reactive-mask regions that degrade FSR 2 stability on surrounding masonry, while `540p` rasterisation softens close-up `5 cm` chip silhouettes.

### Alternative B: Point-sprite billboards with timed 3-second fade-out and no z-buffer
Render chips as screen-aligned 2D quads without a depth buffer and fade them out after a few seconds. Rejected because overlapping quads in dense piles pop in ring-buffer order, 2D sprites lack honest 3D cube face shading, and timed fade-out erases the persistent aftermath litter that sells real structural destruction.

### Alternative C: Simulate all micro-rubble in authoritative CPU `svet-physics`
Route `5–10 cm` chips through `BodyWorld` as `BodyKind::Debris`. Rejected because `65,536` chips exceed `MAX_ENTITIES = 512` by `128x` and would push CPU fixed-point narrowphase tens of milliseconds over `docs/nfr.md` §8's `1.5 ms` budget for sub-gameplay visual litter.
