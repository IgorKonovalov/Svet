# The Micro Voxel Engine's clouds and weather, 2026-12-02: what the frames show, what we plan, and the gap

> **Written:** 2026-12-02 on the branch `look-review-1202c` from main `504a6b4e`. **Read-only:**
> no cargo, no GPU run. Every engine claim below is read from the plan or ADR it names; a claim
> this review infers says so.
> **Asked for by the owner,** who found MishMash's "Raytracing Volumetric Clouds using Voxels
> (Devlog #5)" (YouTube `-vqWzDaWUKk`, 2026-07-14, 3:19, titled on screen "Micro Voxel Engine
> #5") for **clouds and weather**; the rest of the look is covered briefly. The description is
> three sentences and stops mid-sentence ("The clouds use"); no write-up is linked. What the
> author **states** is that description and the on-screen captions: "Raytracing Voxel Cloud
> Volumes", "Volumetric horizon scatter at sunset", "Weather event simulation", "Biome-aware
> Macro-climates", "Cycles weather states and events", "Heat sources locally melt snow",
> "Snowfall alters entire biome", "Clouds are fully 3D and integrated into the World", "Clouds
> represented as coarse Voxel grid", "Compute time: 0.25ms at 1440p (0.25x). Running on Apple
> M1 Pro", "Storm clouds roll in (Sped up)". Everything else is **inferred** from eighteen
> frames at 1280 wide and three short sequences, named below by timestamp. The frames are
> copyrighted and are not in the tree; each is described.
> **What this is not:** a plan. Engine levers worth keeping went to
> [`docs/backlog.md`](../backlog.md) the same day, each citing this review.

The one-paragraph verdict: **the video's clouds are what Plan 0035 already plans, and its
weather is mostly what Plan 0036 already plans; neither is built, so today the gap is the two
plans, not a mechanism.** Its clouds are soft, smooth volumes (no cube is visible anywhere,
even inside one), lit by the sun or the moon with bright rims and dark bases, flown into by
the camera, and thickened into an overcast over a sped-up minute: ADR-0030's shell, its
moon as key light, its camera-in-the-layer fallback and Plan 0036's coverage drive cover each.
The one cloud difference is the storage: the author stores density in a coarse voxel grid,
where ADR-0030 shapes seeded noise by a 2D weather map; that matters only if clouds become
something a simulation or a game writes. No cloud shadow and no light shaft show in any frame.
The weather adds three things our plans do not carry: **the haze thickens with the weather**
(snow and storm reduce the view to a white-out at a few hundred metres, the trait that sells
both), **snow cover that is local** (green ground around torches in a white field), and snow
that whitens whole plants rather than their tops. The first is a small, high-payoff hand-off
from Plan 0036's state to Plan 0035's aerial volume; the other two are parked. Rain is thin
streaks and a grey veil; no wetness, puddle, splash or lightning is shown, so the video cannot
judge those parts of 0036.

## The frames

| at | what is on screen |
|---|---|
| 0:14 | Late afternoon over a meadow of honest-cube grass, lupins and flowers; tall stone pillars. Sun high and large with a wide pale glow; two or three small cumulus, soft, grey-violet on the shadow side. Far pillars fade into a pink haze. HUD: "Sunny with clouds", Cloud 33 %, Humidity 33 %, Wind 0.54x (light), Temp 15.6 C; FPS 49.8, GPU 19.2 ms. |
| 0:20 | Sunset: the sun's disc behind a small dark cloud, which is cut out against it; scattered pink-lit cumulus overhead; a strong warm forward-scatter halo around the sun; pillars beyond 100 m dissolve into peach haze. Caption: "Volumetric horizon scatter at sunset". |
| 0:25 | The sun on the horizon behind silhouetted pines: a deck of broken clouds lit red-pink from below, dark grey on top; three depths of trees, each paler; the foreground in deep shade. The aerial haze is the frame's whole composition. |
| 0:44 | Snowfall in daylight: dense flakes of many sizes, the near ones large, round and soft (out of focus); pines fading to grey within 30 m; a bright white cloud bank low over the hill, its edge drawn in wispy streaks. Caption: "Weather event simulation". |
| 0:44.0 to 0:44.4 (three frames at 0.2 s) | The flakes move between frames, the near ones fastest, mostly down and slightly sideways; the cloud bank does not move visibly. |
| 0:48 | The same snowstorm heavier: the far pines are grey shapes, the cloud bank's lower edge hangs into the trees as streaky veils; flowers still bright in the foreground. A white-out from haze, not from the flakes alone. |
| 1:02 | Night, tundra: a full moon with a soft halo, moonlit clouds in dark blue with paler tops, frosted pale-blue shrubs and grass, a stone bridge with torches whose flames are lit voxels. HUD: "Very sunny", Tundra, Cloud 8 %, Temp -9.6 C, "Feels -6.6 C (heat 6 %)". Caption: "Biome-aware Macro-climates". |
| 1:08 | Close on a campfire: a flame of bright voxels, warm light on the frosted rocks around it falling off over 2 to 3 m; the river dark. "Feels -7.7 C (heat 3 %)": the HUD's felt temperature reads the fire. Caption: "Cycles weather states and events". |
| 1:28 | Night, pine forest after snow: the whole meadow white-grey, every grass blade white on all its sides; pine tiers carry white tops; one patch around four torches is green with red flowers, with a soft edge two to three metres wide. Caption: "Heat sources locally melt snow". |
| 1:44 | A snowed pine forest at night under moonlit cumulus: grass white, pines dark with white on the upper side of each tier. Caption: "Snowfall alters entire biome". |
| 1:56 | Night, the camera rising past pine tops toward low cumulus with soft moonlit rims. Caption: "Clouds are fully 3D and integrated into the World". |
| 2:00 to 2:06 (four frames at 2 s) | The camera climbs and the clouds grow from a layer above the trees to filling the frame within about six seconds of flight; the treeline drops out of view. Inferred: the layer sits low, a few hundred metres up, not kilometres. |
| 2:06 | Close to a moonlit cumulus: lobed, billowing silhouette, lit edges, darker core, smooth gradients; no step or cube edge. Caption: "Lets get a close-up!". |
| 2:16 | Inside the edge of the cloud: the moon visible through thin cloud at the top; a large soft dark mass; the GPU time drops to 3.4 ms with nothing else in view. |
| 2:18 (a crop at 2x) | Inside the cloud: smooth blue-grey gradients with faint vertical and horizontal banding at about 20 to 30 pixel steps. Inferred: a trilinearly sampled coarse grid, or the quarter-resolution buffer's upscale; the author's caption says "coarse Voxel grid". Caption at 2:17: "Clouds represented as coarse Voxel grid". |
| 2:28 | Beside a cloud: a long, low, rounded bank, its top lit, its lower half dark and soft. Caption: "Compute time: 0.25ms at 1440p (0.25x). Running on Apple M1 Pro". |
| 2:40 | Daylight, fair weather: small white cumulus with bright tops and grey undersides, sharp against a blue sky; the ground's lighting is even; no cloud shadow patch on the meadow. Caption: "Storm clouds roll in (Sped up)". |
| 2:37 to 2:46 (four frames at 3 s) | Coverage grows from scattered cumulus to a grey deck with a few gaps; the haze thickens at the same time, the far pines going from green to grey ghosts. |
| 2:52 | Overcast storm: a grey deck with a torn bright gap, faint rain streaks top left, the horizon a white wall at about 100 to 150 m, the near meadow desaturated. |
| 3:00 | Rain: dense thin near-vertical white streaks against the grey sky, sparse against the white horizon; the ground grey-green under fog. No splash, no wet sheen, no puddle on the visible ground. |
| 3:08 | Clearing: a hole of blue sky in a bright white deck whose edges are rimmed in light; the haze still thick at ground level. |

Briefly, the rest (0:28 to 0:36): honest-cube grass and flowers at a fine voxel (a blade one
voxel wide, a flower two to four), rounded grey boulders, a river, and a bridge-building tool
with a ghost outline (content tools, not look). Torches and the campfire are voxel flames.

## Per trait: clouds

### C1. Soft, lit volumes with bright rims and dark bases (0:14, 0:20, 1:56, 2:06, 2:40, 3:08)

- **In the frames:** cumulus with lobed outlines, bright rims toward the light, grey to dark
  undersides, pink-lit from below at sunset (0:25), cut out against the sun's disc (0:20). The
  author states "Raytracing Voxel Cloud Volumes".
- **Ours:** nothing built. [Plan 0035](../plans/done/0035-aerial-perspective-and-volumetric-clouds-with-cloud-shadows.md)
  (approved, not started; its 2026-11-28 amendment awaits approval with ADR-0090) builds the
  shell of [ADR-0030](../adrs/0030-volumetric-cloud-shell-amortised-march-and-projected-shadow-map.md):
  Nubis density (128^3 Perlin-Worley base, 32^3 Worley detail, seeded on the GPU) shaped by a
  weather map, Hillaire's energy-conserving step with three Wrenninge octaves and a two-lobe
  Henyey-Greenstein phase, a seven-sample cone march toward the key light, the key light's
  colour from Plan 0032's transmittance LUT, ambient from its sky-view LUT, Beer-Powder
  switchable (Phase 3). That is the recipe whose look these frames show; nothing in them asks
  for more.
- **Gap:** build Plan 0035. The frames are a reference for its Phase 8 window.

### C2. Clouds by moonlight (1:02, 1:44, 1:56, 2:06 to 2:28)

- **In the frames:** dim blue cumulus with paler tops under a full moon; the moon has a soft
  halo (1:02, 2:16).
- **Ours:** ADR-0030 names the moon as the key light at night, and Plan 0035's Phase 3 is
  titled "... and the moon". The moon's disc is
  [Plan 0032](../plans/done/0032-sun-and-sky-hillaire-atmosphere-time-of-day-and-an-outdoor-testbed.md)'s
  (closed); its phases are [Plan 0037](../plans/done/0037-night-sky-stars-moon-phases-sky-bodies-and-aurora.md)'s.
  Whether our sky draws a halo around the moon: not checked here.
- **Gap:** none beyond the plans.

### C3. Flown into: clouds low enough to reach (1:56, 2:00 to 2:28)

- **In the frames:** the camera climbs from the treetops into the cloud in seconds of flight;
  inside, the image is soft and smooth. Inferred: a base a few hundred metres up.
- **Ours:** ADR-0030's shell is "at 1.5 to 4 km altitude" by default (Plan 0035's TL;DR), the
  base and top being `CloudParams` fields (Decision), and "a camera inside or above the shell
  uses the same segment logic; inside the shell the update falls back to every pixel". So a
  low deck is a parameter, and the inside view is planned. Plan 0035 excludes "clouds below
  the camera's ground (fog banks in valleys)".
