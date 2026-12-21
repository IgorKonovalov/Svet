# The micro voxel rivers look, 2026-12-02: giant trees, cut pieces and generated water

> **Written:** 2026-12-02 on the branch `look-review-1202b` from main `504a6b4e`. **Read-only:**
> no cargo, no GPU run. Every engine claim below is read from the file, ADR or plan it names. A
> claim this review infers says so.
> **Asked for by the owner,** who found MishMash's "Fishing in Micro Voxel Rivers" (YouTube
> `kyd6aBP1-4Q`, uploaded 2026-10-02, 8:19; the title card reads "Micro Voxel Engine #9"). The
> owner said: "look at this huge trees and now debris and destruction is simulated" and "water is
> amazing as well". The video's description states one technique and links no write-up: "Rivers,
> lakes and waterfalls all generate following a terrain physics simulation, ensuring rivers
> always flow down hill and erode a realistic bed which follows the relief of the terrain."
> Everything else here is judged from frames at 1280 wide, named by timestamp. Where a moment
> mattered, I also read short sequences at 2 to 4 frames a second. The frames are copyrighted
> and are not in the tree; each is described.
> **What this is not:** a plan. It splits content levers from engine levers. The engine levers
> worth keeping went to [`docs/backlog.md`](../backlog.md) the same day, each citing this review.

**The verdict.** **The look is very small voxels, heavy pastel haze, soft light, and water that
generation placed and that the renderer draws as a clear, refracting, rippling surface.**

- **Water.** This is where the gap is widest. It is also the one place the video says how it
  works: rivers are carved downhill by a simulation at generation time. On screen they show a
  surface that slopes along the channel, waves stretched along the flow, rings around the
  bobber and the boats, sharp sun glints, and a clear bed with caustic lines.
  - **Ours today:** Plan 0034 (approved, not started) draws a level lake: flat faces with
    global Gerstner normals, a traced reflection and a bent refraction ray.
  - **Not in any document:** generated drainage, a flow direction on the water, or local
    ripples.
- **Trees.** The giants are redwoods clad in ivy, on flared bases. Hollow fallen logs lie at
  any angle among them. Plan 0122 already plans the size: 35 to 60 m giants, crowns made of
  lobes, a footing and regions. What the video adds is content: ivy over whole trunks, hollow
  logs, logs that are not on the grid.
- **Destruction.** The frames do not show what the owner's words suggest.
  - **Seen:** no collapse, no fracture, no debris spray. The white flakes at 5:31 are falling
    snow. A carve into a giant trunk leaves pieces that lie tilted off the world grid. The
    player carves them again while they are tilted, and picks one up as "Log x777".
  - **Not seen:** whether the pieces fell under physics. The sampled frames do not show the
    fall itself.
  - **Against ADR-0098 (proposed):** three of its choices meet this directly. A body settles
    back onto the grid, a body cannot be edited in flight, and the support flood works in
    0.8 m bricks, which a felling notch is far finer than. Those three are the owner's
    questions below.

## The frames

