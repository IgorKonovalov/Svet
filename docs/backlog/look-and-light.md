# Backlog: Look and light

Lighting, sky, far-field look, exposure, water and atmosphere entries from [`../backlog.md`](../backlog.md). Cold ideas live in [`../backlog-archive.md`](../backlog-archive.md).

## Far-field contact GTAO with plane-distance bilateral filter (owner, 2026-12-19)

From the 2026-12-19 teardown of `scallyw4g/bonsai` (`shaders/Ao.fragmentshader`, `Lighting.fragmentshader` `FilterAmbientOcclusion`): horizon-based screen-space GTAO over the existing hit buffer, filtered by a 4x4 bilateral kernel weighted by `dot(N, Ns)^16` and plane distance `|dot(Delta, N)| / (2 * PixelFootprint)` so 90-degree voxel corners stay crisp without cross-face bleed. Gated to far or unbaked pixels past `r_full`, it adds immediate canyon crevice grounding with zero `svet-world` or bake-store changes.
**Pick up:** after Option B's unified 3D sun walk lands, if far-field cliffs still need extra local crease grounding.

## Four-corner bilinear chunk climate and water tints (owner, 2026-12-19)

From the 2026-12-19 teardown of `voxelize/voxelize` (`server/world/voxels/chunk.rs` `biome_tints` & `water_tints`): 28 bytes per chunk (12 B RGB climate tint + 16 B premultiplied RGBA water tint at the 4 XZ corners, owned by generation and untouched by edits) smoothly bilinear-interpolated in the shader. Lets a single `grass`, `foliage` or `water` `u16` material row grade smoothly across regions (ADR-0101) and clear-to-muddy rivers without duplicating material rows or adding per-voxel bits.
**Pick up:** with the next biome or Water 1 (`Plan 0034` redrafted) pass.

## Canyon shadows, `F4` profile shimmer and per-profile discrepancies (owner, 2026-12-18)

