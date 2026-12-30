# Entities: the models we have, how they work, how to make one

An entity is a voxel model on rigid parts that moves without touching the world's voxels: a
creature, a door, a prop that swings. The decisions are ADR-0050 (posed voxel volumes in their
own pool, traced after the world march), ADR-0051 (rigs and clips as text files, sampled in
fixed point by tick), ADR-0117 (the sun's shadow on the world) and ADR-0123 (per-part world-AABB
culling up to 32 parts and fixed-point entity-to-part sockets). The code: `svet-entity`
(models, poses, clips, the ray query), `svet-assets` (`.vox`, `.voxtext` and `.rig` to a
model), `svet-render` (the GPU mirror and tracing) and the fly-through's viewer
(`apps/flythrough/src/viewer.rs`).

## The library

The fly-through's predefined models live in
[`apps/flythrough/assets/entities/`](../apps/flythrough/assets/entities/README.md), one
directory per entry: `<name>.voxtext` (the source), `<name>.vox` (generated from it) and
`<name>.rig`. That directory is the catalogue; `apps/flythrough/tests/cpu/entities.rs` checks every
entry in it.

| Entry | Parts | Clips | Materials (table rows) | |
|-------|-------|-------|------------------------|-|
| `walker` | torso, head, legs, arms | `idle`, `walk`, `turn` | `walker`, `walker_eye` | ![The walker striding in place in the showcase hall, cyan crystals behind it](images/walker-walk.webp) |
| `slime` | gelatinous body dome and two child eyes | `bounce`, `idle` | `jade`, `crystal`, `walker`, `shell` | squash-and-stretch per-axis scale showcase (ADR-0064) |
| `spider` | body, abdomen, eight legs on their own phases, palps, fangs (`leg_broken` alternate) | `walk`, `idle`, `rear`, `death` (one-shot); variants `damaged`, `dead` | `shell`, `rubble`, `rock`, `ore`, `crystal`, `amethyst`, `ember`, `walker`, `walker_eye` | ![The spider walking in place in the showcase hall](images/spider-walk.webp) |

The rows `crystal`, `amethyst` and `ember` are the showcase's, so the spider builds against the
showcase's table (`--source showcase`) and not the streamed cave's. The `walker` rows are in
every table the fly-through builds.

The two loops are rows of [`docs/images/shots.json`](images/shots.json), which holds the
`clip` example's flags for each; `node scripts/shoot-images.mjs --only spider-walk,walker-walk`
renders them again.

### The icons

The chooser and the belt show each entry as a still 64 x 64 picture (ADR-0075), made on the CPU
from the model in its rest pose through the entity raycast: an orthographic view 30 degrees down
from off the model's -x, -y side (so a model facing -y, as the rig grammar has it, shows its
front and its left flank), the silhouette fitted to 56 of the 64 pixels, each pixel the hit
voxel's table colour with a fixed light from `(-2, -3, 6) / 7`, a face's shade `176 + 80` times
its cosine to the light in 256ths (the -x, -y and top faces 198, 210 and 244: three distinct
shades, the darkest at 0.77 of the colour). The icons are made on a worker thread when the
library builds and again when an entry's rig reloads with a changed model; a row or a slot
shows the entry's name until its picture arrives. `apps/flythrough/tests/cpu/icon.rs` pins the
walker's and the spider's icons.

## How they work

### A model is rigid parts on a `.vox`

A model is a list of parts. Each part is a voxel volume (a `svet_world::Prefab`, one `.vox`
model), a parent part, a pivot and a `detail`: 1, 2 or 4 model voxels to a world voxel, so a
part can be finer than the world. Parts are rigid: a part turns and moves as a whole, and no
voxel moves inside it. The caps are `svet_entity::MAX_PARTS` parts a model and
`svet_entity::MAX_EDGE` voxels a side a part, and the renderer draws at most
`svet_render::entities::MAX_ENTITIES` (`512`) entities and
`svet_render::entities::MAX_ENTITY_PARTS` (`2,048`) parts a frame out of a sparse `4^3`-block
`32 MiB` `VolumePool` where empty `4^3` blocks allocate `0 B` (ADR-0127; excess entities are
counted and not drawn).

### The `.rig` file

The rig is a text file beside its `.vox`, one statement a line, `#` a comment. The format's
reference is the module doc of `crates/svet-assets/src/rig/mod.rs`; in short:

```text
vox walker.vox                     # the .vox, relative to the rig
rate 30                            # ticks a second, for viewers
material 1 walker                  # palette index -> a material table row by name
material 2 walker_eye              #   (`_` stands for a space in the row's name)
part torso node torso at 0 0 8 pivot 4 3 0 detail 2
part head  node head parent torso at 0 0 12 pivot 3 3 0 detail 2
body ground radius 4 height 26     # optional: the body a mover gives it
clip nod ticks 30 loop
key 0  head rot x 10
key 15 head rot x -10 move 0 0 0.5
key 30 head rot x 10
```

