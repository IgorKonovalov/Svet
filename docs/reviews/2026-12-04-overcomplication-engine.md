# Overcomplication review, 2026-12-04: engine mechanisms and their knobs

> **Written:** 2026-12-04, on main at `cd70ca4b`, in the `review-overcomplication` worktree.
> **Read-only:** no cargo, no GPU, no test run (six dev lanes held the machine). Everything here
> is from reading the code, the ADRs and `git log`. Two parallel read passes (the light path's
> live and dormant code; the streamer, the mirror and the planted content) fed it; their main
> claims were re-read by hand at the cited lines. A claim not re-read is marked *not verified*.
> **Asked for by the owner:** "any other things that we overcomplicate? I want independent
> review on overcomplication", after the auto exposure's chain met his "compensate half as
> much".
> **Lens:** mechanisms, settings, modes and arms that interact, and mechanisms added to patch
> another mechanism's side effect. Not code size or API breadth: the
> [codebase health review](2026-12-02-codebase-health.md) and the
> [API surface review](2026-12-03-api-surface-review.md) hold those.
> **What this is not:** a plan or an ADR. Every removal below is the owner's pick.

## Verdict

**The exposure is not a one-off, but the problem is narrower than "the engine is
overcomplicated". It is one pattern, in the light path and its queue: a new mechanism became
the default, and the mechanism it replaced stayed, switched off, with its knobs, its shader
code, its tests and in three places its GPU work.** The headless crates, the streamer, the
store's fade and the dig's held estimate are not part of it; their complexity is earned.

The pattern has a cause that is a standing rule: "unpicked arms that cost nothing when off stay
as render settings" (owner, 2026-11-12). The premise no longer holds. Three of the arms do cost
when off (findings 1 and 2), and the pile is large enough that the fly-through carries a table
and a test whose only job is to say which settings do nothing
(`apps/flythrough/src/inert.rs`, `apps/flythrough/tests/gpu_settings_rows.rs`).

Ranked by (player-visible benefit + maintenance saved) / risk:

| # | finding | kind | effort | confidence |
|---|---|---|---|---|
| 1 | Work done for readers that no longer exist: the bake's key rays and re-key, the light pass's sky rays | simplify | small | high |
| 2 | The light pass's screen history is off by default and about a fifth of its shaders | simplify | medium | high on the facts |
| 3 | The bake slice is five stacked knobs; `bake.budget` binds in no profile | simplify | small | high |
| 4 | The auto exposure: add the strength as a replacement, not as knob 18 | simplify | small, at one window | medium |
| 5 | A chunk's sample count is decided twice (coarse pass, tier by band) | read first | small reading | medium |
| 6 | The settings struct: 99 rows, 14 a profile varies, two sets of defaults | simplify | medium | high |
| 7 | The field look: a second surface kept alive, opt-in | owner's call | small to remove | medium |
| 8 | Content arms never picked: two tree forms, three woods modes | simplify | small | medium |
| 9 | The mirror sync is bounded by bytes and by time | read first | small | low |

## Findings

### 1. Work done for readers that no longer exist

**What.** Three pieces of GPU work run under the defaults and reach no pixel.

- **The bake's key light rays.** Every bake job draws `KEY_BAKE_RAYS` (64) key rays a brick
  direction beside its sky rays (`crates/svet-render/src/bake/record.rs:122`,
  `bake/job_loop.rs:876`). Against the tiers' 4096, 1024 and 256 samples that is under 2 %,
  about 6 % and 25 % more rays, the most at the far tier, where most chunks are. Nothing under
  `bake/` reads `key_far`: `Frame::bake_key` hands the bake the key light whatever the setting
  (`frame/baked.rs:407`).
- **The re-key under a moving sun.** `bake/queue/keys.rs` (197 lines) marks every full block
  of the store for a key-only job each time the sun turns past `key_step` (3 degrees, 10 s of
  the default day). With a day cycle running, which any game with a sky will have, the queue
  re-bakes key words for the whole store every 10 s, behind the work the player waits for.
- **The light pass's sky rays.** A sky ray is cast at every hit with no fresh record
  (`shaders/shade.wgsl:294-297`: an unbaked face, a stale dig ring, a dig box, every entity
  and field hit). With no light history its sample is dropped: `pair_step` returns the seed
  (`shaders/pair.wgsl:127-129`), because `accepted` is never true
  (`shaders/temporal.wgsl:924`, `pair.wgsl:325-331`). The fly-through's own table lists
  `lighting.sky_rays` as inert for this reason (`inert.rs:91`). The ray is still marched.

