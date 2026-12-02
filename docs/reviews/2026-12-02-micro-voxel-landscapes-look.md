# The micro voxel landscapes look, 2026-12-02: what the frames show, what we do, and the gap

> **Written:** 2026-12-02 on the branch `look-review-1202` from main `504a6b4e`. **Read-only:** no
> cargo, no GPU run (the lanes hold the perf lock). Every engine claim below is read from the
> file, plan or ADR it names; a claim this review infers says so.
> **Asked for by the owner,** who found MishMash's "Generating Massive Micro Voxel landscapes
> (3,000m+ mountains)" (YouTube `xGkWWfO87no`, 2026-08-18, 3:03) and asked, as with
> [the Crystal Islands review](2026-11-20-crystal-islands-look.md), what we are missing and what
> we can do. The judgement is from nineteen frames at 1280 wide, named below by their timestamp.
> The frames are copyrighted and are not in the tree; each is described.
> **What the author states** (the video's description and its on-screen captions; no write-up is
> linked): three weeks of work on render distance in "my micro voxel engine"; an "Ultra" render
> distance preset at about 45 to 50 FPS on an M1 Pro, using 5 to 6 GB of system memory and 3 GB
> of VRAM ("5 GB Memory + 3.5 GB VRAM" on screen at 2:16); "the cost is fairly fixed given how
> predictable the voxel representation is"; "still plenty of popping and transition issues";
> captions "New Ultra clouds preset", "Experimental stylized water shader" and "Adaptive fog
> hides far-chunk transitions". **Not stated:** the rendering method (marched or meshed), the
> lighting method, the voxel size in metres. Everything about those below is inferred.
> **What this is not:** a plan. It splits content levers from engine levers, and the engine
> levers worth keeping went to [`docs/backlog.md`](../backlog.md) the same day, each citing this
> review.

The one-paragraph verdict: **the look is a long view in thick, warm, sun-lit haze over honest
cubes, with a cloud layer the camera flies above and below, and plain colours.** Up close it is
less refined than ours or Archreon's: flat-coloured grass columns, little per-voxel variation
outside the snow, no visible bloom, soft but simple shading. What sells it is distance and air:
mountains of kilometres seen through layered haze that thickens to hide where the far chunks
end, mist pooled in the valleys, sun shafts through the forest's haze, a sea of cloud below the
peaks, and water that mirrors its banks. Most of that we already carry in approved plans (Plan
0035's aerial perspective and clouds, Plan 0034's traced water, Plan 0033's far field, Plan
0036's snow, Plans 0115, 0116 and 0122's vegetation and trees). The engine gaps it shows are
four: **a haze fitted to the end of the view** (so the far limit and absent clip chunks never
show an edge), **a horizon past 1 to 2 km** for mountain-scale relief, **clouds among the
peaks and fog banks in valleys** (Plan 0035 puts those out of scope), and **sun shafts in the
open**; a fifth, **rounded leaf clumps**, is a likely shading trick worth a cheap trial. The
largest gap is content: our testbed's hills are about +-20 m, theirs are 3 km.

## The frames

