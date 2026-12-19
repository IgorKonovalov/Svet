# ADR-0098: Collapse is rigid bodies in fixed point, detached by the support flood, stepped by the server tick, fractured by seed and settled back into voxels; chips and dust are the client's

> **Status:** superseded by [ADR-0127](0127-engine-physics-is-a-three-tier-fixed-point-solver-with-compound-manifolds-two-body-lifecycles-and-gpu-micro-rubble.md) (never accepted; replaced 2026-12-19 by full-stack three-tier engine physics)
> **Date:** 2026-12-01
> **Related plan(s):** none yet. **Supersedes in part:**
> [ADR-0008](0008-collapse-as-capped-support-flood-and-rigid-vertical-drop.md)'s collapse
> section (the rigid vertical drop and the carve-and-pile removal as the authoritative fall).
> ADR-0008's support flood, its cap and its anchors stand; so does
> [ADR-0016](0016-a-falling-region-crushes-the-sub-threshold-voxels-in-its-path.md) wherever
> the drop op is still called. Rests on
> [ADR-0007](0007-server-op-log-byte-channel-shared-and-owned-clients.md) (the op log),
> [ADR-0050](0050-entities-are-posed-voxel-volumes-in-their-own-pool-traced-after-the-world-march.md)
> and [ADR-0051](0051-rigs-and-clips-are-text-files-sampled-in-fixed-point-by-tick.md) (poses
> in fixed point and Q14), [ADR-0069](0069-a-posed-entity-enters-the-world-as-a-baked-prefab-clipped-to-air-through-the-stamp-op.md)
> (a posed volume enters the world as a stamp), [ADR-0005](0005-vertical-cylinder-collision-by-integer-conservative-advancement.md)
> (integer sweeps), [ADR-0066](0066-a-large-prefab-is-stored-as-bricks-and-its-stamp-is-a-placement-the-world-finishes-as-chunks-arrive.md)
> (a prefab is bricks), [ADR-0073](0073-deterministic-simulation-testing-is-an-in-tree-seeded-harness-at-the-seams-the-engine-has.md)
> (the simulation harness) and [ADR-0094](0094-chunk-scale-dynamics-are-a-seeded-cellular-step-over-active-bricks-one-logged-op-a-tick.md)
> (the cellular step that settles the powder).
>
> **Amended 2026-12-03 (Plan 0125 names):** `MemChannel` is `svet_net::mem_pair()`.

## Context

The owner reopened collapse on 2026-12-01: "I don't like how collapse works now, as there are
no rigid body physics. parts of materials just fails straight down with no ability to roll on
terrain, get cut into pieces or depris. it should be reworked anyways." ADR-0008 chose the
look it rejects on purpose: a region the flood detaches translates straight down by whole
voxels (`drop_region`, `Op::Drop`), or is carved and a fraction piled as rubble
(`remove_region`), and "rotation, tumbling, friction and stacking are not simulated in the
authoritative world". The owner's answers of the same day fix the new shape: **hybrid
authority** (big pieces server-side, deterministic, replayed, they hit players and block
passages; chips and dust cosmetic, client only), **voxels again at rest** (one rounding loss,
at rest only; diggable and walkable again), and **four breaking mechanisms** (seeded fracture
on impact, strength rows in the material table as consumer data, fragments under a size become
ADR-0094 `Powder`, a cosmetic dust burst at every break).