In the 2026-12-18 early spin on `0143 + 0149 + 0150 + 0151` (`--source ruins` and `--castle`),
shadows in the ruins canyon read poorly, noticeable shimmer appears on some render profiles when
cycling `F4`, and different profiles exhibit distinct visual artefacts. Likely interacts with the
far-cliff sky-visibility seam, `sun_term` wall clamping and internal-resolution / FSR 2 profile
steps. **What it takes:** a side-by-side headless rehearsal strip and window comparison across all
four `F4` profiles (`Portable`, `Floor`, `High`, `Rich`) at fixed canyon poses, isolating each
profile's shadow and shimmer mechanism before fixing them together. **Pick up:** post-audit look
track, before [Plan 0146](../plans/0146-a-video-showcase-offline-path-takes.md) or paired with the
[Grand Canyon ruins look pass](world-and-streaming.md#overall-canyon-look-and-strata-against-grand-canyon-usa-reference-owner-2026-12-05-2026-12-18).

## Level-1 sun term clamps tall trunk heights to 30 voxels (`STORE_AREA_MAX`) (Plan 0145 Phase 7, 2026-12-17)

In Plan 0145's live window on grown woods (`~/Work/svet-live-archive/owner-stills/plan-0145/0145-trunk-dist-1-far.jpg`
to `0145-trunk-dist-3-near.jpg`), a giant redwood trunk stays sunlit at level 1 and switches
top-to-bottom to shaded across the level-0/level-1 dissolve seam at `switch_t[0] = 864`. `store_pack`
(`sun_term.wgsl:91, 162`) packs a cell's wall height into 4 bits (`STORE_AREA_MAX = 15` cells, at
most 30 voxels at level 1), and `store_frac` (`sun_term.wgsl:281`) clamps `z` into `[t.top - h + r,
t.top - r]`, so a 300-voxel trunk reads its top 30 sunlit voxels (plus the `k = 0` up-class mix),
whereas level 0 reads unclamped `p.z` under its crown (`store_line_frac`, `sun_term.wgsl:289-295`).
**What it takes:** stop clamping below `t.top - h` (reading shaded below the wall's base) or widen
the wall-height encoding. **Pick up:** when touching ADR-0112 far-to-near sun matching or grown
giant trees.

## Far-field cliffs past `r_full` read 1.0 sky visibility (no local AO or canyon horizon) (Plan 0145 Phase 7, 2026-12-17)

In Plan 0145's live window on ruins (`~/Work/svet-live-archive/owner-stills/plan-0145/0145-ruins-1-far-seam.jpg`,
`0145-ruins-2-near-contrast.jpg`), far cliffs show a sharp contrast seam against baked near cliffs
(matching Plan 0142 Phase 5's far sky error reading below: `0.081` against `0.0055` near). Past
`switch_t[0] = 864`, `reads_store(rec)` (`hitrec.wgsl:258-261`) is false; `sky_ray`
(`light.wgsl:169-196`) only marches the near mirror window (`walk.wgsl:794-803` misses immediately
outside `r_full`), and `above_column` (`walk.wgsl:67-82`) clamps `p.xy` to the near window's edge,
returning `1.0` sky visibility (zero alcove AO, zero opposite-canyon-wall blocking) for every far
cliff above that edge. **What it takes:** walking clip levels in `sky_ray` or baking coarse sky
visibility per clip column or cell. **Pick up:** with the next far-field lighting plan.

## An absent column shows its neighbours' faces through the hole before it lands (Plan 0145 Phase 1, 2026-12-16)

In Plan 0145's landing rig (`apps/flythrough/tests/gpu_load_light.rs`), before a chunk column
inside level 1's start lands, its pixels hit level-0 faces outside the column's box: their
direct light reads 0.45 of the landed value. A claim about the hit pass and the stand-ins'
cover, not the sun term, so not in Plan 0145 (taken on the architect's recommendation,
orchestrator, 2026-12-16). Readings: `docs/plans/logs/0145.md`, run 4. **Pick up:** if a window
through a load shows a dark hole where a column is still absent. **Evidence (Plan 0145 Phase 7,
2026-12-17):** triggered during fast ruins flight
(`~/Work/svet-live-archive/owner-stills/plan-0145/0145-ruins-3-far-cliffs.jpg`,
`0145-ruins-4-moving-holes.jpg`; `sync` deferred 375 to 751 near chunks): absent level-0 chunks
inside `switch_t[0]` are skipped as air (`walk.wgsl:511-512`) while `far_raster.wgsl:177-186`
discards `k == 1` inside `switch_t[0]`, exposing flat 64-voxel internal rock cross-sections
(including below `rock_floor` grey `stone`) and floating canyon rims over sky holes until those near
chunks land; pairs with view-ordered `Tier::Full` streaming and letting level 1 stand in for absent
level-0 chunks.

## The far's shimmer under the jitter has no mechanism's owner (architect, Plan 0136 Phase 3, 2026-12-12)

With the lighting at full resolution the far (past level 1's start) changes 1.96 % of its pixels a
frame at rest in the ruins against the near's 0.61, and its out-of-range share is 3.0 times the
near's at rest and 2.1 on a pan (Plan 0136's log, "Phase 3" and "Phase 3 re-read"). The key is a
mean at rest; the albedo and the shading normal at the jittered hit have none ahead of FSR 2, and
in motion the key is the store's value at the jittered hit. Plans 0136 and 0137 both leave
ADR-0112's read as it is. **What it takes:** Plan 0137's Phase 1 table for the far, by term.
**Pick up:** when that table names the term. In Plan 0136's window (2026-12-12) the owner saw no
shimmer and no dots at High, so nothing but the reading asks for it.
**The table, Plan 0142 Phase 5 (2026-12-15):** at Plan 0142's tip, equal to main's, the ratio
reads 3.46 at rest and 1.93 on run1's pan (the near 0.013 and 0.144 %, as in Plan 0136; the
far at rest 0.045 against 0.039 then). At rest against the 64-frame reference the far's excess
is the **sky** term (0.081 against 0.0148 for near under 2 px and 0.0055 for near 2 to 8 px),
then **albedo** (0.033 against 0.019: sub-pixel far coverage under the jitter); its key and
normals sit under the near's (Plan 0142's log, "Done-when 8"). The owner took Plan 0142's
answer: the ratio is a reading, the bar "each class at most main's". A mechanism starts from
the far hit's sky pair.

## A fallback's mean can take a store pixel's light (architect, 2026-12-07)

