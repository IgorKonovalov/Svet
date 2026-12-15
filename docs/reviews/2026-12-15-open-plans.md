# Open plans review: every plan in the roster, read against the tree (2026-12-15)

> **Written:** 2026-12-15 by a fresh architect reviewer, on the owner's ask at the end of the
> pause: review every open plan before more lanes start. Read at main `f014ec40`, branch
> `review-plans`. Plan 0131 is left out: a dev lane is implementing it.
> **Method:** each plan read in full with its readings log; every name a phase rests on grepped
> in the tree; owner answers read in the plans, the reviews and [`backlog.md`](../backlog.md).
> Five reading agents gathered the evidence; I re-checked in the tree each claim a verdict rests
> on (named in the sections). Nothing was built or run but `check-plan-size.mjs` and
> `check-budgets.mjs`. "A guess" marks what nobody read.
> **Judged against:** the architect skill's plan shape, lane rules, and the cuts the owner took
> in [`2026-12-14-speed.md`](2026-12-14-speed.md) and
> [`2026-12-15-velocity.md`](2026-12-15-velocity.md).
> **Changes nothing:** no plan, index or backlog line is edited here. Amendments follow the
> owner's answers.

**Verdict:** no open plan is ready as written. Two are finished in substance and should close
(0116, 0123 at Part A), one should retire (0103), five need an amendment (0073, 0082, 0084,
0110, 0127), and the rest need a redraft, most as two or three short plans. The cause is the same
everywhere: plans approved four to eight weeks ahead of their turn, then overtaken by Plans
0033, 0133, 0136, 0140 and 0142. The first owner question is therefore about the habit, not
about a plan.

## Summary

| Plan | Verdict | Reason |
|---|---|---|
| 0034 liquids | redraft, as short plans | ten phases, window at phase 9; the reflection's far field, the hit bits and the shadow absorption it assumes changed |
| 0035 aerial and clouds | close the haze half; redraft the clouds as new plans | the haze shipped 12-05 and the plan is at the 800-line cap; two cloud mechanisms are gone from the tree |
| 0036 weather | redraft at its turn, split | its owed re-read never happened; the upscaler mask, the far walk and Plan 0081's wind are gone; a column map already exists |
| 0037 night sky | redraft at its turn, split | eleven phases; the exposure model and the mask changed; only the aurora and the night light need the clouds |
| 0073 settings file | amendment (a short rewrite) | half the file is withdrawn text; the editor's join has no phase; it should follow the settings split |
| 0082 squash and stretch | amendment | sound mechanism, text a month stale: coarse parts, `--lighting` gone, files moved |
| 0084 staged structures | amendment, after question 9 | its kind-7 `IntoAir` stamp is the alternative ADR-0069 rejects; the castle already has stages; the menu page became the belt |
| 0085 entity variants and bake | redraft, in two | over two days; the runtime pool, coarse parts and the picker are missing; its stamp half waits on question 9 |
| 0090 pop counter | redraft at its turn | written against the light pass of 11-18: half tier, near history, `young` and `reset` are gone; its scenes would be born soak |
| 0103 pipeline cache | retire | the driver's cache already warms a second start; no consumer asked; nothing in the tree leaves |
| 0110 math hot paths | amendment, after question 8 | its keep bar is a RENOIR ratio per change, which the RADV rule forbids; its slot is behind four unstarted plans |
| 0116 planted content | amendment that closes it | Phase 3b sits unmerged on a branch since 12-08; the owner judged the far trees at window 0142b; Phase 6b targets a far march that no longer exists |
| 0123 terrain primitives | close at Part A; Part B a new plan | Part B's window judges a fitted fog and a fourth level that are not in the tree, and waits on a plan nobody drafted |
| 0127 tall grass | amendment: cut at its spike | phases 3 to 7 are provisional by its own header; Phase 1 holds three batches; `Leaf` and `Hang` rest on the dropped Plan 0081 |

## What every plan shares

- **The knob caps are full.** `node scripts/check-budgets.mjs`: flags 207 of 207, settings rows
  91 of 91, `Lighting` fields 37 of 37, `AutoExposure` 11 of 11. No open plan has a
  knob-growth line and only 0035 and 0123 have `## What this removes`. The four sky plans
  alone name about sixteen new flags. The removal chores (below) go first, or every approval
  is a cap raise.