- **`part`** takes its voxels from a `.vox` transform node by name (`node`) or a model by index
  (`model`). `pivot` is the point it turns about, in its own model voxels. `parent` and `at`
  hang it: `at` is the pivot's rest place from the parent's pivot, in the parent's model voxels
  (for the root, from the entity's origin). Lengths are decimals in steps of 1/256.
- **`material`** maps a palette index to a row of the consumer's material table by name (or
  `air`, `skip`, or `auto`). Under `Rig::build` (ADR-0065), any palette index omitted or marked
  `auto` resolves automatically from the `.vox` palette entry and `MATL` properties through
  `PaletteRows` (appending a row to the table the first time it is seen); `Rig::build_mapped`
  without `PaletteRows` refuses undecided indices.
- **`clip`** and **`key`**: a clip is keys at integer ticks, per part: `rot <x|y|z> <degrees>`
  (whole degrees, several composing in the order written), `move x y z` (an offset from the
  rest place), and `scale u` (uniform) or `scale x y z` (per-axis in `[0.25, 4]`, multiples of
  1/256, replacing the rest scale of 1; ADR-0064). A part's scale acts in its own frame about
  its pivot and translates its children's pivots and socket attachment offsets without scaling
  or shearing child volumes. With `loop` the clip wraps at its length; without it the clip
  holds there. `stride D` on a clip is the distance one cycle carries the body (0, the default,
  in place).
- **`body`**, at most one: `body ground radius R height H [step S]` (a cylinder for
  `svet_sim::CharacterController`) or `body surface radius R [reach A]` (a sphere for
  `svet_sim::SurfaceMover`, which crawls walls and ceilings; ADR-0062). Lengths are in the root
  part's model voxels, like `stride`; the build gives them in world units on
  `RigModel::body` and `Clip::stride`. Which mover runs is the consumer's call.
- **`variant <name>`** (up to 15 non-base variants; `base` is reserved for variant `0`,
  ADR-0068), followed by any combination of:
  - `hide <part>`: hides a part from primary, shadow and CPU raycast walks while keeping its
    index, pose and GPU instance slot;
  - `swap <part> (node <name> | model <index>) [pivot x y z]`: substitutes an alternate volume
    from the `.vox` file at the part's detail/coarse grain (inheriting the part's pivot when
    omitted);
  - `remap <from> <to>`: replaces material row `<from>` with `<to>` across every voxel in
    both CPU `EntitySet::raycast` and GPU variant palettes.
  Switch variants at runtime via `EntitySet::set_variant(entity, variant)`. One-shot clips
  (without `loop`) hold their last pose and report completion via `Playback::ended(now)`.

### Poses in fixed point, drawn between ticks

A pose places the entity's root with a fixed-point position and a Q14 quaternion, and each part
relative to its parent. `svet_entity::sample` gives a clip's pose at an integer tick: translation
linear and rotation a normalised blend along the shorter arc, all in integers, so a server and
its clients pose alike on every platform. Degrees become quaternions through a committed table
of sines, never the platform's `sin`. A viewer draws between two ticks:
`svet_render::DisplayPose::between` blends the two ticks' placements in `f32` for the frame
only, and every query reads the integer tick's pose.

### Entity sockets

Equipment, clothing and sub-assemblies attach to animated parent limbs as separate entities via
`EntitySet::set_socket(child, Some(Socket { parent, part, local }))` (ADR-0123). `EntitySet`
resolves socketed child roots deterministically in fixed point in parent-first topological order
whenever the parent pose, model or socket changes, rejecting self-loops, cycles and chain depths
over 4 with `PoseError::SocketCycle`. Because `EntitySet::get` returns each socketed child's
resolved world pose, `EntitySet::raycast`, `EntityMirror::set_entities`, GPU outlines (ADR-0074),
sun shadows (ADR-0117) and previous-frame motion vectors follow the parent limb automatically with
no model rebuilding or pool re-upload.

### Drawn, lit, shadowed and queried

