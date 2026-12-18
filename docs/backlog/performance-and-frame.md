# Backlog: Performance and the frame

GPU shader, far-raster, mirror sync, bake thread, startup and unpicked-arm entries from [`../backlog.md`](../backlog.md). Cold ideas live in [`../backlog-archive.md`](../backlog-archive.md).

## Lossless GPU shader, post and far-raster cuts, plus shader `NaN` guards (owner, 2026-12-17)

Unit D of [the deep code audit](../reviews/2026-12-17-deep-audit.md) (sections 1.1, 1.2.1, 1.2.2 and
2.1, zero image change, no knob): `far_raster` sign-major face order (`3 * dir + axis`), Early-Z
(`no discard`) interior-ring pipeline sorted front-to-back and cached bind group/views;
`temporal.wgsl` sky `!rec.found` early-out, lazy `store_key_visibility` and `column_estimate`,
`Params` `StoreHead`, shared 2x2 store taps and lazy `near`/3x3 loads; `composite.wgsl`
view-precomputed `open_cam`, `FLAG_ANY_MARKS` and `rgba16float` HDR target; `mirror.wgsl`
multiply-high shard index once per brick; `fsr2` deletes dead `spd_tail`, hoists `lanczos2` `wx`
(-50M `sin()`/frame) and `rcas` exposure, and adds the 5 exposure/FSR 2 `NaN` guards; `atrous`
single `moments_pass_in` load + `var<workgroup>` tiling and `bloom_threshold` 20x20
`var<workgroup>` tiling + sampled `bloom_down`/`up`/`add`; `Store` 4 GiB cap, `[0,0]` resize clamp
and `GpuWorld` ID on `Frame`. **Pick up:** Wave 2, right after in-progress Plans 0116/0144/0145
and amended Plan 0143, before Plan 0146 and later feature plans.

## Mirror sync, light-range allocator and frame CPU stutter (owner, 2026-12-17)

Unit E of [the deep code audit](../reviews/2026-12-17-deep-audit.md) (sections 1.2.3 and 1.3, no
knob): move `Residency` `Arc::make_mut` outside `world.store.write_lock()` and feed `(loaded,
evicted)` deltas to the bake thread; replace `PoolAlloc`'s O(N) `a.free` scans with per-page
free-slot bitsets (`[u64; 32]`) for O(1) `spare_in_page`/`release_page` and contiguous page
locality; give `sync_far` its own `SyncStats` stage, store 1-bit/cell clip masks for `far_sun`
instead of full bricks, drop `m.quads.clone()`, keep a persistent sorted `dirty_columns` queue,
stack-allocate `tile_mips`, and expose O(1) `GpuWorld::far_pending()`; move `lights.rs` to
quarter-step binned Best-Fit + 1D-contiguous victim eviction + cached `ChunkLights` slices;
coalesce post-submit `device.poll`, untimed `ComputePass`es and no-op `write_far_sun`/HUD writes.
**Pick up:** after Unit D on the Perf track.

## Portable on the baseline iGPU misses its 33.3 ms line while the view loads (RENOIR, 2026-12-16)

Plan 0131's post-merge RENOIR cell (main `5988e562`, outdoor, Portable 1280 x 720 from 640 x
360, `--sun 10,180`, quiet machine): wall p50 36.84 ms while in view waits (line 33.3; the
column read 24.0 forest and 28.4 hills at `cde2e966`, 2026-11-26), 32.99 ms over the whole
path, 2,052 of 4,283 frames over 33.3 ms. The GPU frame p50 is 27.7 ms; `gpu:temporal` 7.1 ms,
`gpu:far raster` 7.6 ms and `gpu:hit` 3.6 ms carry it. No base cell was read, so the landing
fade's share of `temporal` here is unknown (its RTX cost is 0.15 ms at rest). Readings:
`docs/plans/logs/0131.md`, "RENOIR, post-merge". **What it takes:** one RENOIR bisect cell per
merge since `cde2e966` that moved `temporal` or the far raster (Plans 0136, 0137, 0142, 0131),
in a night batch, then the perf plans (0143, 0144) read their RENOIR cells against this.
**Pick up:** the next night batch; Plan 0144's close names its RENOIR effect on the far raster.

## Release `overflow-checks` in the headless crates: one reading of its cost (owner, 2026-12-15)