**The only reader of the stored key visibility is `store_key_cell`**
(`shaders/temporal.wgsl:325-393`), reachable under `key far baked` alone. Under the default
`key far column` every cube face reads the column map's horizon.

**How it got here.** ADR-0079 baked the key light; ADR-0082 made the column's horizon the
default; ADR-0084 wrote it down: "The key bake stays on under `key far column` though no
default pixel reads it [...] Turning it off with no reader is a question for the follow-on
plan, where `record` is picked or dropped." Plan 0104 dropped `key cover record`. The question
was not asked again. The sky ray is the same story from ADR-0070 to ADR-0082.

**Simpler.** The bake draws key rays, and the queue re-keys, only while a setting that reads
them is on (`key far baked`). The light pass casts a sky ray only where its sample can be
shown (the light history on, or `dig hold rays`).

**What it loses.** Nothing on screen under the defaults. `key far baked` switched on mid-run
would wait for a re-bake. The stored words change (zero key visibilities), so store hashes and
some bake tests re-bless. One trap: a dig's held record is told apart by the *absence* of
`KEY_BAKED` (`pair.wgsl:306`), so the flag's meaning must be kept or the held test moved to
its own bit.

**Benefit.** The owner's standing complaint is the wait for light. This is bake budget and
light-pass time returned to it. How much is a guess until read: the far tier's 25 % is
arithmetic, the re-key's share under a day cycle and the sky ray's cost are not measured.

**Effort:** small (two gates, re-blessed store hashes). **Confidence:** high that the work is
unread (ADR-0084 says so; the inert table says so); medium on the size of the gain.

### 2. The light pass's screen history is off by default and still most of its code

**What.** ADR-0082 (accepted 2026-11-24) turned the light passes' screen history off: "every
lighting pixel is computed from this frame's hit, the world's records and the sun". The
history stayed as `light history on`, and with it everything that existed to tune it:

- **Settings.** Of `Lighting`'s 40 fields (`frame/settings.rs:858`), 16 are arms of that
  path or spikes around it, all at their off value in every profile: `light_history`,
  `light_history_far`, `far_light_wide`, `sky_history`, `key_history`, `sky_rays`,
  `key_far` (`baked`, `ray`), `key_far_mix`, `penumbra` (`approach`), `key_cover` (`ray`),
  `landing_fade`, `source_fade`, `sky_bounce`, `key_cap`, `sky_down_skip`, `column_wait`,
  plus `dig_hold` (`rays`, `off`) and `dig_estimate` (`surface`). Two of them
  (`sky_down_skip`, `candidates`) are listed in the settings walk as `Why::Open`: no
  arrangement is known under which they change a pixel
  (`gpu_settings_rows.rs:84-91`).
- **Shader code.** About 350 of `temporal.wgsl`'s 1197 lines, 105 of `pair.wgsl`'s 331, 95 of
  `atrous.wgsl`'s 369 and 40 of `sky_light.wgsl`'s 187 run only under a non-default setting
  or hook: about 600 lines of the four files' 2084 (the read pass's estimate from function
  spans and callers; the reprojection block at `temporal.wgsl:924-1065` alone is 142). The
  visibility pair's two means, firefly clamp, band and seeds (`pair.wgsl:7-31`), the key
  slot's value-range tags (`pair.wgsl:52-64`) and `no_ray_fade` are computed around and never
  shown.
- **Rust.** `landed_word` plumbing for `source_fade`, `column_wait`, the
  `DigEstimate::Surface` branches in `bake/held.rs`, `DigHold::Off` and `Rays` in
  `frame/encode.rs`.
- **Tests.** The files whose helpers set `light_history: true` hold 129 tests (43 ignored);
  every change to `temporal.wgsl` keeps both paths compiling and passing.
- **A mechanism to manage the pile.** `inert.rs` marks menu entries "(inert: light history
  off)" and a `sole` test walks every row to prove it changes the image or is listed.

**How it got here.** Plans 0086, 0094, 0095, 0098, 0100 and 0105 each added an estimator or
an arm; each window picked one; the 2026-11-12 rule kept the rest. `temporal.wgsl` sits 3
lines under the file-size cap.

