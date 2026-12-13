# 0133: The removals: the light history, the field look, the unread GPU work, the bake slice as three numbers

> **Status:** done (2026-12-13): the removals landed with no default pixel moved; the far rest keeps the light history and `KeyFar::Ray` waits for Plan 0140
> **Created:** 2026-12-04, from
> [the engine overcomplication review](../../reviews/2026-12-04-overcomplication-engine.md),
> findings 1, 2, 3 and 7, and the owner's picks of the same day: Q2 (a), Q1 (b), Q4 (a), Q7 (b).
> **Milestone:** cross-cutting (the light path and its queue; `docs/nfr.md` sections 2 and 3).
> **Related ADRs:** [ADR-0109](../../adrs/0109-the-light-pass-keeps-one-path-the-screen-history-the-field-look-and-the-per-second-bake-budget-leave-the-tree.md)
> (accepted at this close, with an Outcome), which supersedes ADR-0052 and clauses of ADR-0082, ADR-0041, ADR-0080 and ADR-0084;
> [ADR-0033](../../adrs/0033-eye-adaptation-as-an-asymmetric-two-stage-exposure-on-the-gpu.md)'s
> amendment of 2026-12-04 (Phase 7).

## TL;DR

The light pass keeps one path. Five things leave the tree: the light pass's screen history with
every arm that acts only through it, the field look (under the tag `archive/field-look`), the
per-second bake budget with its enum, and the GPU work no default pixel reads (the bake's key
rays, the re-key under a moving sun, the sky ray whose sample is dropped), and the auto
exposure's limits that partial compensation switched off (Phase 7). The image under the
defaults does not change: every default golden stays bit-identical, and that is the plan's main
bar. Since Plan 0033 the far rest reads the light history under the defaults, so the history
stays there alone, behind `light_history_far` (owner question 5 (a)). `KeyFar::Ray` stays too
(owner question 6 (a)): it is the one setting under which an entity casts a sun shadow on the
ground, until Plan 0140 draws that shadow under the defaults. The first thing seen is Phase 1's control set and the two archive tags; the first removal
is the field look in Phase 2.

## Context & problem

The review's verdict: one pattern in the light path and its queue. A new mechanism became the
default and the one it replaced stayed, switched off, with its knobs, shader code, tests and in
three places its GPU work. `temporal.wgsl` sits 3 lines under the file-size cap. The
fly-through carries a table (`apps/flythrough/src/inert.rs`) and a test
(`apps/flythrough/tests/gpu_settings_rows.rs`) whose job is to say which settings do nothing.
The owner's standing complaint is the wait for light; part of the bake's budget goes to key
words nothing reads.

Three facts the phases rest on, read in the tree on 2026-12-04 and again at `1280be35` on
2026-12-12:

- **The history is off everywhere but the far rest.** `Lighting::light_history` is false in
  every profile, and `DigHold::On` (the default) keeps no pair in a dig box. Since `65947902`
  (Plan 0033 brief 11e) `Lighting::light_history_far` is on in every profile: where the far
  normal's weight is 1 the temporal pass reprojects the light history (`light_history_at`,
  `history_agrees`, the moments, the pair's means) and `atrous.wgsl`'s `far_rest` keeps the
  spatial variance. Removing the whole path changes 11 401 default pixels of the settings
  walk; removing it off the far rest changes none. The owner's look (Phase 5) is at today's
  default image, not at a new one.
- **Entity hits still take the ray path.** They cast the key ray every frame and show the raw
  sample; FSR 2 alone averages it. With the field look gone they are the only such hits.
- **A dig's held record is told apart by the absence of `KEY_BAKED`** and a bit of the first
  key word (`bake::DIG_HELD`, `pair.wgsl` `store_dig_held`, `bake/record.rs`). Once the key
  bake is gated, every record under the defaults lacks `KEY_BAKED`, so the first key word must
  be zero wherever no dig marked it.

Drift in the review: it counts `gradient.wgsl` (64 lines) under the field look. That file is
the lamp's gradient pass (A-SVGF). Whether it goes is Phase 6's rule, not Phase 2's.

## Decision

Remove, do not gate, wherever the reader is gone. Gate where a reader stays as a named arm
(`key far baked`, owner question 2). ADR-0109 records the alternatives: the history kept as one
comparison lever, the field look frozen or brought level, the per-second arm kept, the held
mark moved to a bit of its own.

**The rule for "acts only through the history"** (Phase 6, mechanical). With `light_history`
gone, `dig_hold` fixed at `on` and the field look gone, a settings row is removed when the
settings walk (`gpu_settings_rows`, its rig extended with a sunlit entity) finds no arrangement
of the remaining rows under which it changes a pixel. A function, target or pass is removed
when no caller is left. A row that still changes a pixel stays only with the question it
answers written in its doc line (owner question 1 covers the rows that act on entity hits
alone).

## Order

- **After Plan 0124 merges.** It is rewriting the no-record sky arms in `pair.wgsl` and
  `temporal.wgsl`. Phase 6 reads 0124's picks first: `lighting.no_record_hold`'s `seeded` arm
  is "today's ray", which goes with the sky ray, so that row keeps `held` alone and goes. If
  0124's window picked `seeded` for a reason the ray carries, stop and tell the architect.
- **Before Plan 0131's Phase 2** (owner question 3). 0131's Phase 1 is readings and can run
  beside. Its read helper then goes into a `temporal.wgsl` about a third smaller. This plan
  keeps the block head's `LANDED_AT` word and its stamp, which 0131 builds on (`FADE_AT`,
  `FADE_FROM`, `FADE_CHAIN` after it), and removes only `source_faded`, its reader. 0131's
  "key re-bake" refade case and its `gpu_sun` bar `a_key_rebakes_landing_at_the_far_is_one_fade`
  then exist under `key far baked` alone; 0131 is re-read once at this plan's merge.
- **Phase 3 before Plan 0129's Phase 2**, which moves the queue's step and drain into
  `svet-runtime`: it should move three numbers, not five knobs.
- **Beside Plan 0132.** Phase 2 touches `gpu_world/` (the band slots); it starts once 0132's
  Phase 3 (the mirror on its cursor) is on main, or rebases on it.
