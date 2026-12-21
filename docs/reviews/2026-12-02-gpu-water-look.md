# The GPU water look, 2026-12-02: a simulated height field over a cube world, and what a cosmetic layer would take

> **Written:** 2026-12-02 on the branch `look-review-1202d` from main `8d5e45fb`. **Read-only:**
> no cargo, no GPU run. Every engine claim below is read from the file, ADR or plan it names. A
> claim this review infers says so.
> **Asked for by the owner,** who found Sam Berk's "GPU Water and Meshing Micro Voxels" (YouTube
> `lJ6xs5sCCy4`, channel `@sam_berk`) and said: "another interesting video - he uses compute
> shaders for water and it looks gorgeous".
> **What the frames are, and what they are not.** The video itself could not be fetched: YouTube
> answered the download with a sign-in check, and fetching it another way was refused. So this
> review is judged from **four frames only**: the author's cover image at 1280 x 720, and
> YouTube's three automatic frames at 480 x 360, whose timestamps YouTube does not publish (they
> usually sit near a quarter, a half and three quarters of the video). No description, chapters
> or write-up could be read, and a web search found none. The frames are copyrighted and are not
> in the tree; each is described. **A frames pass is owed** (the owner's questions, item 3): the
> water's motion, foam and splashes cannot be judged from stills.
> **What this is not:** a plan. It splits content levers from engine levers. The engine lever
> worth keeping went to [`docs/backlog.md`](../backlog.md) the same day, citing this review.

**The verdict.** **The water is a smooth, moving surface laid over an honest-cube world, and
the contrast does most of the work.** The surface is continuous, with no voxel steps. It
carries swells several voxels high, it holds a lake on a shelf above another lake, and it
mirrors a cloudy sky.
- **Technique (inferred):** a 2D height field stepped by a compute shader (shallow water
  equations or the virtual-pipe model), drawn as a displaced mesh. The title says "GPU Water"
  and "Meshing". Spiky slivers along the shore and one-cell columns of water are the artifacts
  a height-field mesh shows (cover, frame 3).
- **Ours:** Plan 0034 draws the same sky mirror and Fresnel on flat faces with analytic wave
  normals. Nothing of ours moves the surface, and nothing gives it a silhouette above a voxel
  (ADR-0029's own Negative).
- **The one mechanism we have no form of** is a running, stateful water surface. Our
  constraint decides how it can exist:
  - The voxels stay the truth: ADR-0094's cellular step, logged and replayed.
  - A GPU height field may only be a **cosmetic render-side skin** over them, stepped by the
    game's ticks, which no deterministic reader ever reads. ADR-0031's weather and ADR-0094's
    own Alternative A already describe that kind of layer.
  - It pays only once water moves. So it waits for ADR-0094's plan, as a backlog entry, and
    Plan 0034 stays as approved.

## The frames

| frame | what is on screen |
|---|---|
| Cover (1280 x 720, the author's pick) | **A lake from above, at an angle, in daylight.** The surface is one smooth sheet with no voxel steps. Long low swells several voxels high run across it, lit along their crests by thin specular streaks and small white glints. The sheet mirrors a broken cloud layer: white cloud on steel-blue sky, sharp and undistorted where the surface is calm, bent along the swells. No terrain shows in the reflection, even next to the banks (inferred: a sky-only reflection, an environment map or a sky ray). At the upper left a second body of water sits on a terrace a few metres higher, as a glossy bulge. **Along every shore, thin pale triangular slivers of water climb the cube terrain**, like spikes standing on the bank. The shallows read paler and milky against the deep blue-grey. The terrain is honest cubes in banded strata (tan, grey, slate-blue), each voxel with a faint darker edge. There are autumn trees in red, orange and yellow, conifers in dark teal, and snow on the far slopes. Far terrain is grey and low in contrast. |
| Auto frame 1 (480 x 360) | No water. A snowy slope close up: cubes a few pixels wide, brown earth patches, grass as single voxel sticks in pale green, conifers and birches behind, a purple flower patch. Flat, soft light. |
| Auto frame 2 (480 x 360) | **A debug view.** A text panel at the upper left, unreadable at this size: about 25 rows of two columns, a parameter list or timings. Under it, giant red mushrooms with white spots, and purple ones, stand in or beside water. The water is a pale grey-blue sheet with darker patches (a sky reflection, inferred) and a cloudy film. Inferred: the author is tuning or timing the water live. |
| Auto frame 3 (480 x 360) | **Water low and close, looking across a basin.** The surface is teal and choppy, with white patches near the banks (foam, or the snowy bank mirrored: the stills cannot tell). Small bright glints sit in the foreground. **Two very tall, thin teal columns** rise out of the water, each about one cell wide. One stands many metres tall in the centre and casts a dark shadow or reflection on the water below it. The other leans by the right bank. Behind, in a light haze: a cliff, a castle-like ridge, the mushrooms and red-and-orange trees. |

**Scale.** At about 2 to 3 pixels a voxel at 1280 across a slope, the voxels are small against
the trees. The size in metres is not stated. The title's "micro voxels" places it with the
three MishMash videos reviewed today, but it is a different author and a different engine.

## The water

### What it is (stated, then inferred)

- **Stated:** only the title, "GPU Water and Meshing Micro Voxels", and the owner's report that
  the water runs in compute shaders. No description or write-up could be read.
- **Inferred, from the frames:**
  - **A 2D height field, not particles or a 3D grid.** The surface is a single-valued sheet over
    the ground: it has no overhangs, no droplets and no spray in any frame. It holds a level
    per basin, with a raised body on a terrace (cover). SPH or FLIP would show loose particles
    or a ragged surface in a still frame. A cellular voxel liquid would show 10 cm style
    steps. Neither appears.
  - **Simulated, not analytic.** The swells in the cover are a few long, uneven fronts, not the
    regular sum of a Gerstner field. The thin columns in frame 3 are exactly what a height field
    shows when one cell is fed far faster than it can drain: a source cell, a splash, or an
    instability. An analytic wave field cannot produce them. The likeliest scheme for a GPU
    height field with terrain under it is the virtual-pipe model of the shallow water
    equations: per cell a water depth and four outflows, stepped in two compute passes
    (inferred; it is the common choice, but the video does not say).
  - **Drawn as a mesh.** The title says "Meshing". The shore slivers look like a grid mesh whose
    vertices sit at the water height of the cells around them: where a dry cell beside a wet one
    takes the wet cell's height, or the ground's, the triangle between them stands up as a spike
    on the bank. That is the classic wet/dry edge artifact of a displaced height-field mesh.
  - **Shading:** a sharp sky reflection weighted by Fresnel (bright at grazing angles across
    the far lake, darker looking down), specular streaks and glints from the sun, and a pale
    milky shallow. No refraction of the bed can be seen in these frames. No terrain shows in
    the reflection, so it is likely a sky lookup and not a traced or screen-space reflection.

### Why it reads as gorgeous

1. **A continuous surface against cubes.** Every solid thing is a cube with an edge line, and the
   water alone is smooth. The eye reads the water as a different substance at once.
2. **Bulk motion.** Swells several voxels high, and water standing at two levels, say the water
   has mass and is going somewhere. A still frame of a Gerstner lake does not say that.
3. **A big, sharp sky mirror.** The clouds fill most of the cover's water, so the lake looks
   bright and deep with no detail of its own.
4. **Highlights on the crests.** Thin streaks and glints along each swell outline its shape.

Points 3 and 4 are shading we already plan. Points 1 and 2 need a surface that moves and sits
off the voxel grid, which we do not have.

### Ours today

- **The surface.**
  [Plan 0034](../plans/done/0034-water-surface-waves-reflection-refraction-underwater-fog.md)
  (approved, not started) with
  [ADR-0029](../adrs/0029-liquid-surfaces-as-analytic-wave-normals-with-traced-reflection-and-refraction.md)
  (proposed):
  - The surface is the face where a liquid meets air. Its normal is a sum of eight Gerstner
    waves at the game's time. "The geometry never moves."
  - One traced reflection ray (`Trace`), or `Sky`, with a `Screen` arm for Floor (amended
    2026-11-28). Snell's bend to the floor, and Beer-Lambert absorption with in-scatter.
  - Since today's amendment (section "Amended 2026-12-02"): 32 analytic ripple rings in Phase
    3, and a sun glint setting (`Off`, `Disc`, `Spread`) on every reflected miss, measured
    for sparkle in Phase 7.
  - Owner, 2026-11-03: liquids keep flat faces.
- **Its stated limits** (ADR-0029, Negative):
  - "The silhouette of a wave is flat ... Waves taller than a voxel are out of reach."
  - Alternative A rejects displacing the geometry. The slab intersection of a height field
    "stays a later quality mode if the owner sees flat horizons".
- **Moving water.**
  [ADR-0094](../adrs/0094-chunk-scale-dynamics-are-a-seeded-cellular-step-over-active-bricks-one-logged-op-a-tick.md)
  (proposed; its plan follows M10):
  - A `Liquid { density, spread }` row in a seeded cellular step over active bricks, one
    logged `Op::Step` a tick.
  - "A liquid moves one voxel a tick" (6 m/s at 10 cm and 60 Hz). A moving brick is lit by its
    last bake.
  - Its Alternative A rejects a GPU step as the world's truth: "atomics order and float paths
    differ per adapter ... replay would need the GPU". It leaves a door open: "A GPU step may
    one day draw a cosmetic layer that nothing deterministic reads, as debris does; it never
    writes the world."
- **Replay.** [ADR-0007](../adrs/0007-server-op-log-byte-channel-shared-and-owned-clients.md):
  a world is its seed plus the op log, replayed on every client.
- **The precedent for cosmetic GPU state.**
  [ADR-0031](../adrs/0031-weather-is-cosmetic-client-state-rendered-against-a-fall-map.md):
  - weather is client state the game advances with `Weather::step(ticks)`;
  - its fall map "is a cosmetic GPU artifact" that gameplay never reads;
  - a game that needs weather in gameplay owns that state in its own deterministic logic.
- **Stability.**
  [ADR-0076](../adrs/0076-light-stability-rules-world-history-per-source-a-fade-per-transition-and-a-ratcheted-pop-counter.md):
  a still world gives a still image after settle (rule 1); the estimate lives in the world,
  so a turn away and back loses nothing (rule 2); every change is one monotonic fade (rule 3).
- **Already filed today, cited here and not filed again:**
  - "Ripple rings and wakes on liquid surfaces": taken into Plan 0034 Phase 3.
  - "Flowing water on screen": a flow field, flow-aligned waves and a river's slope, as a plan
    after 0034's window.
  - "Rivers and lakes by drainage at generation": the consumer's source.
  - "Plan 0034's reflected sun": taken.

### The gap

1. **A surface that moves in bulk.** This is the video's look and it is new to us.
   - Under ADR-0094 a dam that breaks moves 10 cm voxels one cell a tick, each with a flat top.
     The front of the flood is a staircase, and a lake's level drops in 10 cm terraces.
   - Plan 0034's normals ripple on those flat tops but cannot make them swell.
2. **A silhouette taller than nothing.** The cover's swells stand above the water's line. Ours
   cannot, by ADR-0029's own Negative. The Alternative A slab intersection is the march-native
   way to get it, and it needs a height to intersect: analytic (Plan 0034's waves) or simulated
   (gap 1).
3. **Foam** where water churns, if frame 3's white patches are foam. Not in any document.
4. **Shading:** none in kind. Plan 0034's `Sky` arm is what the video appears to show, and its
   `Trace` arm goes further (it reflects terrain, which the video's does not). The glint
   caution of the rivers review stands: a one-pixel glint is FSR 2 sparkle.

### What a cosmetic GPU layer over our liquid would be (a sketch for the ADR, not a decision)

**The shape:**
- `svet-render` holds a **liquid skin**: a world-aligned height field, one cell per voxel
  column, over the liquid surfaces in a window around the camera.
- Each cell holds a water depth and four pipe outflows, plus a foam scalar if foam is wanted.
- The game advances it with `step(ticks)`, as ADR-0031's weather. The engine reads no clock.

**What it reads:**
- The mirror's liquid voxels give the target column height each tick. That is the
  deterministic truth, after ADR-0094's `Op::Step`, an edit or a stream-in.
- The skin relaxes toward the truth, clamped to within one voxel of it. Between steps it
  carries the flow:
  - water entering a carved hole draws down the lake visibly before the voxels catch up;
  - a dam break's front is a smooth slope over the voxel staircase.
- The game's splashes add impulses to the field. Rings and wakes then come from the field
  itself, alongside Plan 0034's analytic rings.

**What it drives:**
- Phase 3's normal: the skin's gradient is added to the Gerstner sum.
- The height for ADR-0029 Alternative A's slab intersection, as a Rich-profile form
  (ADR-0090). This gives the silhouette.
- The flow vector that "Flowing water on screen" needs. A river's slope and its flow-aligned
  waves then read from the skin's velocity, not from a separate field the source supplies.
  That entry's plan should weigh this.
- A foam term in the composite.

**What it never does:**
- write a voxel;
- feed collision, audio, the coarse grid, the logic, the op log or the `.dst` harness.

A player stands on the voxels. The skin can differ from them by at most the clamp. The
renderer's float state may differ per adapter, as the fall map does.

**Which of (a) and (b) the video is.** We cannot tell from four stills. A single-player
voxel game with GPU water is usually (b): the GPU simulation is the water, and the game reads
it back, or does not care about replay. For us only (a) is open:
- ADR-0094 Alternative A and ADR-0007 rule out (b);
- the skin is (a) by construction.

**Cost against `docs/nfr.md`** (every figure a guess; no reading exists):
- **VRAM.** A 512 x 512 window (51 m at 10 cm) at 6 floats a cell (depth, four outflows, foam),
  double-buffered, is about 12.6 MB. That is under 1 % of section 3's 1.5 GB "everything else".
- **The step.**
  - A 262 144-cell window, two compute passes, two to four substeps a tick: about 0.05 to
    0.2 ms on the RTX 3080 Laptop. RADV RENOIR is perhaps 4 to 8 times that.
  - It is charged to section 2's Headroom line (2.6 ms, "volumetrics, game work"). On the
    Rich profile it goes to its "Rich forms" line (6.0 ms).
  - Only windows that hold a surface cell step at all, so a dry cave costs nothing.
- **The slab intersection.** A short root search per liquid pixel, in a slab one to two voxels
  thick: perhaps 0.2 to 0.5 ms on a half-screen lake on the RTX. That is beside Plan 0034's
  projected 0.4 ms refraction walk on the primary-rays line. Rich only, until read.
- **Upload.** The skin's target heights come from bricks the mirror already uploads. There is no
  new CPU-to-GPU traffic beyond a list of dirty liquid columns per tick.

**Stability risk** (stable image first, owner 2026-11-03):
- **Rule 1, still world, still image.** The field must come to rest exactly. Damping alone in
  floats leaves a creeping residue. The skin must snap to its target once the residual is under
  a threshold, and that must be read on lavapipe and both adapters.
- **Rule 2, view independence.** The skin lives in world space, so a turn away and back loses
  nothing while it stays in the window. A column that leaves the window and returns starts at
  rest, at the truth. That is correct for still water and a pop for moving water, which needs
  rule 3's fade.
- **Rule 3, one monotonic fade.** A newly streamed lake starts at its truth, so no pop. A carve
  changes the target, and the skin's relaxation is the fade. It must not overshoot by more than
  the clamp, and sloshing does overshoot by nature. The rule's `T_fade` bound applies to events,
  and a sloshing lake is motion, not an event. The ADR has to say which liquid pixels the
  counter excuses, in the way ADR-0076 lets a `FLICKERS` row flicker.
- **FSR 2.** A moving surface is motion the upscaler cannot see in the camera's vectors. Plan
  0034 Phase 7 already gives liquid pixels the surface point's motion and a reactive value; the
  skin adds the surface's own vertical motion. A slab silhouette adds a moving edge against the
  shore, which is where the upscaler ghosts. Phase 7's readings carry over.
- **The video's own failures are the warning.** The shore slivers and one-cell columns are the
  height field's wet/dry and instability artifacts. On screen at 10 cm, either is an aliasing
  source of exactly the kind the owner refuses. The skin needs:
  - a wet/dry rule that never raises a dry column;
  - a CFL-bounded step, with the outflow scaled so that no cell drains below zero;
  - its height clamped to within one voxel of the truth, which removes the columns by
    construction.

**What the owner gets on screen:**
- a carve into a lake that visibly pulls water toward the hole;
- a released dam whose front is a smooth sloping tongue, not a staircase;
- swells and wakes with a real crest line where the Rich profile draws the silhouette;
- foam where it churns;
- a river surface that slopes and flows without 10 cm terraces.

With no moving water (a still lake or a cave pool), the owner gets nothing Plan 0034 does not
already give.

**The ADR it would be:** beside ADR-0029 and ADR-0094, titled something like "moving liquid is
drawn through a cosmetic GPU height field that relaxes toward the deterministic voxels". It
would:
- amend ADR-0029's "the geometry never moves" for the Rich form;
- turn ADR-0094 Alternative A's cosmetic sentence into a decision.

**The alternatives it would name and reject:**
- **The GPU simulation as the truth** (the video's likely case). Rejected for the reasons in
  ADR-0094's Alternative A and ADR-0007: per-adapter floats, replay needing the GPU, a mirror
  that stops being a mirror.
- **A rasterised water mesh beside the march.** This is the video's way of drawing: a second
  hit source to merge with the hit buffer, temporal pass and FSR 2. Rejected in favour of
  ADR-0029's slab intersection, which stays inside the march and its history.
- **Analytic only, forever.** This is Plan 0034 as it stands. It is cheaper and stateless, but
  it is blind to bulk motion, and so it cannot fix gap 1 once ADR-0094 makes water move.

## The rest of the look, briefly

- **Honest cubes with a per-voxel edge line** on the terrain: a faint darker border on each
  voxel's face, read as a knitted texture (cover, frame 1). Whether it is ambient occlusion
  per vertex of a mesh or a drawn edge cannot be told. Ours: the per-voxel variation the
  Crystal Islands review asked for
  ([`2026-11-20-crystal-islands-look.md`](2026-11-20-crystal-islands-look.md), trait 4;
  answered: a render setting), and the AO colour ramp `docs/nfr.md` lists as the Rich form
  read so far. Nothing new to file.
- **Banded strata** in three or four tones across every slope (cover). This is content: the
  consumer's source, or Plan 0123's terrain primitives and the testbed's rows.
- **Saturated autumn trees, giant spotted mushrooms, snow** (cover, frames 2 and 3). Content:
  Plan 0122's tree palettes and remaps, and the "Biomes beyond the planting" entry.
- **A light haze** on the far cliff (frame 3). Ours: Plan 0035's aerial perspective, approved.
- **Soft, sky-dominated light, no hard shadow** in any of the four frames. The same as the
  rivers and Crystal Islands reviews; Plan 0035 carries it.
- **"Meshing" in the title:** the author draws a mesh, where we march rays. That is not a lever
  for us.

## Content levers (no engine change)

1. **Pale, milky shallows against a blue-grey depth** from each liquid row's absorption and
   scattering. This is Plan 0034's "The shallows" amendment, read at Plan 0114's lake.
2. **A cloud layer for the water to mirror.** The cover's lake is mostly reflected cloud.
   Plan 0035's clouds, with Plan 0034's `Sky` arm reading the sky with clouds, give that
   look with no new mechanism. Worth checking at Plan 0034's window if Plan 0035 has landed
   (inferred: the order puts 0035 after 0034, so the first window has a clear sky).

## Engine levers, ranked by payoff over cost and fit with the stability rules

1. **A cosmetic GPU height field over the liquid voxels** (gaps 1 to 3). New, filed to the
   backlog. Large: an ADR, then a plan. It pays only once ADR-0094 makes liquid move. It
   subsumes foam, gives the flow field a source, and feeds the silhouette.
2. **The slab intersection for a silhouette** (gap 2). This is ADR-0029 Alternative A's "later
   quality mode", already written there. No new entry: it rides lever 1's entry, and Plan
   0034's Phase 9 window says whether flat horizons show before any simulation exists.
3. **Shading** (gap 4): Plan 0034 as amended today. Nothing new.

## For the owner

1. **The cosmetic water skin: when?**
   - (a) **Recommended.** Backlog now, with an ADR drafted alongside ADR-0094's plan after
     M10. A still lake gets the video's shading from Plan 0034 alone. The skin is worth its
     state only over water that moves.
   - (b) An ADR now, beside ADR-0029, so Plan 0034's Phase 3 leaves room for the skin's
     gradient in the normal.
   - (c) Not at all: Plan 0034's analytic surface, and ADR-0094's voxels as they step.
2. **A silhouette from the analytic waves before any simulation?**
   - (a) **Recommended.** Only if Plan 0034's Phase 9 window shows flat horizons. Then it is a
     followup reading of ADR-0029 Alternative A over the Gerstner sum, on the Rich profile.
   - (b) Plan it now as a Rich form of Plan 0034.
3. **The frames pass this review owes.**
   - (a) **Recommended.** Re-run it when the download works: the installed `yt-dlp` is more
     than 90 days old, and YouTube asked for a sign-in. Add the motion, foam and splash
     frames as an addendum here. Nothing above waits on it.
   - (b) Leave the review at four stills.

**Answered 2026-12-02 (owner): all recommended.** 1 (a): the skin stays in the backlog ("Moving
water drawn through a cosmetic GPU height field over the liquid voxels"), its ADR drafted
alongside ADR-0094's plan after M10. 2 (a): a silhouette only if Plan 0034's Phase 9 window
shows flat horizons, then a Rich followup of ADR-0029 Alternative A (recorded in the same
entry). 3 (a): the frames pass is owed as an addendum here when the download works; the
orchestrator runs it.

## Addendum 2026-12-02: the frames pass

> **What was read.** The whole video (360 s, 1280 x 720, 30 fps, video only) fetched with a
> current `yt-dlp`, its description, its English automatic captions (the narration), the overlay
> text on screen, and the description of the earlier video it links (`trmHRxfAt9Y`, "Exploring an
> Infinite Micro Voxel Paradise", 2026-10-31). Two contact sheets at 6 s, about 20 single frames,
> and seven short sequences at 0.2 to 1 s steps were looked at. The frames are copyrighted and are
> not in the tree; each is described. Timestamps are seconds into the video. No repository exists
> yet: the author says he will open-source both engines later.

### Stated, by the author

- **The description:** he moved from path tracing a micro voxel world ("Lithium", the earlier
  video: Rust, ray marching, chunked terrain with LOD, water, clouds) to "greedy meshing and
  rasterization", which "lets me use my GPU to simulate massive amounts of water".
- **The narration:**
  - Doing all rendering in compute left no compute for simulation. The world is now
    "traditional rasterized, basically greedy meshing", meshed "multi-threaded on the CPU", one
    mesh a chunk, "chunks still have LOD". Lighting is "just basic baked ambient occlusion"; no
    sway, no lighting, no sound in this build. An NVIDIA 4070 at about 165 fps (the monitor's
    cap), about 150 while editing.
  - The water: "a LOD version of columns, each which map the flow, volume, and a couple other
    things", computed "all the way out to as far as you can see by using the magic of level of
    detail". "The hard part is I have to interpolate between all of them and also how it deals
    with changing level of detail in the chunks under it."
  - "It only checks down", so falling water does not accelerate and "is falling far faster than
    it should". Meshing pops in after an edit ("meshing does take a second"), and "as I fly back
    and forth, there's a little bit of pop in and you can actually see where the approximation
    gets worse". At 05:08: "a very funny bug. I've had it in both versions of water."
- **The overlay** (readable from 10 s on): right click places "a mound of GPU water that flows
  out"; `T` pours "a stream of water (0.1 m³/s) from 1.5 m above where you look"; `G` drains "the
  water column where you look (1 m³/s)"; brush radius 0.125 to 8 m; **"Water reflections: off, 8
  or 12 screen-space steps"**; a "water lab" of stations, each reset "(terrain and water, in
  place)" and running a script. The stat rows read, on the RTX 4070 (Vulkan): 165 fps, 6.07 ms a
  frame, CPU 2.25 ms, GPU frame 1.48 ms at 165 s; 89 fps, 14.54 ms a frame, GPU frame 1.18 ms in
  the heavy flood view at 195 s (inferred: the GPU row times a part of the frame, not all of it).

### The frames

| t (s) | what is on screen, and what the motion shows |
|---|---|
| 10 | A cliff of banded strata, honest cubes, the overlay's key list (the stated rows above). |
| 66, 114, 120 | Terrain only: cubes with baked AO, grass as voxel sticks, floating islands, haze. No water. |
| 126 to 129 | A calm lake, grazing view. **Crisp concentric ripple rings** spread from three points and cross each other. The far cliff and haze reflect at the grazing angle. |
| 135 to 141 | A tap (`T`) into the lake: **a thin, short vertical jet** one cell wide stands where the stream lands, and rings run out from it. The first pass's "columns" are partly this. |
| 147, 153 | A river between strata walls: a smooth sheet, a pale milky band along each shore, a soft white fringe at the waterline. |
| 155.5 to 158 (0.5 s steps) | **A carve at the shore.** Removal spheres bite into the bank; water runs into the bowl as a smooth tongue, white foam where it falls over the lip, and fills it in about a second. The lake's surface is pulled toward the hole. Then large flat grey triangles stand up out of the bank. |
| 159 | A placed mound: a white, soft spray cloud where the water spills, a smooth sheet flowing out. |
| 165 | **The shore artifact at full size.** Along the bank, translucent grey-blue triangles and slabs, metres tall, lean out of the water up the voxel wall; a picket of thin slivers runs along the waterline. |
| 171, 177 | Wide: a sea out to the haze, flat and calm at distance, islands standing in it. |
| 185 to 188 (0.6 s) | Underwater: the carved bowls' voxel terraces seen through a blue-green tint, no caustics, no bend. |
| 189 | **A wave hitting a wall:** a smooth rolling swell several voxels high, a white spray cloud at the impact, small sun glints, and beside it grey triangles stretched from the water up the bank. |
| 195 | Low over a channel: the strata wall and its overhang arches **reflect in the water**, wobbling with the surface. Terrain reflects, so it is not sky only. |
| 201 to 207 | A waterfall over a strata cliff: a pale, streaked sheet down the wall, foam at its foot. |
| 222 to 227 (1 s) | The mushroom meadow, dry. Two tall, thin, pale columns stand still for seconds before the flood arrives; then **a glossy translucent sheet** slides over the meadow as one smooth front, with no step in it. |
| 228 to 270 | **The flood:** the meadow under a wavy sheet several voxels deep. Swells, troughs, white skirts of falling water around each submerged mushroom cap. Caps under the water read through a pale tint (inferred: transparency with no visible refraction). Large grey-white mottled patches cover much of the surface. |
| 279 | A drain (`G`): a round hole with near-vertical walls punched into the moving water. |
| 303 to 312 (1.5 s) | Flood over the autumn trees: grey patches, the far shore a fringe of grey slivers. |
| 315 to 316 (0.2 s) | **The spikes in motion.** A tall dark spike stands in the water at 315.0 and is gone at 315.2; others rise elsewhere 0.6 s later. The grey patches change shape between 0.2 s frames. |
| 340 to 345 (1 s) | Flying over the flood's edge: grey slabs and spikes along every shore, the surface's detail changing as the camera moves (the stated LOD pop). |
| 357 | Top down from high: a small lake in a meadow, the shoreline clean at that distance. |

### The first pass's inferences, against the frames

| first-pass inference | verdict | what the frames and narration say |
|---|---|---|
| A 2D height field, not particles or a 3D grid | **Confirmed, refined** | Stated: "columns" carrying "flow, volume" and more. Every frame shows one sheet with no overhang and no droplet; spray is a soft white cloud, not particles. **New:** the columns have **LOD** and run to the horizon, and the LOD seams are his stated hard part. |
| Simulated, likely the virtual-pipe model | **Simulated: confirmed. Pipes: still inferred** | The carve fill, the flood front and the drain hole are bulk flow. Per-column flow is the pipe model's state, but the scheme is not named. "Only checks down" says vertical transfer is a plain move, not shallow-water acceleration. |
| Drawn as a displaced mesh | **Confirmed (inferred, strongly)** | The stretched triangles and slabs at 158, 165, 189 and 340 are mesh faces whose vertices took heights from columns on both sides of a wet/dry or LOD edge. The water's meshing is not described. |
| Sky-only reflection | **Refuted** | Stated on the overlay: 8 or 12 screen-space steps. Terrain reflects at grazing angles (126, 195). The mottled grey-white patches seen looking down are inferred to be screen-space misses falling back to a sky lookup with clouds that the visible sky does not draw (the clouds are stated as not yet ported). They change shape frame to frame. The first pass's "cloud mirror" in the cover is most likely these patches. |
| Shore slivers are wet/dry artifacts | **Confirmed, and larger than the stills showed** | Metres-tall translucent triangles at the banks in most water shots, and a picket of slivers along far shores. Always present where water meets a wall. |
| Tall one-cell columns from a fed cell or an instability | **Refined: three things** | (1) Short tap jets, intended (135 to 141). (2) Tall still columns in a dry meadow (224 to 226), cause not shown. (3) **Transient spikes** in the flood that live for about 0.2 s (315), an instability or LOD-seam artifact (inferred), likely the "funny bug" of both versions. |
| Foam (first pass: "foam, or snow mirrored") | **Foam, confirmed** | White spray at impacts (159, 189), skirts around submerged caps, a fringe along shores. It follows the flow, so it is likely driven by the simulation (inferred). |
| Which case the video is: (a) cosmetic or (b) the truth | **(b), confirmed** | The water exists only as "GPU water": mounds, taps and drains act on the columns, and nothing voxel-based is shown holding it. |

### What "Meshing" means

**He meshes the voxels, not only the water.** Stated: the terrain is greedy-meshed on the CPU per
chunk with LOD and rasterised, replacing the earlier ray-marched renderer, so that compute is free
for the water. The water is also drawn as a mesh (inferred from its stretched faces), but the
title's "Meshing Micro Voxels" is the world. For us that is no lever: ADR-0001 marches, and his
own reason for leaving the march (compute too busy to simulate) is a cost claim we would read,
not take.

### What changes for us

- **The look the owner liked is the flow, not the stills.** The carve that pulls the lake into a
  hole within a second (155.5 to 158), the flood front as one smooth sheet (227), rings from a tap
  (129): these are exactly the skin's "what the owner gets" list, and they read well on screen.
- **His failures are all at edges, and they move.** Wet/dry triangles at every bank, LOD seams
  with pop-in, 0.2 s spikes, screen-space reflection patches that reshape each frame. On a still
  frame some look like spray; in motion all four flicker, the kind of instability the owner
  refuses (stable image first, 2026-11-03). Our sketch's clamp (within one voxel of the truth)
  removes the spikes and the tall columns by construction, and its wet/dry rule removes the
  slabs; neither has a counterpart in his water.
- **LOD to the horizon is his choice, and his hard part.** Our sketch steps a window round the
  camera and leaves water outside it at rest at the voxels' truth. That trades his far motion for
  no LOD seam; a seam at the window's edge is then a rule-3 fade, not a pop.
- **Reflections:** his screen-space arm is the unstable one. Plan 0034's `Trace` and `Sky` arms
  do not have its miss patches. Nothing to change.
- **Cost, a data point and not a reading of ours:** a whole rasterised frame with water to the
  horizon on an RTX 4070 reads 6 to 15 ms, with a GPU row of 1.2 to 1.5 ms. That does not bound
  the skin's step, but it agrees with the sketch's guess that a windowed field is a small part of
  a frame.
- **A lever, for the skin's plan:** his "water lab" of stations, each reset in place and run by a
  script. Our equivalent is a set of fixed testbed scenes with the fly-through's camera paths for the
  skin's readings: a carve at a shore, a dam release, a tap into a still lake, a drain, a flood
  over uneven ground. Each is a still-world (rule 1) and fade (rule 3) reading, and the shore
  scene is where the wet/dry rule is judged. Added to the backlog entry.

The owner's answers above stand: the skin stays in the backlog until ADR-0094's plan.