- **The readings are in the old shape.** Nearly every plan reads "both adapters", three quiet
  rounds, at 1080p and FSR 2 at 1.5, inside a phase. The rules now: an ABBA ratio on a named
  scope on the RTX, RADV as one Portable night batch at the close. Floor is at ratio 2 with 8
  jitter phases and sharpness 0 (`crates/svet-render/src/settings/picks.rs:15`,
  `fsr2/settings.rs:11,31`).
- **The window is last.** 0034, 0035's clouds, 0036 and 0037 put one window after six to nine
  dev phases and then write every noisy figure as a test. The rule is one window as early as
  an arm shows, exact tests and goldens after it, noisy image numbers as readings.
- **Shared drift in the render plans.** FSR 2's light-change mask left with Plan 0142
  (`41d3ad55`); the far field is a raster no other walk takes
  (`crates/svet-render/src/shaders/far_field.wgsl:3`); the light pass's near history left with
  Plan 0133 (ADR-0109); the lighting tier and `--lighting` left with Plan 0136
  (`apps/flythrough/src/cli/flags.rs:106`); the composite binds 16 sampled textures and the
  device already raises the limit to 20 (`crates/svet-render/src/device.rs:158-162`); the
  nfr "frame ledger" rows the closes were to replace are gone.
- **The index is stale too.** The Sequence is headed "as of 2026-12-07"; 0035's row still
  queues "5f, part review, merge, 5g", all done; 0116's row says approved where the plan says
  in-progress; item 5 calls 0090 "apps only" though it touches `svet-world`, `svet-render` and
  a shader. `docs/roadmap.md:1106-1117` orders 0036 before 0037, the Sequence the reverse.

## Look track

### 0034: liquid surfaces

Not started; no liquid code exists (no `liquid` in `crates/` or `apps/`).

- **Mechanism drift, the reflection.** Phase 4 has the reflection ray take the far field so "a
  lake mirrors the cliffs" (owner answer 3). Plan 0033 closed with: "No secondary ray has a far
  field, in any profile ... Plan 0034's `Trace` sets no far-field variable"
  (`docs/plans/done/0033-far-field-clipmap-to-a-kilometre.md:521-522`). The plan's own header
  asks for a re-read of Phases 2, 4 and 5 in that case (lines 23-24). Question 2.
- **Mechanism drift, the record.** The two new flags take hit bits 10 and 11; bits 9 to 15 are
  the far record's lit value now (`crates/svet-render/src/shaders/hitrec.wgsl:26-28`).
- **Mechanism drift, absorption.** A shadow-ray absorption over `SHADOW_ABSORB` materials
  already exists in the walk and the bake (`shaders/sky_light.wgsl:44-57`, `bake.wgsl:34-44`).
  Phase 5 builds a second one and says the bake takes no liquid term.
- **Phase 7** edits `upscale.wgsl` (gone, `00b815d1`) and rests its bars on a per-pixel age the
  near light no longer keeps (not traced; a guess that the bar needs rewriting).
- **The scene exists.** The ruins lake is a translucent row "until a liquid row replaces it"
  (`apps/ruins/assets/materials.txt:19-23`) with a golden. The plan builds a new pond in the
  outdoor source and re-pins its hash.
- **Shape.** 720 lines, ten phases, a guess of five to eight lane days. Four reflection arms
  and three glint arms at one window. Phase 8 reads RADV per reflection form. Eight What
  paragraphs over the cap.
- **Order.** First on the look track; every dependency is closed. Its header's "linear M10
  order" is stale.

**Verdict: redraft as short plans.** A first plan of two days: the class, the record, Fresnel
sky, bend and absorption on the ruins lake, one window. Waves, rings and the reflection arms
are a second plan; underwater and lava a third. ADR-0029 (proposed) is refreshed against
ADR-0095 with the first.

### 0035: aerial perspective and volumetric clouds

- **Done on main:** the brief 5 set (5a `e89c4842`, 5c `a13a8219`, 5d `a4da0bc5`, 5e
  `82a478d3`, 5f `e92763a2`, the part review, the merge `792c836f`, 5g `858101c0`). The haze's
  pick moved since: the plan says 1000, the owner picked 300 on 12-06
  (`apps/flythrough/src/hud/media.rs:11`).
