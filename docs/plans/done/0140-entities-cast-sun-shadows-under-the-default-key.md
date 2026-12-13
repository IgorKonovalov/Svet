# 0140: Entities cast sun shadows under the default key

> **Status:** done (2026-12-13): an entity casts a hard sun shadow on a world face under the defaults; `KeyFar::Ray` and the `soft` edge left
> **Created:** 2026-12-12
> **Milestone:** M6 (dynamic entities lit consistently) in [`docs/roadmap.md`](../../roadmap.md)
> **Related ADRs:** ADR-0117 (accepted at this close, with an Outcome); ADR-0050, 0079, 0082, 0084
> **Runs:** after Plan 0133 closes (its Phase 6 leaves `shade.wgsl`'s key path); re-read once
> if Plan 0136 merges first.
> **Source:** the owner, window 0133, 2026-12-12; stills `owner-11-no-spider-shadow.png` and
> `owner-12-tree-shadow-on-spider.png` under `~/Work/svet-live-archive/owner-stills/plan-0133/`.
> **Readings** go in `docs/plans/logs/0140.md`.

## TL;DR

An entity casts no sun shadow on the ground under the defaults: the spiders stand in full sun
with nothing under them. This plan draws that shadow under the default key setting. At a sunlit
world face the light pass walks the entities alone toward the sun (no world march, no random
number, no history) and the result multiplies the face's key light in the same frame. The
first thing seen is Phase 1's reading: how many pixels would walk, and what the walk can cost.
Then two forms of the edge go to one window, a hard silhouette and the sun disc's penumbra;
the owner picks, the other leaves, and `KeyFar::Ray`, kept by Plan 0133 for this question
alone, leaves with it.

## Context & problem

- **The fault** (`docs/plans/logs/0133.md`, "The spiders' sun shadow"). An entity shadows a
  world face only through a ray the light pass casts with `ENTITY_SHADOWS`: the list lights'
  shadow rays and the key ray. Under `key far column` (the default, ADR-0082) and `key far
  baked`, `shade.wgsl`'s `key_from_store` casts no key ray at a world cube face on a frame with
  a valid history; the key visibility is the column horizon or the baked record, and neither
  sees an entity. On main and before Plan 0133 alike.
- **What works today.** An entity receives the world's shadow (`owner-12`). An entity casts a
  list light's shadow (`gpu_entities`, `an_entity_casts_a_hard_shadow_on_the_floor`). Under
  `--key-far ray` every spider casts its sun shadow, as one raw disc sample a frame with the
  world's shadows drawn by the same ray (the stills under
  `~/Work/svet-live-archive/owner-stills/plan-0133/` and the lane's `live/shadow/`).
- **The owner's rules.** A stable image first; nature first; decided on screen; the frame's
  budget held.
- **Nature's figure.** The sun's disc is about half a degree wide, so a penumbra widens by
  about 1 cm per metre between the caster and the ground. A spider's shadow is sharp to within
  a voxel; what a soft edge buys here is a steady edge, not a wide one.
- Serves the consumer's "dynamic entities lit consistently" (`project-context.md`, the
  roadmap's M6 row). Touches `docs/nfr.md` section 2: the lighting line and the entities'
  headroom.

## Decision

ADR-0117: at a world cube face where the light pass leaves the key to the far estimate, it
walks the entities alone toward the sun's centre (`entity_march`, the tree as the bounds test)
and the result multiplies the shown key visibility, with no screen history. We rejected a
shadow map of the entities because it is a second representation with texel crawl and a bias;
entities stamped into the column horizon because a height per column cannot hold the gap under
a body and the world's sources must not see entities; and `KeyFar::Ray` near an entity because
the world's shadow would switch to a raw sample in a patch that travels with the entity.

## Architecture diagram

```mermaid
flowchart LR
    subgraph svet-render
        H[hit pass: world cube face] --> L[light pass]
        E[entity tree and pool] --> W[entity-only walk toward the sun]
        L --> W
        W -->|factor 0..1| T[temporal pass: far estimate of the key]
        C[column horizon or baked record] --> T
        T --> O[shown key light]
    end
```

## Implementation phases

### Phase 1: The reading and the reference test
- **Owner skill:** dev
- **What:** A reading of what the walk would touch and cost at window 0133's pose, the code
  facts the mechanism rests on, and one test of the shadow's shape under today's
  `KeyFar::Ray`. No mechanism yet.
- **Files touched:** `apps/flythrough/tests/gpu_entities.rs` (and `gpu_entities/reading.rs`),
  `docs/plans/logs/0140.md`.
- **Done when:**
  - `gpu_entities` `an_entity_casts_a_sun_shadow_on_the_floor` (lavapipe, about 3 s, a guess
    from its neighbours): a block over a flat floor under a key light, `KeyFar::Ray` with the
    no-jitter hook. Every floor pixel is dark or lit as the block's silhouette projected along
    the key direction says (the CPU reference beside `floor_shadowed`), but for a one-pixel
    band at the edge. Exact.
  - The log holds, at `--source outdoor --time 15:00 --entities 4` at the lane rig's eye and
    at `--entities 64`, RTX 3080 Laptop, Floor profile, 1080p: the count of world cube-face
    pixels the key light reaches; of those, the pixels whose sun ray enters the tree's root
    box, a leaf's box, and an entity voxel (a `reading` test or a feature-gated count, not a
    default flag).
  - **Noisy, no threshold:** the light pass's GPU scope under the defaults and under
    `--key-far ray`, interleaved, at 0, 4 and 64 entities, as ratios with the control's own
    run-to-run ratio beside. It is the upper bound (a full world ray), not the mechanism's
    cost.
  - The code facts, each with file and line: where the far estimate's key is composed and
    which existing channel can carry the factor from the light pass (no new target is
    assumed); whether `entity_fresh` already marks the pixels under a moving entity; whether
    the entity walk can score a closest pass as `walk.wgsl`'s approach does; what an entity
    hit's own key ray is today; the lighting tier (half or full) the edge is computed at.
  - A fact that contradicts ADR-0117 (no channel without a new target; no closest-pass score
    without a second walk) stops the lane for the architect.