What the tree offers. `svet-world` answers "what lost support" as a capped 6-connected flood
over coarse cells with per-material counts and an aabb (ADR-0008, `support.rs`); a prefab is a
brick grid with a content id, and a stamp is a logged op that finishes as chunks arrive
(ADR-0066); every op returns what it changed and replays from the log (ADR-0007), and the owned
client raises `Desync` on the first differing result. `svet-entity` poses rigid voxel volumes
in fixed point (`Fixed3` at 1/256 voxel, `Quat` in `i16` Q14) with an integer ray query into a
part's grid, and bakes a posed volume to a prefab on the world grid by integer sampling, which
the consumer clips to air and stamps (ADR-0069). `svet-sim` sweeps a cylinder or a sphere
against the brick map by integer conservative advancement with an exact integer contact normal
(ADR-0005), on `svet-world` alone. `svet-render` traces entity volumes from a pool after the
world march, lit as moving things are lit (ADR-0050's `EntityLight::World`), and interpolates
poses between ticks in `f32` for display only. `svet-dst` draws seeded scenarios, among them
collapse choices, and shrinks a failing one (ADR-0073).

Four forces make this a decision and not a default:

- **Determinism against the shape of physics.** A body's pose feeds the server's hit test, the
  controller's sweep and the voxels it becomes at rest; the same op log must give the same
  voxels on Linux and Windows and on replay (`docs/nfr.md` section 6). Every physics crate on
  crates.io integrates in floating point; the project's determinism gate
  (`scripts/check-determinism.mjs`) refuses a float in a deterministic crate.
- **The mirror and the pool, not the CPU, set the ceiling.** A body in flight is drawn from the
  entity pool (one bit and an 8-bit palette index a voxel; ADR-0050), so a 64³ body is about
  295 KB of pool and a 16³ body about 4.6 KB; the pool was sized at 8 MiB for hundreds of
  parts. A body that re-entered the world as voxels every tick would re-upload its bricks every
  tick, the ceiling ADR-0094 names.
- **The result is the API.** Whatever a body does, the per-material counts must still add up: a
  detached region, the bodies it becomes, the powder its fragments spill and the voxels that
  land at rest are one conservation the harness can assert.
- **The engine knows no gameplay.** Which materials shatter and how hard is the consumer's
  table; the engine knows a strength, a density, a friction and the debris row a material names.

## Decision

**Collapse makes rigid bodies.** A region the support flood reports is lifted out of the world
into a body, a posed voxel volume that falls, rolls, slides and stacks under a deterministic
fixed-point integrator stepped by the server tick, breaks along seeded planes when it hits hard
enough for its materials, spills fragments under a size as `Powder` voxels, and, once at rest,
is stamped back into the world on the grid as one logged op. Chips and dust are a cosmetic
effect on the client that reads the break events and writes nothing.

### Where bodies live

A new headless, deterministic crate, **`svet-physics`**, holds the `BodySet`, the integrator, the
detachment, the fracture and the settle. It depends on `svet-world` (voxels, prefabs, the
flood's `Region`, `Fixed3`, raycasts), `svet-entity` (`Quat`, the pose types, the integer bake
of ADR-0069, the part-space grid walk) and `svet-sim` (the box distance and the sweep). Neither
`svet-world`, `svet-entity` nor `svet-sim` depends on it, so each stays what it is; `svet-sim`
gains one trait, `Occupancy`, the solid boxes in a region, which `World` implements and which
`svet-physics` implements for a world plus a body set, so the character controller's sweeps see
bodies as obstacles with no dependency on them. `svet-net`, the apps and `svet-dst` depend on
`svet-physics`; `svet-render` does not: it draws bodies as entities and reads the break events.

The body ops are op kinds of `svet-world`'s `Op` (the wire and the log know them), applied
through a **`Dynamics` handler** trait `svet-world` declares and `svet-physics` implements: the
server, the owned client, `LogFile::replay` and the harness each hold the same handler beside
their world, and `Op::apply` delegates a body op to it. ADR-0094's `Step` applies inside the
world because its state is in the world; a body's state is beside it, and the handler is the
one seam that keeps `svet-world` free of a rigid-body integrator.

### The three ops

- **`Op::Detach { cells, seed }`**, the logic's op where `Drop` and `Remove` were its choices.
  It lifts every solid voxel of the named cells' bricks (`INDESTRUCTIBLE` voxels stay, as
  ADR-0016's removal spares them) into one body volume stored as a `Prefab` in brick form, writes
  air in their place, and gives the body an id (sequential, from the log), the identity rotation
  and the region's minimum corner as its position. Both sides lift the same voxels from the same
  world, so no volume crosses the wire. The result is an `EditResult` of the removed voxels plus
  the body's id, census and pose. **A body is at most `MAX_BODY_EDGE` voxels a side** (the first
  value is `svet_entity::MAX_EDGE`, 64, so the renderer's pool draws it unchanged); a region
  wider than that splits at brick boundaries along its longest axis into as many bodies as it
  takes, each a connected component of its half (a component detached by the split is a body of
  its own). **At most `MAX_BODIES` bodies live at once** (the first value is 64, ADR-0050's
  entity count); a `Detach` over the cap is applied as `Remove` with the row's debris material,
  so what cannot fly becomes powder, and the result says so. ADR-0008's flood cap `max_region`
  stays: a cavern roof over it is "supported by its size", as before.
- **`Op::BodyStep { seed }`**, the server's op, one a tick while a body lives, after the logic's
  ops and before ADR-0094's `Step` (so powder a body spilled this tick starts settling this
  tick, by ADR-0094's own order rule). Its result carries, per body in id order, the new pose and
  velocities, and the tick's events: impacts over a speed the consumer sets (body, cell, speed,
  what it hit), breaks (parent, fragment ids, the planes), spills (powder written, per material),
  and the bodies that reached rest. A shared client reads poses from the result and integrates
  nothing; an owned client integrates and compares, so a pose that differs by one unit is a
  `Desync` on the tick it happened.