Plan 0033 brief 11h's code reading: the temporal pass sums the reprojected taps' accumulated
parts with no test of what kind of pixel wrote them, and a fallback holds its mean from
`FALLBACK_CAP` frames. Brief 11h removes the mean at far records, where the owner saw the wash.
Left: a field surface, a translucent hit or an entity whose history comes from a store face
beside it (the moments' w tells the kind). No reading attributes a defect to it. **What it
takes:** the accumulated target read at such a border after a pan. **Pick up:** if a held tint
shows beside an entity. Plan 0133 (closed 2026-12-13) removed the field surface and kept the
history at the far rest alone, so the border left is an entity's.

## A narrow far-normal band stalls the bake queue (architect, 2026-12-06)

Plan 0033 brief 11g's A-1 runs: `--far-normal 0,0.01` put every in-view chunk in the queue's near
band (`bake/queue/tiers.rs` takes its bands from the far normal's), and no job opened after the
pre-roll for 320 frames (`waiting reach 16`, 965 chunks in view waiting;
`docs/plans/logs/0033.md`, "A-1 re-read"). Not read: whether the knob off (`0,0`, the library's
default look) does the same past the light reach, and whether the queue's bands should hang on a
look knob at all. Pick up with the next plan that touches the queue's tiers, or at once if a
consumer runs the face look outdoors.

## Other worlds' skies: the Moon, Mars, Titan, inside Saturn's clouds (owner, 2026-12-06)

"What if I want another planet with a different atmosphere, the clouds of Saturn or the Moon?"
`svet_render::sky::Atmosphere` already takes a planet's radius, shell, Rayleigh, Mie (per
channel, absorbing), ozone, albedo and the sun's size and illuminance: an airless Moon, Mars'
dust or Titan's orange haze are parameter sets from measured values. Missing: a preset file per
world (the `.rig` grammar), stars and the sky bodies by day under a thin sky (Plan 0037), a
second sun, rings and their shadow, several cloud decks and no ground (a gas giant; the owner
sees it with huge storms, constant lightning lighting the clouds from inside, and tornadoes as
vortex volumes in the cloud march). **When:**
after the clouds' plans and the night sky's; the presets first, as data, nature-first and cheap (LUT-only).

## The haze too heavy and too near; humidity as its driver (owner, 2026-12-06)

After Plan 0033's window: "our haze is too heavy, and it should start a bit later"; "maybe we
should simulate humidity". The pick (`HAZE_PEAK` 1000 times physical Mie at a low sun, Plan 0035
brief 5a-w) is about 4.4 extinction a km, a Koschmieder visibility near 0.9 km: fog by the WMO's
line, 35 % of contrast gone at 100 m. It was chosen when the view ended near 32 m. **What it
would take:** first a stills sheet of the peak at 1000, 300, 100 and 30 on the low-sun hills and
the canyon for the owner's eye (a flag, a small chore); then humidity as the haze's driver
(relative humidity over the day, the aerosol's growth with it, a boundary-layer top the haze
stays under, dawn pooling in valleys), placed in the weather's haze state or the clouds' first
plan (Plan 0035 closed on its haze half, 2026-12-15). **When:** the humidity model at the
draft of the clouds' first plan or of the weather's redraft, whichever comes first. **Done
2026-12-06:** the sheet (`--aerial N` takes the peak); the owner picked x300 ("stunning"), now
`HAZE_PEAK`, a visibility near 3 km. Humidity as the driver stays open.

## A provisional sky glows in a closed hall (owner, 2026-12-04)

Plan 0124's window, run 9: the castle nave in the closed cave hall under `--sky on` glowed
pale blue for up to 90 s. With the column wait off, a chunk bakes before the hall's roof is
mirrored and its sky rays read open (`docs/plans/logs/0124.md`, "Runs 9 and 10 read headless"
and "The amendment after the window"). Plan 0124 Phase 6b drops the catch-ups that change
nothing and bakes the rest first in view; the glow then lasts until the roof's tops arrive
(about 8 s, loaded). **What it takes:** a spike that reads which of three removes it at what
cost: tops seeded by the source for columns the mirror has not seen (ADR-0070's Alternative
G as a seed), a re-bake as each top arrives, the footprint's columns streamed upward first.
**Pick up** if the owner still sees the glow after Plan 0124 closes.

## A parent's sky mean mixes covered and open faces (Plan 0124 Phase 7, 2026-12-05)