- **Not started:** cloud Phases 1 to 4, brief 5b, Phases 6 to 9.
- **Mechanism drift, Phase 6.** The "now-and-then pair" in the upscalers' comparison, bar 5 and
  the shadow map's second copy rest on `change_abs` and `change_rel`: no hit in the tree. The
  key multiplier goes "at the read" in `key_sample`: no such function; the key has a near ray,
  the far sun store and the record's lit bits (`shaders/temporal.wgsl:1173-1175`,
  `sun_term.wgsl:395`). Bars 3 and 4 compare an eleven-frame blend that left with ADR-0109.
- **Mechanism drift, `E_sky`.** The reduction's `+z` word now carries the exposure pivot's
  input (`shaders/sky_irradiance.wgsl:8-10`), so clouds move the exposure through it. The plan
  does not know.
- **Owed and unwritten:** the composite-slot amendment its part review asked for before
  Phase 4; a knob-growth line (four flags, four rows).
- **Shape.** Exactly 800 lines, about 330 of them the finished briefs' history. The lane's
  first commit is 12-04. Cloud work is a guess of four to six lane days. Phase 7 runs every
  update mode on both adapters.
- **Open owner input the clouds must take:** humidity as the haze's driver
  (`backlog.md`, "The haze too heavy and too near"), light shafts as an arm of the cloud
  phases ("Light shafts inside structures and through haze").

**Verdict: close it now on the haze half**, with ADR-0030 left proposed for the clouds, and
redraft the clouds as new plans After it: density and lit clouds with a window after the
first lit arm; then the amortised march and the shadow. Question 3.

### 0036: weather

Not started. Its header (line 17) owes an architect re-read against 0035 as closed.

- **Mechanism drift:** the flash in the upscaler's mask (gone); the fall map traced "through
  the far field" (a raster); the wind handed to Plan 0081's `set_detail_wind` (0081 dropped
  12-03, `docs/plans/0036-weather-rain-snow-wind-wet-surfaces-snow-cover-lightning.md:191`);
  puddles on 0034's Fresnel and the glow on 0035's clouds (neither exists).
- **Partly built elsewhere.** A column map of the highest opaque voxel per 2-voxel column,
  kept current by sync and edits and bound in every frame pass, exists
  (`crates/svet-render/src/gpu_world/columns.rs:30`, `shaders/walk.wgsl:80`). It is the fall
  map at slant 0; the plan allots 16.8 MB and a trace pass for its own. The weather haze's
  recommended form is close to the shipped mist (`shaders/composite.wgsl:265-314`).
- **Shape.** 676 lines, eight phases, a guess of four to six lane days; a mid-plan absolute
  bar ("at most 0.8 ms in all", lines 446-448); RADV runs in Phase 6; three flags and three
  rows with no growth line.
- **Order.** After 0037 by the owner's word of 11-17. Rain, snow and the fall map need nothing
  unbuilt; puddles need 0034, the glow needs the clouds.

**Verdict: redraft at its turn, as two or three plans.** Not now: a redraft written today
waits behind the water, the grass, the clouds and the night, and goes stale the same way.

### 0037: night sky

Not started.

- **Mechanism drift, exposure.** `OUTDOOR_MAX` is gone (no hit in `crates/` or `apps/`); auto
  exposure compensates partly toward a pivot that reads `E_sky`. The units paragraph (line
  47), Phase 9 bar 1 (line 486) and Phase 6 bar 6 assume the old model, and the night light
  added to `E_sky` moves the pivot.
- **Mechanism drift, Phase 7:** the mask pair, as in 0035. **Phase 2's rig** assumes 18 jitter
  phases, ratio 1.5, sharpening on and a second upscaler.
- **Dependencies by phase.** Stars, the FSR 2 measurement, the moon, the bodies and the tint
  rest on what is on main. The aurora reuses 0035's cloud march and the night light reads
  `cloud_sky`: neither exists.
- **Shape.** 731 lines, eleven phases, about 55 named tests, a guess of six to nine lane days.
  Eight of its tests are over the soak line by its own estimates, so its gate is thin. Seven
  flags. Phase 9 runs three aurora states by update mode on both adapters.