- **Phase 7 after the exposure chore merges** (branch `chore-exposure-strength`: the strength
  0.5, the limits off by default, its goldens re-blessed). Phase 7 touches no file the light
  phases do but `frame/encode.rs`; it can run any time after Phase 1 once the chore is in the
  lane. A Phase 1 that ran before the chore re-hashes the goldens the chore re-blessed and
  lists them in the log.
- **Phase 7 does not wait for Phase 5's window**: the exposure's limits share nothing with
  the history but `frame/encode.rs`. Phase 8 does wait: its counts, its `rg` over `docs/`,
  its readings and the tip's gate are of the tree after Phase 6.
- **Before Plan 0140** (an entity's sun shadow on the ground under the defaults). 0140 works
  in `shade.wgsl`'s key path after Phase 6 has left it, and decides `KeyFar::Ray` at its own
  close.
- **It takes no slot ahead of Plan 0033.** 0033's brief 0 waits on 0132, not on this plan.
  Pace: seven dev phases at the lanes' measured 20 to 55 minutes each, plus one window.

## Implementation phases

Every bar here is exact unless marked **noisy**. A noisy bar is a ratio against a control run
in the same batch, under the perf lock and `quiet-gate.sh`, with the control run twice to give
the batch's own spread. GPU binaries per phase: `test-changed.mjs --profile gpu --binaries`
with the names the phase gives.

### Phase 1: the tags and the control set
- **Owner skill:** dev
- **What:** Two local tags on the commit the lane starts from, `archive/field-look` and
  `archive/light-history` (the project's `archive/*` convention; pushed when the owner pushes).
  The control set every later phase compares against, written to `docs/plans/logs/0133.md`.
- **Files touched:** `docs/plans/logs/0133.md`; `apps/flythrough/tests/gpu_settings_rows.rs`
  and its support rig (a sunlit entity joins the walk's scene).
- **Done when:**
  - The log holds: the list of goldens rendered under the defaults (every file under
    `apps/flythrough/tests/golden/` and `crates/svet-render/tests/golden/`, less
    `look_contour.png`) with a hash each; the lockstep queue's store hash on the bake tests'
    fixed rigs under each profile; `node scripts/loc.mjs`'s totals line; the counts of
    `RenderSettings::FIELDS` rows and of fly-through flags (`flythrough --help`).
  - The settings walk passes with the entity in its scene (lavapipe, a guess of 5 to 9 s for
    the binary's added renders; soak-marked if a test passes 10 s).
  - **Timing control (noisy, a reading):** two `--profiler-dump` runs each of the outdoor
    forest at 15:00 with the day cycle on and of the hills at noon, RTX 3080 Laptop, 1080p:
    the light pass's GPU scope, the bake thread's key scopes, and frames from start to "no
    chunk in view waits".

### Phase 2: the field look leaves the tree
- **Owner skill:** dev
- **What:** `NormalMode::Contour`, `field.rs`, `field.wgsl`, `field_walk.wgsl`, the mirror's
  band slots and `GpuWorld::with_field_surface`, `build.field_surface`, `field_split`,
  `look.tuning.face_mix`, the hit record's field bit and every `rec.field` clause, `--look`'s
  field value and `--face-mix`, `gpu_look_field`, `look_contour.png`. `Trilinear8` and
  `Gradient27` stay: they are shading normals on the cube hit, and the far normal reads the
  second.
- **Files touched:** `crates/svet-render/src/{field.rs,lib.rs,settings.rs,test_support.rs}`,
  `src/frame/{settings.rs,compose.rs,encode.rs,apply.rs,state.rs,marcher.rs,pipelines.rs}`,
  `src/gpu_world/{mod.rs,slot.rs,window.rs,image.rs,budget.rs,stage.rs}`,
  `src/shaders/{field.wgsl,field_walk.wgsl,hitrec.wgsl,sky_light.wgsl,temporal.wgsl,shade.wgsl}`,
  `apps/flythrough/src/{look.rs,inert.rs,scene.rs,setup.rs,hud/modes.rs}`, `src/cli/`,
  `src/run/`, `apps/flythrough/tests/{gpu_look_field.rs,gpu_look.rs,gpu_level_mirror.rs,gpu_settings_rows.rs,support/}`,
  the examples that name the field, `docs/flythrough.md`, `docs/consumer-guide.md` if it
  names it.
- **Done when:**
  - Every golden of Phase 1's list is bit-identical (binaries `gpu_golden`, `gpu_look`,
    `gpu_castle_golden`, `gpu_level_mirror`, `gpu_settings_rows`).
  - The mirror's slot image for the tests' fixed worlds is byte-identical to Phase 1's (a
    mirror without band slots was already the default); `gpu_level_mirror`'s assertions on it
    hold unchanged.
  - `rg -n "Contour|field_surface|field_split|face_mix|FIELD_WGSL|FIELD_WALK_WGSL|rec\.field" crates apps`
    finds nothing.
  - `git show archive/field-look:crates/svet-render/src/field.rs` prints the file.

### Phase 3: the bake slice is three numbers
- **Owner skill:** dev
- **What:** One struct on `QueueSettings`, `Slice { waiting_ms, landed_ms, dig_extra_ms }`,
  one row `bake.slice` and one flag `--bake-slice WAITING,LANDED,DIG`. `Budget`, its
  per-second arm and parser, `Drain` and its `None` case, `bake.budget`, `bake.drain`,
  `bake.edit_ms`, `bake.ring1_stretch`, `--bake-budget`, `--bake-drain`, `--edit-ms` and
  `--bake-ring1-stretch` go. The ring-1 stretch is the constant 1.5. `SampleCost` and
  `DigCost` stay untouched.
- **Files touched:** `crates/svet-render/src/bake/budget.rs`, `src/bake/queue/{mod.rs,tiers.rs,step.rs,digs.rs}`,
  `src/settings.rs` (the rows, the profiles, Portable's doc line), `apps/flythrough/src/cli/`,
  `src/run/queue.rs`, `src/hud/`, the tests and scripts that pass the old flags,
  `docs/flythrough.md`.
- **Done when:**
  - `the_slice_is_three_numbers` (CPU, under 1 s): Floor, Performance, High and Rich read
    1.5 while a chunk in view waits and 1.0 once none does; Portable reads 6.0 and 1.0; with a
    dig waiting each grows by 3.0 (4.5 and 4.0; 9.0 and 4.0). These are today's effective
    values (the review's table; `dev` confirms how the dig's extra composes with the landed
    slice in today's code and keeps it, stating it).
  - The lockstep queue's store hashes of Phase 1 are unchanged under every profile.
  - Every caller that set a budget over its drain, or `drain: None`, is listed in the log with
    the `waiting_ms` it now sets; none is left implicit.
  - `rg -n "PerSecond|bake-budget|bake-drain|ring1_stretch|edit_ms" crates apps scripts` finds
    nothing but the constant's definition.

### Phase 4: the unread GPU work is gated
- **Owner skill:** dev
- **What:** The bake draws key rays, and the queue re-keys under a moving sun, only while
  `key far baked` is the setting (owner question 2 may remove both instead). A record baked
  without key rays holds zero key words. Switching `key far baked` on marks every full block
  for a key-only job through the re-key's own path. The light pass casts a sky ray only where
  its sample is shown: where a pixel reads the light history (under the defaults the far rest
  and an entity hit) or under `dig hold rays`.
- **Files touched:** `crates/svet-render/src/bake/{job_loop.rs,record.rs,held.rs}`,
  `src/bake/queue/keys.rs`, `src/frame/baked.rs`, `src/shaders/{bake.wgsl,shade.wgsl}`,
  `crates/svet-render/tests/gpu_sun*`, `apps/flythrough/tests/{gpu_bake_tiers.rs,gpu_queue_reach.rs}`.
- **Done when:**
  - `a_column_bake_draws_no_key_ray` (CPU, lockstep, under 1 s): under `key far column` a far
    tier job of 256 samples a direction plans 256 and no key ray, where the control plans
    256 + 64; under `key far baked` it plans 320 as today.
  - `a_moving_sun_opens_no_key_job_under_column` (CPU, under 1 s): a sun turned 30 degrees in
    1-degree steps, from elevation 10 to 40, opens 0 key-only jobs under `key far column` and
    8 under `key far baked` (asserted equal): `key_turned` re-keys when the angle to the
    packed stamp is strictly over the 3-degree step, so the re-keys fall at 14, 17, 20, 24,
    27, 30, 34 and 38 degrees.
  - **The held mark.** `an_unkeyed_record_is_not_held` (CPU, under 1 s): every record a
    non-dig job writes with key rays gated has `KEY_BAKED` clear and
    `record[KEY_WORD] & DIG_HELD == 0`, and the record's held read (`bake/record.rs`) returns
    none for each face. The existing held tests (`bake/held/tests.rs`, the dig tests of
    `gpu_queue_reach`) pass with their assertions unchanged under both key settings.
  - Every golden of Phase 1's list is bit-identical. The store hashes that move are listed in
    the log, each with the reason "key words zero", and re-blessed; a hash that moves in any
    other word is a fault.
  - **Noisy, readings against Phase 1's control:** the bake thread's key scopes read zero
    samples under the defaults; frames to "no chunk in view waits" and the light pass's GPU
    scope as ratios to the control, beside the control's own run-to-run ratio. No threshold:
    a ratio over 1 by more than the control's spread goes to the architect.

### Phase 5: the owner's look at an entity's sun shadow
- **Owner skill:** human
- **What:** One window on Linux, the outdoor scene with a walking entity in sunlight and one
  at a shadow's edge, under the defaults (no light history near), the camera free. The
  question is only whether the entity's sun shadow, one raw key sample a frame under FSR 2,
  shows grain. `light history on` is on its key for comparison, for the last time.
- **Done when:** the owner's words are in the log, and owner question 1's branch is named.

### Phase 6: the light history and its arms leave the tree
- **Owner skill:** dev
- **Owner question 5 is answered (a): the history leaves everywhere but the far rest, and no
  default pixel moves.** The phase waits on Phase 5's window alone. What is live under the
  defaults at `1280be35` (the walk with its sunlit entity, the log's Phase 1):
  `lighting.light_history_far` 11 401 pixels (the far rest), `lighting.sky_rays` 862 (an
  entity hit casts and shows its own sky ray) and `lighting.entity_light` 44.
  - `Lighting::light_history` goes. `light_history_far` is the history's one switch, kept as
    a row with its question in its doc line ("does the far rest need the history under Plan
    0136's filter"). The walk applies the Decision's rule with that row on and off: a
    function, target or row the far rest reaches stays.
  - `sky_rays` stays by the same rule, its question owner question 1's.
  - **`KeyFar::Ray` stays (owner question 6 (a), 2026-12-12).** Under `key far column` and
    `key far baked` a world face casts no key ray on a frame with a valid history, so no
    entity shadows the ground; `key far ray` is the one setting that draws that shadow (the
    log's shadow section). The arm, its `--key-far ray` value and its HUD mode stay, the
    arm's doc line naming its question: "does an entity cast a sun shadow on the ground
    under the defaults (Plan 0140)". The walk's arrangements include `key_far = ray`: a row
    that changes a pixel only under it stays with the same question in its doc line, and the
    log lists each such row.
- **What:** `Lighting::light_history` and, wherever the far rest does not reach it, the
  reprojection it gates
  (`temporal.wgsl`'s history block, `history_agrees`, `count_rejection`, the pair's means,
  `pair_step`, `no_ray_fade`, `key_mean`, `source_faded`, `in_dig_hold`, `light_history_at`),
  the sky ray, `DigHold::Rays` and `Off`,
  `DigEstimate::Surface`, and every row, flag, HUD mode, target and test the Decision's rule
  removes. Expected to go by that rule (the walk decides, the log lists what it found):
  `light_history`, `far_light_wide`, `sky_history`, `key_history`, `key_far_mix`, `landing_fade`, `source_fade`, `sky_bounce`, `sky_down_skip`,
  `column_wait`, `dig_hold`, `dig_estimate`, `candidates` if still `Why::Open`, and the
  history's hooks. Undecided until the walk: `history` (`HistoryKill`), the gradient pass,
  the moments and the previous-frame targets; `penumbra`, `key_cap` and `key_cover`, which may
  act on entity hits. The entity's key ray stays as it is.
- **Files touched:** `crates/svet-render/src/shaders/{temporal.wgsl,pair.wgsl,atrous.wgsl,sky_light.wgsl,shade.wgsl}`
  (and `gradient.wgsl` if the rule takes it), `src/frame/{settings.rs,settings/,encode.rs,targets.rs,compose.rs,pipelines.rs}`,
  `src/settings.rs`, `src/bake/{held.rs,writes.rs}` (the `Surface` branches; `LANDED_AT`'s
  stamp stays), `apps/flythrough/src/{inert.rs,toggles.rs,hud/modes.rs}`, `src/cli/`, the test
  files whose helpers set `light_history: true` (`gpu_sun`, `gpu_sun/history.rs`,
  `gpu_wobble`, `gpu_outdoor`, `gpu_lights`, `gpu_dynamic_lights`, `gpu_exposure`),
  `docs/flythrough.md`.
- **Done when:**
  - Every golden of Phase 1's list is bit-identical. The one cause a golden may move by is a
    random sequence's draw order at pixels that still draw (entity hits, emissive
    candidates); the log names each such golden and its pixels' class, and it is re-blessed
    only under owner question 4. Any other change is a fault.
  - A test that asserted a rule of the image under the defaults keeps its assertion
    unchanged. A test that existed to compare the history against no history, or to bar an
    arm that left, is deleted; the log lists every deleted test by name with which of the two
    it was. A test of the default image that merely set `light_history: true` in a shared
    helper is re-run without it and kept.
  - `INERT_WHEN` holds no row whose reason is `light_history` off or the field look; the
    settings walk passes; no row is `Why::Open`.
  - Each row that stays under `lighting.*` and is not at the same value in every test names,
    in its doc line, the question it answers.
  - `rg -nw "light_history" crates apps` finds nothing. Each name of
    `key_mean|pair_step|no_ray_fade|history_agrees|source_faded|in_dig_hold` that still
    matches is listed in the log with its caller at the far rest; one with no such caller is
    a fault.
  - `node scripts/check-file-size.mjs` passes with `temporal.wgsl` at its new length, stated
    in the log.
  - **VRAM (exact):** the frame targets freed, by name, format and bytes at 1080p output at
    scale 1.5, summed in the log from the targets' own sizes. The sum may be zero (a guess:
    the far rest keeps the previous-frame targets); the log then names each target's reader.

### Phase 7: the exposure's limits leave the tree
- **Owner skill:** dev
- **What:** The mechanisms the chore's defaults switched off go: the sky anchor with its
  share, floor, read-back, tau and lift, highlight protection with its pull bound, and the
  per-scene ceilings. The key, the pivot and its sunlit ground, the strength, `min`, `max`
  (+4 EV everywhere), the time constants and the rate cap stay.
- **Files touched:** `crates/svet-render/src/exposure.rs`,
  `src/exposure/{around.rs,highlight.rs,tests.rs}`, `src/shaders/exposure.wgsl`,
  `src/frame/{encode.rs,mod.rs}`, `src/bake/mod.rs` (the read-back's hook),
  `src/layout_tests.rs`, `crates/svet-render/tests/gpu_exposure.rs`,
  `apps/flythrough/src/cli/{mod.rs,outdoor.rs,settings.rs}` and `src/cli/tests/`,
  `src/hud/modes/exposure.rs`, `apps/flythrough/tests/gpu_exposure.rs`, `docs/flythrough.md`.
- **Done when:**
  - **The premise, read first.** On the lane's tree `AutoExposure::default()` and every
    fly-through start have the strength 0.5, no sky anchor, highlight protection off and
    `max` 16. A default or a scene that still switches one of them on stops the phase and
    goes to the architect; nothing that acts under a default is removed here.
  - Every golden is bit-identical to the chore's re-blessed set (binaries `gpu_exposure` of
    both packages, `gpu_golden`, `gpu_castle_golden`, `gpu_outdoor`, `gpu_settings_rows`).
  - **`AutoExposure` has 11 fields, from the chore's 18** (exact): `sky_anchor_ev`,
    `sky_anchor_share`, `sky_anchor_floor`, `sky_around_tau`, `sky_anchor_lift`,
    `highlight_percentile` and `highlight_max_pull_ev` are gone. `check-budgets.mjs` reads 11.
  - **Seven fly-through flags are gone** (exact, against the count before the phase):
    `--sky-anchor`, `--sky-anchor-share`, `--sky-anchor-floor`, `--sky-anchor-lift`,
    `--exposure-highlight`, `--exposure-highlight-pull`, `--exposure-max`. The cave's and the
    outdoor's own ceiling constants go with the last.
  - `ExposureUniform`, `ExposureState` and `ExposureReadout` lose the words only the removed
    mechanisms wrote or read; `layout_tests` states the new sizes, and the exposure pass maps
    no read-back of the baked sky under the camera.
  - The tests of the strength, the pivot with and without a sky, the `[min, max]` clamp, the
    time constants and the rate cap keep their assertions unchanged. A test that barred a
    removed mechanism is deleted and listed in the log by name. No test is added (no GPU wall
    time grows).
  - `rg -n "sky_anchor|sky_around|highlight_percentile|highlight_max_pull|ExposureHighlight|ceiling_target|step_ceiling|release_top|floor_term|CAVE_EXPOSURE_MAX_EV|CAVE_HIGHLIGHT_PULL_EV" crates apps`
    finds nothing.

### Phase 8: the readings, the docs and the tip
- **Owner skill:** dev
- **What:** The after readings against Phase 1's control, the docs that named what left, and
  the gate at the tip.
- **Files touched:** `docs/plans/logs/0133.md`, `docs/nfr.md` with `docs/nfr/02-frame-budget.md`
  and `docs/nfr/03-memory.md`, `docs/flythrough.md`, `docs/consumer-guide.md`,
  `docs/development.md`, `CHANGELOG.md` (the removed public names), `docs/images/shots.json`
  if a shot used a removed flag.
- **Done when:**
  - The log's "What this removed" table fills this plan's estimates with counts:
    `scripts/loc.mjs` totals before and after (code, tests, WGSL), `RenderSettings::FIELDS`
    rows, fly-through flags, test count from the gate log. A net figure above the low end of
    an estimate's range (less removed than expected) is stated with what stayed and why.
  - **Noisy:** the light pass's GPU scope and frames to "no chunk in view waits" on Phase 1's
    two scenes, as ratios to a control re-run in the same batch from `archive/light-history`.
    Written to `nfr` with machine and commit as readings, not as a new line.
  - `rg` over `docs/` (less `adrs/`, `plans/done/`, `plans/logs/`, `reviews/`) finds no
    removed flag or row named as current.
  - `docs/flythrough.md` names `light_history_far` as the history's one switch with its
    question, and the "What this removed" table has a row for what the far rest kept (owner
    question 5 (a)): the functions, targets and rows by name, from Phase 6's list.
  - `docs/flythrough.md` names `--key-far ray` as the one setting under which an entity
    casts a sun shadow on the ground, with Plan 0140 as the plan that takes its question;
    the "What this removed" table has a row for what `KeyFar::Ray` kept (owner question 6
    (a)), from Phase 6's list.
  - The gate tier at the tip, clippy, fmt, deny, the doc gates, each exit 0.

## What this removes

Estimates from file sizes and the review's spans, 2026-12-04; Phase 8 replaces them with
counts. Lines are net (removed less added).

| what | estimate | from |
|---|---|---|
| WGSL | 1 750 to 1 950 lines | `field.wgsl` 485 and `field_walk.wgsl` 731 whole; about 600 of the light pass's four files (the review's estimate); the sky ray's cast; `gradient.wgsl` 64 if the rule takes it |
| Rust under `src/` | 1 500 to 2 500 lines | `field.rs` 333; the band slots in `gpu_world/` (a guess of 300 to 500); the history's fields, bits, targets and encode; `Budget` and `Drain` (about 150); the flags, toggles and HUD modes; most of `inert.rs` |
| Tests | 4 500 to 6 500 lines, 60 to 110 tests | `gpu_look_field.rs` 1 728 whole (9 tests); `gpu_sun/history.rs` 306 and `gpu_wobble/cover_arms.rs` 364 likely whole; the history arms' tests among the 129 (43 ignored) in files that set `light_history` |
| Settings rows | 18 to 24 of 99 | 13 to 18 under `lighting.*`, 3 under `bake.*` (4 become 1), `build.field_surface`, `look.tuning.face_mix`; enum arms beside (`Contour`, `DigHold`, `DigEstimate`) |
| Fly-through flags | 16 to 20 | the history's and its arms' (`--light-history`, `--sky-rays`, `--sky-history`, `--key-history`, `--key-far-mix`, `--landing-fade`, `--source-fade`, `--sky-bounce`, `--sky-down-skip`, `--column-wait`, `--dig-hold`, `--dig-estimate`), `--face-mix`, four of the five bake slice flags |
| Goldens | 1 | `look_contour.png` |
| The exposure's limits (Phase 7; sizes read on `chore-exposure-strength`, the spans are guesses) | Rust under `src/` 500 to 800 lines; WGSL 100 to 160; tests 600 to 1 000 lines, 10 to 20 tests | `exposure/around.rs` 101 and `exposure/highlight.rs` 141 whole; the ceiling's target, release, floor term and step in `exposure.rs` and `exposure.wgsl` (368 lines today); the flags and per-scene constants in `cli/outdoor.rs`; the highlight and ceiling tests of `gpu_exposure.rs` and `exposure/tests.rs` |
| `AutoExposure` fields | 7 of 18 (to 11, exact) | the anchor's five, highlight protection's two |
| Exposure flags | 7 (exact) | the anchor's four, highlight protection's two, `--exposure-max`; no `RenderSettings::FIELDS` row falls, `lighting.exposure` is one leaf |
| GPU work | key rays (+25 % rays at the far tier, about 6 % mid, under 2 % near), the re-key every 3 degrees, one sky ray per unrecorded hit | arithmetic on the tiers; the time is unread until Phase 4 |
| VRAM | the history's previous-frame targets, if the rule frees them | a guess until Phase 6 sums them |

Under owner question 5 (a) the light pass's share of these estimates falls, by a guess to
under half: the far rest runs the same history block. Phase 8's counts say by how much.

Added: three CPU tests in Phase 4, one in Phase 3, a sunlit entity in the walk's rig; under
150 lines.

**Arms this plan touches that stay, and the question each still answers:**

- `key far baked` (if question 2 keeps it): does a baked key visibility give the mid range the
  shadow detail the column's horizon lacks (ADR-0082's third negative)? It expires at the close
  of the next plan that takes that question.
- `NormalMode::Trilinear8`: none named. It is not this plan's to remove (it is no part of the
  field look); it goes to the settings split after this plan (the review's Q9).
- The entity's key ray rows (`penumbra`, `key_cap`), if the walk keeps them: owner question 1.
- `KeyFar::Ray`, with any row the walk finds live only under it (owner question 6 (a)): does
  an entity cast a sun shadow on the ground under the defaults? Plan 0140 takes the question
  and decides the arm at its close.

## Budgets

- `docs/nfr.md` section 2, the light pass line and the bake line: expected at or under today's;
  read as ratios (Phases 4 and 8), RTX 3080 Laptop. The Radeon iGPU is not read here; the
  removal changes no default pixel there either.
- Section 3 (VRAM): the freed targets, exact, Phase 6.
- Section 7 (the gate tier's wall time): falls with the deleted tests; the tip's gate log
  gives the figure.
- `scripts/check-file-size.mjs`: `temporal.wgsl` leaves the cap's edge.
- `scripts/budgets.json`: `AutoExposure fields` reads 11 under its cap of 17, and the flags,
  WGSL and code-line counts the chore put over their caps fall back under; the close lowers
  the caps to the counts.

## Risks & open questions

- **A golden moves though no default pixel should.** A removed draw may shift a random
  sequence at entity or emissive pixels. The bar treats it as a fault until attributed.
- **The held mark.** A gated key bake that skips the write instead of writing zeros would
  leave old key bits that read as a dig's held faces. Phase 4's test asserts the zero.
- **A test of the default image leans on the history.** Some rigs set `light_history: true`
  in a shared helper for reasons since gone. Phase 6 re-runs them without it before deleting
  anything; one that fails with its assertion unchanged is a finding for the architect, not a
  test to delete.
- **`key far baked` switched on mid-run** waits for a re-bake of the key words. It is an arm
  for a reading, not a shipped mode; the HUD's mode row shows it as today.
- **Three plans in the same shaders.** The Order section is the mitigation; a lane that finds
  0131 already past its Phase 2 stops and asks.
- Determinism, threading and GPU features: no new hazard; nothing here adds a path.

## What this plan does NOT do

- The settings split into shipped settings and `debug` levers, one default for `Lighting`,
  `metering` and `output_hint` (the review's Q9): the plan after this one.
- The coarse pass (finding 5), the trees (finding 8), the mirror's two bounds (finding 9):
  their own windows and plans.
- Tune the exposure: the strength, the pivot and the ceiling stay as the chore set them. Two
  strengths about the pivot and a metered-to-target curve are ADR-0033's deferred
  alternatives. The pit-mouth look (backlog, 2026-11-27) is re-read by the owner after Phase 7,
  not fixed here.
- A steadier sun shadow for entities: a follow-up if Phase 5 sees grain (it saw none).
- An entity's sun shadow on the ground under the defaults: Plan 0140. Window 0133 found it
  missing; the base's still is byte-identical, so no phase of this plan caused it (the log's
  shadow section).
- Phase 5's other two observations, neither this plan's: the rings of dark dots on the grass
  slopes (in the base's still too) and the spiders' sporadic movement (this plan touches no
  entity code). Both are `docs/backlog.md` entries of 2026-12-12, written with Plan 0140's
  draft.
- Renaming `temporal.wgsl` or the pass once little in it is temporal.
- Removing the block head's `LANDED_AT` word (Plan 0131's) or the store's fade.

## Implementation log

> Written by `dev`: one row per phase as its commit lands, then the close block. Readings,
> lists and resume notes go to `docs/plans/logs/0133.md`.

| phase | owner | state | commit |
|---|---|---|---|
| 1: the tags and the control set | dev | done; the timing control's readings follow in the log; `sky_rays` left `INERT_WHEN` and `entity_light` the walk's `INERT` (the entity acts on both); a store-hash reading added to `gpu_bake_tiers` | 11b57408 |
| 2: the field look leaves the tree | dev | done; goldens hash-identical, the walk passes; the hit pass is one pipeline per `ENTITIES` (13 pipelines a frame, 15 before) and `frame_bytes` 48 B less, so `gpu_frame` and `gpu_entities` read the new counts; the rg's one hit is `FAR_FIELD_WGSL` (a substring; none with `-w`); field-only tests deleted, listed in the log | deedcc87 |
| 3: the bake slice is three numbers | dev | done; today's composition is the done-when's (waiting or landed, plus the dig extra); store hashes and steps equal Phase 1's under every profile; every caller's `waiting_ms` in the log; the rg finds nothing; `QueueView::interval_s` went with the per-second arm | 87074915 |
| 4: the unread GPU work is gated | dev | done (the noisy readings in the log: no ratio over the control's spread; the forest under the day cycle lands at 1456 and 1641 frames where the base never did in 3000); the moving sun's 8 key-only jobs under `key far baked` asserted equal after the amendment of 2026-12-12 (follow-up commit); the key rays and the re-key run under `key far baked` alone (`bake_key_of`); the light pass casts a sky ray only where the temporal pass reads it (`sky_sample_read`); goldens hash-identical; the 15 store hashes moved in the key words alone (log) | 3306c664 |
| 5: the owner's look at an entity's sun shadow | human | done (window 0133, 2026-12-12): light history on or off made no difference to the entity's sun shadow, no grain; question 1 (c)'s exception is not triggered, Phase 6 proceeds as amended (question 5 (a)); the owner's fault, the spiders cast no sun shadow on the ground, and two other observations are in the log | committed with this row |
| 6: the light history and its arms leave the tree | dev | done; goldens hash-identical (327 of 327 on the GPU list, the walk passes); `light_history`, `source_fade`, `dig_hold`, `dig_estimate` and `sky_down_skip` left with their flags, `FIELDS` 97 to 92 rows; `history` stays (706 and 941 pixels under a lamp turn at the far rest, 0 in the still walk: a question for the architect in the log); `key_history`, `key_cap` and `penumbra` stay live under `key far ray` alone; the names that still match and their callers at the far rest, the deleted tests by kind and the soak readings in the log; `temporal.wgsl` 1197 to 1176 lines; VRAM freed 0 B (each target's reader named) | 801b6b05 |
| 7: the exposure's limits leave the tree | dev | done; the premise held (log); `AutoExposure` 18 to 11 fields, flags 218 to 211; `ExposureState` 32 to 28 B (its `ceiling` word), `ExposureUniform` 144 to 112 B; the floor read-back went with the books' snapshot of the words under the eye; tests deleted and narrowed listed in the log; goldens hash-identical | caa3d503 |
| 8: the readings, the docs and the tip | dev | done; the removal table with counts, the docs, the changelog and the tip's checks in the log; the timing retake is 8 runs of 8 under one cap state (3.30 GHz): `gpu:light` 0.948 to 0.998 of the base (the control's own 0.955 and 0.960), the forest lands at 1558 and 1680 frames where the base does not in 3000, the hills' frames while in view waits 2.691 and 0.734 beside the control's own 3.912 (one base run read 353 with no waiting rest; the log has the series); the gate tier is the close review's (lane rule 4) | committed with this row |

### Notes

- Readings log: `docs/plans/logs/0133.md` (the drift read at the lane's start is its first section).
- Phase 1: `apps/flythrough/src/inert.rs` and `apps/flythrough/tests/gpu_bake_tiers.rs` (`reading::store_hash_by_profile`) are outside the phase's files.
- Phase 6 stopped before work: `lighting.light_history_far` is on in every profile since 65947902 (Plan 0033), so the light history acts at the far under the defaults (log, drift section).
- Phase 4 stopped one bar: `a_moving_sun_opens_no_key_job_under_column` reads 8 key-only jobs under `key far baked` over 30 degrees, not 10. `key_turned` (`bake/queue/keys.rs`, untouched) re-keys when the angle to the packed stamp is strictly over `DEFAULT_KEY_STEP` 3 degrees, so the intervals are 3 to 4 degrees (re-keys at 14, 17, 20, 24, 27, 30, 34, 38). Options: (a) the bar reads today's 8; (b) `key_turned` re-keys at each 3 degrees (a behaviour change outside this plan). Recommended (a).
- Phase 2: outside the phase's files, inside its crates: svet-render's `gpu_world/{alloc,far,feed,format}.rs`, `gpu_world/image/tests.rs`, `frame/{targets,settings/sky_light}.rs`, `settings/fields.rs`, `layout_tests.rs`, shaders `{common,composite,hit,mirror,walk}.wgsl`, `tests/{gpu_frame,gpu_mirror_alloc,gpu_mirror_budget,gpu_mirror_image,gpu_mirror_tiers}.rs` and `tests/support/mod.rs`; the fly-through's `src/{autopilot,edits,streaming}.rs`, `src/hud/banner_rows.rs`, `src/toggles/cycle.rs`, `tests/{gpu_entities,gpu_settle}.rs` and the test and example files that sized a mirror with the field. Left for later (the log lists them): `svet-runtime`'s field start-up stage, `SyncStats::pack_us`, the cracks view, `--crisp` and the seam rigs, `--band-census`.

- Phase 3: svet-runtime's edits are a mapping (Plan 0129 moved the glue there): `examples/streamed.rs` starts its queue with `Slice::DEFAULT` and no longer passes the step interval; `light.rs`'s docs say slice for budget. `StepBegin::interval_ms` stays (the fly-through's dig watch reads it). The per-second arm's one input, `QueueView::interval_s`, is removed from svet-render's public API. Outside the phase's files: svet-render's `frame/{apply,baked}.rs`, `test_support.rs`, `settings/{fields,picks,tests}.rs`, `bake/queue/{stats,tests,census_tests,books,blocked_tests,split_tests}.rs` and `split_tests/*`, `bake/pre_roll.rs` and its integration tests; the fly-through's `src/toggles{,/cycle}.rs`, `run/{keys,settle,profile,hud_feed,hud_live_tests,tests,edit,dump_black}.rs`, `run/loading/pre_roll.rs` and its tests. `bake/queue/digs.rs` needed no change.

- Phase 7: outside the phase's files, inside its crates: svet-render's `bake/{link,queue/books,queue/mod}.rs`, `bake/around.rs` (deleted), `bake/queue/split_tests/start.rs`, `frame/{baked,bake_thread,compose,readings,sky}.rs`, shaders `{common,composite,sky_irradiance}.wgsl`, `tests/gpu_frame.rs`; the fly-through's `src/{run/mod,profiler/names,hud/modes,hud/stats,hud/stats/tests,hud/modes/tests}.rs`, `examples/hero.rs` and the test files that named the anchor, the highlight, `OUTDOOR_MAX` or the 32-byte state (`gpu_beacon`, `gpu_bloom_golden`, `gpu_ore_golden`, `gpu_castle_golden`, `gpu_outdoor_golden`, `gpu_far_field/golden.rs`, `gpu_fsr2`, `gpu_wobble` and its parts, `gpu_outdoor` and its parts, `support/`). The tile's brightest-channel word in `composite.wgsl` went with highlight protection. Rigs that set the anchor explicitly (soak and readings) now run at the default exposure, not re-run (log).

- Phase 4 missed one test: `apps/flythrough/tests/gpu_bake.rs` `the_key_words_bake_identically` asserted `KEY_BAKED` on every record under the default `key far column`, where Phase 4 bakes no key words; Phase 4 ran no `gpu_bake`. Found by Phase 7's gpu run; the test now bakes under `key far baked`, the same claim (3489d510).

### Close triggers

Written at the close review (2026-12-13): `dev` left the block empty.

- **What shipped:** removals. The field look, the light history off the far rest, the budget
  enum and drain (one `bake.slice`), the key bake and re-key under `key far column` and `ray`,
  the sky ray no pixel shows, the auto exposure's limits.
- **Public API changed:** removed names only, listed in `CHANGELOG.md`'s Unreleased entry;
  added `bake::Slice`, `bake.slice`, `DEFAULT_SLICE`.
- **Budget readings:** `docs/nfr/02-frame-budget.md`, "The light pass and the landing after
  the removals": ratios under one CPU cap state on the RTX 3080 Laptop, loaded (indicative),
  tip `801b6b05` against `archive/light-history`. VRAM freed 0 B from the history, 48 B from
  the split walk. Net lines by `scripts/loc.mjs`, the tip against main `2a9c6c4c`: Rust code
  149 050 to 145 755, Rust test 124 715 to 119 753, WGSL 9 609 to 8 330. Knobs by
  `check-budgets.mjs`: flags 224 to 207, settings rows 103 to 92, `Lighting` fields 41 to 36,
  `AutoExposure` fields 18 to 11; the caps are lowered to the counts plus Plan 0140's approved
  line.
- **Gate at the tip:** the close review's run on `34090493` (main `2a9c6c4c` merged), lavapipe,
  `SVET_REQUIRE_SOFTWARE_ADAPTER=1`, shared perf lock, 4 jobs and a 6G cap (three lanes open),
  guests and binaries built before the lock: the gate tier 2042 run, 2042 passed, 322 skipped,
  1190.8 s; the sole pass over the changed crates 6 run, 6 passed, 78.3 s; clippy, fmt, deny
  and the doctests exit 0; the doc gates and `check-budgets.mjs`
  exit 0. `docs/nfr/07-startup-and-build.md` has the reading.
- **Outstanding `human` phases:** none.

### Close notes (the close review, 2026-12-13, a fresh session)

Clean: no blocker, no major. Every named test asserts its done-when; the done-whens' `rg`
lines find substrings only (`FAR_FIELD_WGSL`, `gpu_beacon`'s `floor_terms`). Settled on the
recommendation (taken on the recommendation, orchestrator, 2026-12-13):

- **The hills' pair a (2.691) is not a regression.** It is inside the control's own spread
  (3.912), the base's three readings (353, 1254, 1381) bracket the tip's (950, 1013, 1470),
  and the queue's depth reaches 0 sooner at the tip in both pairs (0.783, 0.760). The batch
  ran under the 3.30 GHz cap, so it is a ratio and no absolute.
- **`lighting.history` stays.** The still walk reads 0, but the phase's text is "a row the far
  rest reaches stays", and under a turning lamp it changes 706 and 941 pixels there. It is an
  arm with its question named, listed for the next close in the light path.

The minors, the arms that expire next and the field look's leftover readers are in
`docs/backlog.md`, "Plan 0133's leftovers".

## Followups

- `docs/backlog.md`, "Plan 0133's leftovers (close review, 2026-12-13)".
- Plan 0131 is re-read once against the smaller `temporal.wgsl` before its Phase 2.
- The settings split (the review's question 9) is ripe.

## Owner questions

1. **If Phase 5 shows grain on an entity's sun shadow.** (a) The history leaves anyway (you
   rejected it at Plan 0098's W3), the entity's key ray rows stay with the question "which
   form of an entity's sun shadow is steady", and a follow-up plan answers it; with no grain
   seen, those rows become constants at today's values. (b) Phase 6 waits until an entity
   fix lands. (c) The history stays for entity hits alone. **Recommended: (a).**
2. **`key far baked`, the one reader of the baked key words.** (a) It stays as the gated arm
   you picked, with the mid-range shadow question named above. (b) It leaves too, with the
   key bake, the re-key and `bake/queue/keys.rs`: a guess of 500 to 800 more lines removed,
   and the mid-range question answered later from the tag. **Recommended: (a)**, since the
   question is open and the arm now costs nothing while off; (b) is the cleaner tree.
3. **The order against Plan 0131.** (a) This plan after 0124 merges and before 0131's Phase 2,
   so 0131 writes its read helper once, into the smaller file. (b) After 0131 closes; this
   plan then removes around 0131's new helper. **Recommended: (a).**
4. **A golden that moves by draw order alone.** (a) Re-blessed on your eye from one sheet of
   before and after, per golden. (b) The dead draws are kept so that no golden moves.
   **Recommended: (a).**
5. **The far rest reads the light history since Plan 0033 (brief 11e, your pick by eye in
   window 0033b, on in every profile). What does Phase 6 remove?** (a) The history
   everywhere but the far rest: `light_history_far` stays as its one switch, no default pixel
   moves, and less code leaves than you approved (the far rest runs the same block). This is
   Plan 0033 answer 12's standing recommendation. (b) Phase 6 waits for Plan 0136 to close
   and is re-read once: 0136's Phase 3 reads that the far's light still flickers at rest and
   its filter cut removes `far_rest`, so what the far needs may change; Plan 0131's Phase 2
   waits with it. (c) Phase 6's history removal is dropped, this plan closes on Phases 7 and
   8 with no Phase 5 window, and the removal is a new plan after 0136. (d) The far rest
   loses the history too: 11 401 default pixels of the walk change, the far goldens are
   re-blessed, and 0033's rest bars (brief 11j) are re-read against a far with no history.
   **Recommended: (a).** **Answered (a), owner, 2026-12-12.**
6. **`KeyFar::Ray` is the only setting under which an entity casts a sun shadow on the
   ground (window 0133: the spiders cast none under the defaults, on main and before this
   plan alike). Does Phase 6 still remove it?** (a) It stays, with that question in its doc
   line, and Plan 0140 makes entities cast sun shadows under the default key setting and
   decides the arm at its close. (b) It leaves as approved, and until 0140 lands no setting
   draws that shadow. **Recommended: (a).** **Answered (a), owner, 2026-12-12.**

## Amendments

| date | who | change |
|---|---|---|
| 2026-12-04 | owner | Approved as drafted. Q1 **(c)**: if Phase 5 shows grain on an entity's sun shadow with the history off, the history stays for entity hits alone (Phase 6 then removes it for world hits only, and its entity path stays with a named question); with no grain it leaves whole. Q2 (a): `key far baked` stays, gated. Q3 (a): after 0124, before 0131's Phase 2. Q4 (a): a golden moved by draw order alone is re-blessed on the owner's eye from a before/after sheet. |
| 2026-12-04 | owner | Phase 7 added (the readings phase is now 8): the auto exposure's off limits leave the tree (the sky anchor and its fields, highlight protection, the per-scene ceilings) after the exposure chore merges, per ADR-0033's amendment; `AutoExposure` 18 to 11 fields, seven flags, the chore's re-blessed goldens unchanged. |
| 2026-12-12 | architect, taken on the recommendation, orchestrator, 2026-12-12 | Phase 4: the moving sun's bar under `key far baked` is 8 key-only jobs, not 10, the count `key_turned`'s strict comparison gives (the plan left it to `dev` to confirm); the test asserts it equal. |
| 2026-12-12 | architect | Phase 6's premise corrected to the tree: the far rest reads the light history under the defaults (Plan 0033 brief 11e), and `sky_rays` and `entity_light` are live on an entity hit, so `sky_rays` stays by the rule. Phase 6 waits on owner question 5 (new), with (a)'s narrowed shape written in the phase. Phase 7 runs before Phase 5's window; Phase 8 does not. Phase 4's sky-ray wording follows. |
| 2026-12-12 | owner | Q5 **(a)**: the history leaves everywhere but the far rest; `light_history_far` stays as its one switch and no default pixel moves. Phase 6 is the narrowed shape and waits on Phase 5's window alone; Phase 8 lists what the far rest kept. ADR-0109's Decision carries the exception. |
| 2026-12-12 | owner | Q6 **(a)**, after window 0133: Phase 6 keeps `KeyFar::Ray`, the one setting under which an entity casts a sun shadow on the ground, with its question in its doc line; Plan 0140 takes the question. Phase 8 lists what the arm kept. The TL;DR and the Order section no longer wait on question 5 (answered (a)). Phase 5's other observations (dark dots on the grass, the spiders' movement) are named as not this plan's. |