A parent record (and a chunk's summary) is one mean by direction, so a roof's upper face and
the floor under it are one population: a covered face with no record read 0.50 to 1.0 against
a record of 0 (`gpu_no_record`'s boxes; `docs/plans/logs/0124.md`, "The amendment after Phase
7's stop"). Plan 0124 caps a covered face's value (`COVER_CAP`), which bounds the leak and
leaves a dim room until its bake. **What it takes:** two means per direction, covered and
open by the column top at the bake, read by the face's own cover: a record-format change with
an ADR. **Pick up** if the owner sees the dim room, or picks (C) at Plan 0124's question 2.

## A second of settling after a turn: FSR 2's history (owner, 2026-11-26)

After the 60-degree turn of clip `S` (Plan 0104's close): 22.05 levels mean change at outline
pixels with FSR 2 at 1.5 against 0.007 with no upscaler, every geometric edge alike; the
exposure's settle is a smaller part. **A plan reads first:** render scale 1 and 2, jitter phases
8 and 32, FSR 2's history reset at the turn against kept; then the owner's eye on a clip pair.
**Pick up:** when he names it again, or with the crowns' plan if it takes the upscaler's inputs.

## The exposure at a pit's mouth, and how dug interiors should look (owner, 2026-11-20, 2026-11-27)

Looking down a pit he had dug (forest, 15:00): "exposure is too bright on beginning of tunnel",
the upper walls light blue-grey around a black bottom (screenshot
`live/owner-notes/2026-11-27-pit-mouth-exposure.png`, main checkout). Earlier (window 94a) a
small hole read lit: the record is right for its 8-voxel brick, but the bowl's own faces see
less (0.718 against 0.473). His call: a dug interior should read darker than the true aperture.
Candidates: metering on a mostly dark frame, the walls' bounce folded into the floor's record, an
occlusion term at concave faces. **Pick up:** a look plan that reads the two scenes first.
**2026-12-04:** the eye now compensates half (ADR-0033's amendment; "Auto exposure moves too
hard" closed there; the limits left the tree with Plan 0133, closed 2026-12-13); the owner
re-reads the pit mouth under it before any look plan.

## A black band between the forest canopy and the sky, seen from 20 m up (2026-11-26)

Plan 0093's hero candidate 9 (20 m above the forest at sunset, lamp off; command in
`docs/plans/logs/0093.md`): a black band across the width between canopy top and sky. Unread:
the residency's edge, the far normal's band, the fog's lower bound, the sky's horizon term.
**What it takes:** the still, the same pose at noon and with `--far-normal` off, a strip across
the band. **Pick up:** with Plan 0033's render half. **2026-12-05:** the owner saw a black band
below the horizon over the ruins' carved canyon too (Plan 0123's second canyon window, its
readings log); read both scenes in the same strip. Plan 0033 Phase 12 saves its stills and
Phase 13's window looks at it with the far field off and under each arm. **2026-12-06:** the
window gave it no verdict (the overlook: "no significant difference" between the settings);
still open, with Plan 0033's Phase 9.

## Dotted rows and moire on near slopes under a low sun (owner's window, 2026-12-06)

Plan 0033's Phase 13 window, run 6: the outdoor forest pose at `--sun 10,270`, sparse trees, the
far field's raster, lighting at full resolution, fly at x -41.7 y -5513.1 z 725.8. The near
slopes in the lower right show dotted rows and a moire
(`live/verdicts/forest-lowsun-lighting-full-noshimmer.png` in the plan's worktree; the session's
notes in `docs/plans/logs/0033.md`, "Phase 13"). Logged, not judged, and no plan reads it: it is
near-field (level 0), so neither Plan 0033's brief 11e (the far band) nor Plan 0134 (the far key
horizon on stepped walls) covers it. Unread: the key light's source on a grazing slope, the
near far normal's band, the speckle. **What it takes:** the pose headless at half and full
lighting, a term split of the slope (the strip tool). **Pick up:** when the owner names it in a
window again, or with Plan 0033's Phase 9.

## Rings of dark dots on grass slopes (window 0133, 2026-12-12)

Seen in both of the owner's stills of window 0133
(`~/Work/svet-live-archive/owner-stills/plan-0133/owner-11-no-spider-shadow.png` and
`owner-12-tree-shadow-on-spider.png`): arcs and rings of dark dots and short streaks on the lit
grass slopes, following the terrain's contour steps and the edges of the trees' shadows. On main:
the base's headless still at the lane's pose is byte-identical to Plan 0133's
(`docs/plans/logs/0133.md`, "The spiders' sun shadow"), at `--time 15:00`, so not only under a
low sun. Likely the same fault as "Dotted rows and moire on near slopes under a low sun" above
(near field, level 0), not attributed: the column horizon read at a contour step's riser, the
far normal's band, a cover source. **What it takes:** that entry's reading (the pose headless,
a term split of the slope with the strip tool), at this pose too. **Pick up:** with that entry;
the two close together.

## A mip by majority can drop a roof one or two voxels thick

Raised 2026-11-22, untested: at LOD 1 the mip's majority rule may remove a 1 to 2 voxel roof (the
tunnel at x 266 to 290) and let the sun into an enclosed place at a distance. Any far geometry
read from a coarser mip (far hits, visibility) wants "any solid" coverage, not the majority.
**What it takes:** a CPU test of the mip of a one-voxel slab over air, and a reading of the far
shadow under it. **Pick up:** with Plan 0033's render half, which reads coarser mips for far hits.
## Mip exposure at a chunk face: a surface on the face between two chunks downsamples to the material below (Plan 0113 Phase 4, 2026-12-01)