### Phase 2: The two edges behind one setting
- **Owner skill:** dev
- **What:** Exploration. `Lighting::entity_sun_shadow` with `off`, `hard` (the centre ray's
  silhouette) and `soft` (the disc's penumbra by the walk's closest pass), under every
  `KeyFar` value; the factor multiplies the shown key at a world cube face. The mode shows in
  the window.
- **Files touched:** `crates/svet-render/src/shaders/{shade.wgsl,sky_light.wgsl,entity.wgsl,temporal.wgsl}`,
  `src/frame/settings/sky_light.rs`, `src/frame/{settings.rs,encode.rs}`, `src/settings/`,
  `apps/flythrough/src/{toggles.rs,hud/modes.rs,inert.rs}`, `src/cli/`,
  `docs/flythrough.md`, `docs/plans/logs/0140.md`.
- **Done when:** both arms are built behind the row, its flag and a key; the HUD's mode row
  names the arm; the log holds the reading table: per arm against `off`, interleaved, the
  light pass's GPU scope at 4 and 64 entities on the RTX and on RADV RENOIR (Portable), and
  Phase 1's pixel counts again as walked. Stills of the three arms at Phase 1's pose and at a
  low sun go to the lane's `live/`. With no entity drawn the frame dispatches the pipelines it
  dispatches today (the pipeline count read in `gpu_entities`). No bar on the image.

### Phase 3: The owner's window
- **Owner skill:** human
- **What:** One run on Linux: `--source outdoor --entities 4 --entities-walk on`,
  the time of day on its keys (15:00 and a low sun), the arm on its key. The owner
  judges the moving shadow's edge and how it sits beside a tree's shadow, and picks `hard` or `soft`. `off` is on the key because the fault is the before.
- **Files touched:** `docs/plans/logs/0140.md`.
- **Done when:** the owner's words and the pick are in the log, stills in
  `~/Work/svet-live-archive/owner-stills/plan-0140/`.

