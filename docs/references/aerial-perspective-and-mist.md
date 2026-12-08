# Aerial perspective and mist: the owner's targets and external sources

For Plan 0035's brief 5c (the owner's verdict of 2026-12-04 on brief 5a: "it doesn't look right
at all", "it's transparency, not haze"). Collected 2026-12-04. Numbers are the sources' own
unless marked **(derived here)**; **(not opened)** means the record was confirmed and the text
was not read, so the idea is from a secondary source or from memory.

## The targets: three photographs from the owner

The photographs are the owner's references, not ours to publish: they are **not in the repo**.
They sit in the plan's worktree under `live/verdicts/` and in the gitignored
`docs/references/local/haze/`. The window shows each beside its arm.

- **Dawn meadow in ground mist** (`live/verdicts/owner-reference-morning-mist.png`,
  `docs/references/local/haze/owner-morning-mist.png`). Spruces at perhaps 30 to 150 m are soft
  silhouettes: the outline is whole, the contrast is gone, and what replaces it is the mist's
  colour, not the sky behind the tree. The mist is lit: pink and violet from the dawn sky,
  brighter toward the sun, never grey. It is heaviest at the ground and thins with height; the
  sky near the horizon is the mist's colour too, so no tree fades into something brighter than
  the mist around it. The grass a metre away is crisp and dark.
- **Lake at dusk under a thin mist layer** (`live/verdicts/owner-reference-lake-mist.png`,
  `docs/references/local/haze/owner-lake-mist.png`). The layer is a few metres thick and hugs
  the water and the shore. Lower trunks dissolve into it; the crowns above it are crisp,
  near-black silhouettes. So the fall with height is sharp, and a thin layer must be possible,
  not only a deep one. The mist is lit warm by the sunset sky. Behind the trees a ridge
  kilometres away is paler and bluer: distance haze, a second medium, separate from the mist.
  The water still reflects through the mist.
- **Grand Canyon at golden hour** (`live/verdicts/owner-reference-canyon-haze.png`). Each ridge
  behind the last is paler, warmer and lower in contrast, so depth reads as stacked planes.
  Every silhouette stays solid. The haze takes its colour from the low sun: warm, brightest
  toward the sun. This is distance haze over kilometres, with no ground layer.

What the three share, and what brief 5a's far fit broke: **a medium replaces the light behind
it with its own light.** The far fit replaced a far tree with the sky pixel behind it, so the
tree became see-through (`live/verdicts/run1-transparency-owner.png`). In every photograph the
far thing keeps its outline and converges on the colour of the lit medium in front of it.

**Two media, two scales.** Ground mist: metres thick, tens of metres of sight, a sharp fall
with height. Distance haze: aerosol through the whole air, kilometres of sight. The plan names
them separately and the window has an arm for each.

**Our scale against the canyon's (derived here).** The canyon's ridges stand 5 to 30 km off and
lose a third to two thirds of their contrast, an extinction of roughly 0.03 to 0.1 per km: 5 to
20 times our atmosphere's sea-level Mie extinction (0.0044 per km). Our canyon is a few
hundred metres to 1 km across, some 30 times smaller, so the same stacking needs the aerosol at
roughly 150 to 600 times physical. At 300 times, the transmittance is 0.67 at 300 m and 0.27 at
1 km. The lane's reading agrees from the other side: at physical strength the haze moves at most
2/255 over 2 km (`docs/plans/logs/0035.md`).

## Sources

- **"A Scalable and Production Ready Sky and Atmosphere Rendering Technique"**, Sébastien
  Hillaire, EGSR 2020 (Computer Graphics Forum 39(4)).
  <https://sebh.github.io/publications/egsr2020.pdf>, code
  <https://github.com/sebh/UnrealEngineSkyAtmosphere>. The aerial-perspective volume (section
  5.5) is a 32^3 camera-frustum table of the atmosphere's in-scattered light and transmittance,
  read at a surface's depth. What it does: makes a mountain 30 km away take the sky's colour at
  the right rate. What it does not do: anything visible at 1 km in clear air, anything lower
  than its slice (our first slice ends at 31 m, the second at 125 m), or fog. **The one idea
  taken:** the volume stays, as the carrier of the distance haze only; the mist does not go in
  it. (Paper text **not opened** this session; the volume's layout is as brief 5a built it from
  the paper.)
- **"Physically-based and Unified Volumetric Rendering in Frostbite"**, Sébastien Hillaire,
  SIGGRAPH 2015 Advances in Real-Time Rendering.
  <https://www.ea.com/frostbite/news/physically-based-unified-volumetric-rendering-in-frostbite>.
  Every medium is a set of physical properties (scattering, extinction, a phase `g`) and one
  rule applies them; a slice's in-scattered light is integrated in closed form,
  `S (1 - exp(-sigma d)) / sigma`, so a thick slice of dense fog neither gains nor loses
  energy. **The one idea taken:** the mist is a density, an albedo of one and a phase, lit by
  what lights the scene, and its integral along the ray is exact, not a blend factor. (Deck
  **not opened**; from memory and from the later sources that cite it.)