The `Half` downsample reads exposure inside its own chunk, so a voxel whose air neighbour sits
in the next chunk is not exposed; a cell whose exposed children all lie on that face falls back
to the all-children majority (ties to the lower id). On terrain, a thin surface material (moss,
snow, sand over stone) vanishes from the mips on every chunk-face layer, a band every 6.4 m of
height at distance. Plan 0113's decorated slab at `z = 64` read 0 moss cells against 4096 on
the coarse grid. Fix in the mips (read the neighbour chunk's face, or the coarse grid's
exposure); measure the on-screen band first.

## The fired lights' grain: the list lights' visibility on a running mean

Parked 2026-11-18 (Plan 0086 Phase 22, "when I shoot light, walls becoming grainy"; Phase 16 read
it as the list lights', not the sky's: five lights fired, the lit patch's p99 change 25 to 28
levels in flight and 5 to 6 at rest, the same with the sky off). In flight the list changes every
frame and `LIGHTING_LIGHTS_CHANGED` takes the direct part's sample as it is. **What it takes:** the
list lights' shadow visibility on a running mean of its own, reprojected and reset where the light
moves; a running mean is a screen history, which ADR-0082 took out of the default pass, so the
mechanism is chosen again under that ADR after the grain is read under today's defaults. **Pick
up** when a consumer fires lights at walls in the dark, or the owner calls the grain.

## A `Uniform` emitter brick gives no light samples

Noted 2026-11-13: `note_lights` scans `Full` bricks only, so a brick made entirely of one emissive
material contributes no light samples, even on its faces toward air. Not seen on screen. A look
check: a solid emissive block of 8 or more voxels a side in the cave beside a hollow one.

## Darker scenes, and light intensity varied by seed (2026-11-15)

The owner: "we should make lights darker, or random in darkness as well". The cave's ore is
Plan 0126's; left here is a seeded per-light intensity spread in the other test scenes (the
scale over the table is ADR-0045, the per-light intensity ADR-0044). **Pick up:** after Plan
0126's window, and after the Windows brightness entry (Tooling) is explained.

## Light shafts inside structures and through haze (owner, 2026-11-20)