[the weekly review of 2026-12-15](../reviews/2026-12-15-weekly.md), finding 8, question 6 (b): the release profile sets no
`overflow-checks`, so an unchecked integer edge panics a dev build and wraps a release one.
The checked arithmetic at the wire, file and guest edge is `chore-decoders`' (question 6
(a)). **What it takes:** `overflow-checks = true` for `svet-world`, `svet-sim` and `svet-net`
in the release profile, read as ABBA pairs on the edit benches and on one fly-through run's
streaming and frame scopes; the owner picks from the ratio. **Pick up:** at the next timed
batch under the exclusive lock (it needs the GPU turn); until then no figure is claimed.

## The landing fade's code in the tap costs `gpu:temporal` 0.15 ms at rest (Plan 0131's close, 2026-12-15)

With the fade in the light pass (ADR-0108) `gpu:light` + `gpu:temporal` read +0.150 ms at a
still camera after settle and +0.225 ms at the outdoor run's end against main `51dc2fff` (RTX
3080 Laptop, Floor, 2560x1440, a loaded machine; `docs/plans/logs/0131.md`, the fix pass).
The head read is gated by the table word's `TABLE_FADING`; what is left is the fade's code in
the tap behind the flag (compiled out it read +0.085). The owner accepted it ("Accept +0.15
ms, ship"). **What it takes:** a second `temporal` pipeline (and `hit`'s glass read) with no
fade code, chosen a frame while no table word is flagged, or the branch hoisted over the whole
read; an interleaved still pair judges it. **Pick up:** with the next perf plan on the
`temporal` pass (the Denoise line of `docs/nfr.md` section 2 is missed outdoors).

## The hit pass with no far field reads over its 3.0 ms line outdoors on the RTX (2026-12-05)

Plan 0033's brief 0 read the hit pass with the far field off at 3.65 to 4.46 ms on the RTX 3080
Laptop at Floor 1920 x 1080 (vista, outside and forest, `5524ba0e`; `docs/plans/logs/0033.md`),
against section 2's "met" at 2.33 and 1.21 ms (`f8cbcb2d`, other poses). Not the far field's
cost: the near march holds it. It would take a re-read at the old poses and a profiler diff to
say whether the pass grew or the poses differ. Pick up at Plan 0129's close or Plan 0033's
brief 8b, whichever reads the hit pass first.
With the far field (Plan 0033's close, 2026-12-11): the horizon view's hit pass reads 1.16 to
1.37 times its control on the RTX, 3.22 to 3.34 ms (`e32d9012`, loaded). The far raster is 1.2
ms of it on the RTX and 6.1 ms on the RENOIR whatever the sun: vertex work on sub-pixel quads.
**The lever:** fewer quads past level 1, by merged coplanar faces or a later plan's
coarser stand-in.

## The far raster is half the RENOIR's march in the ruins at Portable (Plan 0139 Phase 1, 2026-12-13)

Main's far field, ruins at Portable (internal 853 x 480, two clip levels), the pose of Plan
0139's run 5: the GPU's march reads 29.15 ms a frame filled, `far raster` 14.11 ms of it and
`hit` 5.48 (`6a9242bf`; `docs/plans/logs/0139.md`, run 5), against the 6.1 ms the entry above
gives for the forest. The frame holds 29 to 32 ms against a 16.7 ms pace. Plan 0139 holds the
raster as a ratio to main and cuts none of it. **What it takes:** the entry above's lever
(fewer quads past level 1) read on this pose first: quads drawn a level, and the raster's time
against the count. Plan 0142's porous copies raise `far raster` 2.13 to 2.28 times at the forest's vista (both
adapters) and leave run1's level (its log, Phase 5). Plan 0144's facing direction runs
(`WHOLE_UNDER` 4096) and four indexed vertices a quad over a shared `u32` index buffer bring RTX
3080 Laptop (ROG GA503QS, Ryzen 9 5900HS, `c0d67757`, loaded: indicative) `gpu:far raster` at
1920 x 1080 to 1.958 ms at Floor forest (`gpu:hit` 0.797, GPU sum 6.71; 3 834 389, 805 154 and
856 262 quads drawn at levels 1 to 3; High forest 2.007, `hit` 2.282, GPU sum 13.56), 1.175 ms at
Floor hills (`hit` 1.447, GPU sum 6.77; 1 578 057, 820 355 and 865 202 quads) and 1.054 ms at
Floor ruins (`hit` 1.662, GPU sum 7.31; 1 149 871, 1 080 789 and 1 230 918 quads); the four
RENOIR Portable and Floor forest and ruins cells are queued in the night batch
(`docs/plans/logs/0144.md`, Phase 3). **Pick up:** with the plan that takes "A
range past 1 km", or the next budget pass on the far raster.

## The far field's column tiles are its sync's largest cost while filling (Plan 0139 Phase 6, 2026-12-13)

With the uniform chunks written free and no mesh on the render thread, `mirror sync: far columns` is the
largest self cost under `mirror sync: far field` while the far field fills in flight: 0.40 to 0.44 of it
(82 to 180 ms of 205 to 407 ms over 240 frames, RTX at Floor, the ruins), its p90 a sync 0.15 to 4.4 ms. A
fill writes 1.88 times the column tiles main's wrote (56 913 against 30 279), and 0.85 of the levels' sun-term
writes find the texel unchanged (`docs/plans/logs/0139.md`, Phases 4 and 6). **The fix:** one tile write a
column for a sync's arrivals, and no write where the column's content did not move. **When:** the next far-field
plan (Plan 0141's sun-cell phase, closed 2026-12-14, left these writes as they were).

## The start's wait for the far ground on a slow source (Plan 0139, owner answer 10, 2026-12-13)

A streamed start waits for the coarsest level's clip chunks in view (the stage `streaming the far ground`). On
the ruins that is 2.3 to 2.9 s for 11 079 chunks on the RTX at Floor: the coarse path's generation, then the
uploads (2.6 s over 78 syncs even with every chunk generated, each sync stopped by its bytes). The ruins'
first frame reads about 2.0 times main's and 2.7 times the far field off; the owner's line is 2.5 of main's
there, 1.5 elsewhere. **What brings 1.5 back:** one column read shared down a clip column in the ruins'
coarse path, and the stage's uploads in fewer, larger syncs. **When:** a far-field plan after 0141, on the
owner's word.

## The ruins' far levels fill for minutes (owner, 2026-12-15)

At the ruins' start pose each far level holds about a third of its 44 473 clip chunks 66 s
after the first frame (RTX 3080 Laptop, High, loaded, main `adf93499`;
[the light-on-load spike](../reviews/2026-12-15-light-on-load-spike.md), section 1), where the
woods' ball is whole at 36 to 50 s. Plan 0145 makes what shows meanwhile stable and leaves the
throughput. The owner: the fill's length is Plan 0141's follow-up. Levers already here: "The
full tier's queue in view order", "The far land after a jump", "The start's wait for the far
ground on a slow source", "Settled start never settles on `--source ruins`". **Pick up:** the
far-field plan after Plan 0141, with "Each far level's fill time after the first frame" as its
first reading.

## Each far level's fill time after the first frame (Plan 0033's close, 2026-12-11)

Plan 0033's close review asked for the seconds from the first frame until each level's ball is mirrored. The
log has the total only: 46 s on the RTX, 95 s on the RENOIR. Until level 3 is mirrored, the first frames show
sky past the near. **What it takes:** a per-level line beside `far field: filled N ms after the first frame`.
**When:** the first reading batch of the next far-field plan.

## Smaller far rigs under the 10 s line (Plan 0033's close, 2026-12-11)

Plan 0033's close marked 21 far tests soak (10 to 71 s alone on lavapipe). No smaller gated variant was
written, so these claims run only on the weekly soak: the ten `sun::` bars, the canyon's far field, the windows
following the focus, the bake with the far field on and off, a clip hit's store read and a still camera's far
hits. The rigs' floor sits near the line (Phase 1's plane and box with no level reads 6.7 s). **What it takes:** a
smaller scene per claim (one level, a narrower window, a lower resolution) under 10 s. **When:** the next plan
that touches `gpu_far_field`, or a chore if a soak run fails on one of them.

## A LOD chunk is a full generation, mipped: the LOD shell from the coarse path (2026-12-02)

From [the loading review](../reviews/2026-12-02-loading-and-black-trunks.md), Finding 3. Each LOD
chunk, in the ball from 16 to 24 chunks (about 40 750 of them against 17 157 full), is generated
at full detail and then mipped (`svet-world` `stream/workers.rs` `load_lod`). Under `biomes`, a
level-1 coarse chunk read 9 to 31 ms (Plan 0122's log, Phase 6) for 8 full chunks' volume,
against 5.2 to 6.3 ms a full chunk. That is a guessed 1.6x to 5x on the shell's generation.
**What it takes:** `load_lod` reads the source's `coarse_chunk` at level 1 where the source
supports it, and a test that the mips equal or bound the full chunk's within the far copies'
rule. **Pick up** with Plan 0033's render half, which owns the clip stream and the shell's future.
## The live queue's slice in a flight, read again on the stable no-record image (2026-12-02)

From [the loading review](../reviews/2026-12-02-loading-and-black-trunks.md), Finding 1. In run 2
of Plan 0122's window (loaded), flying over giants, the queue baked 19 to 39 chunks a second at
21.7 to 56.2 ms a second of bake, against a 1.5 ms slice a frame at about 66 fps. 350 to 492
chunks in view were waiting, and 1968 of 3323 steps sent nothing. **What it takes:** the same
flight read again once a face with no record shows a stable answer (Plan 0124, whose Phase 5 reads it first),
then a slice or order change only if the eye still finds the drain slow. Plan 0124 Phase 5 read
it (its log, "The flight": every in-view chunk waits on reach, 64 of 64, in both arms, about 250
chunks baked a second). **Pick up** if the owner's eye still finds the drain slow in a flight.

## A long pre-roll fills the workers' image cap, and a race in the start (2026-12-02)

After the 2026-12-02 reboot the cave's pre-roll took about 50 s of steps instead of 12, the
workers' mirror images (64 MiB cap) filled with chunks the sync did not take, and the sync packed
inline at about 2 ms each (Plan 0117's log). The switched outdoor pre-roll also has a fast and a
slow mode: the slow one re-scores the streamer's flood (17 077 chunks) every step with no time
budget (Plan 0122's log, "Close review fix pass"). **What it takes:** which chunks hold the cap,
then an eviction rule for held images with a test that a capped pool still feeds the nearest
chunks. **Pick up:** the race with the start-up plan (Plan 0124's owner answer 3 of 2026-12-04;
the split run below); the cap with the next streaming plan. Long form in the archive.
Plan 0124 Phase 5's split run (2026-12-04; profiler build, RTX, G2 cold start with the footprint,
loaded; lost the race at try 1, 17 077 resident at the first step; 217 steps, 84 chunks baked,
first frame at 101 s): over the 178 loading frames the main thread's time is the mirror sync's
`write bricks`, 15.6 s self, its `pack slot` 13.3 s at 45 146 calls a frame (p50 55.6 ms a frame,
0.96 in Plan 0122's slow dump); `open jobs` 0.2 s and `score candidates` 0.06 s (Plan 0122's
5.5 s and 3.2 s). Rows in Plan 0124's readings log, Phase 5.
Also unread: Plan 0124 Phase 1's bare-hills spike took 18 s to the first frame against 5.5 s at
the grove; the owner (2026-12-04) folds it into the start-up plan, whose architect reads it first.

## The bake thread's feed on the RTX: the step against the frame (2026-11-26)

From Plan 0099's close: the RTX at Floor feeds 0.58 to 0.61 of the drain slice a frame against
0.85, and the forest's view is final at 17.9 to 19.0 s against 10 (`docs/nfr.md` section 2).
Levers, unbuilt: a submit planned for each frame a step spans; the snapshot's sets kept between
steps; the open jobs' walks made once a step; the queue ordered by what the march touched (a
bit per chunk hit, read back a frame late; voxelbee, devlog 5). **Pick up:** as the next
bake-thread plan, starting with a reading. Long form in the archive.

## Work off the render thread: what the review of 2026-11-26 parked

From [the review](../reviews/2026-11-26-work-off-the-render-thread.md):
- **The acoustics probes on a worker** (0.74 to 1.03 ms a call at 32 sources due): when a
  consumer keeps dozens of moving sources due.
- **The tick, the logic and the movers on a tick thread** (movers +0.40 to +3.07 ms of frame
  CPU): they move together, and the loop is the consumer's; when the first consumer runs
  creatures on its server tick.
- **A scene switch joins the world's build on the render thread** (the window does not answer
  meanwhile): with a start-up plan.

## Start-up: the cold first start, the light pre-roll and the loading stutter (2026-11-16 to 2026-11-27)

- **The cold first start:** at 4 threads the RTX's first frame is 37.3 s (the two `light`
  pipelines are 37 s of 49); left: the census acted on (what a default start needs before its
  first frame), the default-off arms built behind it, why `light` costs the NVIDIA compiler
  19 s. A pipeline cache does not help a first start.
- **A pipeline cache the consumer keeps** (Plan 0103, retired unbuilt 2026-12-15, with
  ADR-0087): the driver's disk cache already warms a second start. **Pick up:** a consumer
  asks for it, or a second start is measured cold (as on 2026-11-16, NVIDIA's cache over its
  size limit).
- **Over the 3 s line** (`docs/nfr.md` section 7): the cave under `near` 4.5 s, the tunnel in
  the window 3.9 s, the hall on the RENOIR 3.5 s.
- **The loading frames stutter** near 24 fps on the cave and castle (a step of 70 to 140 ms
  against the 25 ms slice); the first near step stalls 130 to 210 ms on a cold driver cache.

**Pick up:** before the next tester archive, or when the owner asks for a faster start.

## Small residencies: a headless run at `--residency 3,4` hangs, and the pre-roll never settles at `2,3` or `4,6`

Two sightings, one inferred cause (the pre-roll's wait at a window too small to hold the chunks
it waits for): a headless fly-through with `--residency 3,4` hangs after the live queue starts and
before frame 1, on the plain cave and the outdoor alike (`docs/plans/logs/0032.md`, Phase 3;
`6,8` and `8,12` run); with `--residency 2,3` or `4,6` and `--near 0` the pre-roll runs to its
120 s cap, the camera's chunk never settled (`docs/plans/logs/0075.md`). Not bisected. **What it
takes:** a headless repro at main with the pre-roll's wait condition logged per chunk, then a fix
in that condition. **Pick up** before a consumer runs small residencies, or a test rig needs one.
## A CPU-drawn first frame before the device

Parked 2026-11-16 by the owner. The window shows a loading frame 0.3 to 0.4 s after process start
(RTX), drawn by the GPU right after the device; before it are the instance (78 to 244 ms; about
1.6 s twice on a first launch after a pause, a guess at the dGPU waking), the device and the
surface. On Wayland nothing shows until a buffer is attached, so a frame before the device needs a
CPU-filled buffer (`softbuffer`, or wl_shm and GDI by hand): a dependency and its ADR, about 100
lines in `svet-app`, read on both platforms. **Pick up** if a tester reports a blank window at
start, after a reading of how often the slow instance happens (the `start-up:` lines).

## A beam prepass, or a distance value per brick (near field)

The primary walk skips by occupancy only; there is no coarse depth prepass and no distance
field. A 1/8-resolution beam pass over the chunk, group and brick levels would start each ray
near its hit; a 3-bit Chebyshev distance per brick, mirror-side only, would lengthen the fixed
16-voxel group skip. Both pay in halls and outdoors. The raster question went to Plan 0033's
brief 0 and ADR-0095 (2026-12-01); the near field's beam stays here. **Pick up:** read the steps
view's histogram first, on the RENOIR in the forest and the hall (its hit pass read 25 to 34 ms
at Plan 0096's window).

## The shader toolchain spike: another compiler, pipeline constants, narrower targets (2026-10-31)

(1) naga's SPIR-V against `spirv-opt -O` on the hit shader (VGPRs, ms, both adapters), then
subgroups on the walk. (2) Flags fixed for a pipeline's life (`FLAG_SKIPS`, `FLAG_MASKS`,
`coarse_span`, the composite's view-mode chains, `LIGHTING_GRADIENT`) as `override` constants
(Plan 0044's `COUNT_STEPS` is the pattern). (3) `hit_pos` in `rgba32float` read by every screen
pass, FSR 2's colour input at full float, the translucent layer written on every pixel. Each
about 0.1 ms on the RTX, more on the Radeon. **Pick up:** when no lane holds the GPU, beside
Plan 0110; `flythrough --watch-shaders` (Plan 0092) is its edit loop.

## Shipped settings split from debug levers, one `Lighting` default (owner, 2026-12-04)

[Engine review](../reviews/2026-12-04-overcomplication-engine.md) finding 6, question 9 (a): the
settings struct mixes what a consumer ships with levers only a reading uses, and `Lighting`
has two sets of defaults. **What it takes:** a `debug` group the profiles do not vary and the
consumer guide does not list, and one default. **Pick up:** after the removal plan (the
review's questions 1, 2, 4 and 7) closes, as its last phase or Plan 0071's follow-on, so the
split is made over the rows that are left. **2026-12-13:** the removal plan, 0133, is closed;
this is ripe. The arms no default uses no longer wait for it: the next entry dates them.

## Unpicked arms, each with the date it leaves by (owner, 2026-12-15)

[the weekly review of 2026-12-15](../reviews/2026-12-15-weekly.md), finding 2, question 2 (a): "expires at the next close in its area" removed nothing in
four closes, so each arm has a date. **An arm below leaves at the first close in its area
after its date**, in a chore on the closing lane, unless a window used it since; the close
review names the window or removes the arm. This entry is the one list (the leftovers of
Plans 0133, 0136 and 0140 point here); an arm leaves the list with its code.

- **Now, no date:** `EntityLight::Own`. The chore of 2026-12-16 kept it: the lighting row's
  words `entity light world` are in `gpu_hud_golden`'s `mode_banner.png`, so the arm leaves
  with that golden blessed again; no other golden moves with it (lavapipe, that day). The
  removal as a patch, with the re-blessed banner: `~/Work/svet-live-archive/chore-arms/entity-light/`.
- **After 2026-12-22, the sky and key light** (`frame/settings/sky_light.rs`):
  `Penumbra::Approach`, `KeyFar::Baked` (the bake's key rays go with it; ADR-0082's
  mid-range question), `KeyFarMix::Blend`, `SkyNormal::Face`, `KeyCover::Ray`.
- **After 2026-12-22, the light pass and its filter** (`frame/settings.rs`):
  `FarSunStep::Disc`, `ShadowWalk::Full`, `StoreRead::Normal`, `LightWeights::Face`,
  `YoungFilter::Edges`, `HistoryKill::Gradient` (with the gradient pass, `gradient.wgsl`,
  the strata target and `--history`).
- **After 2026-12-22, the rows off their defaults** the two leftovers lists carried
  (`lighting.*`): `light_history_far` off, `sky_rays`, `sky_history`, `key_history`,
  `candidates`, `sky_bounce`, `column_wait`. For a number or a switch what leaves is the row:
  the default becomes a constant. (`landing_fade` and `key_cap` left with the flag-removal
  chore, 2026-12-15, beside `probe_rays` and `probe_slices`.)
- **Does not expire:** `EntitySunShadow::Off`, the owner's switch for a slow adapter (Plan
  0140's answer 4 (a)).

## Budget lines over with no owner

What is left of the 2026-11-10 static review: **streaming CPU p50, 1.0 ms** (3.4 to 4.2 ms on
record; Plan 0117 reads the sync in motion); **the frame ledger** (`docs/nfr/02-frame-budget.md`,
"Frame ledger (2026-10-31)") whose scenario tables still read `own`, the table light and the
probes with no row for the list lights or the bake's slice: the rewrite is owed at the next close
that re-reads the split; **time to first frame, 3 s** (section 7): the entry "Start-up"
above. Plan 0091's budget scopes make each line executable, so a line with no owner at least has
a counter.

## Plan 0117's followups: the sync's throughput and the refocus on the workers (2026-12-02)

The streamed mirror's 6 ms sync budget (ADR-0089) pins the stages before it, so a cut inside the
budget uploads more chunks a sync and the frame is no faster. Left: Phase 2 (a)'s run groups as
a throughput item (source under the lane's `live/p2-reverted/`); the stream refocus applied on
the workers (`poll` writes `ResidencyPlan`'s `in_flight` and `wanted_since`: a threading change
in `svet-world`, an ADR and a plan; scopes inside `svet-world` would reverse ADR-0077, an owner
question). **Pick up:** the throughput item with "The streamed mirror uploads a fraction" below
(Plan 0135 cut the generation, not the sync); the refocus on the workers when a reading shows the
queue waiting on `poll` (Plan 0135's workers read CPU-bound, so its arm W was never built).

## Settled start never settles on `--source ruins` (2026-12-08)

`--headless --settled-start --source ruins --shot lake` (seed 1, 1920x1080, release, RTX 3080
Laptop) exits without drawing: `not settled after 50000 steps (50000 to residency, 0 of the
queue)`, about 65 s, 17 077 full chunks and the LOD count still growing between two runs
(27 638, then 36 942). **2026-12-12:** the settle's cap now counts progress, not steps; at High
with `--settle-far` it reached 17 077 full and 40 700 LOD chunks after 59 673 residency steps
(172 s at load 42 to 52, RTX) and settled, so the step cap was the wall here; the stills' run
to run variance is not read again. The light queue was empty; residency is what never ends. Found by the
README's ruins stills, which use `--pre-roll-stepped` and fixed frames instead. Their renders
vary run to run at a fixed frame count (largest pairs 0.04 to 0.11 against 0.001 to 0.005 for
the hills' stills), so `ruins-canyon` is `unjudged` in `docs/images/shots.json`. **Pick up:**
with the far field (Plan 0033) or the next ruins plan: read what the residency plan keeps
wanting (the LOD shell over the 2 km basin and the plateau beyond).

## Fast flight outruns generation at 30 m/s (owner's windows, 2026-12-05 and 2026-12-06)

Plan 0135 (ADR-0111) doubled the generations a second and the owner's window passed at about
12 m/s (keys, Shift) and smooth at 30 m/s (`--glide 300`), but at 30 m/s **the land still falls
behind**: at 41 s `queued` 23 458 with as many in flight, the LOD shell 18 032 of its 40 700, the
land in view 16.8 s after the first world frame (still
`~/Work/svet-live-archive/owner-stills/plan-0135/run2-glide300-void-ahead.png`, the run's
`--flight-trace` in the archived `plan-0135/session0135.log`; the headless pairs drained by 60 s,
`docs/plans/logs/0135.md`, Phase 4). The owner closed 0135 as a partial win. **Owner, 2026-12-06:
test it together with the far field** (Plan 0033), which draws the distance the LOD shell now
has to fill. **Pick up:** after 0033 merges, the owner's 30 m/s window over the hills with the far
field on; if the land still falls behind, an architect reading of that run's trace (what the
queue waits on, the order of near and far, the mirror's upload) before any fix. One of the
video's gates. **Owner, 2026-12-07 (weekly review question 7):** before that window, one architect
reading of the two existing traces (headless `queued` 151 at 60 s against the window's 23 458 at 41 s),
with no GPU time.
**2026-12-08 (Plan 0114's window, run 8):** the ruins demo with its overgrowth on
(`--source ruins`, `ruins::vegetated`) outruns at ordinary flying speed too: owner, "difficult to
say, flying outruns". Its generation is the slow case: overgrown 18.5x plain per chunk (Plan 0114
Phase 4), and 13.1x to 18.8x to idle at the default residency (`docs/plans/logs/0114.md`, "The
owed residency"). The reading above should include a ruins run.

## The streamed mirror uploads a fraction of what a fast flight lands (2026-12-04)

Plan 0132 Phase 7, base and tip alike, loaded readings (`docs/plans/logs/0132.md`, "Phase 7: the
architect's reading"): at `--glide 120` and `300` over the outdoor hills a sync uploads 4 chunks
at the median on the RTX (default profile) and 12 on the RENOIR (Portable) while thousands
become resident a second, so the mirror's pending set runs toward the resident count, every
glide's frames sit over section 2's lines (16.6 and 33.3 ms), and a 50-chunk jump lands in view
after 66 s (RTX) and 36 s (RENOIR) against 10 and 30 s. Plan 0132 only keeps the feed out of
the way. **What it takes:** the upload's cost per chunk (`alloc` near 1.5 ms a chunk on the
default profile), fewer chunks made resident before they can be seen, or both; a quiet reading
first. **Read again (Plan 0135 Phase 4, 2026-12-06, RTX box, `--glide 300`, hot):** with the
shell now loading, `pending` max 3 117 to 13 258 against 313 to 517 before, `mirror sync` 3.96
to 7.28 ms a frame and frames over 33.3 ms 1.5 to 1.8x (`docs/plans/logs/0135.md`, Phase 4).
**Pick up:** with the 30 m/s entry above, after Plan 0033's far field changes what the shell
uploads.