**Verdict: redraft at its turn, split.** The stars half can start on main whenever the look
track has a slot; the aurora and the night light follow the clouds. ADR-0032 (proposed) still
routes the night light through the sky ray and is redrafted with it.

### 0127: tall grass and flowers as voxels

Not started. Its names were checked and stand (drafted in Plan 0125's names).

- **Its own header cuts it:** "Phases 3 to 7 are provisional: the architect rewrites them ...
  after the Phase 2 window."
- **Phase 1 holds three batches:** arm A (a decoration rule, CPU), arm B (a new render-side
  fine grid) and a readings batch on both adapters. Nothing says how arm B's voxels are lit:
  they are in no bake, no column store and no mirror brick.
- **`Leaf` and `Hang`** (Phase 5) were drawn forms on Plan 0081's layer. 0081 is dropped and
  ADR-0063 is still proposed under it.
- **Evidence since the draft.** The owner rejected prefiltered cells and took per-voxel reads
  (Plan 0142); one-voxel blades at 30 m are the same sub-pixel case. "Rings of dark dots on
  grass slopes" is open on the same ground.
- **Shape.** Phase 1 is a guess of 1.5 to 2.5 days as written. One flag and one row in the
  spike, no growth line.

**Verdict: amendment.** The plan is Phases 1 and 2; the loser's removal moves into its close;
3 to 7 leave for a successor drafted after the window. Phase 1 splits by arm. Question 6 asks
whether arm A is shown before arm B is built.

### 0110: the math hot paths

Not started. ADR-0088 proposed.

- **The keep bar breaks two rules.** "A change is kept only if it saves at least 5 % of its
  pass or tick on the Radeon RENOIR" (line 30), a median of five runs per rewrite. The rules:
  ABBA on the changed scope; RADV never in ratio pairs. The plan's question is the RENOIR by
  design, so this is the owner's call. Question 8.
- **Name drift:** `isqrt` moved to `crates/svet-world/src/fixed.rs:38`; `Walkers::tick` to
  `apps/flythrough/src/entities/tick.rs`. The filename names an integer root the plan leaves
  alone.
- **The baseline moved.** The passes it guessed at changed (far raster in the hit pass,
  lighting at render resolution). `docs/nfr.md:48` now names the temporal pass as the RENOIR's
  dominant cost, and the backlog routes a `temporal.wgsl` perf pass and three 0.1 ms shader
  items "with Plan 0110"; none is a phase.
- **Order.** "After M10 (0033 to 0037)" now means after four unstarted plans. A `review-perf`
  worktree exists at main's tip: a perf review appears to be in flight.

**Verdict: amendment**, written after the perf review reports and question 8 is answered: the
bar, a `What this removes` and growth line (one row), Phase 4 split, the paths.

## World lane

### 0116: planted content

- **Phase 3b is done and unmerged.** Branch `plan-0116` holds `dd868251` (lay a drape only
  where it can reach the chunk) and its readings, tip `d0739644` of 12-08; the interleaved
  ratios read 43.0 and 29.6. Main's copy of the plan has no 3b row. The absolute bar (62 and
  76 ms) was left to a tip batch nobody ran; the ratio is the bar the rules ask for.
- **Phase 7's far half is answered in effect.** Window 0142b, grown woods under porous
  copies: "distant crowns look like trees"; "I can't see that trees on far land is not real
  at all" (`docs/plans/logs/0142.md:487-493`).
- **Phase 6b (far trees as cards) targets "the far march's WGSL".** The far field is a raster
  (ADR-0095). ADR-0114's Alternative E and ADR-0091's Alternative F still name the trial, so
  dropping it needs the owner's word. Question 4.
- **Phase 5's story changed under it.** Plan 0142 removed the classic trees' supplied envelope
  in the fly-through; every tree far copy is porous
  (`apps/flythrough/src/trees.rs:363`).
- **Phase 8 is the backlog's "One forest".** `TreeForm::Classic` is still the default
  (`trees.rs:168`); the owner's answer of 12-02 makes `grown` the default; three woods modes
  are unpicked and past expiry.