| at | what is on screen |
|---|---|
| 0:03 | The title card over a meadow. In the foreground, a bush of pale-green leaf voxels (each leaf a few voxels long) and orange-red rock. Two tall trunks clad in dark ivy, with sparse round leaf clusters at the top, rise out of frame. Behind them, a lake and a wall of pine silhouettes fade into a pink-grey haze. Soft light, no hard shadow. |
| 0:50 | From inside tall dry grass, looking at a lake. The far shore's pines are flat pale silhouettes in a strong pink haze. To the right is a giant trunk of orange bark under green ivy, its voxels about 2 % of the screen height at arm's length. |
| 1:10 | Lake water from the shore. In the near metre the bed is visible as pebbles and weeds through clear water. Beyond, the surface is a dense field of small white sun glints on blue. The far half reflects the fogged giants, blurred. Ripple rings spread from a splash at the left. Two fish swim visibly just under the surface. |
| 1:24 | **The giants close.** Three or four redwood-like trunks fill the frame, each several metres across (a guess from the grass, a metre high, at their feet). Their bark is orange-brown, almost entirely under a mottled ivy of two greens, and bare bark shows in patches. The bases flare. A hollow fallen log lies at the right: a bark ring with moss on top and an open dark core. The lake in the foreground reflects all of it, wavering. |
| 1:44 | Dusk under the giants. The trunks are near-black columns against a blue sky. Fallen logs lie on the ground at odd angles: their red-and-green checker runs diagonally to the screen while the grass beside them is on the grid. That is the first hint that the logs are rotated volumes. |
| 2:10 | Just after a cut in the video. In a clearing among giant trunks, several red-brown slabs (cut log rounds) and a moss-covered log section lie tilted 20 to 40 degrees. Each slab's voxels are aligned to the slab, not to the world. They do not move across a 4 frame-a-second sequence over 4 s; the camera does. |
| 2:14 | A tilted log at arm's length. Its voxels run diagonally across the frame on a grid of their own. A hollow log end, a dark ring, sits behind it, beside a ruined stump. The HUD reads "Dig: Carve [G]" and "Stone Axe 86%". |
| 2:27 | The base of a giant: a trunk perhaps 6 to 8 m across (a guess), covered in fine dark-green ivy voxels with red berries. Red-brown buttress roots and stumps stand at its foot. Other giants and a narrow conifer stand behind. The counter at the corner reads "x 6104 Log". |
| 2:40 to 2:43 | **The carve, in sequence (4 frames a second).** Axe blows into an ivy-covered trunk, and the frame is a wall of green and red voxels. At 2:42.5 a large flat body of the same voxels enters the right of the frame at an angle. |
| 2:43 | The cut piece lies on the ground, tilted about 20 degrees. Along its silhouette, its faces show a zigzag of stepped edges, the look of a voxel volume traced at an angle to the screen. The forest and grass behind it sit on the world grid. |
| 2:43.5 to 2:50.5 | **The piece carved while tilted (2 frames a second).** The axe chops the rotated piece. Its large faces change between frames and stay off-grid. No chips fly in any frame. |
| 2:50 | The result: a pile of small rotated chunks (bark-red, moss-green, grey) heaped on the grass at mixed angles. One has a white outline and the prompt "Press F to collect Log x777". So a loose piece is an object that knows its voxel count. |
| 3:00 | A broadleaf in daylight: a brown voxel trunk under a crown of rounded leaf clumps in three greens, lit tops and shaded undersides. To the left, a lilac shrub of single violet voxels. To the right, golden-yellow aspens and narrow tiered conifers. |
| 3:20 | A shallow river from the bank. The water is clear to the bed: pebbles in a cracked-mud pattern, green weeds and stones, all displaced by refraction. A mossy boulder breaks the surface, and its submerged part is visible below the waterline. The far water is a deep blue with glints. The fishing line enters the water at a bend. |
| 3:36 | The same river, lower. The bed shows a web of bright thin lines, the look of caustics, and the lines move between frames. The surface's slope is visible as a lighter band where the depth changes. Reflections of the far bank's grass and stones sit on the far water. |
| 4:10 | A pond by a log cabin. The cabin, the reeds and the trees reflect sharply in the calm part and break up where rings spread from the bobber. Each ring is a crisp concentric wave that bends the reflection. Small white sun glints are spread everywhere. |
| 5:06 | A river in a snowy valley at blue hour. The water is a pale turquoise near the bank, darker in the channel. Snow lies on stepped stone banks and on conifers. A few small ice or snow floes sit on the water. Light snowfall. |
| 5:31 to 5:33 | **Not debris (4 frames a second).** White hexagonal flakes cross the frame while the player places a torch on a snow-covered rock. They are snowflakes near the camera, of the same kind as the snowfall elsewhere. Flat white floes lie on the river around the rock. |
| 6:00 | A red meadow (a whole field of crimson grass voxels) under a stormy grey-violet sky. There are layered clouds over far mountains, snow-tipped conifer spires, and a white animal in the grass. Snow falls. |
| 6:35 | From a rowing boat (a voxel entity): reed beds and their reflection in calm water. The boat's wake and the bobber's rings break up the reflection. The glints are sharp white specks. |
| 7:40 | From a canoe going downstream on a narrow river between grassy banks and very tall, narrow conifers. The far trees fade into a warm haze, and the haze carries the far field. The water ahead **slopes down** along the channel. |
| 8:05 | The river close from the canoe. The surface is a strongly directional pattern of chevron ripples **aligned with the flow**, with glints on each crest. The surface visibly tilts downhill toward the bend. No terrace steps are visible at this voxel size. |