- **Gap:** a setting, plus a preset. Owner question 2 below.

### C4. A coarse voxel grid as the cloud's storage (2:17 caption, 2:18)

- **Stated:** "Clouds represented as coarse Voxel grid", together with "Weather Simulation" in
  the title card. **Inferred:** the density lives in a world-space 3D grid of coarse cells
  that the weather simulation fills and moves, sampled with interpolation (no cube is visible,
  only faint banding inside the cloud at 2:18), and the edge detail comes from that
  interpolation rather than a detail noise (the edges at 2:06 and 2:28 are rounder and less
  eroded than a Nubis edge).
- **Ours:** ADR-0030's density is seeded noise remapped by a 2D weather map (R coverage, G
  precipitation, B type); Plan 0036 drives coverage and precipitation over ticks. That gives a
  place-dependent and time-varying sky without a stored volume. ADR-0030 does not list a
  stored density grid among its alternatives.
- **Gap:** a different storage, not a missing look. A grid pays when clouds must be written
  by something (a simulation that advects humidity, a game that places a storm cell, a smoke
  plume that becomes cloud); for a sky the game sets by targets, the 2D map is the cheaper
  answer. Parked as a backlog entry with that condition; owner question 3.

### C5. Coverage that changes over time: the storm rolls in (2:37 to 3:08)

