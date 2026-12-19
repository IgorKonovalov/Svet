# Backlog: World, streaming and structures

World generation, terrain, far-field rings, runtime boundary and stamping entries from [`../backlog.md`](../backlog.md). Cold ideas live in [`../backlog-archive.md`](../backlog-archive.md).

## Sparse far-detail records and analytical far cliff strata (owner, 2026-12-19)

From the 2026-12-19 teardown of `voxelize/voxelize` (`packages/core/src/core/world/far-terrain.ts`): (a) pre-culled sparse 8-byte detail records per far tile preserve thin 1-2 voxel landmark silhouettes (castle crenellations, spires, bridges, thin roofs) that coarse downsampling otherwise drops; (b) analytical world-space strata in the far shader automatically fade contrast as band width approaches 1 pixel.
**Pick up:** alongside the stamped castle's far field or far-range past 1 km plans.

## Sibling-geometry streaming priority and atomic parent-hold fallback (owner, 2026-12-19)

From the 2026-12-19 teardown of `scallyw4g/bonsai` (`src/engine/world.cpp` `ComputePriorityIndex`, `DrawOctreeRecursive`): boost streaming priority for chunks adjacent to non-uniform surface chunks (filling visible geometry ahead of empty sky/deep rock) and keep rendering the coarser parent clip level until all finer child chunks land, eliminating load holes where an absent column exposes neighbour faces.
**Pick up:** with the next streaming-order or far-field load-hole pass.

## Spatial-hash dithered slope transitions and `no_libm` determinism hardening (owner, 2026-12-19)

From the 2026-12-19 teardown of `scallyw4g/bonsai` (`cliffy_hills.fragmentshader`) and `voxelize/voxelize` (`crates/gen/src/landscape/kit/no_libm.rs`, `stages.rs` `dithered_biome`): compare continuous slope/biome transition weights against a deterministic integer world-position hash to break up hard material-swap terraces at 10 cm voxel scale, and harden `scripts/check-determinism.mjs` to also reject `mul_add` and signed-zero-ambiguous float `min`/`max` across deterministic worldgen crates.
**Pick up:** on the next `apps/terrain` or determinism-gate chore.

## One forest: the grown trees picked at a window, classic removed (owner, 2026-12-04)

[Engine review](../reviews/2026-12-04-overcomplication-engine.md) finding 8, question 8 (a): two
tree forms and three woods modes are live and none was picked. **What it takes:** an owner
window on the grown forest (`sizes` against `biomes`), the pick made the default, then the
classic form and the unpicked modes removed with their flags and tests. **Pick up:** first
on the world lane, as one new plan with Plan 0116's Phase 8, once 0116 closes (its roots fix
merges with branch `plan-0116`).

## A stamped castle's far field: the hills past the castle (owner, 2026-12-15)

`castle-skyline` (docs/images/shots.json) shows flat haze past the near slopes: a source wrapped
by a stamped castle (and `--vox`) answers `ClipFill::Unsupported` (`Args::coarse_path` in
`apps/flythrough/src/cli/parse.rs`), so `--far-field on` reserves its pool and never fills. **What
it takes:** a coarse path through the stamp wrapper (the castle's prefab cells over the hills'
own), a plan in the far-field area; then `castle-skyline` takes `--far-field on`, a still past the
fill, and a judged tolerance, and the tester's menu takes the `castle-sun` scene back (out of
`Scene::TESTER` since 2026-12-15; its path and air test stay). **Pick up:** second on the world lane, after one forest (the
Sequence of 2026-12-15).

## The mountains: 1.5 km of relief, a new plan (owner, 2026-12-15)

Plan 0123 closed at Part A; its Part B (Phases 7 to 9 in
[the closed plan](../plans/done/0123-terrain-primitives-gradient-noise-a-curve-and-erosion-proved-on-the-canyon-then-a-mountain-trial.md),
kept as notes) is a new two-day plan: a mountain source on `GradientNoise` and `Curve`,
written against three clip levels and the shipped haze and mist, at most three arms a
question, one owner window. **Unread:** whether the far raster's column tiles and the key
horizon hold 1.5 km of relief; the column bound's wasted chunks (ADR-0102's Outcome).
**Its close decides** `apps/terrain/src/erosion.rs` and `bound.rs`, which no scene calls: they
leave there if unused. Also from 0123's followups: snow by altitude as a decoration rule;
`check-determinism.mjs` over `apps/ruins` and `apps/terrain`. **Pick up:** at its turn on the
world lane (`plans/README.md`, the Sequence).