**Scale.** The voxels are much smaller than ours against the objects. A grass blade is one
voxel wide and about ten tall, a broadleaf's leaf clump is twenty or more voxels across, and the
held axe is built of about a dozen voxels across. The voxel size in metres is not stated. The
game layer (fishing, bait, inventory, boats, a cabin) is the consumer's, and nothing here asks
`crates/` to know it.

## 1. The huge trees (0:03, 0:50, 1:24, 1:44, 2:27, 3:00, 7:40)

- **In the frames:** redwood-like giants several metres across (a guess), with trunks almost
  entirely clad in a two-green ivy and bark showing in patches. Flared buttress bases, root knees
  and stumps sit at their feet. The crowns are sparse leaf clusters high up and mostly out of
  frame. Hollow fallen logs (a bark ring with an open core and moss on top) lie among them **at
  any angle** (1:44, 2:10). Broadleaf crowns (3:00) are rounded leaf masses in three greens with
  lit tops. Golden aspens and narrow tiered conifers give the variety. Far away, the giants and
  the conifer spires dissolve into a strong haze, so the far field shows silhouettes and no
  detail.
- **Ours today:**
  - [Plan 0122](../plans/done/0122-tree-models-with-real-variety-size-classes-to-giants-and-a-first-region-map.md)
    (approved 2026-12-02) plans:
    - giants of 35 to 55 m broadleaf and up to 60 m conifer (350 to 600 voxels), in groves only;
    - crowns as `Union`s of lobes in a `Shell`, a scaffold with whole small crowns at its tips
      (`Tips::Crowns`), and a trunk radius capped by `cap_root`;
    - a giant conifer with a clear trunk to about 60 % of its height and a red-brown bark row;
    - a root drape of radius up to 120 and an `Item::footing` that fills a giant's foot down to
      the ground, with "a root flare on the downhill side";
    - three leaf rows per species, with a remap per plant;
    - regions at 307 m (ADR-0101).
  - Its Risks name "Vines on giant limbs": Plan 0115's vines already wrap the forest.
  - [Plan 0116](../plans/done/0116-planted-content-a-spaced-scatter-of-any-prefab-grown-trees-roots-and-logs-and-their-far-copies.md)
    lays fallen logs as a scatter layer, each "one of the four z turns of `Rot`". So our logs
    sit on the grid.
- **What the video's giants do that Plan 0122 does not plan:**
  - **Ivy as the trunk's surface**, not a fringe. 0122 treats vines on a giant as a risk to
    judge. The video makes them the look. This is content: Plan 0115's vine rule over the
    giant's bark row, at a high coverage.
  - **Hollow logs and stumps under the giants:** content. A log prefab with a core of air is a
    row of Plan 0116's log layer.
  - **Logs and cut pieces at any angle.** We have no static form of this. A turned placement is
    one of four z turns. A prefab baked at any rotation goes through ADR-0069's integer bake and
    lands stair-stepped on the grid. At our 10 cm that is the "Lego" look the owner refused.
    The video keeps the rotated volume, which is what an entity is for us
    ([ADR-0050](../adrs/0050-entities-are-posed-voxel-volumes-in-their-own-pool-traced-after-the-world-march.md)),
    with a pool sized for hundreds of parts. This is an engine question, and it is the same one
    as the destruction section's.
  - **Sparse crown clusters high on a bare trunk:** that is 0122's `Tips::Crowns` on a giant
    conifer's clear trunk. Covered.
  - **Scale and how they are built:** I cannot tell, because no write-up exists. Their LOD at
    distance is hidden by haze. That is Plan 0035's aerial perspective together with Plan
    0033's far field, both planned.
- **The gap:** content for the most part. The engine question is rotated resting pieces,
  filed with destruction below. The ivy and hollow logs went to the backlog as one entry to
  read at 0122's window.

## 2. Debris and destruction (1:44, 2:10, 2:14, 2:40 to 2:50, 5:31)