### Phase 4: The pick is the default; the rest leaves
- **Owner skill:** dev
- **What:** The picked edge becomes the default in every profile and the sun's walk leaves at
  its first hit. The unpicked arm leaves, and `KeyFar::Ray` with its flag value, HUD word and
  arm tests (owner answer 3 (a)). The bars and the golden are written here, against the pick.
- **Order, to close by the morning of 2026-12-15** (the lane's two days): (1) the default,
  the unpicked arm out, the first-hit exit, the three tests and the golden; (2) the budget
  batch, asked of the orchestrator as soon as (1) is green; (3) `KeyFar::Ray` out, with
  `gpu_sun`'s read; (4) the docs and the tip. A step not landed by the evening of 2026-12-14
  is reported to the orchestrator that evening, not carried past the date.
- **Files touched:** Phase 2's files, `crates/svet-render/tests/gpu_sun*`,
  `apps/flythrough/tests/{gpu_entities.rs,gpu_settings_rows.rs}`,
  `apps/flythrough/tests/golden/walker_sun_shadow.png`, `docs/entities.md`,
  `docs/flythrough.md`, `docs/consumer-guide.md`, `docs/nfr.md` with
  `docs/nfr/02-frame-budget.md`, `CHANGELOG.md` (the removed public name).
- **Done when** (`gpu_entities` on lavapipe; Phase 2 read the reference test at 7 to 27 s
  there, so each new test is a guess of 10 to 30 s; a test over the soak line is born
  `#[ignore = "soak"]`):
  - **The first-hit exit.** `entity_sun_factor`'s walk returns at the first entity voxel it
    meets instead of the nearest (a hit is factor 0 under either edge). `entity_march`'s other
    callers keep the nearest hit and their `entity_fresh`. Exact: the reference test's three
    pinned counts and every golden that draws an entity are unchanged by it.
  - `an_entity_casts_a_sun_shadow_on_the_floor` passes under the default `Lighting`, with
    Phase 1's reference unchanged. `hard`: the one-pixel band. `soft`, as built: the factor is
    0 inside the silhouette; the band lies outside it, as wide as `min(t tan(radius), one
    model voxel)` projected on the floor plus one pixel, `radius` the test's key light's; the
    factor does not fall with distance from the silhouette along any row.
  - `a_still_entitys_sun_shadow_is_the_same_every_frame`: two frames of a still scene have
    byte-equal direct light at every world pixel. Exact.
  - `a_moving_entity_leaves_no_stale_sun_shadow`: the frame after a move, no floor pixel
    outside the new silhouette's band is darker than the same frame drawn with no entity.
    Exact. It runs with a second, still entity between the moved one and the sun, so the
    first-hit exit is on the path.
  - With no entity drawn every default golden is bit-identical to main's.
  - `walker_sun_shadow.png`: the walker on the floor under the key light at the defaults,
    blessed on lavapipe, compared by `assert_golden_sized` as `walker_shadow.png` is.
  - The settings walk passes with the row live under the defaults; `rg -nw "KeyFar::Ray"
    crates apps` finds nothing, and `--key-far ray` is refused with the two values named.
  - **`gpu_sun`'s `frame` call sites are read** (Plan 0133's close): the log holds one row a
    test that reaches the helper: what its assertion reads once no world face casts a key ray
    (the key ray's mean, the far estimate, neither), and what became of it: kept as it is,
    moved to a source that still casts the ray (an entity hit, the invalid-history frame), or
    removed with the arm. A test that compares nothing under the remaining arms leaves;
    `reading::reads_a_thin_far_walls_leak` is one to read.
  - **The walk's cost, noisy, a property:** Phase 2's batch again on both adapters (its pose
    and flags, `--entities 64`, the drawn count from the run's `entities` row logged beside):
    `off`, Phase 2's binary at the pick, the tip at the pick, interleaved three times in one
    exclusive lock hold. The tip's light pass p50 over `off`'s is not above Phase 2's binary's
    over `off`'s by more than the three `off` runs' spread (largest over smallest). A miss is
    logged and reported, with no further variant (lane rule 14).
  - **Budget, one batch at the tip, scheduled by the orchestrator:** the light pass's GPU
    scope at Phase 2's pose (`--source outdoor --time 15:00`, its eye), the spider ring at
    the frame's part cap (`--entities 64`, the drawn count logged), RTX 3080 Laptop, Floor,
    1080p, against the 4.0 ms line, with `off` read in the same batch; the figure, the ratio
    to `off` and RADV RENOIR's ratio at Portable go to `nfr` with machine and commit. The pick
    over the line with `off` under it goes to the architect, not to a tuned figure; `off`
    itself over the line is logged as the pose's, not the walk's.
  - `docs/entities.md` says an entity casts the sun's shadow and how, and under `soft` that
    the penumbra is at most one model voxel wide whatever the sun's radius; the gate tier at
    the tip, clippy, fmt, deny and the doc gates exit 0.

## Data shapes

```rust
// illustrative; Phase 4 keeps `Off` and the picked arm
pub enum EntitySunShadow { Off, Hard, Soft }
```

No new buffer or target: the factor rides a channel Phase 1 names. A new target is an
amendment with its bytes.

## Budgets

- **Section 2, the lighting line (4.0 ms) and the headroom line (entities, 2.6 ms):** the walk
  runs at each sunlit world cube face while an entity is drawn. The draft's guess (under
  0.2 ms on the RTX, most rays ending at the root box) did not hold: Phase 2 read `hard` 0.33
  to 0.60 ms and `soft` 0.60 to 1.16 ms over `off` with the part cap full, half the sunlit
  rays entering the root box (the readings log). Phase 4 reads the absolute figure at the
  tip against the line, at the part cap, and RADV RENOIR at Portable as a ratio only.
- **Section 3 (VRAM):** none expected; zero bytes is Phase 1's code fact to confirm.
- A frame with no entity: unchanged, by the pipeline count.

## Risks & open questions

- **A spread crowd.** 64 entities across the view make the root box span most sun rays; the
  tree's inner boxes then do the culling. If Phase 2's ratio at 64 is large, the lever is the
  ray's length cap and a tighter tree, not a different mechanism.
- **Thin parts at the half lighting tier.** A leg a voxel wide may alias when the edge is
  computed at half resolution. Plan 0136 moves lighting to full resolution; the window is
  read on the tier that is the default at that date, and the log names it.
- **Two softnesses at one edge.** A tree's shadow comes from the horizon, the entity's from
  the walk. The window compares them side by side.
- **The spiders move in jerks** (backlog, 2026-12-12). It makes a moving edge harder to
  judge; the window notes it and does not wait for a fix.
- **FSR 2's history** under a moving shadow: `entity_fresh` exists for this; Phase 1 confirms
  it marks these pixels.
- Determinism: render only, nothing in `svet-world` or `svet-entity`. Threading: none. GPU
  features: none new; the walk is the one the list lights' shadow rays already run.

## What this plan does NOT do

- An entity's shade of the sky's light (a dark patch under a body in shade or under cloud):
  the sky term never sees an entity. A later entities plan.
- A shadow on a far-field face or past the key ray's length cap.
- Change the world's key sources (the horizon, the record) or an entity hit's own key ray.
- Smooth the spiders' movement, or the rings of dark dots on grass slopes: backlog entries of
  2026-12-12.
- Entity shadows from more lights than the list lights and the sun.

## What this removes

`KeyFar::Ray` (Plan 0133 kept it for this plan's question): the arm, the `--key-far ray`
value, its HUD word, the world face's key ray in `shade.wgsl` where no other arm reaches it,
and the tests that exist to bar or read that arm; a row the settings walk finds live only
under it goes by Plan 0133's rule. The unpicked edge arm. Phase 1's pixel counts stay only as
a `reading` test. Lines are counted at the close by `scripts/loc.mjs`.

**Knob growth:** one `Lighting` field (`entity_sun_shadow`), one settings row
(`lighting.entity_sun_shadow`), one fly-through flag (`--entity-sun-shadow`), net, with
`off` and the picked arm after Phase 4 (owner answer 4 (a): on in every profile). One enum arm of `KeyFar` leaves.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-12 | owner | all | Approved as drafted. Q1 (a): the entity-only walk toward the sun (ADR-0117). Q2 (a): both edges go to the window and the owner picks. Q3 (a): `KeyFar::Ray` leaves in Phase 4. Q4 (a): one row stays, `off` or on, on in every profile; the knob-growth line (one `Lighting` field, one row, one flag) raises the caps in `scripts/budgets.json`. |
| 2026-12-13 | architect | 4 | Taken on the recommendation, orchestrator, 2026-12-13: the budget is read at the part cap (`--entities 64` cannot draw 64 spiders) at Phase 2's pose; the sun's walk gets a first-hit exit before the bar is read, with an interleaved property bar; the `soft` bar is the edge as built; `gpu_sun`'s `frame` call sites are read with `KeyFar::Ray`'s removal; the phase is ordered to close by 2026-12-15. The horizon skip, the length cap and the wider penumbra go to the backlog. No bar loosens, the 4.0 ms line stands. |

## Implementation log

> Written by `dev`: one row per phase as its commit lands, then the close block. Readings,
> lists and resume notes go to [`docs/plans/logs/0140.md`](../logs/0140.md).

| phase | owner | state | commit |
|---|---|---|---|
| 1: The reading and the reference test | dev | done | f8eae8d3 |
| 2: The two edges behind one setting | dev | done | 351a72dc |
| 3: The owner's window | human | done 2026-12-13, window 0140a: the pick is `hard` ("no meaningful difference between soft and hard, use what is cheaper"; "overall good"); the low sun not judged | the readings log |
| 4: The pick is the default; the rest leaves | dev | done: step 1 in 437c5591, `KeyFar::Ray` out in c965f299 (a checkpoint), the settings walk's fix, the budget batch and the docs in 075f11de | 075f11de |

### Notes

- **The tree against the draft.** The plan was drafted before Plan 0133 merged; nothing it
  names is gone. `Params::lighting2`'s shader constants come from `src/frame/compose.rs`,
  which `Files touched` does not list.
- **Phase 1, deviations.** The pixel counts come from a `reading` test that rebuilds the
  fly-through's scene, not from the fly-through. The timing batch's "64 entities" draws 36
  spiders (the 512-part cap). The reference test's passing run was taken on a tree that held
  Phase 2's changes (the readings log says why).
- **Phase 2, files outside the list** (same crates): `shaders/common.wgsl` (the `KEY_ENTITY`
  tag beside `KEY_COVER`), `src/frame/compose.rs` (the two shader constants),
  `src/frame/settings/tests.rs`, `apps/flythrough/src/cli/tests/outdoor.rs`,
  `src/run/hud_live_tests.rs` and `tests/menu.rs` (the tables that list every row, entry and
  key). `inert.rs` and `encode.rs`, which the list names, are untouched: no inert row (the
  settings walk draws an entity and finds the row live under the defaults), no new pipeline,
  target or binding.
- **Phase 2, deviations.** The key is `O`, a new row of the shortcut table. The lighting row
  and the banner name the arm only when it is not the default, as `key cover` does. Under
  `KeyCover::Ray` the factor multiplies the near cover's answer in the light pass instead of
  riding its own tag. Under `KeyFar::Ray` the row changes nothing (the key ray meets the
  entities). The soft edge's penumbra is at most one of the part's voxels wide and lies
  outside the silhouette. "The pixel counts again as walked" is Phase 1's count over 4 (the
  half tier), not a second count.
- **Phase 2, readings against the plan's guess.** The walk's cost at 36 drawn spiders on the
  RTX is over the guess of 0.2 ms under both arms; the tables are in the readings log.
- **For Phase 4, noticed and not acted on.** `--entities 64` draws 36 spiders, so the budget
  line's "64 spiders" cannot be drawn as written. The default light pass with entities drawn
  reads 2.6 to 2.9 ms at 36 spiders at this pose before the walk. The levers not built are
  listed in the readings log. Plan 0133's close review asked that `gpu_sun`'s 39 `frame` call
  sites be read when `KeyFar::Ray` is touched: Phase 2 did not touch the arm; it is Phase 4's.
- **A fact the plan's premises miss.** The fly-through's sun has a 3 degree angular radius
  (`--sun-radius`), not the real quarter degree the plan's "1 cm per metre" comes from.
- **Phase 4, files outside the list** (same crates): `apps/flythrough/src/run/still.rs`,
  `src/hud/modes/sky_words.rs`, `src/cli/tests/outdoor.rs`, `tests/menu.rs`,
  `tests/gpu_outdoor.rs` with `gpu_outdoor/far_return.rs`, `tests/gpu_wobble.rs` with
  `tests/support/wobble.rs`, `tests/gpu_entities/sun.rs` (new: the sun shadow tests, moved out
  of `gpu_entities.rs` for the file-size gate), `crates/svet-render/src/frame/compose.rs`,
  `src/frame/settings/tests.rs`, `src/bake/queue/split_tests/keys.rs`. `docs/consumer-guide.md`
  is untouched (it names neither arm).
- **Phase 4, deviations.** The reference test reads the fourth frame after a history reset
  and keeps `LightHooks::key_no_jitter` for the first frame's ray. The moved test's move is 8
  voxels in one frame, the still cube 16 voxels up the sun and 4 aside. `shade.wgsl`'s key ray
  at a world cube face stays (an invalid-history frame, a sky-change frame and `key far baked`
  with the approach penumbra still reach it), and `LIGHTING_KEY_BAKED` stays as a bit that is
  now always set. The `key_history`, `penumbra` and `key_cap` rows stay. The property batch's
  `off` arm was Phase 2's binary, not the tip's; the budget batch reads the tip's own `off`.
- **Phase 4, the settings walk.** It failed on c965f299: `lighting.key_far` changes no pixel
  at its test value (`baked`, the one value left beside the default). The row is added to the
  walk's `INERT` as `Why::Queue`: the record's key visibility is baked only under `baked`, by
  the live queue's re-bake, which the walk does not run. `lighting.penumbra`'s `live_under`
  in `inert.rs` is key far baked with the far normal off (it was `key far ray`); under key
  far baked alone the walk's frame holds no near cube face and the row changes no pixel
  there. No test in the gate shows `lighting.key_far` changing the image through the walk.
- **Phase 4, the budget batch.** Read loaded (1-minute load 2.8 to 17.4) with the CPU capped
  at 3.30 GHz at every stamp: indicative. `--entities 64` draws 36 spiders (the part cap).
- **Phase 4, what no bar reads after the arm left.** The disc penumbra's width from a cast
  ray, `key_cap` on a cast ray, and a tree shadow's travel by the ray; the tests removed with
  the arm are listed in the readings log, a row a test.
- **Phase 4, noticed and not acted on.** On a frame whose history is invalid (the first
  frame, a resize, `reset_history`) a near cube face casts the key ray, runs no entities' walk
  and shows the far estimate: an entity's sun shadow is absent there for that one frame. Read
  from the code, not from a run.

### Close triggers

- **What shipped:** feature. An entity casts a hard sun shadow on a world cube face under
  every `KeyFar` value, by an entity-only walk in the light pass that leaves at its first hit;
  `KeyFar::Ray` and the `soft` edge are removed.
- **Public API changed:** added `svet_render::settings::EntitySunShadow` (`Off`, `Hard`),
  `Lighting::entity_sun_shadow`, the settings row `lighting.entity_sun_shadow`, the
  fly-through's `--entity-sun-shadow off|hard` and its key `O`. Removed `KeyFar::Ray` and
  `--key-far ray` (`CHANGELOG.md`). Shader interface: `Params::lighting2` bit 14 (the row on),
  the `KEY_ENTITY` tag in `common.wgsl`; no new target, buffer or binding.
- **Budget readings:** `docs/nfr.md` section 2's lighting row and
  `docs/nfr/02-frame-budget.md`, "The entities' sun shadow in the light pass". The light
  pass's GPU p50, `--source outdoor --time 15:00 --entities 64` (36 spiders drawn, the part
  cap), 1920x1080, `c965f299`'s code, one exclusive perf lock hold an adapter, `off` and
  `hard` alternated three rounds, 2026-12-13, ROG Zephyrus G15 GA503QS; the CPU capped at
  3.30 GHz at every stamp, the 1-minute load 2.8 to 17.4: indicative. RTX 3080 Laptop at
  Floor: `hard` 3.527, 3.042, 3.260 ms against `off` 3.186, 2.694, 2.978 (1.107, 1.129,
  1.095), all under the 4.0 ms line. RADV RENOIR at Portable: `hard` 9.940, 9.973, 9.910 ms
  against `off` 8.282, 7.995, 8.059 (1.200, 1.247, 1.230). The property batch of step 2 (the
  tip against Phase 2's binary) is in the readings log. VRAM: no new allocation. Knobs by
  `check-budgets.mjs`: flags 208 of 208, settings rows 93 of 93, `Lighting` fields 37 of 37,
  `AutoExposure` fields 11 of 11. Net lines not read (`scripts/loc.mjs` is the close's).
- **Gate at the tip** (`075f11de`'s tree, four lanes open, `lane-run.sh 4 6G`):
  `cargo nextest run --workspace --profile quick --no-fail-fast`: 1662 run, 1641 passed, 21
  failed, all of `svet-script-wasm` for guests not built in this worktree; after
  `scripts/build-guests.sh`, `cargo nextest run -p svet-script-wasm --profile quick`: 27 run,
  27 passed. `cargo test --doc --workspace`: exit 0. `cargo clippy --workspace --all-targets
  --features flythrough/wasm,flythrough/profiler,flythrough/far-read -- -D warnings`: exit 0.
  `cargo fmt --all --check`: exit 0. `cargo deny check`: exit 0. `node scripts/ci-cheap.mjs`:
  20 of 20. The phase's gpu binaries on lavapipe (`lane-check.sh 4 6G
  gpu_sun,gpu_entities,gpu_settings_rows,gpu_outdoor,gpu_wobble`, on `c965f299`): 61 run, 61
  passed. The settings walk alone on lavapipe with the phase's fix: 1 run, 1 passed. Not run:
  the gate tier and the sole pass (the close review's). `rg -nw "KeyFar::Ray" crates apps`:
  nothing.
- **Outstanding `human` phases:** none. The low sun was not judged at window 0140a.

## Followups

- `docs/backlog.md`, "Plan 0140's leftovers (close review, 2026-12-13)": the one frame without
  the shadow after a history reset, the always-set `LIGHTING_KEY_BAKED`, what no bar reads,
  the arms that expire, the quiet re-read of the budget, the low sun.
- `docs/backlog.md`, "The sun walk's levers not taken, and the light pass's cost with
  entities".

## Owner questions

Answered by the owner at approval, 2026-12-12: **1 (a), 2 (a), 3 (a), 4 (a)**, each the
recommended answer. The knob-growth line is approved with them.

1. **How does an entity shadow the ground under the default key?** (a) The light pass walks
   the entities alone toward the sun at each sunlit world face and multiplies the key light by
   the result: no world ray, no random number, no history, nothing new in VRAM (ADR-0117).
   (b) A shadow map of the entities drawn from the sun each frame: a cheap filtered lookup, a
   new pass and target, edges that can crawl as an entity moves. (c) Entities stamped into the
   column horizon each frame: one source for trees and entities, but it cannot hold the gap
   under a body on legs. **Recommended: (a).**
2. **Which edges go to the window?** (a) Both: the hard silhouette and the sun disc's
   penumbra; you pick by eye and the other leaves. (b) The penumbra alone; the hard arm is
   never built. **Recommended: (a)**: nature's penumbra under a spider is about a centimetre,
   so the two may look alike, and the hard arm is the cheaper one.
3. **`KeyFar::Ray` once this lands.** (a) It leaves in Phase 4: its one question is answered.
   (b) It stays until the next plan in its area closes. **Recommended: (a).**
4. **The switch after the pick.** (a) One row stays, `lighting.entity_sun_shadow` `off` or
   on, on in every profile: a slow adapter or a consumer can switch it off. This is the
   knob-growth line: one `Lighting` field, one row, one flag. (b) No row: always on, the
   field, row and flag leave in Phase 4 and the knob growth is none. **Recommended: (a).**