## A range past 1 km: levels and radii by pixel footprint, more octaves (owner, 2026-12-08)

The owner's reference is another voxel engine drawing 32 km with no visible shimmer. Plan 0033's
footprint study (`docs/plans/logs/0033.md`, "Footprint study (2026-12-08)", its section 3 (b) and
"The reference engine") reads its range as octaves, not radius: with each level's radius sized
to the pixel's footprint (about 17 clip chunks at a 1080-line frame against today's 22) every
octave costs the same, so 1.5 km is four levels, 6 km six, 49 km nine. All arithmetic, nothing
measured. **What it takes:** a new ADR over ADR-0028's radius clause; the level count past
three (`CLIP_LEVELS`, the hit flags' level bits, the column tiles, deeper mips); the radius
following the profile's internal frame; VRAM and generation against `docs/nfr.md` sections 3
and 5. Takes in the entry below. **From Plan 0033's shortened path (owner, 2026-12-09), nothing
read:** the cost of a longer reach (larger radii and a fourth level for every profile, on the
raster's pool: VRAM and the far raster's time per step against the control; the 374.5 MiB the
march held on the canyon is what it may spend) and Rich's fourth level to about 2 km as a
candidate setting, the owner's pick in a window. **Pick up:** a plan of its own after Plan 0033
closes; its first phase reads that cost, from Phase 7's pick of the switch.
**Takes Plan 0123's Phase 8b** (owner, 2026-12-15, at that plan's close at Part A): the
mountains seen whole, the owner's window on 1.5 km of relief at the longer range, with the
relief picked in `15,000..=20,000` voxels there. It needs the mountains' plan closed first.

## The far field's cut readings: the strip re-read, the exit line, the forest tables (owner, 2026-12-09)

Plan 0033's shortened path cut three reading items no pick waited on; each as written is in
`docs/plans/logs/0033.md` ("Moved from the plan, 2026-12-09 (the shortened path)" and
"2026-12-05"). The strip re-read: the ring's hard edge against a per-chunk fade, and MSAA 4x on
the far prepass against none. The per-level exit line: ground pixels, their mean luminance and
the fallback pixels per hit level, with a fallback mark in the hit flags. The forest under a low
sun: five configurations per adapter and the far-tree shadow ratio per level; the owner judges
the far forest by eye. **What it takes:** each is a rig and one batch under the lock. **Pick
up:** only if the owner's Phase 9 window names the ring's edge, late far chunks or the far
forest's cost as a defect.

## A horizon past 2 km: clip levels beyond the fourth (2026-12-02)

From the micro voxel landscapes review (trait 2): 3 km mountains seen whole. Plan 0033 draws
three levels to about 1 km; the fourth, once a Rich candidate, is the entry above's. **What it
takes:** a fifth level (3.2 m cells, about 4.5 km), deeper mips, the VRAM per level against
`docs/nfr.md` section 3. **Wanted by** the mountains' plan (the entry "The mountains" above; Plan
0123's "Amended 2026-12-02 (owner)" lists the needs and projects the VRAM). **Pick up:** a plan of its own,
drafted at Plan 0033's brief 0 verdict, landing after 0033 closes.

## Biomes beyond the planting (owner, 2026-12-02)

