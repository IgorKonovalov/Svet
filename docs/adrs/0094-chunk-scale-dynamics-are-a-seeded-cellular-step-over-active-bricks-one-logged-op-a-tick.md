# ADR-0094: Chunk-scale dynamics are a seeded cellular step over active bricks, one logged op a tick in `svet-world`; large events are the logic's ops, not a scheduler of their own

> **Status:** proposed (draft, 2026-12-01; the plan follows M10, owner 2026-12-01)
> **Date:** 2026-12-01
> **Related plan(s):** none yet. The plan is drafted after M10 closes (owner, 2026-12-01,
> `docs/reviews/2026-12-01-backlog-review.md` question 5). Rests on
> [ADR-0007](0007-server-op-log-byte-channel-shared-and-owned-clients.md) (the op log),
> [ADR-0008](0008-collapse-as-capped-support-flood-and-rigid-vertical-drop.md) (collapse, no
> rigid bodies), [ADR-0003](0003-sphere-residency-with-lod-ring-and-edit-persistence.md)
> (residency) and [ADR-0012](0012-mask-first-brick-with-per-brick-palette-planes.md) (the
> brick). Generalises the roadmap's M10 item "Flowing liquids".

## Context

The owner wants Noita- or Teardown-style dynamics (sand that pours, liquids that flow, fire
that spreads, materials that react) and "large world events" that run over many chunks
(`docs/backlog.md`, "Chunk-scale world dynamics"; owner, 2026-11-03 and 2026-11-04). The storage
layer is ready for it and the simulation layer is absent: chunks are 64³ voxels of 8³ bricks
behind per-chunk locks (ADR-0002, ADR-0012), residency has two tiers (ADR-0003), every op
returns its touched chunks and per-material counts, the coarse grid updates from that result,
and a server tick changes the world only when an op is applied (ADR-0007). Nothing revisits a
chunk over time: there is no active set, no scheduler, and collapse (ADR-0008) is pull-based
and per edit.

The reference model is Noita's falling-sand automaton (Petri Purho's accounts, read 2026-11-03;
no file under `docs/references/` holds it): powders try down then down-diagonal; liquids down
then sideways, swapping by density; fire ignites a flammable neighbour; a material-pair table
drives reactions; 64 × 64 chunks each keep a dirty rect so settled material costs nothing; a
checkerboard of chunks lets four threads step without locks because a cell moves at most a
bounded distance a step. Noita's rigid bodies ride on Box2D over the grid and are re-rasterised
each frame; that part conflicts with ADR-0008 and the roadmap's physics row.

Four facts shape the mechanism:

- **Determinism.** The world is a pure function of its seed and its op log (ADR-0007): an owned
  client applies every op itself and raises `Desync` on the first differing result; CI pins a
  hash on both arms (`docs/nfr.md` section 6). Whatever moves the sand must move it
  bit-identically on Linux and Windows and again on replay.
- **Cost is set by what moves, not by what is resident.** A resident world is hundreds of MiB
  (`docs/nfr.md` section 3); a step that visited every voxel would cost seconds. A brick
  holds 512 voxels; a churning 10 m cube is about a million voxels, about 2000 bricks.
- **The mirror is the ceiling, not the CPU.** Every brick the step writes re-uploads: about
  1 KB a brick against section 2's 1.0 ms streaming line (section 4 fits 6400 bricks, 6.4 MB,
  in it for a burst of edits, not every tick). The light bake re-bakes bricks within
  `DIG_REACH` (32 voxels) of an edit's box (ADR-0046's rings), so a churning liquid treated as
  a dig would re-bake its surroundings every tick.
- **The engine knows no gameplay.** A material row carries typed fields the engine reads
  (`flags`, `acoustic`) and a `payload` it never reads. "Sand", "water" and "fire" are the
  consumer's names; the engine may know only the physics they share.

## Decision

`svet-world` gains one deterministic op kind, `Op::Step { seed, cap }`, applied by the server
as the last op of a tick whose active set is non-empty, after the logic's ops, through the
same `apply_seq` path as every op: it takes a seq, is appended to the op log and announced to
every client as `Applied` with its result. A tick whose active set is empty logs nothing. The
step is a pure function of the resident world and its op: the server derives `seed` from the
session seed and the tick, and the op carries it so that replay, the owned client and the
simulation harness (ADR-0073) apply the entry with no hidden input.

