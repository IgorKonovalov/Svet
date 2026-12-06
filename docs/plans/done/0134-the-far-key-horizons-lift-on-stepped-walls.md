# 0134: The far key horizon's lift on stepped walls

> **Status:** done (2026-12-06). Close review clean on its bars; the owner's verdict on the reported wall is pending, the distant shimmer went to 0033 brief 11b.
> **Created:** 2026-12-05
> **Milestone:** cross-cutting (the light path); found on M10's canyon
> **Related ADRs:** ADR-0079, ADR-0082, ADR-0084, ADR-0109
> **Runs:** now, on an idle lane; merges before Plan 0133's Phase 1 takes its control set

## TL;DR

Lit canyon walls that step in plan carry black lines one voxel wide, which crawl as the camera
moves. They come from the far key source (`KeyFar::Column`, the default): the column horizon
lifts the hit along the **face** normal, while the face is shaded by the **smoothed** normal, so
a one-voxel face on a stepped wall reads "under my own column" and goes black beside lit
neighbours. The fix keeps `Column` and changes how the horizon's point is lifted or how its
own-cell rule applies; two small arms are read headless first, one is kept, the other is
deleted. `KeyFar::Ray` is not brought back: Plan 0133 Phase 6 removes it as planned. The first
thing seen is Phase 1's sheet: the same canyon wall under today's lift, each arm, and the ray.

## Context & problem

- **The defect.** `column_key_visibility` (`crates/svet-render/src/shaders/key_horizon.wgsl`)
  takes `q = p + n * SEED_LIFT` (2.5 voxels) and returns 0 where `q` lies under its own map
  cell's top. The temporal pass hands it `lift_n = nf`, the axis face normal
  (`temporal.wgsl`, through `key_cover_far` in `pair.wgsl`). Where the far normal's weight is
  above 0 the key term is shaded by `rec.n`, the smoothed normal. On a wall that is diagonal
  or curved in plan, a face whose axis normal points along the wall lifts into the next step's
  cell and reads 0, while the smoothed normal says it faces the sun.
- **The evidence** (rendered, not in the repo; under
  `.claude/worktrees/chore-wall-shimmer/live/`): `canyon-static-montage.png` (17 one-setting
  arms, only `--key-far ray` clears the lines), `crop-canyon-base-vs-keyray.png` (the still
  bar), `offsets-montage.png` (the crawl over eye offsets of 0, 0.5, 1 and 3 voxels), and
  `--far-normal 0,0.001` turning the lines into broad black faces. The scripts that shot them
  are `arms.sh` and `offsets.sh` beside the images.
- **The history.** These are the own-cell parity stripes Plan 0086's call 1 lifted over
  ([its decision](0086-still-outdoor-light-baked-sky-visibility-a-long-history-solid-canopy-shadows-and-stair-history.md);
  [`logs/0100.md`](../logs/0100.md), "The lift, 2.5 voxels"). The lift covers grid-aligned walls
  and terraces. The sky term got a smoothed-normal fix for the same class (Plan 0086 Phase 13,
  `SkyNormal::Smoothed`); the key term never did. No regression commit exists.
- **Consumer need:** a stable image with no crawl (owner, 2026-11-03). No `nfr.md` budget
  line moves; see Budgets.

## Decision

Keep `KeyFar::Column` as the default and repair the horizon's read at the faces where the face
normal and the shading normal disagree. Phase 1 reads two arms and Phase 2 keeps one:

- **`shading`:** the lift runs along the shading normal `rec.n` (equal to the face normal
  where the far normal's weight is 0, so the near is untouched).
- **`wall-own`:** the own-cell rule applies only where the lift normal faces up; a wall face
  reads the march alone.

If neither clears the canyon alone, the dev reads both together as a third arm and says so in
the log. We rejected **`KeyFar::Ray` by default** because it reverses ADR-0082 (a key ray and
its grain at every far pixel, with no history to calm it) and would hold Plan 0133 Phase 6 and
ADR-0109, which remove it. We rejected **a smaller or larger `SEED_LIFT`** because
`logs/0100.md` already read lifts of 1.5 and 0.5: the lift's length trades stripes for missing
step shadows and does not address the direction.

No ADR: the rule is a mechanism inside ADR-0079's horizon and gets a code comment. If the owner
picks question 1 (b), that is a new ADR superseding ADR-0082's default and ADR-0109's clause.

## Implementation phases

### Phase 1: the arms read on the canyon and the grid rigs
- **Owner skill:** dev
- **What:** Exploration, no bars. A temporary `--key-lift face|shading|wall-own` (a
  `lighting.key_lift` row, mode shown in the window) and the same three rules in the CPU
  port `Columns::walk_at`. Read each arm on the canyon poses and on Plan 0100's rigs; build
  one sheet.
- **Files touched:** `crates/svet-render/src/shaders/{key_horizon.wgsl,pair.wgsl}`
  (`temporal.wgsl` is 3 lines under the file cap: it changes one line and does not grow),
  `crates/svet-render/src/frame/settings/sky_light.rs`, `apps/flythrough/src/cli/`,
  `apps/flythrough/src/hud/modes.rs`, `apps/flythrough/tests/support/cover.rs`,
  `apps/flythrough/tests/gpu_wobble/{cover.rs,walked.rs}`, `docs/plans/logs/0134.md`.
- **Done when:**
  - The arms are built, the window shows the mode, and `face` renders bit-identical to main
    at the canyon pose (exact: the arm is the control).
  - The log holds the canyon table: per arm (`face`, `shading`, `wall-own`, and
    `--key-far ray` as the reference), at `--source ruins --seed 1 --shot canyon` and at
    `--eye 2639.5,1106.5,580.5,45,-30.5` over eye offsets 0, 0.5, 1 and 3 voxels
    (`offsets.sh`'s poses, `--settled-start --time 12:00`, headless), the count of pixels in
    the wall crop darker than the ray arm's by more than half its luminance.
  - The log holds the grid table: per arm at `SVET_COVER=w3`, `w1`, `slot` and `terr`
    (binary `gpu_wobble`, `cover::reading::sun_under_cover`, the walked rows), the faces dark
    where the 64-ray reference is lit, and the breaks, beside three runs of `face` for the
    spread. Image and face counts, not timings; the dev box's RTX, as Plan 0100's were.
  - `live/sheet-0134.png`: the crop of `crop-canyon-base-vs-keyray.png` per arm, and one
    terrace and one grid-wall crop per arm.
  - No golden is touched.

### Phase 2: the picked arm becomes the rule
- **Owner skill:** dev
- **What:** The pick (owner question 2) becomes the horizon's one rule, with a comment that
  carries the mechanism. `--key-lift`, its row, its HUD mode and the unpicked arms leave. One
  new headless test; the moved goldens are re-blessed on lavapipe.
- **Files touched:** Phase 1's files (the setting and flag deleted),
  `crates/svet-render/tests/gpu_sun/key.rs`, the goldens that move, `docs/flythrough.md` only
  if Phase 1 touched it.
- **Done when:**
  - **New test** (binary `gpu_sun`, expected under 10 s on lavapipe, a guess; `soak` if over):
    a wall stepping one voxel across per voxel along (45 degrees in plan), the sun square on
    it and nothing between, the far normal's weight forced to 1 under `KeyFar::Column`: the
    count of sun-facing wall faces whose key visibility reads under 0.99 is 0 (exact). The
    log states the count the same test reads with the face lift, which must be above 0 (the
    test bites).
  - The existing slab test's ramp assertion and the own-cell test (a floor under a roof at a
    zenith sun stays dark) pass unchanged.
  - On `w3`, `w1`, `slot` and `terr` the faces dark where the reference is lit are no more
    than the same batch's `face` control plus the spread of its three runs (noisy; Phase 1's
    definition). No new stripe on the terrace and grid-wall crops by eye.
  - The canyon crop shows no line the ray crop does not show, by eye against
    `crop-canyon-base-vs-keyray.png`; the before and after crops are in the log's sheet.
  - Each moved golden is named in the log with its cause (far faces whose normals disagree);
    a golden that moves on a grid-aligned scene is a fault, not a re-bless.
  - `rg -n "key_lift|key-lift|KeyLift" crates apps docs/flythrough.md` finds nothing.
  - The tip: `node scripts/test-changed.mjs --profile gpu --binaries gpu_sun gpu_wobble
    gpu_outdoor`, then the gate tier, `check-budgets.mjs` and `check-file-size.mjs` at exit 0.

### Phase 3: the owner's window on the carved canyon
- **Owner skill:** human
- **What:** The owner flies the wall of the reported still
  (`--source ruins --seed 1 --canyon carved --eye 1525.3,-567.2,-88.6,190,-8`, Plan 0123's
  lane, with this fix merged in) and main's `--shot canyon`, walking and panning along it.
- **Done when:** The owner says the lines and their crawl are gone and no new stripe shows on
  the terraces nearby; or names what remains, which goes back as an amendment.

## Budgets

- **Frame time (`docs/nfr.md` section 2):** not read. Both arms keep the march's texel reads
  and loop counts; one changes a vector, the other adds one compare. If the kept rule adds a
  texture read, Phase 2 reads the temporal pass's scope in a `--profiler-dump` pair
  (`profile-top.mjs --against`) on the dev box and logs it.