Plan 0122 gave `svet_world::regions` (ADR-0101) and region kinds that set the trees and the
ground's top row. Left: terrain shape per region (with the node graph below); climate fields
biasing a site's kind; Plan 0114's ruin sites on `Regions`; a consumer-side cache of grown items
if giants push the first frame past 3 s; a size weight per region kind (some kinds larger, as
Minecraft's snow biomes run larger than its deserts). Grass per region is Plan 0127's. **Pick
up:** by the owner's word.

## Overall canyon look and strata against Grand Canyon (USA) reference (owner, 2026-12-05, 2026-12-18)

At Plan 0123's second canyon window (2026-12-05) the carved canyon's rock beds
(`apps/ruins/assets/materials.txt` `rock-*` rows) read less red than reference photos
(`docs/references/local/canyon/`; Plan 0114's 2026-12-08 window accepted the interim palette).
In the 2026-12-18 early spin on `--source ruins`, the owner asked for a dedicated pass on the
overall canyon look using the **Grand Canyon (USA)** as the visual reference: horizontal sedimentary
strata bands, stepped cliff/talus relief, natural warm/red palette variation, erosion character and
dramatic shadow framing so the canyon feels large-scale and close to nature. **What it takes:**
reference stills of the Grand Canyon beside `overlook` and `canyon` shots across sun angles, tuning
basin relief/terrace curves, strata bed thicknesses and `rock-*` rows in a look window (paired with
[canyon shadows and profile shimmer](look-and-light.md#canyon-shadows-f4-profile-shimmer-and-per-profile-discrepancies-owner-2026-12-18)).
**Pick up:** post-audit ruins look pass.

## Rivers and lakes by drainage at generation (2026-12-02)

From [the micro voxel rivers review](../reviews/2026-12-02-micro-voxel-rivers-look.md) (water 1).
MishMash's description: rivers, lakes and waterfalls come from "a terrain physics simulation",
so rivers always flow downhill and erode a bed. A river is global, while our chunks generate
alone and in any order. **What it takes:** a coarse drainage map built in integers over a
coarse height grid, once per world or per large tile with fixed borders, read by chunks as they
read noise. It lives in the consumer's source ("terrain stays the game's source"), with at most
a `svet-world` helper. It feeds the flow field (Look and light). **Pick up:** with the terrain
noise entries or Plan 0114's lake. **Owner-decided, 2026-12-02:** generation lives in the
consumer's source; the engine adds only the flow field on liquids and perhaps a coarse drainage
helper in `svet-world`. No engine hydrology module.
## A node graph for terrain rules, consumer side (owner, 2026-11-29)

Terrain rules authored as nodes (noise, shaping, splines, biome fields) and evaluated in code: gap
6 of `docs/references/procedural-terrain-and-vegetation.md` (parameter fields owned by the
consumer, not biomes in the engine) and ADR-0072's authoring goal (text, then a compiler, then
WASM). **What it takes:** a text graph format that compiles to a deterministic integer source, so
the engine stays rule-free. The coarse volume preview (a source's density as a volume) belongs
with it; Plan 0114 Phase 1 ships the slice previews. **Pick up:** after the demo (Plan 0114) needs
more than one biome.
## A two-stage world source: shape, then decorate by slope

From another voxel engine (2026-11-19): shape (solid or air, with colour), take the gradient,
then decorate with the surface normal in hand (cliff rock on steep faces, grass on flat ground),
tuned in a hot-reloaded playground. **What it takes:** a `WorldSource` helper in `svet-world`, on
the CPU, and a reloadable parameters file in the fly-through. The part to copy first: the
noise-to-value remap through a polyline (a table of `(in, out)` points, integer-friendly) and a
small visualizer that draws the curve while it is edited; terrace, plateau and cliff come from
that one remap. **Pick up:** with Plan 0114's canyon or Plan 0113's rules by shape, which are the
same idea. **Partly taken 2026-12-02 by [Plan 0123](../plans/done/0123-terrain-primitives-gradient-noise-a-curve-and-erosion-proved-on-the-canyon-then-a-mountain-trial.md)** (approved): the remap as `svet_world::Curve`,
its plot in the relief example, and decoration by slope in the mountain source. Left here: the
`WorldSource` helper and the hot-reloaded parameters file.
## A foundation under a snapped structure

Parked 2026-11-19 (Plan 0083's window 83c: the castle's ghost floated over the hills). The snap
takes one column (the lowest), so on a slope one side is sunk or floats. A foundation that fills
the footprint's columns from the base down to the terrain is a stamp that writes into air only,
which Plan 0084's write policy (ADR-0067) gives. **Pick up** when 0084 lands: `foundation on|off`
beside `clear box`, the fill in the structure's most-used row, as a third stamp of the click.
## Versioned saves and logs, migrated on load

Our spill and log files refuse any other version (`persist.rs`, `wire.rs`). **What it takes:** pure
migration functions in `svet-world`, one per version step, each tested on fixed vectors. Size S to
M. **Pick up before** the first consumer ships a save or a recorded log that must survive an
engine upgrade.