- **In the frames:** scattered cumulus to a grey deck in about ten seconds of sped-up video,
  then a clearing with bright-rimmed holes.
- **Ours:** ADR-0031's `Weather` approaches the game's target linearly over the ticks it
  names and hands cloud coverage to Plan 0035; ADR-0030's weather map is "the one input Plan
  0036 drives (coverage, type, precipitation, wind offset)".
- **Gap:** none beyond the plans.

### C6. Cloud shadows, light shafts (none seen)

- **In the frames:** no cloud-shadow patch on the ground in any daylight frame (2:40's
  meadow is evenly lit under scattered cumulus), no crepuscular ray at 0:20 or 0:25.
- **Ours:** Plan 0035's Phase 6 projects a 512 x 512 transmittance map onto the ground
  (ADR-0030); light shafts are the backlog's "Light shafts inside structures" entry, which
  names cloud gaps too. So here we plan more than the video shows.
- **Gap:** none.

### C7. Cost (stated)

- **Stated:** 0.25 ms at 1440p at a quarter scale, on an Apple M1 Pro. Not a reading we can
  compare: the scene, the cloud cover and what "0.25x" scales (inferred: the cloud buffer's
  resolution) are not given.
- **Ours:** Plan 0035's share is 1.0 ms proposed on the Floor; the 2026-11-17 answers set
  Floor to `OneInFour` and Portable to `OneInSixteen` with the shadow off. The video's figure
  says nothing against those lines; it says the look is reachable by an amortised, reduced
  buffer, which is ADR-0030's design.