| at | what is on screen |
|---|---|
| 0:02 | Title "Micro Voxel Engine #8". Snowfield at arm's length: snow as stacks of near-white cubes one to two voxels wide, a pale blue tint on the shaded sides; a snow-laden conifer left; cliffs behind under a grey-white sky; far ridges fading into a flat pale haze. The cubes are clearly visible: honest cubes. A dig-tool HUD ("Dig: Carve") and an FPS counter (51.8). |
| 0:09 | "Landscapes and Draw-distance". From under a red glider wing: a snowy valley of steep rock walls, the far wall a few hundred metres off at most, already pale with haze; snow on every top face of the rock and on each conifer's tiers. Overcast, no cast shadow. |
| 0:20, 0:32 | "New Ultra clouds preset", "Ultra viewing distance running at 45-50 FPS on M1 Pro GPU". Above a sea of cloud at golden hour: billowing tops lit pink and peach on the sun side, blue-grey in shade; a peak pierces the layer right; the sky a gradient blue to peach. The camera is above the cloud layer. Speed lines (a game effect). |
| 0:38 | A meadow at sunset: one-voxel-wide grass columns in yellow-green, red and pink flowers a few voxels across, a lavender spike; a pond behind; tall conifers left; bare white trunks (snags) across the far field; a mountain in thick warm haze, a wisp of cloud at its shoulder. The forest's silhouettes go grey-violet with depth in three or four steps. |
| 0:44 | The same meadow turned: orange and yellow grass, the pond reflecting the sky; a tree line in front of the haze; the near grass shows two or three hues, not a speckle. |
| 0:50 | "Experimental Stylized water shader". The pond close: the far bank mirrored on dark water with soft ripple distortion, lily pads (green discs a few voxels across with a pink-orange flower), small bright glints on the ripples, the bottom faintly visible near the shore. Orange-tipped reeds in front. |
| 1:04, 1:10 | Night: a deep blue tint over everything, moonlit grass a little lighter, a dark mountain under a dark cloud base; no stars visible; the haze still reads as a lighter band at the horizon. |
| 1:19 | "Adaptive fog hides far-chunk transitions". Midday from the glider: a white cumulus near the camera, red sandstone mesas and grey mountains beyond, everything past a few hundred metres washed toward a warm grey-beige. The fog is far heavier than clear-air haze. |
| 1:31 | A beach: palms with banded trunks and frond tufts as voxel clusters, tan sand terraces in clear voxel steps, a sea with sun-glitter, far islands and a mountain greyed by haze, scattered small clouds. A crab-like creature in the foreground (gameplay). |
| 1:41 | A rocky shore under a mountain wall: a broad dark band of shadow across the slope (a ridge's or a cloud's, inferred), the shadowed slope still detailed; haze between shore and mountain; a palm grove on a spit. |
| 1:52 | Night by the shore: a big broadleaf tree with clumped crowns, pale moonlit flowers in the foreground, low cloud wrapping the mountain's upper half. |
| 2:04 | Night meadow from above: grass columns, red mushrooms with white spots, purple and white flowers, a dark river; snags in the far mist. |
| 2:16 | "Currently uses 5 GB Memory + 3.5 GB VRAM". Dusk river valley: dark conifers, white snags, a spire mountain in blue haze, low cloud. |
| 2:28 | Morning from a canoe ("Primitive Canoe"): a river reflecting the conifers and the bank, sun glints; a huge rock spire and snow peaks behind, each further one paler; sunlit haze in the gap between the forests; a pink cloud. |
| 2:40, 2:46 | Snow country from above: snow-capped conifers in rows, snowfields in visible steps; at 2:46 a darker rectangle at the right edge of a far snowfield, a chunk at a different level of detail (the transition the description admits). |
| 2:50 | The canoe in a forest river at midday: giant conifers right with crowns built of rounded clumps (each clump shades like a ball: lit on top, dark below and at its rim); a snow-streaked spire in haze; a beam-like bright haze between the trees left (sun shafts, inferred); a white cloud. |
| 2:58 | The same river further: a mossy boulder with a blue-grey rock; the mountain face ahead shows its far cells as coarse blocks with snow streaks; haze fills the valley floor; the near conifer's clumps again read as round puffs. |

What these add to the captions: the voxel is small against the plants (grass one voxel wide,
a flower two to four), and the far mountains are drawn in visibly coarser cells (2:46, 2:58),
so there are levels of detail; whether they are meshed or marched is not stated. Its voxel size
is unknown in metres.

## Per trait

### 1. A long view in thick, layered, warm haze (0:02, 0:09, 0:38, 1:19, 2:28, 2:58)

- **In the frames:** every frame past a few hundred metres is half haze. It is warm at golden
  hour, grey-beige at midday, blue at dusk; each further ridge is a step paler; mist pools on
  valley floors (2:58) and between forests (2:28). The 1:19 caption says the fog adapts to
  hide far-chunk transitions, so its density is tied to what is loaded, not only to physics.
- **Ours today:** nothing in the composite yet. Plan 0035's brief 5a (approved; first on the
  look track after Plan 0112, ahead of Plan 0033's render half, by Plan 0033's 2026-11-28
  amendment) builds Hillaire's aerial-perspective volume, 32^3, applied as
  `L * T_ap + S_ap` to every surface pixel; its Rich form is a height-fog density term in the
  same volume ("altitude falloff, in-scattered by the sun, the canyon's mist") and 64 slices
  (Plan 0035, "Amended" section of 2026-11-28). Brief 5a-w is the owner's look and picks a
  strength (the Rayleigh and Mie scale).