**Simpler.** One removal plan after the next owner window that touches light: delete the
light history and every arm that acts only through it, as Plan 0104 did for Plan 0100's arms.
Keep an arm only where the owner names the question it still answers. Going forward, an
unpicked arm lives until the *next* plan in its area closes, then goes, with its ADR's Outcome
saying where to find it in history.

**What it loses.** The ability to flip back in a window and compare, which the owner used to
diagnose the wobble (2026-11-21). The cheap way to average a noisy per-frame sample, if a
future feature wants it (ADR-0082 names this). And one thing to check before deleting:
**entity and field hits still take the old path.** They cast the key ray every frame and,
with no history, show the single raw sample (`temporal.wgsl:1166-1168`); FSR 2 is then the
only thing averaging an entity's sun shadow. That is either a visible grain on entities
nobody has reported, or fine; it needs an eye before the path they borrow is removed.

**Effort:** medium (a plan of 3 to 4 phases, goldens untouched if done right, many test files
edited). **Confidence:** high on the facts; the call is the owner's.

### 3. The bake slice is five stacked knobs, and `bake.budget` binds in no profile

**What.** How many milliseconds the queue bakes in a frame is decided by:
`bake.budget` (`frame:MS` or `second:MS,CAP`, ADR-0052), `bake.drain` (`drain_ms`, `line_ms`,
ADR-0080 rule 3), `bake.edit_ms` (ADR-0046), `bake.ring1_stretch` (Plan 0099), then the price
fit that turns the milliseconds into samples (`SampleCost`, five constants, and `DigCost`,
two classes; `bake/budget.rs:233-420`).

With a drain set the slice is `max(drain_ms, budget)` while a chunk in view waits and
`line_ms` once none does (`bake/budget.rs:167-173`, `bake/queue/tiers.rs:227-233`). Every
profile sets a drain, and in every profile the budget is at or under `drain_ms`:

| profile | `bake.budget` | `bake.drain` | slice while waiting | slice once landed |
|---|---|---|---|---|
| Floor, Performance, High, Rich | 1.5 | 1.5, 1.0 | 1.5 | 1.0 |
| Portable | 0.75 | 6.0, 1.0 | 6.0 | 1.0 |

So `bake.budget`, its `Budget` enum, the per-second arm, `--bake-slice` and `--bake-budget`
decide nothing unless a caller raises them over the drain. The Portable profile's doc line
still says "a halved bake slice" (`settings.rs:281`); its effective slice while waiting is
four times the floor's. ADR-0052's title says the budget is per second; its own Outcome kept
per frame as the default on 2026-11-12 and the per-second arm has been unpicked since.

**How it got here.** Each plan added a term on top of the last and kept the last as the base
case: 0046 the slice, 0067 the per-second form, 0096 the drain, 0099 the stretch and the
price.

**Simpler.** One struct, three numbers: milliseconds while in-view work waits, milliseconds
once landed, extra milliseconds while a dig waits. `Budget`, the per-second arm and the
`drain: None` case go. `ring1_stretch` is 1.5 in every profile and an owner's pick: a
constant.

**What it loses.** The per-second budget, which was meant to keep bake throughput level when
the frame rate drops. It lost its window once; if a slow adapter brings it back it is ten
lines. `SampleCost` and `DigCost` stay: they answer a measured fault on the slow adapter
(Plan 0099 Phases 2b and 2d) and have no knob.

**Effort:** small. **Confidence:** high (the table is arithmetic on the profiles' values).

### 4. The auto exposure: the strength should replace mechanisms, not join them

**What.** `AutoExposure` has 17 fields (`crates/svet-render/src/exposure.rs:137-208`). Nine
exist to bound how far the eye opens: `min`, `max`, `sky_anchor_ev`, `sky_anchor_share`,
`sky_anchor_floor`, `sky_around_tau`, `sky_anchor_lift`, `highlight_percentile`,
`highlight_max_pull_ev`. Two more live in the fly-through because they did not fit the
engine's defaults: a ceiling per scene (`--exposure-max`, +2 EV for the outdoor and the cave,
else +4) and the pull bound (`--exposure-highlight-pull`). The ceiling has a target, a
release toward a top, and its own rate-capped step (`ceiling`, `ceiling_target`,
`release_top`, `floor_term`, `step_ceiling`), fed by a read-back of the baked sky visibility
under the camera (`exposure/around.rs`).