Inside the castle's keep: "it would be nice in the future rays of light inside such
structures"; outdoors, the micro voxel landscapes video shows faint shafts between trunks (its
trait 4). A low-resolution in-scattering march along the view ray that samples the key light's
shadow, stable while it converges. No plan carries it (Plan 0035 lists shafts out of scope).
**Pick up:** as an arm of the clouds' first plan (Plan 0035 closed on its haze half,
2026-12-15), or with the castle's root light fixes.
2026-12-06, the same gap outdoors: with the sun behind a canyon wall the haze's sun glow shows
over the wall as if the rock were not there, because the haze's in-scattering takes no shadow
(the owner's still: plan-0033 `live/verdicts/sun-glow-through-mountain.png`). The shadowed
march above fixes both; nature-first and costed per profile.
2026-12-08, seen again at the castle's approach at 08:00: the sun's glow shows through the
fortress's towers and curtain wall (`~/Work/svet-live-archive/owner-stills/plan-0120/
0120-haze-glow-through-wall.png`), and inside the church: the nave fills with a sunlit glow
under a closed roof (`0120-haze-glow-inside-church.png`). Second owner report, so it is owed a
plan, not a pick-up.

## Smoke and valley fog: a game-writable local media volume (wanted, owner 2026-12-02)

"We will definitely need smoke and valley fog." An engine mechanism to design: a coarse density
grid near the camera (and/or per region) that a consumer writes (smoke, steam, a fog bank), plus
a valley-fog source by height above ground and terrain hollows, sampled at the M8 slot of Plan
0035's `media` section and its shadow and sky reductions. The sky stays ADR-0030's. **What it
takes:** an ADR beside ADR-0030 (volume against shell; froxels, a world-space grid or a clipmap;
who writes it; cosmetic or replayed; the light through it; nothing in the bake). **Order:** after
the clouds' plans (Plan 0035's brief 5b, moved out at its close) and the weather's haze term. Long form (the owner
questions for the ADR, the risks) in the archive.

## Mirrors, lenses and a turning lighthouse (owner, 2026-12-03)

After Plan 0126's beacon window: "later we can do a real lighthouse, and for that we need a light
that has direction ... will we be able to make mirrors, lenses etc?" What exists: the frame's
light list (ADR-0044) already takes spot lights (`dir` and a cone), so a consumer can turn a
beam every frame today; what is missing is the beam seen in the air, which is "Light shafts"
above or the media volume below. Mirrors and lenses: the marcher has no reflected or refracted
ray for solid rows today (glass is transmission only, ADR-0047); Plan 0034 (water) brings a
reflected ray and refraction for liquids, and a mirror or lens row would generalise them to a
material property (a specular share and an index of refraction per row), each a second march
for the pixels that show one. **What it takes:** an ADR after Plan 0034 lands (one bounce or
more, the cost per pixel against `docs/nfr.md`, how the bake and the light store see them,
caustics out of scope). **Pick up:** after Plan 0034's reflection phases.

## Root light fixes after the castle's window: a plan's outline (owner, 2026-12-08)

Plan 0120's window: "architecture is great, the only problems are lighting", then "i don't
think we should address castle by settings, we should fix root problem instead". The castle
merges as built; the four findings are engine work (stills in
`~/Work/svet-live-archive/owner-stills/plan-0120/`, the words in `docs/plans/logs/0120.md`,
Phase 7). The recommended order, stable image first: (1) a spike at the owner's poses and
hours that splits the dawn blotches and the window smear into their sources and reads the
castle's glass as ADR-0047 rows; (2) the haze's in-scatter shadowed ("Light shafts" above,
twice reported, its mechanism known); (3) the glass (next entry, an ADR); (4) the blotches'
fix the spike names. One plan or two (2 can ride the clouds' first plan) is the draft's call.
**Pick up:** first on the look track, with the light-on-load spike of "Next up" (owner,
2026-12-15; was: right after Plan 0033 closes).

## Glass lit by the sky behind it, not self-lit (owner, 2026-12-08)

"At sunset the castle is very bright", from the windows and not from light inside; "the glass
doesn't look like glass, more like a coloured panel" (`0120-dusk-glass-glow-outside.png`,
`0120-dusk-glass-lit-vault.png`, `0120-glass-flat-panel-outside.png`). The castle's glass is
opaque emitting rows, constant against an exposure that moves about 100 times over the day.
Wanted, from nature: a pane as bright as the daylight it passes, dark from outside, with a
little of the sky on it, and its colour on the floor. ADR-0047's translucent rows already
filter what is behind them and pass the light rays whole, so the spike first reads the castle
with such rows. **What it takes:** an ADR beside ADR-0047: a per-channel transmittance on key,
sky and bake rays through translucent rows (the absorb walk carries a scalar one), the sky in
the pane's reflected share, perhaps diffusion. Rejected: an emission scaled by the sky's
level (it lights the room from no direction and still glows from outside). The plan re-blesses
Plan 0120's sun goldens and the README's castle. Takes Plan 0120's "coloured light" followup.

## Blotchy indirect light in a dim interior and on walls at dawn (owner, 2026-12-08)

"Strange light inside in the early morning": cloud-like blotches on the church's apse vault at
dawn (`0120-dawn-apse-blotchy-light.png`), and the same mottling on the sunless outside walls
(`0120-glass-flat-panel-outside.png`). The source is unread; guesses: the brick records' few
sky samples shown at a high exposure, or the half-resolution light's denoise. In the same
still the open apse tracery reads pure white beside the coloured glass: the sky at an interior
exposure, a matter for the exposure entries, not a glazing pick. **What it takes:** the
outline's spike (composite, direct, indirect and temporal read apart at the pose, still and
moving), then the fix it names.

## Smeared stripes over the church's side windows (owner, 2026-12-08)

In `0120-dawn-apse-blotchy-light.png` the nave's side windows carry diagonal smeared stripes
of the glass's colours along their reveals. Unread; guesses: the emitting glass's light on the
jambs stretched by the denoise or the upscaler's history at a grazing angle. It may leave when
the glass stops emitting. **What it takes:** read in the outline's spike with the glass both
ways; a fix only if it stays.

## Unbaked roofed-interior sky-ray fireflies in `castle_sun_nave_golden` (soak, 2026-12-19)

After Plan 0145 Phase 8 removed the `far_normal_weight >= 1.0` cutoff on unbaked covered faces,
`castle_sun_ward_golden` improved sharply (eliminating pitch-black unbaked towers; re-blessed ahead
of `v0.98.0`), while `castle_sun_nave_golden` (an unbaked roofed church interior past radius 1
around `eye`) stopped reading fake bright open-sky column light on the right wall but now shows
sparse blue stochastic sky-ray fireflies on the dark center wall under the rose window until the
bake queue lands on it (`live/castle-check/before-nave.png` vs `after-nave.png`).
`castle_sun_nave_golden` stays intentionally un-blessed until the fireflies are resolved. **What it
takes:** firefly clamping or variance gating on unbaked covered-face sky rays in dark interiors.
**Pick up:** Look Polish wave (`v0.99.0`), alongside the castle root light fixes above.

## Per-source indirect light (2026-10-22, reaffirmed 2026-11-04)

The owner wants bounce light only from some sources ("fire on a stick or fire in a dungeon"; the
headlamp and simple lights direct only). ADR-0043 shrank the probes to a lamp-bounce channel;
Plan 0058 built the per-light `BOUNCE` flag. Left: the per-emissive-material flag and the
channel's redesign. A cave mouth gets no bounced sun until this is taken. **Pick up:** when the
first consumer's torches need bounce, or the owner asks.

## More than sixteen lights: a world-space light grid (2026-11-10)

ADR-0044 shades sixteen list lights, each pixel looping over all; 64 glowing creatures meet the
cap first. A grid of cells around the camera (a guess: 16-voxel cells, 64 a side) holding a bit
mask of the lights in reach; world space, because the bounce channel and the change mask need it
off-pixel. The cheaper first step: the engine picks the sixteen that matter most, with
hysteresis. Cost per light in reach: 0.17 ms RTX, 1.54 ms RENOIR (Plan 0058). **Pick up:** when
a scene wants more than sixteen; an ADR amending ADR-0044.

## Flowing water on screen: a flow field, flow-aligned waves, a river's slope (2026-12-02)

From the micro voxel rivers review (water 2 and 3): ripples stretched along the flow, a surface
tilted downhill, boats drifting. **What it takes:** a flow vector per liquid surface column,
supplied by the source and carried by the mirror; the wave normal stretched along it and tilted
by the gradient; risers shaded as surface; the same vector read by floating bodies. **Owner,
2026-12-02:** a followup plan after Plan 0034's Phase 9 window; the river's generation stays the
consumer's ("Rivers and lakes by drainage", World).

## Moving water drawn through a cosmetic GPU height field over the liquid voxels (2026-12-02)

From the GPU water review: a render-side skin (a virtual-pipe height field in a window around
the camera, stepped by the game's ticks, relaxing toward the mirror's liquid voxels and clamped
within one voxel of them) that drives the normal, a slab silhouette at Rich, foam and the flow
vector; it never writes a voxel. Rejected: GPU simulation as the truth, a rasterised mesh.
**Owner, 2026-12-02:** stays here; its ADR is drafted alongside ADR-0094's plan after M10. Long
form (the frames pass, the scenes for its readings) in the archive.

## A trunk under its own crown gets no sun once settled (owner, 2026-12-15)

At rest, with every record landed, a grown giant's trunk reads (25,23,23) near and (46,47,47)
as a level-1 record: no sun at all, because the key's far visibility is the column horizon
(`key far column`, `key cover off`, the defaults) and a column under a crown top is shadowed
whole, however porous the crown
([the light-on-load spike](../reviews/2026-12-15-light-on-load-spike.md), owner question 1).
The owner: not part of Plan 0145, which is the load only; its own look question. Candidates,
unread: a cover source under a canopy (ADR-0084's setting, off), a porosity per column cell
in the sun term, the baked key ray where a record holds one. **Pick up:** a look plan on the
woods' light at rest, with a still under the crown at noon and at a low sun first. Stills:
`owner-stills/spike-light-on-load/sizes-trunk-f00001-00080-00160-01499.png` in the live
archive.

## A lit strip in a shadow and a dark band on the ruins' lake, at rest (owner, 2026-12-15)

Over the ruins' first lake (`--source ruins --seed 1 --eye 1448,1000,-400,90,-33`) a lit strip
inside a shadow and a dark band on the water run along the sun's azimuth, the shape of the
owner's still `owner-stills/plan-0142/0142a-img22.png`. Not the load's: a run with every level
whole before frame 0 (`--settle-far`) shows both, 0.7 % mean difference from the settled
frame of a loading run (`owner-stills/spike-light-on-load/ruins-lakepose-settledfar-f00119.png`
and `ruins-lakepose-f01499.png`;
[the spike](../reviews/2026-12-15-light-on-load-spike.md), cause 4 iii). A fault of the sun term
at rest, outside Plan 0145. **What it takes:** a reading of which tile, layer and class the
strip's and the band's pixels read (`lit_read`, `store_own_visibility`), at that pose,
settled. **Pick up:** its own small plan in the look queue, or the water plan if the band
turns out to be the lake's.

## Frame 0 of a headless run is white (2026-12-15)

Every headless run's first frame reads a mean of 251 of 255: the exposure starts at 1.0
(`crates/svet-render/src/exposure.rs`). Not checked in a window
([the light-on-load spike](../reviews/2026-12-15-light-on-load-spike.md), section 1).
**What it takes:** one look at a window's first frame; if it shows, the exposure starts from
the scene's first metered value.

## The sun walk's levers not taken, and the light pass's cost with entities (Plan 0140, 2026-12-13)

Plan 0140's Phase 2 read the entity-only sun walk over its guess; its Phase 4 takes the
first-hit exit only (the lane's two days). Left, with the readings in `docs/plans/logs/0140.md`:
- **The horizon skip:** no walk where `key_horizon_at` already reads 0. Saves in shade, nothing
  on open ground; at the half tier the light pass and the temporal pass can disagree along a
  shadow's edge, so it needs a reading of the pixels that change.
- **A length cap on the walk:** unread whether the cost follows the ray's length past the root
  box; it cuts long shadows at a low sun, the owner's to judge.
- **The first-hit exit for the other `.found`-only callers** (the list lights' shadow rays,
  `sky_shadowed`): it changes which pixels `entity_fresh` marks.
- **The default light pass with entities drawn:** 0.08 ms with none, 1.3 to 1.4 ms at 4
  spiders, 2.6 to 2.9 ms with the part cap full, straight down from 14 m, RTX, Floor, before
  any walk. Not attributed. **What it takes:** a `profile-top.mjs --against` diff of the two
  dumps and the entity hit's own rays counted.

**Pick up:** the next entities plan that reads the light pass, or a RENOIR reading at Portable
that names the walk.

## A fresh hole's light lands a frame late in scene B (owner, 2026-12-15)

`flicker::a_fresh_hole_holds_its_value_until_its_light_lands` (soak) at the spawn pose: scene A
passes with the accepted ring (RING_AT 1.15 at D+0, 0.90 at D+1). Scene B's dig 5 lands at D+3
against the D+2 bound, and the ring reads white on 21.67 % of its pixels for 2 frames (black-32
2.93 %, white-16 0.28 %). This is a real flash. The owner kept the bar: the test stays red, and
the landing mechanism gets its own small plan (what dig 5 waits on in B; the soak chore's logs
hold the readings). **Pick up:** that plan, next in the look queue after Plan 0131 merges, since
0131 moves the landing fade into the light pass.