- **Gap:** the physical haze is carried. Two things it does not carry: (a) **the view's
  end.** Plan 0033 ends the primary ray at the far limit and makes leaving the coarsest ball,
  passing the far limit, or an absent coarsest clip chunk air to a primary ray ("Absent is
  sky"); a grep of the plan finds no fade at the far limit. So a ridge cut at 1 or 2 km meets
  the sky with an edge, and a not-yet-generated clip chunk is a hole to sky, unless the haze
  is thick enough there. Clear-air haze at 1 km is thin (inferred from Hillaire's
  coefficients, not read off our LUTs). The video's answer is a fog fitted to the loaded
  range: **new backlog entry**. (b) The height fog's density is Rich only; whether the floor
  should carry some is brief 5a-w's call.

### 2. Mountains of kilometres, seen whole (0:09, 1:19, 2:28, 2:58; title)

- **In the frames:** spires and ridges far taller than anything near, several in depth, the
  farthest pale outlines. The author's preset spends 3 GB of VRAM and 5 to 6 GB of RAM on it.
- **Ours today:** Plan 0033 (in progress, world half first) draws three clip levels of 20, 40
  and 80 cm cells to about 1024 m at Floor, two to 512 m at Portable; a fourth level to about
  2 km is a Rich candidate read in Phase 8 and kept only by the owner's window (its 2026-11-28
  amendment). Its out-of-scope list names "more than three levels, or a horizon beyond
  1024 m" and says deeper levels need deeper mips. ADR-0028 rejected a heightfield beyond the
  full-detail radius (Alternative A: a second representation, no overhangs) and impostors or a
  rendered horizon (Alternative C: rays cannot trace them). Our budgets (`docs/nfr.md`
  section 3): the world in VRAM 3 GB on the baseline card's 6 GB, the world in RAM 4 GB; read
  so far 0.30 GB live on the hills and 0.47 GB in the cave at full residency, before the far
  field exists. The testbed's hills are about +-20 m (`apps/flythrough/src/outdoor.rs`'s
  header: `AMPLITUDE` 140, 50, 10 over a shift of 15).
- **Gap: content first, then range.** Mountain-scale relief is a source's work (the backlog's
  "Terrain noise gaps" erosion filter, "A two-stage world source", "Biomes beyond the planting"
  terrain shape per region). Seeing it whole wants a level past the fourth (1.6 m cells to
  about 4 km): the clipmap doubles per level, so the mechanism is the same, but the mips, the
  VRAM and the march's length are not free. **New backlog entry**, behind Plan 0033's Rich
  fourth-level reading. The M1 Pro's GPU is roughly the baseline card's class by published
  FP32 figures (inferred, not measured), so "an ultra preset at 45 to 50 FPS" is not out of
  reach in kind, but we hold Floor to 60 on that card and their figure is a Rich-like preset.

### 3. Clouds the camera flies above, and low cloud on the peaks (0:20, 0:32, 1:52, 2:16)

- **In the frames:** a continuous cloud deck below the peaks, lit warm on top; cloud wrapping a
  mountain's upper half; wisps at a shoulder (0:38).
- **Ours today:** Plan 0035 (approved) puts a Nubis-style shell from 1.5 to 4.0 km above the
  ground altitude (`CloudParams` fields), marched amortised, with a projected shadow map; it
  handles the camera inside and above the shell (its update rules). It names as out of scope
  "clouds below the camera's ground (fog banks in valleys)". Whether a consumer lowering the
  shell base to meet tall terrain works (Plan 0035 has the march clip against the hit buffer,
  ADR-0018) is not checked here.
- **Gap:** the deck itself is Plan 0035 with tall terrain. Cloud that sits among peaks and
  pools in valleys is a parked item: **new backlog entry**, picked up at Plan 0035's window
  and only once there is terrain tall enough to need it (trait 2).

### 4. Sun shafts through haze in the forest (0:38, 2:28, 2:50)

- **In the frames:** bright, slanted haze between trunks and over the river where the sun
  comes through gaps; dark haze in the trees' shadow. Faint, not graphic god rays.