**How it got here.** A patch stack in the plain sense. Full compensation over-opened shade by
day, so the sky anchor capped it (Plan 0094). The cap crushed real dark places, so it
releases by the sky in view (share). A forest floor sees little sky, so it also holds by the
sky over the floor (ADR-0081), smoothed (tau). The release over-opened a tunnel at noon, so
the lift bounds it. Bright lamps blew out, so highlight protection caps the eye; that pulled
too far near a lit wall, so the pull is bounded. Every step fixed a consequence of "the eye
compensates in full".

**The backlog's chore** (`docs/backlog.md`, "Auto exposure moves too hard") adds the owner's
strength `k` as one more setting at default 1 and keeps everything else. That is knob 18.

**Simpler.** At the same window, run one more arm: `k` with the stack off. The existing
fields already switch it off (`sky_anchor_share` 0, `sky_anchor_lift` none,
`highlight_percentile` 0), so the arm costs nothing to build. If the owner takes it, the
model is: key, pivot, strength, `min`, `max`, the three time constants, the rate cap; the
share, the floor and its read-back, the tau, the lift, the pull and the per-scene ceiling go.
The reasoning: at `k` 0.5 a place 8 EV darker than sunlit ground opens 4 EV, which is where
the anchor's ceiling sits today, so most of what the stack clamps never gets asked for.

**What it loses.** The stack tells "dark place by day" from "night"; a single strength does
not, so it needs a pivot when there is no sun (a fixed key is the obvious one). A lamp close to a wall may still blow out without the highlight cap;
that is the arm most likely to stay. The pit-mouth complaint (backlog, 2026-11-27) is the
test.

**Effort:** small (one extra arm at a window already owed; the removal is a chore after the
pick). **Confidence:** medium: the arithmetic says the clamps go slack at 0.5, only the
window says whether the picture holds.

**Correction (2026-12-04, from the chore's log):** `sky_anchor_share` 0 does not switch the
stack off, it holds the anchor whatever is in view; the switch is `--sky-anchor none`
(`sky_anchor_ev` none), under which the share, floor, tau and lift do nothing.

### 5. A chunk's sample count is decided twice

**What.** ADR-0046's coarse pass (`bake.coarse_samples` 256, `bake.near` 2,
`bake.full_first`) and ADR-0080's tier by size on screen (`bake.tiers` 4096, 1024, 256) both
answer "how many samples does this chunk get first". They compose in `count_at`
(`bake/queue/tiers.rs:59-78`): a chunk with no block, outside the full-first shell, whose
band wants more than 256, bakes at 256 and is refined later to its tier. So every near- and
mid-band chunk past 2 chunks from the camera is baked twice, opens two jobs and lands twice
(two fades).

**Why it matters.** ADR-0080's Outcome found the RTX's bound on landing was "the queue's CPU
per job opened", not the slice. The coarse pass exists so that something lands soon. ADR-0103
(Plan 0124, in flight) gives an unbaked face a graded answer with no record, which is the
same promise from the other side.

**Simpler.** One rule: a chunk bakes once, at its band's tier. `coarse_samples`, `near` and
`full_first` go from the live queue (the pre-roll keeps its own near set).

**What it loses.** A real record 4 to 16 times sooner at mid and near range, where ADR-0103's
graded answer is cruder than 256 samples. Whether the eye prefers one later landing or two is
not known.

**Effort:** a reading, not a change: `--coarse 0` exists; Plan 0124's window can carry the
arm. **Confidence:** medium.

### 6. The settings struct: 99 rows, 14 a profile varies, two sets of defaults

**What.** `RenderSettings::FIELDS` has 99 rows (`crates/svet-render/src/settings.rs:519-`).
The profiles' table (`PROFILE_PICKS`) holds 14 of them; Performance and High differ from Floor
in the scale (and the output hint), Rich in two rows. The other 85 are one value everywhere. Of those:

- about 20 are the dormant arms of finding 2 and the queue arms of findings 3 and 5;
- 12 are `build.*`, of which no caller outside tests varies `light_chunk_cap`,
  `light_sync_samples` or `entity_pool_bytes`, and `light_samples` is documented as "a
  reading lever";
- `metering` is inert under every arrangement (`inert.rs:94-101`: the auto exposure meters
  by its own `AutoExposure::metering`, so the row is a duplicate that feeds a readout);
- `output_hint` is "a size the consumer reads; the engine never applies it".

