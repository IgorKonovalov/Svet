# ADR-0107: The engine's run-time policy lives in a `svet-runtime` crate of parts the game calls from its own loop

> **Status:** accepted (2026-12-05, Plan 0129's close)
> **Date:** 2026-12-03
> **Related plan(s):** [Plan 0129](../plans/done/0129-an-engine-runtime-layer-out-of-the-testbed-the-streaming-radius-the-queue-step-the-start-up-stages-and-the-entity-pool.md)

## Context

About 2 700 lines of engine policy live in `apps/flythrough`
(`docs/reviews/2026-12-02-codebase-health.md`, section 2): the streaming radius from the
mirror's pressure (`streaming.rs`, 531 lines: `RadiusRule`, `Deferrals`, the sync budget), the
bake queue's per-frame step and drain rules (`run/queue.rs`, 1 016), start-up as stages of
steps (`run/loading.rs`, 890, and `run/loading/pre_roll.rs`, 311; ADR-0059), and the entity
pool's free, retry and reset path (`entities/pool.rs`, 314). None of it names the testbed's
scenes, keys or HUD, and every game that streams a world and lights it needs the same rules. A
second consumer copies them or rewrites them.

The engine is a library, not a framework (ADR-0001): the game owns its loop and its entity
model. `svet-render` holds the mechanisms (the mirror, the frame, the live queue, the pre-roll's
stepper) and stays GPU-only; `svet-world` stays headless and deterministic. The policy above sits
between them and the loop: it reads the mirror and the queue, and it drives the streamer, which
writes the world (the write capability is ADR-0106's, drafted beside this one).

## Decision

We add a crate, `svet-runtime`, that depends on `svet-world` and `svet-render` and holds the
run-time policy as parts a game calls from its own loop, each usable alone: the streaming radius
rule and the deferrals (`streaming`), the live queue's per-frame step and drain (`light`), the
start-up stages and their progress (`startup`), the entity pool's recovery (`entities`), and a
fixed-step tick accumulator (`tick`). No part owns the loop, a window or an input; each takes
the objects it reads by reference and returns what it decided, so a game that wants its own rule
for one part keeps the others. The fly-through becomes the crate's first caller and keeps its
printed lines, HUD rows and flags.

**Owner's answer (2026-12-03, `docs/reviews/2026-12-03-backlog-review.md` Q4 (a)):** a new
`svet-runtime` crate over `svet-world` and `svet-render`, not modules in `svet-render`
(Alternative A). The ADR stays proposed until Plan 0129 lands.

## Consequences

### Positive
- A second consumer gets the streaming, start-up and light pacing the testbed was tuned on,
  without copying `apps/`.
- `svet-render` stays mechanism only; a game with its own policy never compiles the runtime.
- The rules get unit tests at the engine's level (the radius rule's lavapipe walk to its floor
  is the first fault such a test catches).

### Negative
- One more crate in the workspace and in `check-surface.mjs`'s pins, and a public surface to
  keep stable after Plan 0125 has just cut one.
- The parts must take the fly-through's printed readings out through return values or counters
  instead of printing, which grows a few result types.
- The move touches the fly-through's loop in several places; the testbed's behaviour must stay
  bit-identical (the headless hashes and goldens are the check), which makes the plan long.

## Alternatives considered

### Alternative A: modules in `svet-render`
The parts live in `svet-render` under `runtime::`. Rejected because `svet-render` would hold
policy over `svet-world`'s streamer and the world's writes, which are not GPU work, and a game
that brings its own policy would still compile and see it; the crate's root was cut to the
consumer's names by Plan 0125 for the same reason.

### Alternative B: an `Engine` object that owns the frame loop
One type steps the world, the streamer, the queue and the frame each tick. Rejected: it is a
framework, which ADR-0001 rules out; the first consumer owns its loop, its server tick and its
entity model.

### Alternative C: leave the policy in the app and document it
Rejected: the backlog entry's reason; the second consumer rewrites 2 700 lines that the first
was tuned on, and the rules stay untested outside the testbed.

## Outcome (2026-12-05, Plan 0129's close)

Accepted. The decision held: `svet-runtime` holds the policy as parts a game calls from its own
loop (`streaming`, `light`, `startup`, `entity_pool`, `tick`), none owns the loop, a window or
an input, and the fly-through is the first caller with its flags, printed lines and HUD rows
kept. `crates/svet-runtime/examples/streamed.rs` steps a streamed world headless with the parts
alone, and `gpu_runtime_example` runs it on lavapipe. Where the tree differs from the text above:

- **The crate depends on `svet-entity` too**, for the entity pool's recovery over a game's
  models (`entity_pool::ModelSet`).
- **The entity part's module is `entity_pool`, not `entities`:** `check-surface.mjs` refuses a
  root name shared with `svet_render::entities`.
- **Less moved than the context's 2 700 lines.** The rules moved (about 540 code lines in the
  crate's `src/`); the stepping state, the scenes' flags and prints, and the sync budget's
  constants (ADR-0089) stay in the app, which shrank by 182 code lines. The crate's API
  documentation, its tests and `FixedStep`, which is new, are the rest.
- **The fault the radius rule fixes:** the record term lowers the full radius only when the
  reservation lacks the current radius's records and a radius a chunk smaller needs fewer; the
  lavapipe outdoor keeps `r_full 16` at 0.909 record pressure.
- **The fly-through's server ticks at 60 Hz through `FixedStep` in a window** (at most 4 a
  frame); a headless run feeds one period a frame, so every vector and golden is unchanged.