## Per trait: weather

### W1. Haze that thickens with the weather (0:44, 0:48, 2:37 to 2:52, 3:00, 3:08)

- **In the frames:** in snow the pines go grey at 30 m; in the storm the horizon becomes a
  white wall at about 100 to 150 m and stays thick through the clearing at 3:08. The haze
  moves with the weather in the 2:37 sequence, in step with the coverage. This, more than the
  particles, is what makes both scenes read as weather.
- **Ours:** Plan 0035's Phase 5 (brief 5a, ahead of the clouds) adds Hillaire's aerial
  perspective, with a Rayleigh and Mie scale the owner picks at brief 5a-w, and its
  2026-11-28 amendment trials "a height-fog density term in the same volume (altitude
  falloff, in-scattered by the sun ...)" as the Rich form. Plan 0036's `WeatherState` holds
  rain and snow rates, wind, wetness, snow cover, cloud coverage and a lightning rate; it
  drives the clouds and nothing in the aerial volume (its "What this plan does NOT do" lists
  no haze, and a grep of the plan for fog or haze finds none). M8's local fog volume is
  separate (Plan 0035, "the aerial-perspective LUT and M8's fog are different volumes").
- **Gap: engine, small, the one worth taking.** A `WeatherState` field (a haze or visibility
  target) that Plan 0036 hands to the aerial volume's Mie and height-fog density, stepped by
  the same ticks, so a storm or snowfall pulls the horizon in. It needs the height-fog term on
  every profile, or at least a weather-only form of it, where the amendment has it on Rich
  only. New backlog entry; owner question 1.

### W2. Snow and rain as particles (0:44 to 0:48, 2:52, 3:00)

- **In the frames:** snow is dense round flakes of many sizes, the nearest large and soft,
  moving down and a little sideways; rain is thin near-vertical streaks, visible against the
  grey sky and lost against the white horizon. No splash.
- **Ours:** Plan 0036's Phase 3: stateless hashed particles in a camera box, drawn after the
  upscaler, depth-tested, hidden under ADR-0031's fall map, shaded by a stand-in from two
  `sky_radiance` reads (architect call 10). Splashes are a followup.
- **Gap:** none in kind. The near flakes' softness (out of focus) is a look parameter for
  Phase 3's window, not a mechanism.

### W3. Snow cover: whole plants white, and melted around heat (1:28, 1:44)

- **In the frames:** grass blades are white on every side; pine tiers are white on top; a
  patch of two to three metres around torches stays green, with a soft edge. The author
  states "Heat sources locally melt snow" and "Snowfall alters entire biome"; the HUD's
  "Feels ... (heat 6 %)" reads the fire.
- **Ours:** Plan 0036's Phase 4 blends the albedo toward snow by
  `saturate(1.6 cover - 3.0 (1 - n_g.z) - 0.25 noise) x sky_open`, with `n_g` from the
  27-count gradient around the hit voxel and `cover` one level for the whole view. So snow
  lies on tops and slopes, not on vertical blade sides (the gradient of a one-voxel blade is
  horizontal at its sides: inferred), and nothing varies the level by place. The owner's
  answer of 2026-11-17 made snow on Plan 0081's layer a followup. Plan 0036's Followups list
  "a per-place rain rate, read from a supplied weather map's G channel"; nothing covers a
  per-place snow or wetness level.