- **Growth (`scripts/budgets.json`):** a guess of under 15 WGSL lines and one test of about
  60 lines net; flags and settings rows net 0 (Phase 1's row leaves in Phase 2). If the flag
  cap bites between the two commits, the dev carries the arm as a test-only hook bit instead.

## Risks & open questions

- **`shading` may bring terrace stripes back:** a diagonal lift of 2.5 voxels raises the
  point 1.77, under a cell-mate two voxels up. The `terr` row is there to catch it.
- **`wall-own` may leave the staircases** (walls stepping across and up), whose faces look up.
  The canyon table reads it; the combined arm is the answer if so.
- **`key_cover_near`** (`sky_light.wgsl`, `key_cover ray`, off by default) calls the same
  horizon with the shadow normal. It takes the same rule; its test stays as it asserts.
- **Plan 0133.** Its main bar is "every default golden bit-identical", so this plan's
  re-bless lands before 0133's Phase 1 control set, or 0133 re-takes the set (question 3).
  Phase 1 here uses `--key-far ray` as its reference, so it runs from a tree that still has
  it; nothing else here needs `Ray`, and 0133 Phase 6 does not wait.
- **The README's canyon image** may move; the close's `shoot-images.mjs --check` lists it.

## What this plan does NOT do

- No change to `SEED_LIFT`'s length, the march, the refine, or the map's cell size.
- No key-light twin of `SkyNormal::Smoothed` as a setting: one rule, no arm.
- No fix for the lift's known hole (a step under 2.5 voxels casts no far shadow;
  `logs/0100.md`), which is the heightfield's limit and stays with ADR-0084.
- Nothing on the near key path, the bake, or entities.

## What this removes

Phase 1's own rig (`--key-lift`, `lighting.key_lift`, its HUD mode, the unpicked arms and
their CPU-port branches) leaves in Phase 2. Nothing older leaves: the plan repairs a default
and replaces no mechanism. `KeyFar::Ray`, the one arm that hides the defect today, loses its
last question with this fix and leaves under Plan 0133 Phase 6, not here.

## Owner questions

1. **Direction.** (a, recommended) Keep `Column`, fix the lift, `Ray` leaves with 0133.
   (b) `KeyFar::Ray` by default: reverses ADR-0082, holds 0133 Phase 6, needs a new ADR.
2. **Who picks the arm after Phase 1.** (a, recommended) The orchestrator, from the sheet:
   the arm with no canyon line and no new grid stripe, the shorter shader on a tie; the
   owner judges it in Phase 3. (b) The owner picks from the sheet before Phase 2.
3. **Order with Plan 0133.** (a, recommended) This merges before 0133's Phase 1. (b) Beside
   it, and 0133 re-takes its control set after this merge.
4. **Phase 3's scene.** (a, recommended) The carved canyon in Plan 0123's lane, folded into
   its next window. (b) Main's `--shot canyon` alone, right after Phase 2.

**Answered 2026-12-05 (owner, at the go): (a) on all four.**

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-05 | orchestrator (owner's merge-on-recommended rule) | 2 | The new test's wall steps one voxel across per two along (`x + 2y < 97`), not 45 degrees: at 45 degrees the 2.5-voxel lift always clears the next step's cell, so the face lift reads 0 dark faces too and the test cannot bite. With the rig the rule reads 0 of 1083 and the face lift 152 (log). Owner may change. |
| 2026-12-06 | orchestrator (on the recommendation) | 3 | The owner's window showed a distant shimmer the reading traced to the shading normal under FSR 2 jitter, not the key horizon (log, "Phase 3 window verdict and reading"): 0134 closes on its bars and the shimmer goes to Plan 0033's brief 11b. Pending: the owner's word on the reported wall's lines and crawl. |

## Implementation log

> Written by `dev`: one row per phase as its commit lands, then the close block. Readings,
> attempts and resume notes go to `docs/plans/logs/0134.md`.

| phase | owner | state | commit |
|---|---|---|---|
| 1: the arms read | dev | done; readings in [`logs/0134.md`](../logs/0134.md) Phase 1; arms on `--light-hooks liftshading,liftwallown` (deviation); `face` against main not bit-identical (main against itself is not) | 26f9064e, 7b037586 |
| 2: the picked arm becomes the rule | dev | done; `wall-own` picked by the orchestrator under Q2(a); the new test's wall steps one across per two along, not 45 degrees (deviation: a 45-degree wall does not bite); no golden moved | committed with this row |
| 3: the owner's window | human | flown 2026-12-05; the distant shimmer routed to 0033 brief 11b (amendment 2026-12-06); the owner's word on the reported wall pending | ce840004 |

### Notes

### Close triggers

- **What shipped:** the far key horizon's own-cell rule applies only where the lift faces up
  (`key_horizon.wgsl`, and the CPU port in `support::cover` and `walked.rs`); one gpu_sun test.
- **Public API changed:** none.
- **Budget readings:** frame time not read (one compare added, no texel read); growth +5 WGSL
  lines, +76 test lines, flags and settings rows 0.
- **Gate at the tip:** the close review's, on the tree holding main 4efd63bb (readings log).
- **Outstanding `human` phases:** Phase 3's question on the reported wall, owed by the owner.

## Followups

- **A far wall face under an overhang now reads the march alone** (close review, minor): the
  own-cell rule no longer darkens a sun-facing wall whose lifted point sits under its own cell's
  roof (a cave mouth, an arch). The CPU port's breaks rose with it (slot 7075 to 28728 px, w1
  1410 to 2820 px; `logs/0134.md`, Phase 1's grid table), and `key_horizon.wgsl`'s comment
  ("a grid-aligned wall lifts into open air") holds only with no roof above. For the owner's
  window on the reported wall; a light leak there is a plan of its own, not a re-open.
- **The distant shimmer:** Plan 0033's brief 11b (`docs/backlog.md`, "Taken by open plans").