- **In the frames:**
  - The axe's carve ("Dig: Carve") into a giant trunk leaves large flat pieces lying tilted on
    the ground, each on a voxel grid of its own.
  - The player carves those pieces again **while they are tilted** (2:43.5 to 2:50.5). What
    remains is a heap of small rotated chunks, and one of them is offered as "Log x777".
  - Fallen logs elsewhere lie the same way (1:44, 2:10).
  - **Not seen:** a piece in mid-fall, a tree toppling, fracture, flying chips or dust. The
    sampled sequences show the pieces only at rest while the camera moves. The white flakes at
    5:31 are snowflakes.
  - **Inferred, not seen:**
    - The pieces are free rigid voxel bodies. The tilt, the own grid and the zigzag silhouette
      at 2:43 suggest it.
    - They stay rotated at rest and stay editable as bodies. Carving a tilted piece changes it
      in place.
    - Picking one up removes the whole body and returns its voxel count.
- **Ours today:**
  - [ADR-0008](../adrs/0008-collapse-as-capped-support-flood-and-rigid-vertical-drop.md)
    (accepted):
    - a capped support flood over 0.8 m coarse cells;
    - a brick with fewer than `solid_min` solid voxels is not load-bearing;
    - "a piece's cut is 0.8 m blocky";
    - voxel-granular support rejected "for a distinction no consumer asked for".
  - [ADR-0098](../adrs/0098-collapse-is-rigid-bodies-in-fixed-point-detached-by-the-flood-fractured-by-seed-and-settled-back-into-voxels.md)
    (proposed; its plan follows M10):
    - `Op::Detach` lifts the named cells' bricks into a body of at most 64 voxels a side, at
      most 64 bodies at once;
    - a fixed-point integrator stepped by the server tick (`Op::BodyStep`);
    - fracture along seeded planes;
    - `Op::Settle` bakes the body back onto the grid at rest, with one rounding loss;
    - chips and dust are the client's.
  - ADR-0098 also says **"A body is not editable in flight"**. It rejected **"Bodies stay
    entities at rest"** (its Alternative D), because the pool would grow with every collapse.
  - [ADR-0094](../adrs/0094-chunk-scale-dynamics-are-a-seeded-cellular-step-over-active-bricks-one-logged-op-a-tick.md)
    takes small fragments as `Powder`.
- **Fit with ADR-0098:** the integrator, the op log and determinism fit unchanged. Three
  choices meet the video head on.
  1. **Felling needs a fine cut.** A notch through a trunk is a few voxels, while ADR-0008's
     flood sees bricks. With 0122's giant trunks (24 to 60 voxels across), a notch empties no
     whole brick layer, so nothing detaches. A thin trunk might, by `solid_min` (an
     inference). And `Detach` lifts every solid voxel of the named bricks, which takes ground,
     roots and neighbouring plants with the trunk.
     - **What it would take:** a `Detach` form that names a seed voxel and floods voxels inside
       a capped box (bounded, unlike the world-wide voxel flood ADR-0008 rejected), so the body
       is exactly the component above the cut.
  2. **Pieces at rest stay rotated in the video.** ADR-0098 settles them onto the grid on
     purpose. At 10 cm the settle stair-steps a tilted log; at the video's scale the steps
     would be small.
     - **The middle path:** resting bodies stay entities up to a count or a voxel budget, then
       the oldest settle. That is Alternative D bounded by a cap.
  3. **Editing a body.** A carve into a resting piece is what the player does most in the
     video. ADR-0098 allows a dig only after the settle. Under its rule, the tilted piece the
     player chops would already be grid voxels. That is consistent, but it is not this look.
  - **Smaller items:** taking a whole body as an item is a consumer op over a body id, and its
    result is the body's census. That fits "every edit returns what it changed". The 64-voxel
    edge caps a giant's trunk section: a 6 m piece of a 3 m trunk is several bodies.
- **The gap:** engine, and it belongs to ADR-0098's plan. Filed as one backlog entry beside
  "Collapse as bodies": felling by a voxel-granular capped detach, resting bodies kept rotated
  up to a cap, and edits to a resting body. The owner questions below carry the choice.

## 3. Water (0:03, 1:10, 1:24, 3:20, 3:36, 4:10, 5:06, 6:35, 7:40, 8:05)

- **Stated in the description:** rivers, lakes and waterfalls are generated by "a terrain
  physics simulation": rivers always flow downhill and erode a bed that follows the relief.
  This is hydrology at generation time, not a running fluid. In the frames the water never
  spreads or drains.