**The active set is a 512-bit brick bitmap per resident chunk.** An op's write marks the
written bricks and the bricks within one voxel of its aabb active; a step marks the bricks it
moved a voxel into or out of; a brick the step visits without moving anything leaves the set.
The step visits active bricks in one canonical order: layers bottom to top, and within a layer
the 2 × 2 × 2 brick checkerboard's eight parities in turn, each parity in ascending chunk and
brick coordinate. A voxel moves at most one voxel a visit, and bricks of one parity are two
bricks apart, so the visits of a parity are independent and a later parallel step (one thread
per parity, under the lockstep rule of `best-practices.md`, Threading) gives the serial result
by construction. Within a brick, voxels update bottom to top; ties between two candidates for
one destination fall to the lower coordinate, then to the seeded draw.

**The cap bounds a tick.** `cap` is the most active bricks a step visits; the scan starts after
the brick where the previous step stopped (a cursor the world holds, itself a function of the
log), and bricks beyond the cap stay active for the next tick. The result says how many it
visited, moved and left over, so the host reads the backlog without a clock.

**The engine knows physics classes, the consumer names the rows.** The material row gains a
typed `dynamics` field, read like `flags`: `Static` (the default), `Powder { density }`,
`Liquid { density, spread }`, `Decay { to, rate }`; and the material table gains a
**reaction table** of `(a, b) -> (a', b', rate)` pairs the consumer supplies as data, `rate`
in 1/65536 a visit. Powders fall and slide; liquids fall, then spread, and a denser voxel
sinks through a lighter one; a decaying voxel becomes `to` at `rate` (fire is a consumer's
`Decay` row that reacts with its flammable neighbours through the table, not a kind the engine
names); gases are not voxels (M8's coarse volume stands). The `payload` stays opaque and
unread. `INDESTRUCTIBLE` voxels never move or react.

**The step is an edit for everything downstream.** Its result carries the edit-result
vocabulary (`changed_from`, `touched`, `aabb`), so the coarse grid updates from it, the far
field's overlay folds it in, the mirror re-uploads its bricks and the logic may ask
`unsupported` on its cells; a step never calls the support flood itself (ADR-0008 stays
pull-based), and a region a drop lands activates its bricks like any write, so rubble settles
by the same rule. It also carries `moved` and `reacted` per material and the visit counts,
because a motion-only step conserves every material's count and the harness asserts it.

**The renderer treats a step as motion, not as a dig.** Its bricks re-upload on the sync's
per-brick path; they do not enter the dig ring's priority (ADR-0046, ADR-0083). A moving brick
is lit by its last bake until it settles, and its chunk re-bakes once the step leaves it alone
for a fixed number of ticks the plan names (ADR-0076's fades carry the switch).

**Streaming.** The step runs over resident full chunks only. A face brick whose neighbour
chunk is LOD-only or absent reads that neighbour as a wall: nothing crosses, nothing falls out
of the world. The active bitmap is part of the chunk and persists with an edited chunk
(ADR-0003), so evicted sand resumes where it stopped when its chunk returns. A bounded world
replays exactly; a streamed world replays under ADR-0007's standing caveat that residency must
be reproduced, and an owned client's `Desync` names the step whose residency differed.

**Large events are the logic's.** The `Logic` is deterministic and re-simulated (ADR-0007), so
a dam that breaks at tick 4000 is a carve the logic issues at tick 4000, and the water flows
by itself because a write activates its neighbours. The engine adds one op for the case where
nothing is written: `Op::Activate { lo, hi }` marks a box's bricks active, logged like any op.
There is no engine-side queue of scheduled ops.

```mermaid
sequenceDiagram
    participant S as Server tick
    participant L as Logic
    participant W as World (svet-world)
    participant G as OpLog
    participant C as Clients
    participant R as Mirror (svet-render)
    S->>W: submitted ops, boundary
    S->>L: tick(inputs)
    L->>W: apply(ops)
    S->>W: Step{seed, cap} if active set non-empty
    W-->>S: StepResult (changed_from, touched, moved, left over)
    S->>G: record(tick, seq, Step)
    S->>C: Applied(Step, result)
    C->>R: dirty chunks, per-brick upload; no dig ring
```

## Consequences

### Positive

- One mechanism covers powders, liquids, decay and reactions, and M10's "Flowing liquids"
  item becomes a `Liquid` row with no plan of its own.
- Determinism and replay cost nothing new: the step is an op like a carve, 25 bytes an entry
  (tick 8, seq 4, kind 1, seed 8, cap 4; a sphere carve is 47), applied by the owned client
  and compared result for result. Saves, late join and the simulation harness need no new
  path; a `.dst` scenario gains a step kind and a conservation invariant.
- Cost scales with active bricks, not resident ones; settled material costs no visit, and the
  cap makes the worst tick a parameter.
- The canonical checkerboard order fixes the serial result now and leaves the door to a
  parallel step that must equal it, which is the project's threading rule anyway.
- The consumer's materials stay the consumer's: the engine's vocabulary is four classes and a
  pair table.

### Negative

- **A per-tick ceiling the mirror sets.** At the 60 Hz tick (`apps/flythrough/src/fly.rs`,
  `TICK_HZ`) a cap of 2000 bricks re-uploads about 2 MB a tick, 120 MB/s, against section 2's
  1.0 ms streaming line whose p99 is already missed (22.5-32.9 ms, d20bf31). **Guess:** the
  first cap is 512 bricks (262 144 voxels, about 0.5 MB a tick) and the plan reads the sync's
  cost at 512, 1024 and 2000 on the dev box and on RENOIR before any line is written.
- **The step's own CPU is a guess until measured.** Section 4's carves write about 400 000
  voxels a millisecond with counting and dirty marking; a visit reads neighbours and draws, so
  **guess** 2 to 4 µs a brick, 1 to 2 ms a tick at a cap of 512, on the dev reference. The plan
  adds an `nfr.md` section 4 line for "a step over N active bricks" and measures it.
- **Moving material is lit stale.** Until a brick settles its light is its last bake; a
  waterfall in a lit cave shows the light of the rock it replaced. The alternative (bake every
  tick) is the churn the Context names, so this is the accepted look until a reading says
  otherwise. The settle delay is the plan's to pick.
- **A liquid moves one voxel a tick.** At 10 cm that is 6 m/s at 60 Hz, a sand's pace; a fast
  flow needs several visits a tick or a wider move, each a change to the "at most one voxel"
  rule the checkerboard relies on. Deferred to the plan with the reading in hand.
- **Starvation at the cap is per tick, not per place.** The cursor rotates, so every active
  brick is visited eventually, but a scene over the cap runs in slow motion everywhere, not
  only far from the camera. A distance-ordered scan would make the result depend on the focus,
  which the log does not carry; rejected for that reason.
- **The log grows at the tick rate while anything moves.** An hour of continuous churn is
  216 000 step entries, about 5.4 MB, on top of ADR-0007's growth; compaction stays M9's.
- **The coarse grid and the far-field overlay churn with the step.** Every touched chunk
  rebuilds its mips through `note_edits`; the plan coalesces this per chunk (a rebuild at
  most every N ticks while active) or the LOD ring flickers at the step rate.
- **Residency changes the result in a streamed world.** The wall rule is conservative but not
  invisible: a pile at a chunk face stops when the far side is LOD-only and resumes when it
  loads. ADR-0007 already owes the server's ownership of focus points for exact replay.
- **Fire is a row, not a state.** A burning voxel is a material id, so a burning plank is
  "fire" to every reader (collision, acoustics, the coarse grid) and the plank's own id is
  lost unless the reaction table maps it back. A per-voxel attribute plane (ADR-0012's
  reservation) would keep both and is the alternative the plan may reopen with the owner.

### The plan after M10

Walking skeleton: a `Powder` row, `Op::Step` on the wire, the active bitmap, the server
issuing the step, and the headless proof the backlog names: a 1 m sand column released over a
pit lands as the same pile with the same hash on both CI arms, and a motion-only step
conserves every material's count. Then, in order: the fly-through toggle with its mode on
screen and a scene that pours; `Liquid` with density swaps and spread; `Decay` and the
reaction table with a consumer-side fire; the renderer's settle rule and the mip coalescing;
the `.dst` step kind; the section 4 line read on the dev box and RENOIR. Not in it: a parallel
step, a faster-than-one-voxel liquid, gas, rigid debris.

## Alternatives considered

### Alternative A: GPU-side simulation

Step the mirror's bricks in a compute pass and read the changes back. Rejected because the
authoritative world would then follow the GPU: atomics order and float paths differ per
adapter, lavapipe and the Windows arm would not agree, replay would need the GPU, and the
mirror would stop being a mirror (ADR-0002). A GPU step may one day draw a cosmetic layer
that nothing deterministic reads, as debris does; it never writes the world.

### Alternative B: Rigid-body debris (Noita's bodies, Teardown's pieces)

Detached pieces as bodies that rotate, tumble and re-rasterise. **Not part of this ADR.** On
2026-12-01 the owner reopened ADR-0008's collapse: "I don't like how collapse works now ...
parts of materials just fails straight down with no ability to roll on terrain, get cut into
pieces or depris. it should be reworked anyways". Collapse as bodies gets a separate ADR of
its own, which supersedes ADR-0008's collapse section; it starts as an owner interview. This
ADR's step stays a voxel step. The two meet where a body's smallest fragments become `Powder`
voxels that this step settles.

### Alternative C: A whole-world or whole-chunk scan a tick

Visit every resident voxel, or every voxel of every dirty chunk, each tick. Rejected for
cost: the resident world is hundreds of MiB and a dirty chunk is 262 144 voxels for a pile of
a hundred; the cost must follow the moving voxels, which the brick bitmap gives at 64 bytes a
chunk.

### Alternative D: The consumer steps materials from the logic through `Host` calls

Keep the engine ignorant of powders and liquids; the WASM logic reads and writes voxels. Rejected
because a host call costs 1.56 µs over native (`docs/nfr.md` section 4): a million active
voxels a tick is seconds, and the behaviour would run once per peer with no shared result.
The engine owns the physics classes; the consumer owns the names and the pair table.

### Alternative E: Log the trigger, not the steps

Log "dynamics on, cap C" once and let replay re-derive a step every tick. Rejected because the
log would stop being the single order of truth (ADR-0007): a replayer would have to know the
server's issuing rule and the active set's emptiness at every tick, a shared client would get
no result to read, and the simulation harness could not shrink a failing run to the step that
caused it. Twenty-five bytes a step buys all three.

### Alternative F: An engine-side event scheduler

A server queue of `(tick, op)` the logic fills, so "the roof falls at tick 4000" is engine
state. Rejected because the logic is already deterministic and re-simulated: the queue would
duplicate its state and split replay's truth between the log and a second structure the save
would also have to carry. `Op::Activate` is the only engine-side event primitive.

### Alternative G: A dynamics thread of its own

Step the world on a background thread between ticks. Rejected now: the result must be applied
at one fixed point of the tick in `seq` order, the floor machine has no idle core, and the
checkerboard already gives a parallel step inside the tick when a reading asks for one.

## Outcome

_(Added at acceptance if the plan falsifies something above.)_

## Owner answers (2026-12-01)

The five questions the draft raised, answered before its plan:

1. **The step runs after the logic's ops.** It is the usual order in falling-sand games: the
   logic sees last tick's motion, and its own writes start moving in the same tick.
2. **Moving material is lit by its last bake until it settles.** This is accepted for the
   first plan, and the plan's window judges it. If it reads wrong there, the lever is a cheap
   short-range shadow update for moving bricks, not a bake every tick.
3. **Fire is a `Decay` row.** The consumer's reaction table maps a burning material to what it
   becomes. The per-voxel attribute plane (ADR-0012's reservation) stays the answer if a game
   needs a burning thing to keep its identity.
4. **A liquid moves one voxel a tick** (6 m/s at 10 cm and 60 Hz) in the first plan, and the
   plan's window reads whether that looks slow.
5. **Plan 0034's "flow later" is this ADR's.** 0034 stays surfaces only.