- **Ours today:** nothing. The backlog's "Light shafts inside structures" (2026-11-20, the
  owner in the castle's keep) holds a low-resolution in-scattering march that samples the key
  light's shadow, and says it "belongs with Plan 0035's volumetrics ... the plan names light
  shafts through cloud gaps". Plan 0035's out-of-scope list in fact names "light shafts
  (crepuscular rays) through cloud gaps", so no plan carries it.
- **Gap:** the same mechanism, outdoors: the existing entry gains this review's outdoor case
  (edited, not a new entry), and its wording on Plan 0035 is corrected.

### 5. Water that mirrors its banks (0:50, 1:31, 2:28, 2:58)

- **In the frames:** the bank and trees mirrored with ripple distortion, small sun glints, a
  dark body with the floor visible in the shallows, lily pads. The caption calls it stylized.
- **Ours today:** Plan 0034 (approved, after Plan 0033): eight Gerstner wave normals on a flat
  liquid face, a traced reflection ray shaded by the store, the key light with a shadow ray
  and one sky ray, a refracted ray to the floor, absorption by path length; screen-space and
  planar reflections rejected (ADR-0029). A reflection that misses reads `sky_radiance(r)`
  (Plan 0034's Decision, item 4). The sun's disc is not in that function: the composite's miss
  adds it separately, `c = (sky_radiance(d) + body_disc(d)) * ex` (`composite.wgsl`;
  `body_disc` in `sky.wgsl`). So as written the reflected sun, and with it the glints, would be
  missing (inferred from the plan's text; the phase may add it).
- **Gap:** one line for Plan 0034's phase: the reflected miss should add `body_disc`, or the
  sun's glints on waves are absent. Otherwise none in kind; the frames are a reference for Plan
  0034's window. Filed in the backlog (Look and light) for Plan 0034's phase to read. Lily pads are
  content (Plan 0115's sprinkle or a placed prefab on the liquid's top face).

### 6. Snow on every top face (0:02, 0:09, 2:40, 2:46)

- **In the frames:** snow as real white voxels on rock ledges and on each conifer tier, by
  height on the mountains; the grass under it pokes through as columns.
- **Ours today:** Plan 0113's decoration pass (a rule reads a voxel's neighbourhood: "stone
  with sky above becomes moss") makes snow on tops a consumer rule with an altitude test; Plan
  0036's snow cover is cosmetic, on the surface, reading the 27-count gradient (its header).
- **Gap: content.** A snow rule in the testbed's decoration rules, with a snowline, when a
  scene has the height for one.

### 7. Grass and flowers as voxel columns (0:02, 0:38, 0:44, 2:04)

- **In the frames:** blades one voxel wide and three to eight tall, in two or three hues per
  patch, never cut at an edge; flowers and mushrooms a few voxels across.
- **Ours today:** Plan 0115's floor form (blobs, strands, sprinkles as world voxels); the
  backlog's "Tall grass, wind and variety" (Plan 0081 parked: its sub-voxel blades are cut at
  edges) and "Finer than 10 cm where it shows".
- **Gap:** carried. The frames are one more witness for the tall-grass entry's "tall growth as
  voxels" option (no cut edge), noted there. Their voxel against the blade is finer than ours
  or the same; unknown in metres.

### 8. Leaf crowns as rounded clumps (1:52, 2:50, 2:58)

- **In the frames:** each clump of needles is a blob of a few voxels that shades like a ball:
  bright on the sun side and top, dark under and at the rim, the voxel steps visible on its
  outline but not across its face. Whether that is a smooth normal per clump, an ambient
  occlusion at clump scale, or colour painted into the model is not stated (inferred: a
  smoothed normal, because the gradient follows the sun's side).
- **Ours today:** the shading normal is the face's, blended toward the 27-count gradient only
  where a voxel is small on screen (ADR-0042, the far normal; `LookParams::far_normal`); the
  whole-frame gradient was called plastic up close by the owner and read about +1.5 ms in the
  hit pass on the RTX (ADR-0042's Context). Our crowns are Plan 0115's noise-perturbed blobs
  (solid ellipsoids) and Plans 0116 and 0122's grown trees with per-crown shades (Plan 0112's
  speckle on top).
- **Gap: engine, small.** A smooth normal on foliage rows only, as a per-material style
  (ADR-0063's render-side word), would make a blob read as a puff without touching rock.
  **New backlog entry**, a window trial on Plan 0122's trees; cost a guess (a share of
  ADR-0042's +1.5 ms by the foliage's share of the frame).

### 9. Night (1:04, 1:10, 1:52, 2:04)

- **In the frames:** a blue, darker, desaturated frame with the moon's light; no stars.
- **Ours today:** Plan 0032 (closed) set the time of day and the moon as the key light; Plan
  0037 (approved) adds stars, the moon's phases and a blue-shifted desaturated night tint.
- **Gap:** none; carried.

### 10. Far-chunk transitions (2:46; the description)

- **In the frames:** a block of far snowfield at another level's colour; the author says the
  transitions still pop.
- **Ours today:** Plan 0033's level band is dithered for FSR 2 to resolve, and Plan 0090's pop
  counter is the ratchet for "no pop" (ADR-0076).
- **Gap:** none in kind; the video shows the failure our rules exist to prevent, and its own
  cure (fog over the seam) is trait 1's entry.

### 11. Bloom and tone (all frames)

- **In the frames:** no visible bloom; the sun is never in frame; highlights do not clip.
- **Ours today:** Plan 0119 (approved) adds bloom; the ACES fit per channel.
- **Gap:** none; the frames do not rest on bloom.

## Content levers (no engine change; the testbed's sources and palette, a consumer's assets)

1. **Tall relief:** a mountain source (hundreds of metres of relief, cliffs, a snowline) in the
   testbed or Plan 0114's canyon, through the existing terrain entries (erosion, two-stage
   source, terrain per region). Without it no far-field or haze lever shows what this video
   shows.
2. **Snow by altitude and exposure** as a Plan 0113 decoration rule.
3. **Snags and clumps:** bare white trunks among living trees and clumped crowns as Plan 0122
   species rows; lily pads on still water.
4. **Haze strength** at Plan 0035's 5a-w window: the frames ask for much more than clear air,
   warm at a low sun.

## Engine levers, ranked by payoff over cost and by fit with the stability rules

1. **A haze fitted to the view's end** (trait 1). New. Small: a distance term in Plan 0035's
   composite `media` section that reaches full at the far limit and covers absent coarsest
   clip chunks; stateless, so no pop. After Plan 0035's 5a and Plan 0033's render half.
2. **A smooth shading normal on foliage rows** (trait 8). New. Small; the gradient exists;
   the owner's eye on Plan 0122's trees.
3. **Sun shafts in the open** (trait 4). Existing entry, extended. Medium; a low-resolution
   march against the key light's shadow.
4. **Clouds among the peaks, fog banks in valleys** (trait 3). New. Medium to large; needs
   Plan 0035's clouds and tall terrain first.
5. **A horizon past 2 km** (trait 2). New. Large in VRAM and march length; behind Plan 0033's
   Rich fourth-level reading and a tall-terrain source.
6. **The reflected sun on water** (trait 5). New, a one-line note for Plan 0034: its
   reflection miss adds `body_disc`. Trivial; ranked here only because it waits for that plan.
7. Aerial haze, water, snow cover, night, bloom (traits 1, 5, 6, 9, 11): Plans 0035, 0034,
   0036, 0037 and 0119 as approved; the frames are references for their windows.

## For the owner

Answered 2026-12-02 (owner): all recommended (the mountain source and the far-limit fog: the backlog and Plan 0035's 2026-12-02 section).

- **Tall terrain in the testbed:** whether a mountain source (content lever 1) is wanted now.
  Recommended: **not before Plan 0033's render half and Plan 0035's 5a**; then as a short
  apps trial (it is what makes levers 1, 4 and 5 testable), with the terrain entries.
  Alternative: now, as a world-lane chore, so 0033's flight has relief to cross.
- **The view's end:** a physical haze only, or an artistic fog fitted to the far limit.
  Recommended: **the fitted fog as a render setting**, on in the profiles whose far limit is
  short (Portable, Floor), judged at 5a-w's window. Alternative: physical only, and the far
  limit's edge left to the dithered band and the clip levels.