- **In the frames:**
  - **Surface:** clear water, with the bed seen through it and displaced by refraction (1:10,
    3:20). Reflections of shore, trees and cabin, sharp on calm water and broken by waves
    (1:24, 4:10, 6:35). Whether the reflection is traced or screen-space cannot be told from
    these shots. A turquoise-to-blue shift with depth (5:06). Fresnel brightening toward
    grazing.
  - **Flow:** the river's surface **slopes** along its channel (7:40, 8:05), with ripples
    stretched along the flow (8:05).
  - **Local disturbance:** crisp concentric rings around the bobber and splashes (1:10, 4:10),
    and wakes behind the boats (6:35).
  - **Bed:** moving bright lines on the river bed, read as caustics (3:36).
  - **Glints:** dense, pixel-sized sun glints over every surface.
  - **Floating things:** boats and floes ride the surface. The canoe goes downstream with the
    current (7:40), which suggests a flow speed the bodies read (an inference).
  - **Not seen in the sampled frames:** foam or white water, and the waterfalls the
    description names.
- **Ours today:**
  - [Plan 0034](../plans/done/0034-water-surface-waves-reflection-refraction-underwater-fog.md)
    (approved, after Plan 0033) with
    [ADR-0029](../adrs/0029-liquid-surfaces-as-analytic-wave-normals-with-traced-reflection-and-refraction.md):
    - a `LIQUID` row;
    - the surface is the face where a liquid meets air;
    - a sum of eight Gerstner waves evaluated at the flat face, driven by the game's time;
    - one traced reflection ray, with a `Screen` arm for Floor (amendment 2026-11-28);
    - Snell's bend to the floor;
    - Beer-Lambert absorption, plus in-scatter from the floor's light;
    - the view from under water.
  - Owner, 2026-11-03: liquids keep flat faces.
  - Plan 0034's "does NOT do": flowing liquid, caustics, rain on water. Its Followups list
    "Caustics on underwater floors, derived from the same wave sum".
  - ADR-0094 (proposed) makes flowing liquid a `Liquid` row of the cellular step, "one voxel
    a tick" (6 m/s at 60 Hz).
  - Plan 0122 and the backlog's terrain entries leave out rivers and erosion. Plan 0122's "does
    NOT do" names "rivers". The backlog's "Terrain noise gaps" holds an erosion filter for
    Plan 0114's canyon.
- **The gap.** Plan 0034 gives the lake at 1:10, 3:20 and 4:10 except the rings and the
  caustics. It does not give a river.
  1. **Water that generation places.** Nothing in our documents carves a drainage network.
     - **It conflicts with how chunks generate:** a river is a global property (it flows from
       a source to a sea across many chunks), while our sources generate each chunk alone and
       in any order (pull-safe).
     - **What it would take:** a coarse drainage map built once per world, or per large tile
       with fixed borders, over a coarse height grid in integers. Chunks then read it as they
       read the noise.
     - **Where it lives:** the roadmap says "terrain stays the game's source", so the river
       generator is the consumer's, with at most a helper in `svet-world`.
  2. **A flow direction on the water**, which the renderer stretches its waves along and a
     floating body drifts by. Plan 0034's waves are global. ADR-0094's cellular step moves
     voxels, not a surface flow, and a river of moving voxels at one voxel a tick over
     kilometres would be an active set no budget holds. So a river is static voxels plus a flow
     field. It is not simulation.
  3. **A river's slope.** A river dropping one voxel every N voxels is a series of 10 cm flat
     terraces with vertical risers under Plan 0034's rule. The video's surface tilts with no
     visible step, partly because its voxels are smaller. The lever is in the analytic normal:
     tilt it by the flow's gradient, and shade a liquid riser as surface, not as a wall. There
     is no new geometry, and it keeps the owner's flat faces.
  4. **Local rings and wakes.** These are analytic too: a short list of ring sources (where,
     when, how strong) the game supplies per frame, summed into the wave normal. They are
     stateless and deterministic in time, so they fit ADR-0029 and the stability rules
     ([ADR-0076](../adrs/0076-light-stability-rules-world-history-per-source-a-fade-per-transition-and-a-ratcheted-pop-counter.md)).
  5. **Caustics:** already Plan 0034's followup. The video raises its rank, not its kind.
- **A caution.** The video's glints are single bright pixels that change every frame. Under
  "stable image first" and FSR 2 this is exactly what reads as sparkle. Plan 0034 Phase 7
  measures the liquid pixels' history before it builds, and the window there is where a glint
  rule (clamped, or spread over a footprint) gets picked.