- **Gap, two parts.** (a) Whole plants white: the video's look is a palette swap of the
  vegetation, which a consumer can do as content (a snowed row set) or which a per-material
  "takes snow on all faces" flag in the render-side style word would do; not filed, the owner
  sees 0036's window first. (b) Local melt: a per-place multiplier on the cover (and wetness)
  level, from a 2D map the game supplies around the camera or from the lights flagged as heat
  in ADR-0044's list. New backlog entry, beside 0036's per-place rain followup. The first
  consumer is underground, so this is for a later consumer.

### W4. Climate per biome and a weather cycle (0:14, 1:02, 1:08, the HUD throughout)

- **In the frames:** a weather state per biome (Pine Forest, Tundra) with cloud, humidity,
  wind and temperature, a roll and a time left before the next state.
- **Ours:** ADR-0031 makes the schedule the game's: the game sets targets, `Weather` steps
  toward them, and "a game that needs weather in gameplay ... owns that state in its own
  deterministic logic". Regions are ADR-0101 (proposed) and Plan 0122; the backlog's "Biomes
  beyond the planting" holds climate fields.
- **Gap: consumer and testbed content.** A fly-through demo that cycles weather targets by
  region is an apps chore once 0036 lands; no engine lever.

### W5. Not shown: wet surfaces, puddles, lightning, wind on plants

- Rain falls at 3:00 but the visible ground shows no darkening, sheen or puddle; no strike is
  shown; wind on grass cannot be judged from stills. Plan 0036's Phases 4 and 5 and the
  backlog's "Tall grass, wind and variety" carry them; this video neither supports nor
  weakens them.

## The rest of the look, briefly

- **Sunset haze and the sun's halo** (0:14, 0:20, 0:25): the video's strongest frames, and
  the backlog's Archreon finding again: the atmosphere does the work. Plan 0035's brief 5a.
- **Honest cubes at a fine voxel** (0:28 to 0:36): blades one voxel wide, flowers of a few;
  the backlog's "Finer than 10 cm where it shows" entry stands.
- **Voxel flames lighting the frost** (1:02, 1:08): the backlog's "Flames made of real
  voxels" entry and ADR-0044's list lights.
- **Exposure:** night scenes sit low-key with the moon and fire as the only near-whites,
  like the cave reference of 2026-11-20; no change.

## Engine levers, ranked by payoff over cost

1. **Weather thickens the haze** (W1). New backlog entry. Small once Plan 0035's brief 5a
   lands: one state field and one hand-off. The highest payoff in the video.
2. **Snow and wetness per place: local melt** (W3b). New backlog entry. Small to medium;
   not for the first consumer.
3. **Cloud density from a coarse world grid** (C4). New backlog entry, low: only if clouds
   must be written by a simulation or a game.
4. Everything else (C1, C2, C3, C5, W2): Plans 0035 and 0036 as approved; the frames are a
   reference for their windows (0035 Phase 8, 0036 Phase 7).

## For the owner (recommended option first)

Answered 2026-12-02 (owner): all recommended (Plans 0035 and 0036, 2026-12-02 sections). Added the same day: "we will definitely need smoke and valley fog", so the grid of question 3 is wanted as a local media volume, not for the sky (the backlog's "Smoke and valley fog").

1. **Weather-driven haze.** Recommended: **an amendment to Plan 0036 at its re-read** (after
   0035 brief 5a has shown the volume): `WeatherState` gains a haze target that scales the
   aerial volume's Mie and height-fog density, on every profile; the window judges snow and
   storm with and without it. Alternative: leave it in the backlog until 0036's window asks.
2. **A low cloud deck in the testbed.** Recommended: **add a low-deck preset (a base of a few
   hundred metres) to Plan 0035's Phase 7 presets**, so Phase 8's window sees the fly-into
   view this video shows; the default altitude stays 1.5 to 4 km. Alternative: no preset;
   the base stays a field a consumer sets.
3. **Clouds as a stored voxel grid.** Recommended: **no; keep ADR-0030's noise shell and the
   2D weather map**, and leave the grid parked until a simulation or a game needs to write
   cloud. Alternative: re-read ADR-0030 before Plan 0035's Phase 2 with the grid as an
   alternative.