- **Shape.** The lane's first commit is 12-01. ADR-0091 is still "proposed, draft" with five
  phases on main.

**Verdict: amendment that closes it.** Merge main into the branch, restate 3b's bar as the
ratio read, merge. Record the far half from window 0142b. Retire 6b and Phase 6's RADV half.
Close on Phases 1 to 6 and 3b; accept ADR-0091 with an Outcome naming porous copies. Phase 8
and "One forest" become one new plan After it.

### 0123: terrain primitives

Part A is on main, reviewed clean 12-05. Part B (Phases 7 to 9, the mountains) is open.

- **Phase 8's window judges "the haze and its fitted fog"** (lines 291-299). Plan 0035's far
  fit was rejected and removed (`a13a8219`); main has haze and mist media.
- **"Plan 0033's fourth level if that plan kept it."** It did not:
  `CLIP_LEVELS: u8 = 3` (`crates/svet-world/src/clip.rs:22`).
- **Phase 8b waits on "the fifth-level plan"** (line 308). No such plan exists; the backlog's
  "A range past 1 km" replaced the idea with different arithmetic and its own first phase.
  Phase 9 starts after 8b, so the plan cannot close as written. Its own risk section names
  the lever: close at Phase 8 and hand 8b to the level plan's window.
- **Dangling input:** Phase 7 uses the erosion filter "at the canyon's picked strength"; the
  canyon's pick was the basin and no strength was picked.
- **Code waiting on Part B:** `apps/terrain/src/erosion.rs` and `bound.rs` have no caller in
  any scene (the Part A review kept them for Phase 7).
- **Not verified:** whether the far raster's column tiles and the key horizon hold 1.5 km of
  relief at all.

**Verdict: close at Part A** (accept ADR-0102 with an Outcome, read the net lines). The
mountains are a new two-day plan After it, written against three levels and the shipped
media, at most three arms a question; 8b goes to the far-range plan. Question 5.

## Tools lane

### 0073: the settings file

Not started. No loader exists (no `toml` in the workspace table).

- **The editor does not draw the field table.** The amendment of 12-11 says it does; the
  editor draws the menu's entries through `tree`
  (`apps/flythrough/src/inspect/tree.rs`, `apps/editor/src/ui/settings.rs`). The join was owed
  by whichever landed second; that is 0073, and no live phase carries it.
- **Stale rows:** Phase 4's `second:4` budget text left with Plan 0133 (`bake.slice`, three
  numbers); the HUD warning stays "until the menu opens" for a menu that is withdrawn; the
  Budgets paragraph reads a "menu closed" frame.
- **Order by its own question 2:** "a leaf renamed after files exist turns saved keys into
  warnings." The settings split renames and removes leaves; the flag-removal chore deletes
  flags Phase 1's table would map. Both go first.
- **Shape.** 356 lines, about half withdrawn text; three CPU phases, a guess of one lane day.
  Two flags, no growth line. ADR-0058 is accepted; the plan says proposed.

**Verdict: amendment, as a clean rewrite** to its three phases plus the `tree` join (or a line
that the join is out), sequenced after the split. Question 10 asks one plan or two.

### 0090: the pop counter

Not started. ADR-0076 proposed.

- **Written against 11-18's light pass.** "160 x 90 lighting pixels, FSR 2 at 1.5" (line 15):
  the lighting tier is gone. Sources `sun ray`, transitions `young` and `reset` (lines 18-19):
  the near history is gone and the key's ray form left with Plan 0140. Phase 3's `flash` on
  the dig's hold: removed by Plan 0133.
- **Its own ADR moved.** ADR-0076 gained a sixth rule on 11-20: readings on the undrained
  image as well (`docs/adrs/0076-*.md:132`). The plan counts five and drains first.
- **Plan 0131, in flight, removes the `fades` stage** its record-state read-back sits on.
- **The gate arithmetic is void.** It retires tests for headroom that are already soak, and
  reads the gate at 1107 s (line 43) against today's figure in `docs/nfr.md` section 7.
- **Born soak.** Comparable rigs at full-resolution lighting read 24 to 38 s loaded; most
  scenes would be over the 10 s line (a guess: nothing was timed). The ratchet would then run
  weekly, in a tier that is red and that the velocity review found unread.