There are also two sets of defaults. `Lighting::default()` gives a manual exposure, no lamp
bounce, `StoreRead::Face`, `LightWeights::Normal`; `RenderSettings::default()` is the Floor
profile, which overrides all four (`settings.rs:335-342`). A consumer who builds a `Lighting`
by hand gets a look no profile ships.

**How it got here.** ADR-0055 made every knob a row so a window could flip it, which worked.
Nothing takes a row out.

**Simpler.** Two tiers by name: the settings a game ships with (the 14, the look and colour
rows, the lamp, the exposure: about 30), and `debug` levers a reading uses, outside the
profile table and the settings walk. `Lighting::default()` becomes the Floor's lighting.
`metering` and `output_hint` go. Findings 1 to 5 remove another 25 or so. Plan 0071's
amendment already moves hooks under `debug`; this is the same cut one level up.

**What it loses.** The one flat list `--settings` prints. Nothing on screen.

**Effort:** medium, mostly mechanical, best after finding 2's removal so it is not done
twice. **Confidence:** high on the counts.

### 7. The field look: a second surface kept alive, opt-in

**What.** The field surface (ADR-0041, `NormalMode::Contour`) is 1613 lines of its own
(`field.rs`, `field.wgsl`, `field_walk.wgsl`, `gradient.wgsl`), a second mirror layout (band
slots, a `Rebuild` setting), `field_split`, and a `!rec.field` clause in the light path's
predicates (31 files name it). The owner made cubes the default on 2026-11-01 and the field
opt-in. The calm-light plans since (0098, 0100, 0105) moved the cube path; field hits still
take the pre-ADR-0082 ray path (finding 2).

**Simpler.** Decide. Either it is a look the first consumer may ship, in which case it is
owed the calm-light work the cubes got, or it leaves the tree (a tag keeps it).

**What it loses.** The smooth look, which was the owner's first preference ("no Lego look")
and the reason the path exists. That is why this is a question and not a recommendation.

**Effort:** small to remove, large to bring level. **Confidence:** medium.

### 8. Content arms never picked: two tree forms, three woods modes

**What.** The fly-through keeps `--tree-form classic|grown` with `classic` still the default
(`apps/flythrough/src/trees.rs:156`), `--woods first|sizes|biomes` with `first` the default,
`--trees none|sparse|forest`, and two species schemas for the grown form (`Species`, 12
fields; `Row`, 22). The engine side is one mechanism (`PlantedSource`) and is fine; `Item`'s
`rest` and `footing` are one rule ("fill the columns below the base") under two names.

**Why it matters more than its size.** This morning's soak triage has a re-planted forest as
its leading hypothesis for three red tests: goldens and rigs are pinned to whichever arm was
the default that week. Every unpicked content arm multiplies the scenes the light work is judged on.

**Simpler.** Pick the forest the engine is judged on (the owner's window), make it the
default, drop `classic` once the far copies it alone feeds have another consumer.

**What it loses.** The classic trees' cheap load in tests. **Effort:** small after the pick.
**Confidence:** medium (the read pass's facts; the default re-read by hand).

### 9. The mirror sync is bounded by bytes and by time

**What.** One chunk upload stops at `sync_budget_bytes` (2 MiB) and at `sync_budget_time`
(6 ms, ADR-0089, added "on top of" the bytes); the time budget then needed a sizing cache
with an exact re-size as its backstop. The inline packing arm stays beside the workers'
(ADR-0089 made workers the default, bytes identical).

**Simpler.** Read which bound binds in a `run.json` (`time_deferred_chunks` against the bytes
stop); drop the one that never does, and the inline arm.

**What it loses.** If the bytes go: a clock-free bound tests can rely on. That may be reason
enough to keep both. **Effort:** small. **Confidence:** low: *not verified* which binds.

## Earned complexity: leave it

- **The streamer** (`crates/svet-world/src/stream/`). Two tiers, a hysteresis, five job kinds
  in a fixed order, an incremental shift with an oracle that proves it equals the rebuild.
  Minimal for what it does. `hysteresis` is 1 everywhere and could be a constant; nothing
  else.
- **The store's fade and the dig's held record** (`FADE`, `DIG_FADE`, `bake/held.rs`). These
  are what "every change is one fade" and "no waiting" (ADR-0076 rules 3 and 6) cost once the
  screen history is gone. They are the replacement, not the leftover.
- **The column map's horizon for the key light.** One smooth source, no ray, no history: the
  simple thing, already picked.
- **The price fit in the bake** (`SampleCost`, `DigCost`). Constants, no knobs, a measured
  fault behind each.
- **The bake thread's write lists and ordering** (ADR-0083). Complicated because the frame
  must not wait on the bake; the alternative was the 15 ms step on the render thread.
- **The mirror's reservation, deferral and time budget**, and the lights buffer's allocator:
  each layer has a reading behind it (*the readings not verified here*).
- **Determinism's gates and the fixed-point edit math.** Not examined in depth; nothing seen
  that a simpler rule would replace.

Not examined: the probe volume behind the lamp's bounce (six settings for one light's
bounce; worth a look of its own), FSR 2's settings, audio, entities, the pre-roll (Plan 0124
is rewriting it).

