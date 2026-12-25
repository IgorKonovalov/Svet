# ADR-0068: An entity's variants are recipes in its model: a volume per part and a palette per variant, picked per instance by one index

> **Status:** accepted
> **Date:** 2026-11-16
> **Related plan(s):** [Plan 0085](../plans/done/0085-entity-variants-holding-clips-and-an-entity-stamped-into-the-world.md)

## Context

The owner asked (2026-11-16) how an entity changes state: "the spider is healthy, then damaged,
then dead - is it 3 separate entities or one with modes?" The engine knows no gameplay, so
"healthy" and "damaged" are the game's words; what the engine owes is a mechanism by which one
entity, keeping its identity, its pose, its clips and its history on screen, can look and hit
differently: a part gone (a torn-off leg), a part's volume replaced (a broken leg), a material
replaced on every voxel that carries it (a charred shell).

Four facts shape the choice. ADR-0050 draws a model as one GPU instance per part (`MAX_PARTS = 32` under [ADR-0123](0123-per-part-leaf-culling-lifts-max-parts-to-32-and-sockets-pose-child-entities.md)), 128 B, and the
instance names its volume by a word offset into the sparse `4^3`-block pool ([ADR-0127](0127-engine-physics-is-a-three-tier-fixed-point-solver-with-compound-manifolds-two-body-lifecycles-and-gpu-micro-rubble.md), word 24); the volume's header names
its 256-entry palette of material ids, which is shared by every instance of every model that
uses that prefab (Plan 0062's dedupe by content id). Word 25 holds the slot and generation (Plan 0078), word 26 packs `INSTANCE_MOVED` plus [ADR-0125](0125-runtime-vox-import-appends-rows-to-a-fixed-capacity-material-slab-without-reloading-the-world.md)'s `INSTANCE_GHOST` alpha/tint, and words `29..=31` pack quantized per-part local AABBs (`ax, ay, az`, [ADR-0123](0123-per-part-leaf-culling-lifts-max-parts-to-32-and-sockets-pose-child-entities.md)), while **word 28** packs `vol.size` (`<= 64` per axis) in bits `0..24` and leaves **bits `24..32` free**. The headless query (`EntitySet::raycast`) walks every part of an entity's model with
no per-part state and reads the material straight from the prefab, and it is the server's
authority on what a ray hit, so whatever the picture does the query must do the same. And a
model's part count is what Plan 0078's stable instance slots and the temporal history key on: a
change that alters the part count costs the entity its slots and its pixels a frame of history.

## Decision

A **variant** is a recipe declared in the model (and so in the `.rig`): for each part (`hidden: u32` bitmask across `MAX_PARTS = 32`), hidden or
drawn, and which volume it draws, its own or one of the model's **alternates** (extra volumes
from the same `.vox`, with a pivot, at the part's detail/coarse grain); and a list of **material remaps**
`(from, to)` applied to every voxel of every part. An entity carries one `u8`, its variant index
(`0..16`, `0` is the base model), set at runtime (`EntitySet::set_variant`). The part count never changes:
a hidden part keeps its index, its pose and (under Plan 0078) its instance slot, flagged hidden via `INSTANCE_HIDDEN` in **bit `31` of word `28`** (with empty quantized AABB / skipped leaf traversal) so the walk skips it and its box leaves the entity's box. A swap
changes the instance's volume word. A remap is resolved **at upload**, not at the pixel: for each
volume, the mirror appends up to `15` variant `256`-word palettes right after the base palette (`pal = vol + entity_data[vol + 6u] + variant_slot * 256u`), and **bits `24..28` of instance word `28`** carry the 4-bit `variant_slot` (`0` = base palette). The headless query applies the same recipe: it
skips a hidden part, walks the chosen volume and maps the hit's material through the remap list,
so the server and the picture name the same part and the same material. At variant 0 every
result is bit-identical to today's.

## Consequences

### Positive
- One entity through every state: its `EntityId`, pose, playback, slots and screen history
  survive a variant change; the change costs one `u8` on the CPU and a rewrite of the instances
  the frame writes anyway.
- The instance record stays 128 B; the per-pixel cost of a variant is one flags read per part
  visited (the hidden check) and the same palette read as today from another address.
- Variants compose: a hidden leg, a swapped leg and a charred shell are one variant or three,
  as the author likes, with no combinatorial set of models in the pool.
- The remapped material is a real material row, so an emissive remap glows and a charred one
  reads through the same table the world reads; the headless hit reports the remapped id, which
  is what a game's rules want to know.

### Negative
- **Pool bytes per variant.** Each alternate is a full volume, and each remapping variant costs
  1024 B per volume whose palette it touches: a fourteen-part model with twelve distinct
  volumes pays about 12 KiB for every variant that remaps a shared material. Plan 0085 reads it
  on the spider.
- **Word 28's upper byte is spent.** Bits `24..28` (`variant_slot`) and bit `31` (`INSTANCE_HIDDEN`) occupy 5 of word `28`'s 8 free bits while keeping the instance record at `128 B`.
- **A remap set is fixed at upload.** A runtime remap the `.rig` did not declare needs a new
  variant, a re-upload of the model and `free_model` of the old (ADR-0060); Alternative C would
  have allowed it for a per-pixel cost.
- **An alternate must fit the part's frame.** Its grid shares the part's pivot (or states its
  own) and detail; an author who draws a stump in a different box places its pivot by hand.
- A hidden part still occupies an instance slot and still gets a pose sampled for it, so the
  CPU composition cost of a model does not fall when parts are hidden.

## Alternatives considered

### Alternative A: a model per state, swapped by `EntitySet::replace`
The game uploads `spider`, `spider_damaged` and `spider_dead` as three models and swaps them
under one `EntityId` (Plan 0078's `replace`). No new engine concept. It lost because the pool
pays every part again per state (the fourteen-part spider about 225 KiB a copy against about
45 KiB for its variants), the states multiply (a torn leg times a charred shell is four
models), a swap that changes the part count loses the slots and a frame of history, and the
hit record of the frame before names volumes the swap freed. It stays the route for a change
that is a different model (a chrysalis, a pile of parts), which Plan 0085 documents.

### Alternative B: a palette per instance
Every part instance carries its own 1024 B palette in the pool, written at upload and rewritten
on a remap. The simplest shader. It lost on bytes and churn: 512 instances times 1 KiB is
512 KiB reserved for a feature most instances never use, a remap rewrites a palette per part at
runtime through the queue, and two walkers of the same model stop sharing anything.

### Alternative C: remap pairs resolved at the pixel
The instance names a short list of `(from, to)` pairs in the pool and `entity_part` loops over
them after the palette read. Arbitrary runtime remaps with no upload. It lost because it adds a
loop and up to eight compares to every entity hit and every entity shadow hit on the slow
adapter, where Plan 0062 read 64 walkers at +32 to 34 ms already, for a flexibility the `.rig`
can declare up front.

### Alternative D: hide a part by not writing its instance
The frame writes fewer instances and a shorter leaf run, no shader change. It lost because Plan
0078 gives an entity a contiguous run of slots sized by its part count, keyed by `(entity,
part)` for the frame before's transform and the history; a run that shrinks and grows as parts
hide and show would reallocate slots and bump generations on every change, costing the history
the flag keeps for free.

## Outcome

- **2026-12-25 (Plan 0085 close):** Accepted. `EntityMirror::bytes()` stayed `33,849,344 B` (`+0 B`, `INSTANCE_WORDS = 32`, `variant_slot` in word `28` bits `24..28` and `INSTANCE_HIDDEN` in bit `31`). Adding `leg_broken`, `damaged` and `dead` variants to the 14-part `spider.rig` raised its sparse pool footprint from `101,144 B` to `130,424 B` (`+29,280 B` / `+28.6 KiB`, deduplicated across volumes whose base palette a remap touches), and 64 walking `damaged` spiders read `1.533 ms` `gpu:hit` p50 vs `1.574 ms` `base` (`-2.6%`, `march GPU` `4.254 vs 4.303 ms`) at Floor 1080p on RTX 3080 Laptop (`ec88822b`).