The renderer keeps the parts' volumes in an entity pool beside the world's bricks and a small
tree over the entities' boxes, rebuilt each frame, with each instance carrying a quantized
per-part world AABB inside its existing 32-word record (`+0 B` VRAM) so primary, shadow and
sun-shadow walks skip non-intersected limbs before `world_to_part` local DDA (ADR-0123). A primary ray marches the world, then walks
the tree with the world's hit as its limit, and keeps the nearer hit; the list lights' shadow
rays do the same, so an entity casts the list lights' shadows. It casts the sun's (or the
moon's) shadow on the world too: a world face's sunlight comes from the column map or the
baked record with no ray, so at each sunlit world face the light pass walks the entities
alone toward the disc's centre, stops at the first entity voxel it meets, and a face whose
walk meets one shows no sunlight that frame (ADR-0117). The shadow is the hard silhouette
whatever the sun's radius, it moves with the entity in the same frame with no history, and
`lighting.entity_sun_shadow` (`--entity-sun-shadow off` or `O` in the fly-through) switches
the walk off for a slow adapter. An entity's own faces take the sun through their own shadow
ray, which meets the world and the other entities. Probe and bake rays never see an entity, so
it does not light or occlude the baked light. An entity hit is shaded by the list lights like
a world hit, shows its material's emission, and reads its share of static emissive and sky
light from the baked records of nearby world faces, modulated by near-entity sky occlusion and
downward `-Z` soffit bounce (Plan 0158, Plan 0172).

The headless query is `svet_entity::EntitySet::raycast`: it returns the entity, the part, the
model voxel, the face and the distance, in integer arithmetic. It does not see the world; the
consumer raycasts the world first and gives its distance as the entities' limit.

### Baked and stamped into the world

A fallen creature or opened articulated prop can leave the entity pool and become ordinary
diggable, collidable, baked-lit world voxels with zero ongoing entity-trace cost (ADR-0069):

1. `svet_entity::bake_pose(&model, &pose, variant, Coverage::Half)` resamples every visible
   part in deterministic integer arithmetic (`detail^3` fixed-point world sub-centres per world
   voxel, respecting `Part.coarse`, `PartPose::s` per-axis scale, `Variant` alternate swaps and
   material remaps, and ascending part-index overlap order up to `256^3` world voxels) onto a
   trimmed masked `svet_world::Prefab` and its world `origin`.
2. Register the baked `Prefab` in `PrefabRegistry` and submit `Op::Stamp` at `origin` with
   `Rot::IDENTITY` and `StampPolicy::IntoAir` (wire kind `11`, ADR-0067) so floor and wall rock
   stay untouched (`EditResult::skipped`) and `LogFile` saves replay bit-identically.
3. In a rendered loop (`flythrough`'s `entity into the world`, also `entity: into the world` over
   `svet-inspect`), drop the entity from the CPU `EntitySet` when the tick applies the stamp while
   holding its frozen GPU instance until `GpuWorld::sync` finishes uploading the stamp's dirty
   chunks, avoiding both a 1-frame vanish and a 1-frame double-draw.

## Making a new one

1. **Draw the voxels.** Either write a `.voxtext` (the format is the module doc of
   `crates/svet-assets/src/voxtext.rs`: `color <char> <index> r g b` lines, then per part a
   `model <name> at x y z` and its `layer`s from the bottom up), or model it in MagicaVoxel with
   one model per part and name each transform node after its part. Turn either into the other
   with `cargo run -p svet-assets --example voxtext -- to-vox x.voxtext x.vox` (or `from-vox`).
   Keep each part within the size cap and z up; the library's models face -y.
2. **Write the rig.** A `part` line per part with its pivot (where the joint is, in the part's
   voxels) and its `at` (where that joint sits on the parent's pivot); optional `material`
   lines bind palette indices to named rows of the consumer's material table (or `air` / `skip`).
   Under `Rig::build` (ADR-0065), indices with no `material` line (or `material N auto`) resolve
   automatically from the `.vox` palette and `MATL` properties via `PaletteRows`; an unknown
   named material or an undecided index under a strict `Rig::build_mapped` table is refused
   with a `rig line N: ...` error.
3. **Look at it live.** `flythrough --source showcase --model path/x.rig --clip walk`, then
   `` ` `` opens the chooser with the model selected, `Enter` takes it into placement mode and
   a left click places it at the aim (or `--entities N` places a ring); `Left` and `Right`
   change the clip and `Down` pauses. Save the `.rig` or the `.vox` and the viewer
   reloads it within a second, keeping every placed copy; an error keeps the old model and
   shows `rig line N: ...` in the banner.
4. **Add it to the library.** Put `x.voxtext`, `x.vox` and `x.rig` in
   `apps/flythrough/assets/entities/x/`, and name it in that directory's README.
   `cargo nextest run -p flythrough --test cpu -E 'test(/entities/)'` then checks that the
   voxtext converts to the committed `.vox` and that the rig builds against the showcase's table.
5. **Record it.** `scripts/record-clip.sh -- --rig apps/flythrough/assets/entities/x/x.rig
   --clip walk` renders the clip headlessly and writes `target/clip/x-walk.gif`; the
   [fly-through page](flythrough.md#recording-clips) lists its options.