## Owner questions

1. **The unread work (finding 1).** (a) Gate the bake's key rays, the re-key and the light
   pass's sky rays behind the settings that read them, as a chore now; (b) fold it into the
   removal plan of question 2; (c) leave it. **Recommended: (a).** It is the one finding that
   buys landing time, and it does not wait on any pick.
2. **The dormant light history (finding 2).** (a) A removal plan: the history and every arm
   that acts only through it leave the tree; (b) remove the arms but keep `light history on`
   itself as the one comparison lever; (c) keep all. **Recommended: (a), after one look at an
   entity's sun shadow with the history off**, since entities borrow that path.
3. **The standing rule of 2026-11-12** ("cheap modes stay settings"). (a) Amend: an unpicked
   arm stays until the next plan in its area closes, then is removed unless you name the
   question it still answers; (b) keep the rule as is. **Recommended: (a).**
4. **The bake slice (finding 3).** (a) Three numbers (waiting, landed, dig extra), the budget
   enum and the per-second arm removed, the stretch a constant; (b) keep. **Recommended:
   (a).**
5. **The exposure (finding 4).** At the strength's window, (a) add the arm "strength with the
   anchor's share, floor, lift and the pull off" and, if it holds, remove them; (b) the
   strength on top of today's stack, as the backlog has it. **Recommended: (a).**
6. **The coarse pass (finding 5).** (a) Carry a `--coarse 0` arm into Plan 0124's window and
   let the eye pick one landing or two; (b) leave. **Recommended: (a).**
7. **The field look (finding 7).** (a) It stays a candidate look and is owed a plan to bring
   its light level with the cubes; (b) it leaves the tree under a tag; (c) it stays as is,
   frozen. **Recommended: (b) unless the smooth look is still wanted for the first consumer;
   (c) is the costly one, because every light plan pays for it without fixing it.**
8. **The trees (finding 8).** Which forest is the one the engine is judged on: (a) grown,
   `sizes` or `biomes`, picked at a window, classic removed; (b) classic stays the default.
   **Recommended: (a).**
9. **The settings tiers (finding 6).** (a) Split shipped settings from `debug` levers after
   the removals above, one default for `Lighting`; (b) leave the flat list. **Recommended:
   (a), as a phase of the removal plan or of Plan 0071's follow-on.**

## Owner answers (2026-12-04)

The owner: "we probably should have done it sooner. More code means less performance and more
bugs. We need a rule that would prevent such situations in the future, and scheduled
independent review." The rule and the weekly review are recorded in the
[process review](2026-12-04-overcomplication-process.md)'s answers.

1. **(b)** The unread GPU work is folded into the removal plan of question 2.
2. **(a)** A full removal plan, after one look at an entity's sun shadow with the history off.
3. **(a)** Arms expire: an unpicked arm stays only until the next plan in its area closes,
   then goes unless the owner names the question it still answers. This amends the rule of
   2026-11-12.
4. **(a)** Three numbers.
5. **(a)** The "strength with the stack off" arm at the strength's window; the stack is
   removed if it holds.
6. **(a)** A `--coarse 0` arm in Plan 0124's window.
7. **(b)** The field look is removed from the tree under a git tag.
8. **(a)** The grown forest is picked at a window and classic removed, after Plan 0116's
   roots fix.
9. **(a)** Shipped settings are split from debug levers after the removals, with one
   `Lighting` default.

**What carries them.** 1, 2, 4 and 7: the removal plan, owed a draft. 3: the architect and
orchestrate skills (the close review lists the arms that expire with the close). 5: the
backlog's "Auto exposure moves too hard". 6: Plan 0124's window, owed an amendment. 8 and 9:
backlog entries of this date.