- **Still needed?** The need is the owner's first priority, and an exact count is the kind of
  bar the new rules keep. Whether lavapipe gives the same count three times is unread; the
  plan's Phase 1 bar 2 is that question.
- **Shape.** 425 lines, six phases, a guess of three to four lane days; six What paragraphs
  over the cap; two flags and a public `svet-world` material bit with no reader.

**Verdict: redraft at its turn**, after the soak is green and Plan 0131 closes. The first plan
is the skeleton, the still scenes and the bit-stability reading, and says outright that it is
a soak-tier net. If the counts are not bit-stable it retires there. Question 11.

### 0103: the pipeline cache

Draft, parked twice. The one reading (`docs/plans/logs/0103.md`, Findings): a driver-warm
start builds pipelines in 0.36 to 0.54 s on both adapters against 35.5 to 36.7 s cold on the
RTX; the plan would gain 0.1 to 0.3 s a start. Its pick-up condition, a consumer or tester
reporting cold second starts, has no record anywhere. The backlog's start-up entry says the
cache "does not help a first start".

**Verdict: retire.** What leaves: the plan to `done/` as abandoned (Plan 0118's form), ADR-0087
marked never accepted, the roster row and the "Parked" line. No code leaves; the test hook
and `the_pipeline_cache_pays` predate it. The readings log stays, and one backlog line keeps
the trigger.

## Entities

All three were approved 11-16 and last edited at the rename of 11-24. Every prerequisite is
closed. ADR-0064, 0067, 0068 and 0069 are all proposed.

### 0082: squash and stretch

- **Coarse parts** (Plan 0083 Phase 7b, `Part.coarse` at
  `crates/svet-entity/src/model.rs:37`) postdate every formula: `part_point`, the local
  units, `PartXform::from_parts` and instance word 27 all carry `coarse`. No test covers a
  scaled coarse part.
- **`--lighting full` and `--lighting half`** (lines 116, 295) are refused flags now.
- **Paths:** `crates/svet-render/src/entities.rs` is a directory. `rig.rs` is at 1151 lines
  of a 1200 cap, with no split named.
- **Sun shadows** (ADR-0117) follow the instance transform; no done-when reads one.
- **Shape.** Three dev phases and a window, a guess of 1.5 to 2 days. Phase 3 holds the
  grammar, the slime, a golden and a two-adapter reading.

**Verdict: amendment.** Restate the formulas with `coarse` and add one coarse case; drop the
lighting flags; fix paths; name the `rig.rs` split; one sun-shadow done-when or an exclusion;
the reading as a scope ratio; split Phase 3; the removes and growth lines.

### 0084: staged structures

- **The conflict.** It adds wire kind 7 with an `IntoAir` policy (ADR-0067). ADR-0069, Plan
  0085's, rejects exactly that as its Alternative B: "A mode byte in op kind 2's payload (or a
  kind 7) ... It lost on the wire change" (`docs/adrs/0069-*.md:79-84`). Both were approved
  the same day; the Sequence builds 0085's server-side clip first and then makes it
  redundant. Question 9.
- **Placements.** A stamp past residency becomes a `Placement` applied later (ADR-0066,
  `crates/svet-world/src/stamp.rs:389-423`). Phase 1 gives the policy and region to the op
  alone; nothing says what a placement carries or what `skipped` means for it.
- **The writer.** `World::stamp` is `pub(crate)`; the entry is `WorldWriter::stamp`
  (`crates/svet-world/src/writer.rs:102`). The log format is 3, not 2.
- **Phase 2's castle item is done differently:** `apps/castle/src/parts.rs:10` has six stages
  with layers; the plan names four and a "keep" that does not exist. `VoxScene.layers` orders
  by id; the plan orders by a number in the name.
- **Phase 3's "Structures page" is the belt** now (Plan 0083's amended Phase 6), with a clear
  box stamped first: an `IntoAir` stage after an air box is unconsidered.
- **A second consumer waits:** the backlog's "A foundation under a snapped structure".

**Verdict: amendment, near a redraft of Phases 2 and 3,** once question 9 is answered.

### 0085: entity variants, holding clips, an entity stamped into the world