## The rest of the look, briefly

- **Haze carries the depth** (0:03, 0:50, 1:10, 7:40): strong pastel aerial perspective, pink by
  day and blue at dusk, which also hides every far LOD transition. Ours: Plan 0035 (approved,
  not started).
- **Soft, sky-dominated light** with no hard sun shadow in any frame, the same as the Crystal
  Islands review's trait 6. Ours: the sun as one ray at a 3 degree disc (ADR-0027) and the baked
  sky (ADR-0070); a sky-dominated preset belongs to Plan 0035's clouds.
- **Weather:** snowfall as near-camera flakes, snow on banks and conifers, a stormy sky (5:06,
  6:00). Ours: Plan 0036 (cosmetic, not written as voxels).
- **Palette:** whole fields of one saturated hue (6:00's red meadow), three greens per crown,
  golden aspens. This is content. Plan 0122's palettes and remaps and the backlog's "The
  atmosphere and the palette do most of the work" carry it.
- **Fine grass:** one voxel wide at its scale. Ours: the backlog's "Finer than 10 cm where it
  shows".

## Content levers (no engine change)

1. **Ivy over a giant's whole trunk** (Plan 0115's vines on 0122's giant bark rows at a high
   coverage), **hollow fallen logs and stumps** as rows of Plan 0116's log layer, and **red-brown
   buttress roots** on 0122's footing. To be judged at Plan 0122's Phase 7 window.
2. **Turquoise shallows to blue depths** from the absorption colour per liquid row, already
   Plan 0034's amendment ("The shallows", read at Plan 0114's lake).
3. **Pastel haze strength** under Plan 0035, tuned per scene.

## Engine levers, ranked by payoff over cost and fit with the stability rules

1. **Local ripples: analytic rings and wakes in the wave sum** (water 4). New. Small: a short
   list in `LiquidParams`, no state, deterministic in time. It could be an amendment to Plan
   0034's Phase 3 before that plan's go.
2. **A flow field on liquid surfaces: flow-aligned waves and a sloped river's normal** (water 2
   and 3). New. Medium: a per-column flow vector the source supplies and the mirror carries,
   read by the wave normal and by bodies. It is part of Plan 0034's successor or an amendment.
3. **Felling and loose pieces for ADR-0098's plan** (destruction 1 to 3). New, beside
   "Collapse as bodies". Large; it lands with that plan after M10, and the owner's answers below
   shape it.
4. **Rivers and lakes by drainage at generation** (water 1). New. Large, mostly consumer-side,
   with at most a `svet-world` helper for a coarse drainage map. Pick up with the terrain entries
   and Plan 0114's lake.
5. **Caustics** (water 5): Plan 0034's followup, unchanged; no new entry.
6. **Ivy-clad giants, hollow logs** (trees): content, one entry to read at Plan 0122's window.

## For the owner

Answered 2026-12-02 (owner): all recommended (ADR-0098's note, the backlog's entries, Plan 0034's 2026-12-02 section).

1. **Resting pieces: grid or rotated?**
   - (a) **Recommended.** Keep ADR-0098's settle onto the grid, with the "snap to the nearest
     of the 24 axis turns within about 10 degrees" option kept open for its window. Bounded
     memory, diggable, one loss.
   - (b) Resting bodies stay rotated entities up to a count or voxel budget, and the oldest
     settle. This is the video's look, bounded, and it amends ADR-0098's Alternative D.
   - (c) Rotated forever. That is the Alternative D ADR-0098 rejected.
2. **Felling: does ADR-0098's plan take a fine cut?**
   - (a) **Recommended.** Yes: a `Detach` form from a seed voxel, flooding voxels within a
     capped box, so the part above a notch becomes exactly one body.
   - (b) No: the consumer's logic detaches named bricks, and the cut stays 0.8 m blocky.
3. **Rivers: where does the generation live?**
   - (a) **Recommended.** In the consumer's source. The engine gains only the flow field on
     liquids, plus perhaps a coarse drainage helper. "Terrain stays the game's source."
   - (b) An engine hydrology module in `svet-world`.
4. **When do ripples and flow reach Plan 0034?**
   - (a) **Recommended.** Rings and wakes as an amendment to Phase 3 now (stateless, small),
     and the flow field as a followup plan after 0034's window.
   - (b) Both wait as followups.