- **`Op::Settle { body }`**, the server's op for every body the step reports at rest, in id
  order, in the same tick. It is ADR-0069's path: the body's volume is baked at its pose onto the
  world grid (one sample a world voxel at the inverse-transformed cell centre), clipped to air,
  and written as a stamp at the bake's origin; the body leaves the set. The result is the stamp's
  `EditResult` plus the body id and the census difference, **`gained` and `lost` per material**,
  which is the one rounding loss the owner accepted: a tilted slab lands as a stair-stepped slab
  with a few voxels more or fewer than it left with. The landed voxels are world voxels again:
  diggable, walkable, lit by the bake, active for ADR-0094's step like any write, and the flood
  may detach them again. A body whose box leaves the resident full chunks settles at once where
  it is, as a placement where its chunk is not resident (ADR-0066).

`Op::Drop`, `Op::Remove` and `Op::Pile` stay in the API and the wire so every save replays; the
fly-through's logic moves to `Detach`, and the drop is no longer the fall the engine recommends.

### The integrator

Hand-written, in `svet-physics`, integer throughout. A body's state is its position (`Fixed3`,
1/256 voxel), its orientation (a quaternion in `i32` Q30 for integration, rounded to `i16` Q14
for the pose the renderer and the hit test read), its linear velocity in 1/256 voxel a tick and
its angular velocity in 1/65536 turn a tick (`i32`), its mass (the sum of its voxels' `density`)
and its inertia (a 3 × 3 symmetric matrix from the voxel sums in the body's own frame, computed
once at detach in `i64` and inverted once in `i128`). Gravity is a parameter of the set in
1/256 voxel a tick². One step is: integrate velocities, find contacts, solve, integrate
positions, then rest detection; every loop runs over bodies and contacts in a canonical order
(body id, then voxel coordinate), so a parallel step, if a reading ever asks for one, must
equal it (the threading rule of `best-practices.md`).

**Contacts against the world** come from the body's **shell**, its voxels with an air neighbour
inside the volume, computed once at detach and at every break. Each shell voxel's centre is
carried from last tick's pose to this tick's, and the segment is a `svet-world` raycast: the
first solid world voxel it enters gives the contact point and an exact face normal, as the
cylinder sweep does (ADR-0005). A body over a stride (the plan picks it, a guess is 8³ voxels)
samples its shell at a deterministic stride so a 64³ body costs no more than a few hundred
rays. **Contacts between bodies** are an aabb overlap in id order, then the smaller body's shell
samples transformed into the larger's frame and looked up in its grid, the part-space walk of
`svet-entity`'s ray query; the normal is the larger body's face at the hit. **Kinematic
colliders** (the controllers' cylinders, registered by the consumer each tick) are static boxes
to a body: it rests on a player's head or slides off, and the impact is an event the consumer
turns into its own rule (fall damage is a controller event, ADR-0008). The **solver** is
sequential impulses over the contact list with a fixed iteration count (a guess: 4), a Coulomb
friction cone from the pair's `friction` rows (the smaller of the two), restitution 0 (voxel
debris does not bounce; the scatter comes from fracture), and a split impulse for position
correction so a body never sinks more than a bounded depth into a face. **Rest** is a body whose
linear and angular speeds have stayed under `v_rest` and `w_rest` for `REST_TICKS` consecutive
ticks while touching something (a guess: 10 ticks at 60 Hz); a body in free fall never rests.

### Fracture

The material row gains four typed integer fields the engine reads, written in the table file's
`.rig` grammar (ADR-0065) as `density <u16>` (mass a voxel, default 1; the same field
ADR-0094's `Powder { density }` reads), `strength <u16>` (a closing speed in 1/256 voxel a tick;
default `u16::MAX`, unbreakable), `friction <u8>` (in 1/256, default 128) and
`debris <material>` (what a fragment under the minimum becomes; default the material itself).
Names and payloads stay the consumer's.

**An impact whose relative normal speed reaches the body's `strength` breaks it.** The body's
strength is the smallest `strength` among the materials holding at least an eighth of its
voxels, so a vein of glass does not shatter a rock slab and a slab of glass shatters whole.
The break draws `n` planes (2 or 3, by the body's voxel count) from the body's seed (the
`Detach` seed, the body id and its break count through `SplitMix64`): each passes within a few
voxels of the impact point with a normal from a fixed table of 26 small integer directions, so
the side test is `dot(n, p - c) >= 0` in `i64`. The planes cut the voxel set into at most 2^n
cells; each cell's 6-connected components become new bodies with the parent's velocity at their
centroid plus a small seeded outward kick, a new shell and a new pool volume. **A component under
`MIN_FRAGMENT` voxels (a guess: 8) is spilled**: its voxels are written at their grid-rounded
world cells as their rows' `debris` material, clipped to air, so a `Powder` debris row settles
under ADR-0094's step and a `Static` one stays where it lands (the consumer's choice; the
fly-through's table names a powder). The step's result reports fragments, spills per material
and the voxels lost to clipping, and the sum equals the parent's census. A fragment may break
again; a depth cap (a guess: 2) bounds the cascade in one tick.

### Network, replay and the harness

The log carries ops, not results (ADR-0007): a `Detach` is `21 + 12n` bytes plus the seed,
like a drop of `n` cells; a `BodyStep` is 25 bytes a tick, ADR-0094's `Step` size; a `Settle`
is 17. The `Applied` message carries the result: **a guess of 40 bytes a body a tick** (id,
pose, velocities) plus the events, so 64 bodies at 60 Hz are about 150 KB/s on the channel;
free on a `mem_pair()` channel, a figure for M9's transport, which may send thin clients the op alone and
let them integrate. Replay re-runs the integrator from the log, which is why it is integer: the
course of a slab detached over a slope that rolls, breaks and settles pins its world hash and
its final poses on both CI arms (`docs/nfr.md` section 6). `svet-dst` gains a `Detach` step kind
and four invariants after every step: the census conservation above; no body sample deeper
than the solver's bound inside a solid; every body at rest settles within `REST_TICKS` plus one;
and the owned client's poses equal the server's. The streamed caveat of ADR-0007 stands: a
body over a chunk whose residency differs on replay settles at a different tick, and the owned
client's `Desync` names it.

### Rendering and the cosmetic tier

A body in flight is **one entity of one part** (`detail` 1, `coarse` 1) whose volume is the
body's prefab, uploaded to the pool at detach and at every break and freed at settle
(ADR-0060); the renderer interpolates two ticks' poses as it does for clips (ADR-0051). It is lit
as every entity is, by `EntityLight::World` (ADR-0050's Outcome), and casts the list lights'
shadows; the hole it left re-bakes as a dig. At settle the entity leaves and the stamp's bricks
arrive through the mirror's sync a frame or more later, ADR-0069's blink; the plan reads it and
holds the entity one frame past the stamp's upload if the window sees it. ADR-0094's "lit by
the last bake" rule is for voxels that move inside the world; a body is not in the world, so
entity lighting is the rule here.

**Chips and dust** are `svet-render`'s, client only, never written to the world and read by
nothing deterministic: a bounded pool of chips (small one-part entity instances with an `f32`
integrator of gravity, one bounce against the coarse grid and a lifetime, a guess of 1024 alive)
and a dust burst at every break and spill event, seeded from the event so a golden is
reproducible. Dust needs a drawing path the renderer lacks: the backlog's world-space sprite
cards are its first use, and until they exist the burst is chips alone. An owned client and a
shared client show the same chips because they read the same events.

```mermaid
sequenceDiagram
    participant L as Logic
    participant S as Server tick
    participant W as World (svet-world)
    participant B as BodySet (svet-physics)
    participant C as Clients
    participant R as svet-render
    L->>W: unsupported(cells)
    L->>S: Detach{cells, seed}
    S->>B: lift region, air in the world
    S->>C: Applied(Detach, census + pose)
    loop every tick while a body lives
        S->>B: BodyStep{seed}
        B->>W: shell raycasts, powder spills
        S->>C: Applied(BodyStep, poses + events)
        C->>R: entity poses; chips and dust from events
    end
    S->>B: Settle{body} for each body at rest
    B->>W: bake at pose, clip to air, stamp
    S->>C: Applied(Settle, EditResult + gained/lost)
```

## Consequences

### Positive

- The look the owner asked for: pieces fall, roll on terrain, slide, stack, break into pieces
  and spill dust, and what lands is rock again. Collapse stays emergent and authoritative, as the
  roadmap's physics row decided; only the mechanism of the fall changes.
- Determinism and replay cost nothing new in kind: three op kinds through the one log, results
  compared body for body by the owned client, a harness step kind and four invariants. The
  integrator is integer, so the gate that guards `svet-world` guards it.
- The dependency count stays zero: the integrator, the fracture and the bake are a few thousand
  lines on types the tree has (`Fixed3`, `Quat`, `Prefab`, the raycast, the sweep's box
  distance).
- Memory at rest is the world's: a settled body is bricks, not an entity, so nothing grows with
  the number of collapses, and every downstream reader (coarse grid, walkable map, acoustics,
  the bake, the far field) sees a stamp it already understands.
- The consumer's materials stay the consumer's: four integer rows and a debris name.

### Negative

- **The rounding loss is real and visible.** A slab that lands at 20 degrees becomes a staircase
  with `gained`/`lost` voxels of a few per cent of its shell (a guess; the plan reads it). The
  owner accepted one loss at rest; the plan's window judges the look, and a snap to the nearest
  of the 24 axis rotations within a small angle is the lever if it reads wrong (owner question 3).
- **CPU per tick is a guess until measured.** Shell raycasts dominate: a 1000-voxel body has
  about 490 shell voxels, so **a guess of 20 µs a body a tick** on the dev reference and about
  1.3 ms for 64 bodies, which would draw on `docs/nfr.md` section 2's headroom line and section
  8's locomotion line. The plan adds a section 8 line, "a body step over 64 bodies of 1000
  voxels", and reads it on the dev box and on RENOIR before any line is accepted. A `Detach` of
  a 4096-cell region (eight 64³ bodies) is guessed under 10 ms (the drop of the same reads
  7.4-8.7 ms); a `Settle` of a 32³ body under 5 ms (ADR-0069's spider bake guessed 10-20).
- **Wire cost scales with bodies, not with edits.** 40 bytes a body a tick is a guess; a
  collapse of 64 bodies is 150 KB/s for as long as they roll, which the in-memory channel does
  not feel and M9's transport must budget (thin clients integrate from the 25-byte op instead).
- **The pool is the body cap's other half.** Sixty-four 64³ bodies would be 19 MB of entity
  pool against ADR-0050's 8 MiB; the cap is on count, so the plan also caps total body voxels
  (a guess: 2 M, about 18 MB at 9 bits a voxel) and spills the overflow as powder, or raises the
  pool, and says which.
- **Sample-based contact is approximate.** A shell sampled at a stride can let a thin world
  wall (one voxel) slip between two samples; the raycast per sample stops tunnelling along the
  path, not between samples. The plan's invariant bounds penetration, and the stride is 1 for
  bodies under the stride threshold.
- **The flood's cut is still 0.8 m blocky** (ADR-0008's granularity stands); the fracture planes
  hide it where a body breaks, not where it merely falls whole.
- **A body is not editable in flight.** A dig that crosses a flying body carves the world behind
  it; the body is diggable again at rest. The consumer may `Detach` a settled piece again.
- **Two more op kinds and a handler seam.** Every holder of a world that applies ops (server,
  owned client, replay, harness) must hold a `Dynamics` handler or refuse body ops; a save that
  holds a `Detach` does not replay on a reader with no `svet-physics`.
- **Fracture is a look to tune by eye.** Planes from a 26-direction table give flat, faceted
  pieces; the first window may ask for jitter in the plane position or a Voronoi cut, both
  seeded, neither in this ADR.
- **Streaming changes a body's fate.** A body that rolls out of the resident full chunks settles
  at the edge, as a placement; on replay with a different residency it settles at a different
  tick (ADR-0007's standing caveat, which the server's ownership of focus points will close).

### The plan after M10

Walking skeleton: the `svet-physics` crate, `Op::Detach` and `Op::BodyStep` on the wire, the
`Dynamics` handler on the server, the owned client and replay, a one-body integrator with
world contacts and rest, `Op::Settle` through ADR-0069's bake, and the headless proof: a slab
detached over a 30-degree slope rolls, comes to rest and lands as the same voxels with the same
hash on both CI arms, its census conserved to the reported `gained`/`lost`. Then, in order: the
fly-through's logic on `Detach` with its mode on screen and the collapse course rewritten on
bodies; body-body contacts and stacking; the strength rows, the seeded fracture and the powder
spill against ADR-0094's `Powder`; kinematic colliders and the controller's `Occupancy`; the
entity draw and the settle blink; the chips; the `.dst` step kind and invariants; the section 8
line read on the dev box and RENOIR. Not in it: dust cards (the backlog's sprite entry), a
parallel step, bodies that bend or joint, bodies as persistent entities.

## Alternatives considered

### Alternative A: Keep ADR-0008's rigid vertical drop

The region translates straight down by whole voxels, one logged op a tick, lossless, 78-82 µs
a slab (`docs/nfr.md` section 4). Rejected by the owner's words of 2026-12-01: no roll, no
pieces, no debris. The ops stay for saves and as a logic's choice; they stop being the fall the
engine recommends.

### Alternative B: Client-only cosmetic bodies over an authoritative drop

ADR-0008's own cosmetic layer: the server drops, the client animates pieces with a float
rigid-body library and nothing deterministic reads them. Rejected because the owner chose
hybrid authority: a piece that blocks a corridor or lands on a player must be the same on every
machine, and a cosmetic body that rolls where the authoritative slab fell straight shows two
worlds at once for as long as it rolls.

### Alternative C: A floating-point physics crate (`rapier`, `avian`, `parry`)

`rapier`'s `enhanced-determinism` feature claims bit-identical results across IEEE 754 platforms
through `libm`. Rejected on four counts: the project's gate forbids floating point in the
deterministic crates and the owned client's `Desync` would become the only proof of a claim we
do not own; the voxel world would need a collider representation rebuilt on every edit (the
reason ADR-0005 rejected it for the controller); the tree is about thirty crates (`nalgebra`,
`parry`, `simba` and theirs) against a workspace that pins and audits every one; and the parts
that are ours either way (lifting a region, fracturing a voxel set, re-rasterising at rest) are
most of the work. A software-float build (`softfloat`) would be bit-exact and an order of
magnitude slower; not pursued.

### Alternative D: Bodies stay entities at rest

Never stamp back; a settled body is a sleeping entity with its true rotation. Rejected by the
owner (voxels again, one rounding loss) and by cost: every primary and shadow ray walks the
entity tree for every piece ever fallen, the pool grows with the number of collapses, the body
is never diggable, walkable through `svet-sim` or lit by the bake, and nothing downstream (the
coarse grid, acoustics, the far field) sees it.

### Alternative E: Bodies re-rasterised into the world every tick (Noita's rigid bodies)

The body is world voxels, rewritten at its new pose each tick, so collision, digging and
lighting are free. Rejected because it rounds the volume every tick, compounding the loss the
owner allowed once; because every brick it crosses re-uploads every tick, ADR-0094's mirror
ceiling; and because its light would churn through the bake rings on every tick.

### Alternative F: Bodies inside `svet-world`

Put the body set and the integrator in the world crate so `Op::apply` needs no handler.
Rejected because `svet-world` would gain quaternions, an inertia solver and a contact solver
beside storage, streaming and edits, and because `svet-entity`'s pose and bake types would have
to move down or be duplicated; the `Dynamics` handler is one trait and keeps the layering.

### Alternative G: Translation-only bodies

Pieces that fall and slide but never rotate: no quaternion, no inertia, contacts stay
axis-aligned, and the rest pose needs no resampling. Rejected because "roll on terrain" is the
owner's first complaint, and because the integrator's rotation is the smaller half of the work
next to detachment, fracture and settle.

## Owner questions

1. **Body size cap:** 64 voxels a side (`svet_entity::MAX_EDGE`), wider regions split at brick
   boundaries into several bodies. **Recommended:** yes; a 6.4 m slab is a body, a 20 m roof is
   several, and the pool draws each unchanged.
2. **Over the body count cap:** the overflow region becomes powder through `Remove` with the
   debris row (recommended), or falls by ADR-0008's drop (the look the owner rejects, kept for
   the case).
3. **The rest pose:** always resample (one rule, recommended), or snap to the nearest of the 24
   axis rotations when within about 10 degrees so a slab that lands nearly flat lands exactly
   flat with no loss. The window decides; the ADR carries resample as the default.
4. **The break test:** a closing-speed threshold per material (size-independent, recommended;
   Teardown's rule), or an energy per voxel so larger bodies are tougher.
5. **Cascades:** fragments may break again to a depth of 2 in one tick (recommended), or once.
6. **The dust:** chips alone until the sprite cards exist (recommended), or the cards' entry is
   picked up with this plan.
7. **The crate's name:** `svet-body` (recommended) or `svet-physics`.

### Answers (owner, 2026-12-01)

Questions 1 to 6 take the recommended option. Question 7: the crate is **`svet-physics`**,
scoped to rigid bodies and their joints, after Source's split (a rigid-body and constraint
module that reads a shared surface-property table it does not own). This ADR's plan builds the
bodies only; joints (hinges, ropes, ragdolls, bodies the character pushes and carries) come by a
later plan into the same crate. The material rows stay in `svet-world`'s table; cellular
dynamics stay in `svet-world` (ADR-0094) and the character controller in `svet-sim`.

### Note (owner, 2026-12-02, the micro voxel rivers review)

From [`reviews/2026-12-02-micro-voxel-rivers-look.md`](../reviews/2026-12-02-micro-voxel-rivers-look.md),
answered "all recommended": the plan takes **a fine cut**, a `Detach` form from a seed voxel
that floods voxels inside a capped box, so the part above a felling notch is exactly one body
(whole-brick `Detach` lifts ground and roots with a thick trunk, and a notch empties no 0.8 m
brick layer). **Resting pieces still settle onto the grid**; question 3's snap to the nearest of
the 24 axis turns within about 10 degrees stays open for the plan's window, and Alternative D
(rotated at rest) stays rejected. A body is still not editable before it settles. The
Decision above is not rewritten; the plan states the seed form's cap and bars.

## Outcome

_(Added at acceptance if the plan falsifies something above.)_