- **Fits still:** instance word 31 is spare and bit 1 of word 26 is free, as ADR-0068 needs.
- **Missing:** the entity pool in `crates/svet-runtime/src/entity_pool.rs` (Plan 0129), coarse
  parts in the bake and the alternates, the picker (now merged, so its row is mandatory), the
  sun-shadow path, `--lighting half` in three goldens.
- **Arms:** `Coverage`'s loser "stays a setting" (owner, 11-12) against the rule that an
  unpicked arm expires. Two flags against a full cap.
- **Shape.** 593 lines, three large dev phases, a guess of three to four lane days. Its own
  line 33 owes an architect re-read before the lane starts.

**Verdict: redraft, in two.** (a) Variants and `Playback::ended`. (b) The bake and the stamp,
after 0082 (the scale in the bake) and after question 9.

## Backlog items ripe for a plan or chore

| Item (`backlog.md` heading) | Why now | Size | Slot |
|---|---|---|---|
| Soak tests red on main | the owner ordered it first (velocity review, section 6); a `chore-soak-green` worktree exists with no commit yet | chore | before any render lane |
| The reviews' harness pass, runner library and dev chore (no entry) | not landed: no `heavy-cpu` group in `.config/nextest.toml`, no runner library | three chores | with the above |
| Reading rigs out of the default testbed | the census is done; the chore frees flag budget every plan here needs | chore | first on the tools lane |
| Shipped settings split from debug levers | ripe since Plan 0133; takes `Trilinear8` and the expired arms; precedes 0073 | one to two days | tools lane, second |
| The grown woods' light on load, with the ruins' far shading while loading | owner, 12-14: "clearly wrong on load"; breaks "no waiting for light"; the proof is specified (a strip of stills) | half-day spike, then a plan | look track, first |
| Root light fixes after the castle's window (with glass, blotches, stripes) | pick-up was Plan 0033's close; its stills predate Plan 0136 and are re-taken first | two days | look track, with the spike above |
| A stamped castle's far field | owner, 12-15, "after the pause"; cause known (`ClipFill::Unsupported` through the stamp wrapper) | one day | world lane |
| One forest: grown picked, classic removed | folds into 0116's Phase 8 successor | one window and removals | world lane |
| Leftover chores of Plans 0133, 0136, 0140 (dead readers, `LIGHTING_KEY_BAKED`, `dig_depth`) | `dig_depth` says before 0131's Phase 2 | chore | beside 0131 |
| The editor: iterate after Plan 0138 | "pick up: now"; needs a short interview; where 0073's join shows | a day a round | tools lane |