- **"Volumetric Fog: Unified compute shader based solution to atmospheric scattering"**,
  Bartlomiej Wronski, SIGGRAPH 2014 Advances in Real-Time Rendering.
  <https://advances.realtimerendering.com/s2014/wronski/bwronski_volumetric_fog_siggraph2014.pdf>.
  The froxel volume of Assassin's Creed 4: density and lit in-scatter per frustum cell, a
  front-to-back march over the slices, then one filtered fetch per pixel. The talk names its
  own limit: the result is soft and carries no detail finer than a cell. **The one idea taken,
  as a warning:** a froxel cannot hold an edge thinner than itself. A mist layer 3 m thick seen
  from 100 m is under two degrees tall, about one of our 32 rows, so the lake photograph's
  crisp crowns over dissolved trunks cannot come from the volume. (Slides **not opened**; the
  pipeline is from secondary write-ups.)
- **Exponential Height Fog**, Unreal Engine documentation.
  <https://dev.epicgames.com/documentation/en-us/unreal-engine/exponential-height-fog-in-unreal-engine>
  (opened). Fog Density is "the global density factor"; Fog Height Falloff "controls how the
  density increases as height decreases"; a second fog layer has its own density, falloff and
  height offset; Directional Inscattering "approximate[s] inscattering from a directional
  light" with an exponent for the cone's size; the sky atmosphere can feed the fog's
  non-directional colour. It is evaluated per pixel in closed form, with no volume. **The one
  idea taken:** the ground mist is this: a density that falls exponentially with height,
  integrated analytically along each pixel's ray, coloured by the sky's ambient plus a sun lobe.
  Two numbers the owner turns (density, falloff) and a base height make both the deep meadow
  mist and the thin lake layer. We take the phase function in place of Unreal's exponent and
  the sky's own light in place of a colour picker.
- **Volumetric Fog**, Unreal Engine documentation.
  <https://dev.epicgames.com/documentation/unreal-engine/volumetric-fog-in-unreal-engine>
  (opened). "Computes participating media density and lighting at every point in the camera
  frustum" in "relatively low-resolution" voxels "aligned to the camera frustum", with "a heavy
  temporal reprojection filter" whose side effect is that fast lights "leave lighting trails";
  water-based media "have an albedo close to 1"; inside its view distance it replaces the
  height fog's colour, so the two "can't be blended precisely". **The one idea taken:** what we
  leave out and why. Shadowed mist (shafts through trees, a lamp's cone) needs this volume and
  its temporal filter; that is M8's local fog (the backlog's "Smoke and valley fog"), not this
  brief. An unshadowed, analytically integrated mist needs neither.
- **"Creating the Atmospheric World of Red Dead Redemption 2: A Complete and Integrated
  Solution"**, Fabian Bauer, SIGGRAPH 2019 Advances in Real-Time Rendering.
  <https://advances.realtimerendering.com/s2019/index.htm> (abstract opened; slides **not
  opened**). The abstract's claim: techniques that follow physical light transport "while
  giving artists control". From a secondary write-up: fog is authored as a start height, a
  falloff and a density per region, a frustum volume carries the near range, and time of day
  and weather drive the values. **The one idea taken:** physically shaped, artist scaled. The
  shape of the medium is physics (exponential in height, a real phase, lit by the real sky);
  its amount is a number a person turns, well past what the air really holds, and a preset per
  time of day ("dawn mist") is the unit of authoring.
- **Koschmieder's visual range**, `V = 3.912 / sigma` (the distance at which contrast falls to
  2 %; from memory, **not opened**). It gives the density its meaning **(derived here)**: fog
  is a visual range under 1 km (extinction over 3.9 per km); the meadow photograph, with trees
  going at 100 to 150 m, is roughly 20 to 40 per km at the ground. Clear air at our sea-level
  values is a visual range past 100 km, which is why brief 5a showed nothing.
- **Photographs of layered ridges.** Wikimedia Commons, Category "Atmospheric perspective",
  <https://commons.wikimedia.org/wiki/Category:Atmospheric_perspective> (for instance "Blue
  ridge Mountains layered.jpg" and the Clingmans Dome views of the Great Smoky Mountains).
  **The one idea taken:** the test of distance haze is that planes separate. Each ridge is one
  flat tone, lighter than the one before it, and its top edge stays sharp against the next.
  Haze that softens edges or lets one ridge show through another is wrong.

## What follows for the engine

- A medium is `c T + S`: it dims what is behind it and adds its own light. It never blends
  toward the background.
- Ground mist is closed form per pixel (Unreal's height fog, lit physically). Distance haze is
  the aerosol in the volume brief 5a built, with a strength past physical.
- A strength past physical is applied on the view path only. Scaling the whole atmosphere 300
  times puts the low sun behind an optical depth near 9 at 10 degrees of elevation **(derived
  here:** 0.0044 per km, a 1.2 km scale height, an air mass of 5.6), which removes the warm
  light the canyon photograph is about.
- Shadowed, local and edited media are a different mechanism (a lit froxel volume) and stay
  with M8.