Not ripe: a range past 1 km (needs its cost reading first, and gates the mountains' 8b only);
the far's shimmer under the jitter (the owner saw none).

## Proposed Sequence

0. **Process, before any render lane** (the owner's order of 12-15): the soak-green chore,
   then the harness pass, the runner library and the dev chore.
1. **Now:** 0131 (in flight). Beside it, docs only: close 0116 (after its branch merges),
   close 0123 at Part A, close 0035 on the haze half, retire 0103.
2. **Look track (serial; one window each):** the light-on-load spike with the castle's root
   light fixes → water 1 (0034 redrafted, the ruins lake) → 0127's spike → clouds 1 → the
   stars half of 0037 → water 2, clouds 2, the aurora and night light, weather, each redrafted
   one plan ahead of its turn.
3. **World lane:** one forest (0116's successor) → the stamped castle's far field → the
   mountains (0123's successor).
4. **Tools lane:** the flag-removal chore → the settings split → 0073 → the editor's next
   round. 0090 redrafted once the soak is green and 0131 is closed.
5. **Entities:** 0082 → 0085a (variants) → 0084 → 0085b (bake and stamp).
6. **Perf:** 0110, amended from the perf review in flight; slot by question 8.

Changes from today's Sequence: the process chores and the light spike go ahead of the water;
0034, 0035, 0036 and 0037 stop being four long plans in a row; 0084 moves between the halves
of 0085; 0090 leaves the "apps only" line; 0116 and 0123 leave the roster.

## Owner questions

1. **Plans drafted far ahead go stale: redraft one plan ahead of each track's turn?** Every
   plan here approved more than two weeks before its turn needs a redraft.
   (a) **Recommended:** a track holds one ready plan and one being drafted; plans further out
   are a roster line "redraft at its turn" with their design kept as notes (0036, 0037, the
   later water and cloud plans, 0090).
   (b) Redraft all of them now, and accept a second re-read at each turn.
2. **0034's first plan and the far cliffs in the lake.**
   (a) **Recommended:** water 1 on the ruins lake (no new pond), the window after Fresnel,
   bend and absorption; a reflection shows sky past the near window, as Plan 0033 closed it;
   the cliffs' reflection is judged at that window and, if wanted, designed in water 2.
   (b) Design the far field in reflections first (the raster cannot serve a secondary ray;
   the backlog's distant-land cubemap is the nearest idea).
3. **Close 0035 on the haze half and make the clouds new plans?**
   (a) **Recommended:** yes.
   (b) Keep one plan: cut its history to the log and amend Phases 4, 6 and 7 in place.
4. **0116's Phase 6b, far trees as cards.**
   (a) **Recommended:** retire it on window 0142b's verdict; ADR-0091's Alternative F is
   closed as not tried; 0116 closes and "One forest" follows.
   (b) Keep the trial as its own plan, redesigned for the far raster.
5. **0123: close at Part A, the mountains as a new plan at three levels?**
   (a) **Recommended:** yes; `erosion.rs` and `bound.rs` stay until that plan's close and
   leave there if unused; Phase 8b goes to the far-range plan.
   (b) The same, but remove the two files now and bring them back from git if wanted.
   (c) Hold Part B until a far-range plan exists.
6. **0127: arm A before arm B?** This inverts answer Q2 (a) of 12-03, "both arms".
   (a) **Recommended:** build and show the 10 cm blades first (a decoration rule, hours); the
   5 cm fine grid is built only if the eye rejects A's width. It is a new GPU layer with an
   open lighting question.
   (b) Both arms before the window, as answered.
7. **Retire 0103?**
   (a) **Recommended:** yes, with one backlog line for its trigger.
   (b) Leave it parked.
8. **0110's judge and slot.**
   (a) **Recommended:** the RTX judges each change by an ABBA ratio on its scope; the RENOIR
   is one Portable night batch at the close, and the clock sweep stays as the plan's one
   spike run there. The slot is set when the perf review in flight reports.
   (b) An exception to the RADV rule: the RENOIR judges every change, as written.
   (c) Keep it last, after M10, unamended until then.
9. **One "only into air" stamp, or two?** ADR-0067 (Plan 0084) builds what ADR-0069 (Plan
   0085) rejects.
   (a) **Recommended:** one mechanism, 0084's stamp policy: it has two more consumers
   (generation, the foundation under a snapped structure). 0085b uses it and drops its clip;
   ADR-0069 is redrafted while proposed. Order: 0082 → 0085a → 0084 → 0085b.
   (b) Keep ADR-0069's server-side clip for the corpse and 0084's policy for stages, two
   mechanisms, today's order.
10. **The settings split and 0073.**
    (a) **Recommended:** two plans, the split first (engine, gpu tier), then the file (apps
    only) over the rows that are left.
    (b) One plan with the file as its last phases.
11. **0090.**
    (a) **Recommended:** redraft at its turn as a small soak-tier plan whose first phase reads
    whether lavapipe's counts are bit-stable, and retire it there if not.
    (b) Retire it now and rely on the stillness and flicker tests once they are green.
12. **The look track's first slot.**
    (a) **Recommended:** the light-on-load spike and the castle's root light fixes before the
    water: a stable image is the first priority, and every grown-woods window shows the fault.
    (b) Water first; the light fixes ride between look plans.

**Not verified here:** any wall time or reading; that `plan-0116` merges clean and its tests
pass on today's main; that the far raster holds 1.5 km of relief; lavapipe's run-to-run
stability for 0090; the bodies of ADR-0029, 0030, 0031, 0032, 0068 beyond the lines quoted;
what the `review-perf` and `chore-soak-green` worktrees will land.

## Owner answers (2026-12-15)

The owner took every recommendation: (a) to questions 1 to 12. Question 8's slot follows the
performance review of the same day (`2026-12-15-performance.md`), whose answers put the sky
term's perf plan and the far raster plan first on the perf line.
