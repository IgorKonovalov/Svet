# 0035: Aerial perspective over the near and far field, and volumetric clouds that shadow the ground

> **Status:** done (2026-12-15), closed on its haze half: the aerial perspective and the haze and mist media shipped; no cloud was built, and the clouds become new plans drafted at their turn
> **Close (2026-12-15, the owner's answer 3 (a) to [the open plans review](../../reviews/2026-12-15-open-plans.md)):**
> **shipped**, on main since 2026-12-05: the brief 5 set, which is the aerial-perspective volume in the composite, the
> distance haze and the ground mist as lit media, the enclosed camera's weight, the media by the sun, the dawn golden
> and the README's two dawn stills (briefs 5a, 5c, 5d, 5e, 5f and 5g; the part review of 2026-12-05 read 5a to 5f). The
> haze's peak moved after this text: the owner picked 300 on 2026-12-06, the plan says 1000. **Moved out**, to the
> clouds' plans (density and lit clouds with a window after the first lit arm, then the amortised march and the
> shadow): Phases 1 to 4, brief 5b, Phases 6 to 9, the composite-slot amendment the part review asked for before
> Phase 4, the `## Followups`, and the owner's two inputs in `docs/backlog.md` (humidity as the haze's driver, light
> shafts as an arm). The cloud phases below are design notes for those drafts, not a contract: the review lists what
> the tree no longer has under them. ADR-0030 stays proposed and is redrafted with the first of them. No close review
> ran at this close; nothing was built or measured for it.
> **Created:** 2026-10-22
> **Milestone:** M10: Outdoors in [`docs/roadmap.md`](../../roadmap.md)
> **Related ADRs:** [ADR-0030](../../adrs/0030-volumetric-cloud-shell-amortised-march-and-projected-shadow-map.md)
> (proposed with this plan), ADR-0018, ADR-0026, ADR-0027, ADR-0028, ADR-0031, ADR-0044, ADR-0046, ADR-0055, ADR-0061,
> ADR-0070, ADR-0076, ADR-0090
> **Source:** the owner's interview of 2026-10-22; the roadmap's M8 note on fog, dust and smoke (long form in the log).
> **Starts after:** the brief 5 set is first and merges to main before Plan 0033's render half; the cloud phases start
> on main after Plan 0034 merges. `dev` re-reads every path at its base: the tree's names win.
> **Written against:** [Plan 0032](0032-sun-and-sky-hillaire-atmosphere-time-of-day-and-an-outdoor-testbed.md)'s
> section "Interface for Plans 0033 to 0037", Plan 0058's direct target, Plan 0086's Interface, and main 3b3986d0 (the
> 2026-11-17 re-read). The probe volume (ADR-0043) takes no sky, sun or cloud term. Readings: `docs/plans/logs/0035.md`.

## TL;DR

Two things make an outdoor view read as outdoors: distance haze and a sky with weight in it. This plan builds the
aerial-perspective volume ADR-0026 leaves to it (Hillaire 2020's 32^3 froxel LUT from Plan 0032's LUTs) and applies it
to every surface pixel, near and far field, in the composite. Over it sit two lit media the owner tunes (brief 5c): a
distance haze (the aerosol, turned up past physical) and a ground mist (thin or deep, heavier at the ground). Each dims
what is behind it and adds its own light; neither blends toward the sky. That part runs first. It then adds a volumetric
cloud layer: a spherical shell at 1.5 to 4 km whose density is seeded Perlin-Worley and Worley noise shaped by a weather
map, ray-marched at half the internal resolution per axis, one pixel in every 2 x 2 per frame, with a reconstruction
pass that reprojects the rest by the cloud's depth and the wind. Clouds are lit by the sun or the moon through a short
cone march with three scattering octaves and an ambient term. A 512 x 512 transmittance map, projected along the light
onto the shell's base, multiplies the key light's visibility where it is read, and a small map of the sky under clouds
feeds Plan 0086's `E_sky` reduction. The cloud walking skeleton is Phase 1's flat grey overcast slab over an empty
world, and a headless test that reads its front depth at 1500 m from the ground and at 1000 m from 5 km above.

## Context & problem

After Plan 0032 the outdoor testbed has a physically based clear sky, a sun and a moon, and after Plan 0033 terrain to
about 1 km. Distant terrain has the same contrast as near terrain, so the far field reads as a model, and the owner's
target look (2026-11-28) leans on a very long view in haze. The sky is always clear: no cloud, no overcast light, no
moving shadow, and no surface Plan 0036's weather can attach to (ADR-0031 hands coverage to this plan).

Outdoors is a general engine capability (owner, 2026-10-22). Nothing here names a game concept: the game sets coverage,
type, precipitation and wind, or lets Plan 0036's `Weather` set them; the engine reads no clock.

Facts the design uses:

- **Sphere arithmetic.** With ground radius `R = 6360 km` and a shell from 1.5 to 4.0 km, a ray from the ground spans:
  straight up, 1.5 to 4.0 km; at 30 degrees of elevation, 2.999 to 7.992 km; at 5 degrees, 16.953 to 44.151 km; at 2
  degrees, 39.475 to 94.524 km; horizontal, from 138.14 km. From 2 km (inside) it spans 0 to 2.0 km up and 0 to 0.5 km
  down; from 5 km looking down, 1.0 to 3.5 km. These are the Phase 1 test table.
- **The near and far field write one hit buffer.** The record carries `t` per pixel (`BIG` on a miss); the far field is
  the same walk continued into coarser clip levels, and its hit carries its level in the record's bits 7 and 8. The
  march clips at `t` and the composite tests against it.
- **What Plan 0032 offers.** World +z is up, +x east, +y north; `sky_altitude(p)` maps a position to metres.
  `sky_radiance(d)` and `transmittance(alt_m, mu)` are linear and not pre-exposed. A plan that draws on miss pixels adds
  absolute radiance to the composite's `c` times `exposure_now()` once; the meter reads `c / ex`, so anything added to
  `c` is metered. The key light (the sun above the horizon, else the moon, else none) is in the sky uniform. The direct
  target's accumulation follows a change to 90 % within eleven frames. A term that changes the direct target frame to
  frame stays under the upscalers' mask thresholds or adds its own now-and-then pair, and raises neither
  `LIGHTING_LIGHTS_CHANGED` nor `LIGHTING_EMISSION_CHANGED`. No sky, sun, cloud or weather term enters the bake.
- **What Plan 0086 changes (ADR-0070).** The sky term at a face is `v(n) E_sky(n)`: a visibility baked per brick
  direction times six axis irradiances reduced from the sky-view LUT each frame. The sky ray runs only where the store
  is stale and scores 1 or 0. The key light's visibility may move onto the same 64-frame running mean (0086 Phase 6,
  after a reading). A plan that changes the sky's radiance changes `E_sky`.
- **Cloud radiance fits the target.** The brightest cloud radiance is forward-scattered sunlight, the sun's illuminance
  times `HG(0.8, 0) = 3.58`: about 10 700 at the draft's illuminance guess of 3000. `common.wgsl`'s `HDR_MAX` is 60 000
  and the direct and irradiance stores clamp to it.
- **FSR 2 reprojects a miss by its ray direction** (`fsr2/input.wgsl`) and does not follow the wind. The cloud image
  must be temporally stable by itself (the reconstruction pass), and FSR 2 must be told not to lean on its history where
  cloud moves over the pixel.
- **The bake compiles `march.wgsl` and `light.wgsl`** (`bake_source()`, `bake/pipeline.rs`), and its layout is the
  shared `world_layout`. The cloud terms live in a source of their own.

## Decision

**We apply the aerial perspective in the composite and render clouds per ADR-0030.**

- **Aerial perspective.** A new `sky_aerial.wgsl` pass builds the volume every frame per view: 32 x 32 x 32
  `rgba16float`, in-scattered radiance per unit illuminance (rgb, both bodies summed as the sky-view LUT does) and mean
  transmittance (a), integrated along each froxel column from the camera with Plan 0032's `transmittance` and
  multiple-scattering lookups. Depth slices are quadratic, slice `k` ending at `32 km * (k / 32)^2`, so 1 km spans the
  first six slices (`32 km * (6/32)^2 = 1.125 km`) and the last is 1.97 km thick. In `composite.wgsl` every surface
  pixel's pre-exposed radiance `L` at hit distance `t` becomes `L * T_ap(uv, t) + S_ap(uv, t) * exposure_now()`, near
  and far field alike, and the cloud pass applies the same to each cloud sample at its depth. Beyond 32 km a cloud reads
  the last slice. A primary miss is not touched: the sky-view LUT holds the whole path.
- **Two lit media the owner tunes** (owner, 2026-12-04; targets and sources in
  [the reference](../../references/aerial-perspective-and-mist.md)). The far fit is removed: it replaced a far hit with the
  sky behind it, which is transparency. Both media are `c T + S` and are scene input on `Sky`, like the atmosphere (a
  game drives them by time of day and weather), not settings rows. They bind nothing new: the sky uniform's `haze` word
  and `mist` vector carry them, in its old padding.
  - **Distance haze.** `Sky::haze: f32` (1 is physical) multiplies the Mie scattering and extinction inside
    `sky_aerial.wgsl`'s march only. The sun's own path and the sky LUTs stay physical, so a low sun keeps its warm light
    and the haze takes it through the Mie phase the march already has. A far hit converges on the haze's colour.
  - **Ground mist.** `Sky::mist: Mist { density_per_km, falloff_m, base_m, g }`: density `density * exp(-max(h - base,
    0) / falloff)`, constant below the base. The `media` section integrates it along each pixel's ray in closed form
    (two pieces, split at the base plane), which the volume's slices (31 m, 125 m) cannot hold. `T = exp(-tau)`, `S =
    (1 - T) J ex`, `J` the mean sky radiance (from `sky_e`) plus the key light (`sky.key_e`, dimmed by the mist's own
    slant depth) times Henyey-Greenstein at `g`. Albedo one. It runs after the haze, and on misses too.
  - **The view's end and the void.** A miss takes the mist with `t` unbounded, so the horizon and the unstreamed void
    read as the mist's colour, what a far hit converges on. A downward miss takes the haze as a hit on the base plane
    would. With both media off or physical the void band stays dark until Plan 0033's far field fills it.
  - **Where the sky ends (briefs 5d, 5e).** One weight per pixel scales both media whole: 0 where the hit and the
    camera are both enclosed, 1 in the open. The sun's shadow in open air is M8's. The testbed ties its picks to the
    sun, and its mist to the forest scene.
- **One composite rule for every medium, two volumes.** The composite applies media from far to near: aerial perspective
  on the surface (the haze in it), then the ground mist, then clouds, then (M8, later) the local fog volume, each as `L
  = L * T + S` at the pixel and its depth. M8's fog is not put in the aerial volume: that spans 32 km in 32 slices and
  holds only the atmosphere, while dust and smoke need decimetre to metre slices over the first 100 m and edit-driven
  density. They share the rule and its place, a `media` section of `composite.wgsl`; M8's plan adds its term after the
  clouds.
- **The media section sits ahead of the variant select, and is metered.** It modifies `c` after the hit's emission and
  before the translucent layer, so the display variant, FSR 2's HDR variant (a text replacement of `HDR_TARGET`) and the
  exposure meter all carry haze and cloud with no branch of their own.
- **The shell and the density.** Shell base 1.5 km, top 4.0 km above Plan 0032's ground altitude (both `CloudParams`
  fields). Density follows Schneider 2015 and the Nubis talks: base volume 128^3 `rgba8unorm` (R a Perlin-Worley, GBA
  Worley fBm at 4, 8 and 16 cells per tile), detail volume 32^3 `rgba8unorm` (RGB Worley fBm at 2, 4, 8 cells per tile),
  a 128^2 `rgba8unorm` curl-noise texture, all tileable, generated once by `cloud_noise.wgsl` from `CloudParams::seed`
  with full mip chains.
- **The weather map.** A 512 x 512 `rgba8unorm` texture over `extent_m` (32 km by default) with repeat addressing,
  generated from the seed or supplied by the game. Its channels are a contract Plan 0036 conforms to: **R coverage, G
  precipitation, B cloud type, A unused and written 0.** G is what Plan 0036 drives; this plan only darkens the cloud
  base by it. No glow or lightning slot. Effective coverage is `clamp(R + 2 * (coverage - 0.5), 0, 1)` and effective
  type `clamp(B + 2 * (cloud_type - 0.5), 0, 1)`, so `coverage = 0` is no cloud and `coverage = 1` is overcast whatever
  the map says. The base shape is remapped by coverage, multiplied by a height profile per type (stratus low and thin,
  cumulus tall and rounded), and eroded by the curl-distorted detail, wispy at the base and billowy at the top. Map and
  noise sample at `world_xy_m + wind_offset_m` (z is up) and the altitude.
- **Lighting of the cloud.** Per view sample: `sigma_t = extinction * density` (0.05 per metre, a guess to tune by eye),
  albedo 0.99, Hillaire 2016's energy-conserving step integral, three octaves with extinction, scattering and
  eccentricity scaled by 0.5 per octave, a phase blending Henyey-Greenstein lobes at `g = 0.8` and `g = -0.5`. The key
  light is the body in the sky uniform, its radiance through `transmittance(alt, mu)` at the sample's altitude; a
  seven-sample cone march toward it (six near samples and one far one, detail noise on the first three) gives its
  transmittance. With no key light the cloud takes the ambient term alone: a `cloud_ambient` dispatch reduces the
  sky-view LUT's upper hemisphere to one irradiance, scaled from the ground's bounce at the shell base to the full value
  at the top. Schneider's Beer-Powder term is the switchable alternative.
- **Resolution and time.** The cloud buffer is half the internal size per axis. The march dispatches one pixel per 2 x 2
  block (`OneInFour`, the default), one per 4 x 4 (`OneInSixteen`), or every pixel (`Every`, used inside the shell and
  by the goldens); the marched pixel follows a Bayer order of the frame index and starts at a blue-noise offset. The
  reconstruction pass reprojects every pixel's transmittance-weighted mean depth through the previous view after
  subtracting the frame's wind displacement, clamps the history to the box of this frame's marched neighbours, blends a
  marched pixel at 0.25 over valid history, takes the history alone for the others, and falls back to the nearest
  marched neighbour where history is invalid.
- **Composite.** The cloud buffer is upsampled with bilinear weights zeroed for texels whose front depth lies beyond the
  pixel's hit `t`, then applied after the aerial perspective and before the translucent layers. Its absolute radiance is
  multiplied by `exposure_now()` there, once.
- **Cloud shadow.** `cloud_shadow.wgsl` rebuilds a 512 x 512 `r32float` transmittance map every frame over a 4 km
  square, texel-snapped (7.8125 m per texel), centred where the camera projects along the key light onto the plane of
  the shell base; a texel marches 16 base-shape samples along the light through the shell, capped at 10 km of path. A
  receiver at `p` reads the texel where `p + light_dir * (base_alt - alt(p)) / light_dir.z` lands; off the square, with
  the light below 2 degrees of elevation or with no key light it reads the square's mean transmittance (1 with no key
  light). `cloud_sun_transmittance(p)` multiplies the key light **at the read, after whichever history its visibility
  rides** (owner, 2026-11-17): the pair stores the geometric 0-or-1 visibility, the map's value is deterministic per
  pixel and needs no history, so a shadow step reaches the ground on the next frame where the key light is on Plan
  0086's pair. Where it stays on the direct target, the multiplier enters `key_sample` and the blend's eleven frames
  stand. Near-field and far-field receivers darken under the same cloud.
- **A moving shadow and the upscalers.** The upscalers' comparison gains a now-and-then pair: the map of this frame and
  of the frame before, each with its square's origin, two copies that swap. The mask compares `key_light_at(p, n) *
  cloud_sun_transmittance` under the two and marks the pixel changed and reactive past Plan 0058's `change_abs` and
  `change_rel`. It sets neither lighting change bit, and not Plan 0086's sky-change bit (which resets the whole direct
  accumulation).
- **The sky under clouds.** A 128 x 64 `rgba16float` map of the upper hemisphere's radiance with clouds composited
  (`cloud_sky`, azimuth by elevation, 32 view steps, one eighth of its texels per frame). **The `E_sky` reduction reads
  `cloud_sky` in place of the clear sky-view LUT while clouds are on** (2026-11-17), so the six axis irradiances carry
  the overcast and every face reads them through its baked visibility with no per-pixel noise; the sky ray scores a
  visibility and needs no cloud lookup. `cloud_sky_radiance(d)` stays as the function the reduction and a later plan's
  secondary-ray miss call. Primary misses keep `sky_radiance(d)` with the cloud buffer composited over it.
- **Where the cloud light lives.** The shadow maps, `cloud_sky` and the two functions sit in a new source,
  `cloud_light.wgsl`, in `LIGHT_MODULES` (`frame/pipelines.rs`) and the upscalers' input modules, never in
  `bake_source()`. `light.wgsl` and `march.wgsl` gain no cloud name. A group 0 binding enters the shared layout and not
  the bake's module. A test asserts a baked face is byte-equal with clouds on and off.
- **Camera inside or above the layer.** The segment is computed from the two spheres for any altitude: below, it starts
  at the base; inside, at the camera; above, at the top. From above, only the first entry into the shell is marched (a
  ray that dips under the base and re-emerges is cut at the base). Inside the shell the update is forced to `Every` and
  history is blended at 0.5, because near cloud has parallax a one-in-four update ghosts. The cloud shadow and
  `cloud_sky` are independent of the camera's altitude.
- **Weather input.** `CloudWeather { coverage, cloud_type, precipitation, wind_m_s, wind_offset_m, evolution }` and
  `WeatherMap::{Procedural, Supplied}` are the whole input, per frame, not settings. `CloudWeather::scattered()` and
  `overcast()` are the presets, in `svet-render`. The engine never advances `wind_offset_m`;
  `CloudWeather::advance(dt_s)` is a pure helper the caller (the testbed, or Plan 0036's `Weather::step`) calls.
- **Settings and entries** (ADR-0055, ADR-0061). `RenderSettings` gains `clouds.update: CloudUpdate` (`Settle`),
  `clouds.lighting: CloudLighting`, `clouds.shadow: bool`, `aerial.on: bool` and `fsr2.reactive_cloud: f32`, the last
  four `Live`; each is a `FIELDS` row with a
  `with_test_value` arm, a `PROFILE_PICKS` row and the fly-through's `render_settings()`. `Clouds::set_weather`,
  `set_weather_map` and `set_seed` go in `NOT_SETTINGS`. Every toggle is a `Press::Menu` entry of `toggles::TOGGLES`
  with no key (group `Lighting`); its `get` is the banner's word, `--keys` lists it, and Plan 0080's
  `every_toggle_and_action_is_an_entry` and `the_source_reads_no_key_the_tables_miss` pass.
- **Profiles** (owner, 2026-11-17 and 2026-11-28; the Phase 8 window decides the defaults). The plan stays whole. Floor:
  `OneInFour`, the shadow on, aerial on. Portable: `OneInSixteen`, the shadow off (the shadow map and `cloud_sky` are
  the per-frame cost that does not scale with the buffer), aerial on. Aerial is on in every profile; the media are scene
  input and the same in every profile. Two forms (ADR-0090): every profile takes the 32^3 volume; Rich's candidate is a
  faster cloud update mode read on the RTX in Phase 7. Phase 9 writes the cost-per-profile table.

Rejected (media, 2026-12-04; ADR-0030 takes them at Phase 9 with the picks): the far fit; the mist as a density in the
froxel volume (a cell is taller than the layer); the haze strength over the whole atmosphere (at 300 times a sun 10
degrees up sits behind an optical depth near 9); a fog colour setting (the sky lights it).

Rejected: marching every pixel every frame, marching the noise along every sun shadow ray, clouds in a froxel volume
shared with the aerial perspective and the fog (ADR-0030); the 2.5D layer (the owner's interview); a flag inside
`light.wgsl` for the cloud light; relying on thresholds instead of the shadow's pair; Portable with clouds off, or the
clouds cut to a later plan (owner question 2).

## Architecture diagram

```mermaid
flowchart LR
    subgraph game [consumer or Plan 0036]
        WX[CloudWeather\ncoverage type precip wind]
    end
    subgraph render [svet-render]
        N[cloud_noise.wgsl\nonce, from seed] --> NV[(base 128^3, detail 32^3,\ncurl, weather map)]
        A[Plan 0032 LUTs\ntransmittance, multiscatter,\nsky-view] --> CS
        A --> AP[sky_aerial.wgsl\nAP volume 32^3]
        HB[(hit buffer\nnear + far field t)] --> CM
        NV --> CS[cloud_shadow.wgsl\nshadow map now and before,\ncloud_sky]
        CS --> L[light pass\nkey light x cloud T at the read,\nE_sky reduced from cloud_sky]
        CS --> U
        NV --> CM[clouds.wgsl\nmarch 1 in 4, half res]
        AP --> CM
        CM --> R[cloud_reconstruct.wgsl\nreproject by depth and wind]
        R --> C[composite media section\nAP, mist, clouds, layers]
        L --> C
        AP --> C
        C --> U[upscaler\nchange mask, reactive]
    end
    WX --> NV
    WX --> CM
```

## What Plans 0036 and 0037 may rely on

A name here is a contract; `dev` may add to it and does not rename it without an architect amendment.

- **Rust, `svet_render::clouds`.** `Clouds`, `CloudParams`, `CloudWeather` (with `advance`, `scattered()` and
  `overcast()`), `WeatherMap::{Procedural, Supplied}`, `CloudUpdate::{Every, OneInFour, OneInSixteen}`,
  `CloudLighting::{Octaves, BeerPowder}`, `CloudDebug`, `Clouds::set_weather`, `Clouds::set_weather_map`,
  `Clouds::bytes`, `Clouds::effective_update`, and the CPU `cloud_segment`.
- **The weather map.** 512 x 512 `rgba8unorm`, repeat addressing over `extent_m`: R coverage, G precipitation, B cloud
  type, A unused and 0. Plan 0036 drives G through `CloudWeather::precipitation` or a supplied map. No glow slot.
- **WGSL.** `cloud_segment` (the shell's ray segment), `cloud_sun_transmittance(p)` and `cloud_sky_radiance(d)` in
  `cloud_light.wgsl`, and the `media` section of `composite.wgsl` with its far-to-near order: aerial perspective,
  the ground mist, clouds, then a later medium's term.
- **Passes.** `sky_aerial`, `clouds`, `cloud_reconstruct` and `cloud_shadow` in `FRAME_PASSES`; the cloud buffer's front
  depth and mean depth per texel, for a plan that draws behind or in front of cloud.
- **Miss pixels.** A plan that draws on miss pixels behind the clouds (stars, an aurora) adds its radiance to `c` before
  the media section, so the cloud covers it.
- **Change rule.** The shadow's now-and-then pair is in the upscalers' comparison. A later term that scales the
  directional sample (a lightning flash is not one; it is its own term) follows Plan 0032's rule, not this plan's pair.
- **Headroom.** The allotment table in Budgets.
- **Not offered.** Clouds in water reflections, cloud light in the probe volume or the baked store, light shafts, a
  per-pixel march end.

## Implementation phases

Each phase ships as its own commit. The architect reviews once at the end, in a fresh session. **Run order:** brief 5a,
then 5c, 5a-w, 5d, 5e and 5f, the part review and the merge, 5g on main; then Phases 1 to 4, brief 5b, Phases 6 to 9.

**Exploration (owner, 2026-11-10; lane rules 2b).** Phases 1 to 7 are exploration and the owner's window in Phase 8 is
their gate. Each lands its CPU tests of data, determinism and API. Every test that judges the image (goldens, SSIM or
pixel floors, stillness, settle and difference bars) runs as a reading from `live/`, a `mod reading` or the strip tool,
recorded in the readings log, and is written as a test in Phase 9 against the picks. Phase 7 keeps its switches, banner
and readings; its goldens and image bars move to Phase 9. The mechanisms and bars stand; only when they become tests
moves.

**Goldens.** Blessed on lavapipe at the harness's 320 x 180 under its floor (at most 0.1 % of pixels differ by more than
2/255 in any channel), the count of changed pixels printed. Every existing golden stays byte-identical with clouds off
and aerial off.

**Tests and tiers.** A phase gates on `node scripts/test-changed.mjs --profile quick` and `--profile gpu --binaries <the
gpu_* binaries it names>` under the perf lock; the tip gates on `cargo nextest run --profile gate`. A CPU-only bar is a
unit test in `src/clouds.rs`. Tests on an empty world or a synthetic scene live in
`crates/svet-render/tests/gpu_clouds.rs` and `gpu_aerial.rs`; tests that need the outdoor source or the far field live
in `apps/flythrough/tests/gpu_clouds.rs` and `gpu_aerial.rs`. **Every time below is an estimate: nothing was run.**
`dev` reads each with `node scripts/test-times.mjs`; a test over 10 s on lavapipe (60 s on CI; `docs/nfr.md` section 7)
is `#[ignore = "soak"]`, leaves the gate, and the phase keeps the smaller variant its done-when names. A number a
done-when says is "printed" is printed by the test that asserts beside it. A measurement that asserts nothing is
`#[ignore]`d inside a `mod reading`. A fly-through run is a run, not a test.

**Slots, bits and entries.** This plan names no binding slot, flag bit or key. Each addition takes the next free one,
read at the phase start. Each toggle is a menu entry; its contract is the word its banner shows, a done-when asserts
that word, and the banner test drives the entry's `flip`.

**The tree's names (re-read 2026-11-17 at main 3b3986d0; Plan 0045 split the old files, see "Where things moved" in
[Plan 0045](0045-structure-pass-split-the-mega-files-share-the-fixtures.md)).**

- **Frame.** `frame/mod.rs` (`Frame`, `sky: SkyState`; `resize` and `set_resolution` go through `set_sizes`, where `Clouds` resizes), `frame/encode.rs` (`FRAME_PASSES`; 1193 of 1200 lines, `record` near the 150-line function cap), `frame/pipelines.rs` (`PASSES`, `LIGHT_MODULES`), `frame/compose.rs` (`shader_sources`, which `gpu_shader_portability.rs` walks, so that test needs no edit). The cloud state, pipelines, uniform and textures go in a new `frame/clouds.rs` on `frame/sky.rs`'s pattern (a `(label, modules, entry)` table, `OnceLock` pipelines, `prepare`, `dispatches`, `bytes`); `sky_aerial` joins `frame/sky.rs` (333 lines) or the same new module.
- **No sampler exists.** No compute pass binds a sampler or a 3D texture: `gpu_util.rs`'s `Io` offers `Float` (2D, not filterable), `Uint`, `Store`, `Uniform`, `Storage`, `ReadStorage`, and the sky LUTs are read by a hand-written bilinear `lut_tap` over `textureLoad`. Phase 2 adds the `Io` and layout variants for a filtering sampler and 3D textures with mips (`rgba8unorm` is filterable in WebGPU core). `r32float` and `rg32float` are not filterable without a device feature the plan refuses: the shadow map's and the depth buffers' bilinear reads are by hand.
- **Pass order.** `cloud_shadow` and `cloud_sky` precede `light`; `clouds` and `cloud_reconstruct` follow `hit` and precede `composite`; all precede `upscale` (`fsrs_passes_close_the_frame_passes` in `fsr2/mod.rs` pins the tail). A pass named `sky aerial` lands in the HUD's "sky passes" sum (`run/hud_feed.rs` `sky_row`).
- **The light pass.** `sky_light.wgsl`: `key_sample` is the one place the directional sample's visibility is computed (`sky_shadowed`), `sky_ray_sample` the sky ray's lookup; `shade.wgsl` re-casts the key ray in the steps view and takes the multiplier too.
- **The composite.** `composite.wgsl`: the miss `c = (sky_radiance(d) + body_disc(d)) * ex`, then the hit's albedo, `lit_at` and emission, then the cracks view (which meters before the layer), then `c = layer * ex + T * c`, then `select(display(c), c, HDR_TARGET)` and `meter_of(c / ex)`. Its group 2 uses bindings 0 to 10 and its layout is declared in **three** places that change together: `frame/pipelines.rs` (`PASSES` composite), `frame/upscale.rs` (`composite_hdr_pass`) and `frame/encode.rs` (the bind group).
- **Group 0.** Next free bindings 19 and up (5 and 6 are also unused); a new storage buffer raises `STORAGE_BUFFERS_NEEDED` (13), textures and uniforms do not. `blue_noise` is at binding 12 (128 x 128 `r8unorm`), read through `rand(px, dim)` or a direct load; `hash_u32` (lowbias32) exists, a PCG hash and a Bayer order do not.
- **FSR 2.** `crates/svet-render/src/fsr2/{mod,pipelines,prepare,resources,settings}.rs`; `Fsr2Settings` (`reactive_translucent`), `InputUniform` with one free `_pad` word (for `reactive_cloud`), `fsr2/input.wgsl` (`light_changed` calls `sky_light_changed`; a miss gets motion by ray direction only). `upscale.wgsl` (`up_light_changed`) is the `own` upscaler's, still in the tree.
- **The fly-through.** `cli/outdoor.rs` (the flags beside `--trees`; `cli/flags.rs` is at 1190 lines), `cli/tests.rs`, `toggles.rs`, `run/frame.rs` (`clock.advance` then `set_sky`: `CloudWeather::advance(dt)` goes there), `hud/modes.rs` (1197 of 1200 lines: the cloud words go in a new module or a split `dev` makes first), `hud/stats.rs`, `run/hud_feed.rs` (the autopilot print, `frame_bytes`), `docs/flythrough.md`. Banner tests: `run/tests.rs` (`the_banner_names_*`, 1151 of 1200 lines), `hud/modes.rs`'s and `daylight.rs`'s tests.
- **Tests.** `gpu_golden.rs` is at 1885 of 2000 lines: the goldens go in `gpu_outdoor_golden.rs` (the `Hills` rig). `gpu_fsr2.rs` is at 1975 of 2000 and its tone helper takes no `Sky`. Rigs to reuse: `gpu_sky.rs` (`empty`, `noon`, `south`), `gpu_sun.rs` (the floor rig, `Sky::uniform`, `still_frame`), `gpu_outdoor_golden.rs` (`Empty`, `Hills`), `support/stillness.rs` (`outdoor_level_on`, `run_under_sky`). The readings log starts from an existing log's shape.
- **The far field.** "The smallest clip radius Plan 0033 accepts" is `far_field.r_clip` at its test minimum (0033 Phase 3 uses 6).

### Phase 1: The shell, a flat layer, and its front depth (walking skeleton)
- **Owner skill:** dev
- **What:** `Clouds` and `CloudParams` with a debug flat density (`density = effective coverage` in the shell, no
  noise). `clouds.wgsl` marches every internal pixel through the shell segment (camera-relative, the planet centre as an
  offset, altitude from `sky_altitude`), clipped at the hit `t` and at 60 km, with Beer transmittance, one unshadowed
  key-light term and the ambient term, writing radiance, transmittance and front depth; the `media` section applies it
  where the pixel's `t` lies beyond the front depth. `cloud_segment` exists in WGSL and as a CPU reference. A cloud
  entry cycles `off` and `flat overcast`.
- **Files touched:** new `crates/svet-render/src/clouds.rs`, new `crates/svet-render/src/frame/clouds.rs`, new
  `crates/svet-render/src/shaders/clouds.wgsl`, `frame/mod.rs` and `frame/encode.rs` (the `Frame` owns `Clouds`, a
  `clouds` timestamp in `FRAME_PASSES`), `shaders/composite.wgsl` and the three composite layouts, `lib.rs`, new
  `crates/svet-render/tests/gpu_clouds.rs`, the fly-through's `cli/outdoor.rs`, `toggles.rs` and the banner's new
  module.
- **Done when:**
  1. `cloud_segment_matches_the_sphere_table` (a unit test in `clouds.rs`, CPU, under 1 s): for `R = 6360 km` and the
     shell at 1.5 and 4.0 km the CPU `cloud_segment` returns, within 1 m: ground up `[1500, 4000]` m; ground at 30
     degrees `[2999, 7992]` m; ground at 5 degrees `[16953, 44151]` m; ground at 2 degrees `[39475, 60000]` m (the cap);
     ground horizontal empty (it starts at 138.14 km, past the cap); 2 km up `[0, 2000]`; 2 km down `[0, 500]`; 5 km
     down `[1000, 3500]`. For the low shell of 0.3 and 1.0 km (Phase 7): ground up `[300, 1000]` m, 0.5 km up (inside,
     looking up) `[0, 500]` m, 2 km up looking down `[1000, 1700]` m.
  2. `the_gpu_segment_agrees_with_the_cpu` (`gpu_clouds.rs`, about 2 s): a probe dispatch of the same rays agrees with
     the CPU reference within 1 m (camera-relative f32).
  3. `a_flat_overcast_hides_the_sky_at_the_shell` (`gpu_clouds.rs`, about 3 s): over an empty world with the flat layer
     at coverage 1 and extinction 0.05 per metre, from the ground looking up the centre pixel's front depth is 1500 m
     within one step (2500 m / 64 = 39 m) and its transmittance is 0 (optical depth 125, under the 0.01 early-out); from
     5 km looking down, front depth 1000 m within 39 m and transmittance 0. With coverage 0 the frame is byte for byte
     the frame with clouds off.
  4. `the_cloud_toggle_names_its_mode` (a unit test beside the fly-through's banner tests, CPU, under 1 s): the entry
     changes the banner's text to `clouds off` and `clouds flat overcast` in turn.

### Phase 2: Seeded noise, the weather map, the Nubis density and the weather input
- **Owner skill:** dev
- **What:** the `Io` and layout variants for a filtering sampler and 3D textures with mips. `cloud_noise.wgsl` generates
  the base, detail and curl textures and their mips from the seed (a PCG hash of cell coordinate and seed places the
  Worley points, wrapped by the tile period; the hash and a Bayer order are new WGSL) at `Clouds::new` and on
  `set_seed`; `cloud_weather.wgsl` generates the procedural weather map. `Clouds::set_weather` and `set_weather_map`
  (`WeatherMap::Supplied { size, texels, extent_m }`, uploaded once per call); the two presets; the Decision's density
  replaces the flat one (kept as `CloudDebug::Flat`). A cheap-then-fine step scheme: base-only samples at twice the step
  until density appears, back one step, full samples until six consecutive empty ones. The cloud entry's cycle gains
  `scattered` and `overcast`.
- **Files touched:** new `shaders/cloud_noise.wgsl`, new `shaders/cloud_weather.wgsl`, `clouds.wgsl`, `clouds.rs`,
  `frame/clouds.rs`, `gpu_util.rs`, `frame/pipelines.rs`, the settings' `NOT_SETTINGS`,
  `crates/svet-render/tests/gpu_clouds.rs`, the fly-through's `toggles.rs` and banner module.
- **Done when:**
  1. `the_noise_is_a_function_of_its_seed` (`gpu_clouds.rs`, about 8 s, the 2.4 million texels generated three times):
     two generations with seed 1 on one adapter read back byte-identical base, detail and curl textures, and seed 2
     differs from seed 1 (the test prints the number of differing texels).
  2. `the_base_noise_tiles` (`gpu_clouds.rs`, about 3 s): for every channel of the base volume, the mean absolute
     difference across the wrap seam (column 127 against column 0) is no greater than the largest such difference
     between any two adjacent interior columns.
  3. `a_supplied_disc_clouds_only_its_cone` (`gpu_clouds.rs`, about 4 s): a supplied 512 x 512 map over 4 km with R = 1
     inside a 300 m disc at the origin and 0 elsewhere, at `coverage = 0.5`, over an empty world with the camera on the
     ground at the origin looking straight up. Every pixel more than 12.5 and less than 40 degrees off vertical reads
     transmittance exactly 1.0. The lower bound: a ray there is already `1.5
     km * tan 12.5 = 333 m` off axis at the shell base, past the disc's 300 m plus two 7.8 m texels of filter (the weather
     map is not curl-distorted). The upper bound: the map repeats every 4 km, so the disc's first copy starts at 3.7
     km, and a ray 40 degrees off vertical is `4 km * tan 40 = 3.36 km` off axis at the shell top. The mean
     transmittance of the pixels within 10 degrees is below 1.0. With `coverage = 0` every pixel reads 1.0 whatever
     the map.
  4. `advance_moves_the_offset_by_wind_times_time` (a unit test in `clouds.rs`, CPU, under 1 s):
     `CloudWeather::advance(2.0)` with wind (3, -1) m/s moves `wind_offset_m` by exactly (6, -2).
  5. The banner test of Phase 1 names `clouds scattered` and `clouds overcast` in the cycle.

### Phase 3: Light: the cone march, scattering octaves, the phase, ambient, and the moon
- **Owner skill:** dev
- **What:** the Decision's cloud lighting: the seven-sample cone march (near samples at cumulative 30, 75, 135, 210, 300
  and 405 m, one far sample at 1.2 km), the step integral with three octaves, the two-lobe phase, the `cloud_ambient`
  reduction, `CloudLighting::{Octaves, BeerPowder}`, the moon as the key light when the sky uniform says so. A
  cloud-lighting entry with its banner.
- **Files touched:** `clouds.wgsl`, new `shaders/cloud_ambient.wgsl`, `clouds.rs`, `frame/clouds.rs`,
  `crates/svet-render/tests/gpu_clouds.rs`, the fly-through's `toggles.rs` and banner module.
- **Done when:**
  1. `clouds_scatter_forward` (`gpu_clouds.rs`, about 6 s): with `CloudWeather::scattered()` at seed 1 over an empty
     world and the sun at 20 degrees of elevation in front of the camera, the mean radiance of cloud pixels within 10
     degrees of the sun's direction is higher than that of cloud pixels 80 to 100 degrees from it, in both lighting
     modes (the test prints the ratio for each).
  2. `a_thin_layer_reads_the_single_scattering_closed_form` (`gpu_clouds.rs`, about 2 s): with one octave, both phase
     lobes at `g = 0`, ambient off, and the flat debug layer at coverage 1 and extinction 4e-6 per metre (`tau = 2500
     m * 4e-6 = 0.01` across the shell), the cloud buffer's centre texel seen straight up from the ground with the sun at
     zenith reads within 2 % of `E * albedo * tau * exp(-tau) / (4 pi)` (view and light paths sum to `tau` at every
     depth; the cone march's light-path estimate can be off by at most the whole `tau`, 1 %, which the 2 % covers).
  3. `the_moon_lights_clouds_at_night` (`gpu_clouds.rs`, about 4 s): with the sun 10 degrees below the horizon and the
     moon at 40 degrees, cloud pixels have radiance above zero and below the same view at noon.
  4. The banner test names `cloud light octaves` and `cloud light beer-powder` in turn.

### Phase 4: Half resolution, the update modes, reconstruction, and the camera in the layer
- **Owner skill:** dev
- **What:** the half-size cloud buffer, the three `CloudUpdate` modes, `cloud_reconstruct.wgsl`, the composite's
  depth-weighted upsample, and the forced `Every` with blend 0.5 inside the shell, all per the Decision. FSR 2's input
  pass reads the upsampled cloud's `1 - transmittance` into its reactive mask, weighted by `reactive_cloud` (a starting
  value Phase 8 judges), as `reactive_translucent` does a layer's. An update-mode entry with its banner.
- **Files touched:** `clouds.wgsl`, new `shaders/cloud_reconstruct.wgsl`, `composite.wgsl`, `fsr2/input.wgsl`, `fsr2/`
  (`InputUniform`'s free word, `Fsr2Settings`), the settings' `FIELDS`, `clouds.rs`, `frame/clouds.rs`, `frame/mod.rs`
  (`set_sizes`), `frame/encode.rs` (`cloud_reconstruct` in `FRAME_PASSES`), `crates/svet-render/tests/gpu_clouds.rs`,
  the fly-through's `toggles.rs` and banner module.
- **Done when:**
  1. `the_amortised_march_converges_on_the_full_one` (`gpu_clouds.rs`, about 20 s, three 64-frame series at 320 x 180):
     with a still camera on `scattered()`, `OneInFour` and `OneInSixteen` after 64 frames each differ from `Every` after
     64 frames by a mean absolute difference smaller than `Every`'s own first frame's difference from it (the test
     prints the difference per mode). Over the soak line it is marked soak and the gate keeps the same claim at 160 x 90
     internal.
  2. `the_march_dispatches_its_share` (`gpu_clouds.rs`, about 2 s): at 320 x 180 internal the cloud buffer is 160 x 90;
     `OneInFour` marches 80 x 45 = 3 600 rays (a sixteenth of 57 600); `OneInSixteen` marches 40 x 23 = 920 rays on
     frames whose Bayer row is 0 or 1 and 40 x 22 = 880 on rows 2 and 3 (90 rows is not a multiple of 4).
  3. `history_follows_a_turn_and_the_wind` (`gpu_clouds.rs`, about 10 s): a camera yawing 0.5 degrees per frame keeps
     history in at least 95 % of the cloud pixels whose reprojection lies inside the previous frame; a still camera with
     the wind moving the field 50 m per frame keeps history in at least 95 % of cloud pixels with wind compensation, and
     its 8-frame image is closer to `Every` than the same run with compensation off (the test prints the two
     differences).
  4. `inside_the_shell_every_pixel_is_marched` (a unit test in `clouds.rs`, CPU, under 1 s): with the camera at 2.5 km
     altitude `Clouds::effective_update` returns `Every` whatever the mode, and at 0.5 km and 5 km returns the mode.
  5. `fsr2_reads_cloud_into_its_reactive_mask` (`gpu_clouds.rs`, about 3 s): under FSR 2 the reactive mask reads 0 on a
     clear-sky miss and the tuning's value under an opaque cloud.
  6. The banner test names `cloud update every`, `cloud update 1 in 4` and `cloud update 1 in 16` in turn.

### Phase 5: Aerial perspective in the composite, the media rule and the meter

- **Owner skill:** dev

Split into briefs on 2026-11-28; the bars keep their numbers. The done briefs' texts, files, deviations, readings and
the owner's words are in the readings log. **Done:** 5a (e89c4842: `sky_aerial.wgsl`, the composite's `media` section,
`--aerial`, bars 1 to 6), 5c (a13a8219: the far fit out; `Sky::haze`, `Sky::mist`, `--mist`), 5a-w (human; haze 1000
and the forest's dawn mist kept), 5d (a4da0bc5: the enclosure weight, the sun share, the defaults; bars 5d-1 to 5d-3).
**5e (dev; done, 82a478d3):** `open_hit = smoothstep(1/8, 1/2, x)`; the dawn mist the default under
`--source outdoor` only; `the_default_mist_is_the_forests`, `a_tunnel_wall_takes_no_medium`. **The owner passed the
set on 5e's stills (2026-12-05): "haze and mist also good".** Brief 5e's text is in the readings log.

**Brief 5f (Owner skill: dev; next): the pick as a golden, the arms that expire, the budgets, main merged in.**
- **What:** What is left before the brief 5 set merges to main: one golden of the picked look, the testbed arms no
  default uses removed, the budgets read on the tree with main merged in.
- **Files touched:** the fly-through's `cli/outdoor.rs`, `cli/mod.rs`, `cli/tests/outdoor.rs`, `hud/media.rs`,
  `docs/flythrough.md`, `apps/flythrough/tests/gpu_outdoor_golden.rs`, a new `golden/media_dawn.png`,
  `docs/plans/logs/0035.md`.
- **The arms.** `--aerial` keeps `on|off`, `on` the haze at x1000; `--mist` keeps `off|dawn`. `--aerial S`,
  `--mist D,F[,B]`, the `aerial` entry's physical step and the code only they reach leave. `Sky::haze` and `Sky::mist`
  keep their numbers: they are the consumer's API and the bars' physical control (`gpu_aerial.rs`).
- **Done when:**
  1. `media_dawn_golden` (`gpu_outdoor_golden.rs`, about 8 s on lavapipe, a guess; noisy, by the harness floor): the
     `Hills` rig at 06:30 facing the sun with the media's defaults, 16 frames, matches its blessed image within the
     floor, and the same frame with `aerial` off fails that floor against it (the golden shows the media).
  2. `the_media_flags_take_their_picks` (`cli/tests/outdoor.rs`; exact): `--aerial 300` and `--mist 30,8` are refused
     with the usage's words, `--aerial on` resolves to haze 1000, the `aerial` entry steps on and off only.
  3. Main is merged into the lane first. The log holds `check-budgets.mjs` and `loc.mjs` before and after on that
     tree: net lines by crate, flags, settings rows, each cap still over with its excess. The fly-through's code
     lines fall (a guess: 60 to 120). Bars 1 to 6, 5d-1 to 5d-3 and 5e's two stay green (`gpu_aerial`,
     `gpu_media_tone`, `gpu_outdoor_golden`); the gate tier passes at the tip.

**The part review and the merge (no phase).** A fresh architect session reviews the set (d143c162 to 5f's tip) by the
close review's lenses and proposes the caps' raise; no close ceremony, as Plan 0033's world half. Then the merge.
**Done 2026-12-05 at c5ed7e17: clean** (gate 1905 of 1905; five caps raised; two minors and a nit to a fix pass; log).

**Brief 5g (Owner skill: dev; on main after that merge, a chore beside any lane): the README's dawn pictures.**
- **What:** The owner, 2026-12-05: "we should add some of this misty forest and sunrise into readme pics". Two stills
  join `shots.json` and the README's outdoor section; the rows `--check` finds stale are re-shot in the same hold.
- **Files touched:** `docs/images/shots.json`, new `docs/images/sunrise.webp` and `mist-forest.webp`, the re-shot
  files, `README.md` (two references with alt text), `docs/plans/logs/0035.md`.
- **The rows** (as `canopy`'s: a still, width 1600, quality 82, seed 1, `cap_bytes` 300000, `--headless
  --settled-start --render 1920x1080 --frames 96`, `still_at` 95, the default profile).
  `sunrise`: `--source outdoor --time 06:30`, the rehearsal's `dawn-5e` (the spawn outside, facing the mouth and the
  sun over the ridge); candidates `--time 06:20`, `--time 06:45`. `mist-forest`: `--source outdoor --trees forest
  --spawn forest --time 06:30`; no rehearsal pose shows a forest (its hills are sparse), so this is a guess with
  candidates `--spawn grove`, `--spawn edge`, `--eye 0,640,579,0,5` and `--eye 0,640,579,180,0` (`canopy`'s point,
  level, toward and away from the sun). `dev` renders every candidate to a sheet in `live/readme5g/`; the orchestrator
  picks by eye (trunks fading into a lit mist; the sun's glow over the ridge) and the owner sees the page.
- **Done when:**
  1. `node scripts/check-images.mjs` exits 0: both files under their caps, alt text on both, the README's total
     printed (1 560 110 of 5 000 000 bytes before; the two add at most 600 000).
  2. Each new row's `tolerance` is read from six renders, every pair, as the guide says, and `note` names the
     reading; a row whose runs spread too far is `null` with `unjudged`.
  3. `node scripts/shoot-images.mjs --check` runs first on main; each row over its tolerance (`castle` since Plan
     0128; `canopy` and `skylight` are outdoor rows the media may move) is re-shot with `--only`, its share before in
     the log, and `--check` then exits 0.

**Brief 5b (Owner skill: dev; in Phase 5's place after Phase 4).** Cloud samples through the volume (`clouds.wgsl`), bar
4's overcast half, and bar 3 with the far field at the smallest clip radius Plan 0033 accepts. Clouds seen from under
the mist take it as a miss does.

- **Done when** (bars 1, 2, 5 and 6 are brief 5a's tests, done; their statements moved to the readings log):
  1. `the_volume_reads_sea_level_extinction_at_a_kilometer`. 2. `a_hit_at_the_camera_keeps_its_radiance`.
  3. `the_volume_agrees_with_the_brute_force_march` (the fly-through's `gpu_aerial.rs`, about 15 s): on the outdoor
     source at noon with the far field at the smallest clip radius Plan 0033 accepts, the LUT image agrees with the
     brute-force image within the harness floor, and along the centre row a pixel's transmittance does not rise with
     its hit distance. Over the soak line it is soak and the gate keeps the comparison with the far field off.
  4. `haze_and_cloud_are_metered` (`svet-render`'s `gpu_aerial.rs`, about 4 s): over an empty world at noon with a fixed
     view, the meter's mean luminance equals the mean of the read-back composite's `c / ex` within 1 % with clouds off
     and with `overcast()`, and the two means differ by more than 5 % (that overcast moves the meter, not which way).
  5. The tone pass agrees with the display variant byte for byte with aerial and clouds on (`gpu_media_tone.rs`).
  6. With clouds off and aerial off the frame is the base commit's, byte for byte.

### Phase 6: Cloud shadow on the key light, and the sky under clouds
- **Owner skill:** dev
- **What:** `cloud_shadow.wgsl` builds this frame's copy of the transmittance map and the `cloud_sky` map. New
  `cloud_light.wgsl` holds the two shadow-map copies with their origins, `cloud_sky`, `cloud_sun_transmittance(p)` and
  `cloud_sky_radiance(d)`. The key light takes the multiplier at the read (Decision); the `E_sky` reduction reads
  `cloud_sky` while clouds are on; the upscalers' mask gains the shadow's pair. A cloud-shadow entry with its banner.
  Nothing here touches `probe_update.wgsl`, `probes.rs`, the bake's source or `bake.wgsl`.
- **Files touched:** new `shaders/cloud_shadow.wgsl`, new `shaders/cloud_light.wgsl`, `sky_light.wgsl` and `shade.wgsl`
  (the key light's visibility, the steps view's key ray), Plan 0086's reduction pass (`sky_view.wgsl` or the pass after
  it, as 0086 Phase 4 lands it), `fsr2/input.wgsl` and `upscale.wgsl` (the pair), `frame/pipelines.rs`
  (`LIGHT_MODULES`), `clouds.rs`, `frame/clouds.rs`, `frame/encode.rs` (`cloud_shadow` in `FRAME_PASSES`),
  `crates/svet-render/tests/gpu_clouds.rs`, new `apps/flythrough/tests/gpu_clouds.rs`,
  `apps/flythrough/tests/gpu_bake.rs`, the fly-through's `toggles.rs` and banner module.
- **Done when:**
  1. `the_shadow_map_follows_the_light` (`svet-render`'s `gpu_clouds.rs`, about 4 s): in the flat debug density with a
     shell from 1.5 to 2.0 km, coverage 0.5 and the supplied 300 m disc map of Phase 2, the camera at the origin at
     ground altitude, a probe dispatch evaluates `cloud_sun_transmittance` at ground-altitude points (x, y). With the
     sun at zenith, (0, 0) reads at most 0.01 (optical depth `500 m * 0.05 = 25`) and (500 m, 0) is exactly 1.0. With
     the sun at 45 degrees of elevation toward +x, (-1750 m, 0) reads at most 0.01 (its ray crosses the shell at x from
     -250 to +250 m, inside the disc; path 707 m, optical depth 35) and (+300 m, 0) reads exactly 1.0 (its ray crosses
     at x from 1.8 to 2.3 km). With no key light every point reads 1.0.
  2. `no_cloud_no_shadow` (`svet-render`'s `gpu_clouds.rs`, about 3 s): with coverage 0 the direct target is byte for
     byte that with the cloud shadow off.
  3. `a_shadow_step_is_followed_within_eleven_frames` (`svet-render`'s `gpu_clouds.rs`, about 5 s): on a lit level floor
     under the disc map, moving the disc 1 km in one frame, a floor pixel that goes from lit to shadowed reads within 10
     % of its new direct value after eleven frames (the direct target's blend), and no lighting change bit was set on
     any of those frames. Where the key light is on Plan 0086's pair the bound is "within one frame of the map's
     change"; `dev` reads which at the base and the log says which.
  4. `a_moving_shadow_edge_trails_by_at_most_four_frames` (`svet-render`'s `gpu_clouds.rs`, about 8 s): with the wind
     carrying the disc's shadow edge two shadow texels a frame across the floor for 32 frames, the half-value crossing
     of the accumulated direct target trails the map's edge by no more than four frames of motion (an exponential blend
     at Plan 0058's `ALPHA` of 0.2 puts a moving step's half value `ln 0.5 / ln 0.8 = 3.1` frames behind; `dev` reads
     `ALPHA` at the base and recomputes the bound if it differs). The test prints the lag. On the pair the bound is one
     frame, as bar 3.
  5. `fsr2_marks_a_moved_cloud_shadow` (`svet-render`'s `gpu_clouds.rs`, about 4 s): under FSR 2, on the frame after the
     1 km move of bar 3, the change and reactive mask is set on floor pixels whose shadow changed and 0 on floor pixels
     whose shadow did not; with the disc still it is 0 everywhere on the floor.
  6. `an_overcast_sky_lights_the_ground_dimmer_and_greyer` (the fly-through's `gpu_clouds.rs`, about 12 s): on the
     outdoor source at noon with the far field off, the mean rgb of the sky term over ground pixels, read where the
     temporal pass writes it (the store's part, not the direct target), is lower under `overcast()` than under a clear
     sky, and its blue-to-red ratio is lower (the test prints both).
  7. `a_baked_face_ignores_the_clouds` (`gpu_bake.rs`, about 6 s): a baked face is byte-equal with clouds and the cloud
     shadow on and off, and Plan 0032's `a_baked_face_ignores_the_sky` stays green. `gpu_shader_portability.rs` still
     compiles the bake's module, which holds no cloud name.
  8. `reading::cloud_sky_stillness` (`svet-render`'s `gpu_clouds.rs`, a reading): under `scattered()` with wind at 10
     m/s, the frame-to-frame change of the six `E_sky` values (a CPU readback of the sky uniform), recorded beside Plan
     0032's jump rule. **Stop rule:** if it is over that rule (first written as the 99th percentile over `change_abs`),
     `dev` stops for an architect amendment before Phase 7; the candidate is a slower `cloud_sky` update.
  9. The banner test names `cloud shadow on` and `cloud shadow off` in turn.

### Phase 7: The testbed's presets, the goldens, and the readings on both adapters
- **Owner skill:** dev
- **What:** flags on the outdoor source (`--clouds off|flat|scattered|overcast|low`, `--cloud-update`, `--cloud-light`,
  `--cloud-shadow`, `--aerial`); the testbed calls `CloudWeather::advance` with its frame `dt`; one mode line; the
  autopilot prints the four cloud timestamps and `Clouds::bytes`; the settings rows and profile picks; three goldens;
  readings on both adapters. `low` is a testbed preset, not a default (owner, 2026-12-02): base 0.3 km, top 1.0 km,
  coverage 0.6, type 0.5, the other `CloudParams` as `scattered`.
- **Files touched:** the fly-through's `cli/outdoor.rs`, `cli/tests.rs`, `run/frame.rs`, `run/hud_feed.rs`,
  `hud/stats.rs`, the banner module, `docs/flythrough.md`, `apps/flythrough/tests/gpu_outdoor_golden.rs`, new goldens
  `apps/flythrough/tests/golden/clouds_overcast.png`, `clouds_cumulus_sunset.png` and `cloud_shadow_terrain.png`,
  `docs/nfr/02-frame-budget.md` and `docs/nfr/03-memory.md` (the readings), `docs/plans/logs/0035.md`.
- **Done when:**
  1. The three goldens render on lavapipe at 320 x 180 with seed 1, `Every` update, wind offset zero and 16 frames, and
     match their blessed images within the harness's floor: **overcast** (`clouds_overcast_golden`, far field off, about
     15 s: coverage 1, type 0.2, sun at 40 degrees, camera on the terrain looking 15 degrees up), **scattered cumulus at
     sunset** (`clouds_cumulus_sunset_golden`, about 25 s: coverage 0.45, type 1.0, sun at 3 degrees, camera facing 30
     degrees off the sun's azimuth, aerial perspective on, the far field at the smallest clip radius Plan 0033 accepts),
     **cloud shadow on terrain** (`cloud_shadow_terrain_golden`, about 25 s: coverage 0.45, type 1.0, sun at 50 degrees,
     camera 60 m above the terrain looking 35 degrees down, the same clip radius). The overcast golden has no far field
     so that one cloud golden stays in the gate whatever the other two read; a far-field golden over the soak line is
     marked soak.
  2. The mode-line test shows every word of every entry of Phases 1 to 6 changing: the cloud preset (with `clouds low`),
     the cloud lighting, the update mode, aerial and cloud shadow.
  3. The readings of the Budgets table are runs of the fly-through on both adapters, recorded in
     `docs/nfr/02-frame-budget.md` and `docs/nfr/03-memory.md` labelled by adapter and commit, with the default update
     mode per adapter chosen from them and named in the log. The base is the outdoor frame as Plan 0032 Phase 7 read it
     (5.1 to 5.6 ms RTX, 37.5 to 45.8 ms RENOIR at 1080p), re-read at the lane's start. They add the low preset with the
     camera below, inside and above the deck (the inside pose is the every-pixel cost), and Rich's faster update mode on
     the RTX.
  4. `a_low_deck_hides_the_sky_at_its_base` (`gpu_clouds.rs`, about 3 s; a reading until Phase 9): the flat layer with
     the low preset's base and top at coverage 1, extinction 0.05 per metre, from the ground looking up: front depth 300
     m within one step (700 m / 64 = 10.9 m), transmittance 0 (optical depth 35).

### Phase 8: The owner's windowed check
- **Owner skill:** human
- **What:** the owner flies the outdoor testbed on Linux (pinged when ready, batched with the other outdoor checks; the
  slow adapter is one pose per preset): overcast, scattered cumulus through a sunset into night, a flight up through the
  shell and above it, a climb from the ground through the low deck and out above it, the cloud shadows crossing terrain
  with the wind, each lighting mode and update mode, the aerial perspective on and off, under FSR 2.
- **Files touched:** `docs/plans/logs/0035.md` (dev records the owner's verdicts).
- **Done when:** the owner has named the lighting mode and update modes to keep (per adapter and profile), said whether
  the look is smooth and natural (no banding, no blocky reconstruction, no ghost trailing a turn, no shimmer under a
  moving shadow), whether the view inside the low deck is smooth and the preset stays, and picked among Rich's
  candidates; every toggle's banner was seen on screen.

### Phase 9: The picks as tests
- **Owner skill:** dev
- **What:** the image tests, goldens and bars Phases 1 to 7 name, written now with the values the Phase 8 window
  settled, the readings they replace cited from the log; the cost-per-profile table.
- **Files touched:** the `gpu_*` test files and `golden/` images Phases 1 to 7 name, `docs/plans/logs/0035.md`.
- **Done when:** every image test Phases 1 to 7 name exists, asserts the picked value or the bar the plan states (a bar
  the window moved says so in the log, with the owner's words), and passes in the gpu tier under the lock; each one over
  10 s on lavapipe is `#[ignore = "soak"]` and passes once by name. A test for a mechanism the window dropped is not
  written, and the log names it.

## Data shapes

```rust
// illustrative: the inputs, all in svet-render::clouds
pub struct CloudParams {
    pub seed: u32,
    pub base_km: f32, pub top_km: f32,      // 1.5, 4.0
    pub extinction_per_m: f32,              // 0.05, a guess tuned by eye
    pub albedo: f32,                        // 0.99
    pub max_distance_km: f32,               // 60
    pub view_steps: u32, pub light_steps: u32, // 64 and 7 (dev reference)
    pub octaves: u32,                       // 3; scale 0.5 per octave
    pub phase: [f32; 3],                    // g forward 0.8, g back -0.5, back weight 0.2
    pub update: CloudUpdate, pub lighting: CloudLighting, pub debug: CloudDebug,
}
pub struct CloudWeather {
    pub coverage: f32, pub cloud_type: f32, pub precipitation: f32, // 0..1 each
    pub wind_m_s: [f32; 2], pub wind_offset_m: [f32; 2], pub evolution: f32,
}
impl CloudWeather {
    pub fn scattered() -> Self { /* coverage 0.45, type 1.0 */ }
    pub fn overcast() -> Self { /* coverage 1.0, type 0.2 */ }
    pub fn advance(&mut self, dt_s: f32) { /* offset += wind * dt */ }
}
pub enum WeatherMap { Procedural { extent_m: f32 }, Supplied { size: u32, texels: Vec<u8>, extent_m: f32 } }
pub enum CloudUpdate { Every, OneInFour, OneInSixteen }
pub enum CloudLighting { Octaves, BeerPowder }
```

GPU resources, arithmetic (internal 1920 x 1080 as the worst case; at 720p internal the cloud-buffer rows shrink to
4/9):

| resource | format | size | bytes |
|---|---|---|---|
| base noise, with mips | rgba8unorm 3D | 128^3 down to 1^3: 2 396 745 texels | 9 586 980 |
| detail noise, with mips | rgba8unorm 3D | 32^3 down to 1^3: 37 449 texels | 149 796 |
| curl noise | rgba8unorm | 128^2 | 65 536 |
| weather map (R coverage, G precipitation, B type, A 0) | rgba8unorm | 512^2 | 1 048 576 |
| cloud shadow map, this frame's and the one before | r32float | 512^2, two copies | 2 097 152 |
| `cloud_sky` | rgba16float | 128 x 64 | 65 536 |
| cloud history: radiance + transmittance | rgba16float | 960 x 540, two copies | 8 294 400 |
| cloud history: front and mean depth | rg32float | 960 x 540, two copies | 8 294 400 |
| this frame's marched samples | rgba16float + rg32float | 480 x 270 (sized for `OneInFour`; `Every` marches it four times a frame) | 2 073 600 |
| aerial-perspective volume, one view | rgba16float 3D | 32^3 | 262 144 |

About 31.9 MB (31 938 120 B), against §3's "everything else" line; the frame's own targets and Plan 0032's LUT bytes are
in `docs/nfr/03-memory.md`. A second view adds a second aerial-perspective volume and a second set of cloud buffers.
Storage-texture formats are WebGPU core (`rgba8unorm`, `rgba16float`, `r32float`, `rg32float`), so no adapter feature is
requested.

## Budgets

Every projection is a guess: nothing here was measured. The dev box is the RTX 3080 Laptop GPU at 720p internal and
1080p output under FSR 2; the slow adapter is the Cezanne Radeon on RADV. The lines are `docs/nfr.md`'s; their readings
are in `docs/nfr/02-frame-budget.md` and `docs/nfr/03-memory.md`. Each "before" is read at this plan's base commit, on
both adapters, under the perf lock.

| `nfr.md` figure | projection (guesses) | how the close measures it |
|---|---|---|
| §2 Headroom (volumetrics) | RTX: march 0.3 to 0.6 ms in `OneInFour`, reconstruct 0.05 ms, shadow map and `cloud_sky` 0.1 to 0.2 ms; slow adapter eight to nine times that (a guess from the two adapters' compute and bandwidth ratio), 3.6 to 7.7 ms, hence `OneInSixteen` and 32 view steps as its candidate profile. The ledger's "clouds and aerial perspective" row (0.5 to 1.0 ms RTX, budgeted) is what the close replaces | runs of `flythrough --source outdoor --clouds scattered --render 1920x1080 --internal-scale 1.5 --headless --frames 300`, and `--clouds overcast`, per-pass timestamps, median of the last 30, three runs, `--adapter` on each of the two adapters, every update mode |
| §2 Upscale, tone map, post | the composite's aerial perspective and cloud upsample add 0.05 to 0.1 ms on the RTX; `sky_aerial` (32 768 froxels, 32 steps each) under 0.05 ms; the mask's two shadow-map reads under 0.05 ms. **This line is already over under the FSR 2 default** (`docs/nfr.md` §2), so the reading is the delta against the base, not a pass | the composite's, `sky_aerial`'s and the upscaler input's timestamps, same runs, `--aerial on` against `off`, `--cloud-shadow on` against `off` |
| §2 Lighting | one bilinear read per directional sample, under 0.05 ms | the light pass's timestamp, cloud shadow on against off |
| §3 Everything else in VRAM | 31.9 MB at 1080p internal (table) | `Clouds::bytes` printed by the autopilot |
| §7 Time to first frame | noise generation once, a few milliseconds on the RTX. **This line was already missed at Plan 0059's close**, so the reading is the delta | the autopilot's startup timers, clouds on against off, both adapters |

**The headroom allotment.** §2's Headroom line is 2.6 ms on the floor (Plan 0069's close rebalanced it from 2.1). This
plan owns the table that splits it across the outdoor media; Plans 0036 and 0037 cite it and do not restate it. Every
row is a proposal until a reading replaces it.

| plan | what | share of the floor's headroom (proposal) |
|---|---|---|
| 0035 | clouds, cloud shadow, `cloud_sky`, aerial perspective | 1.0 ms |
| 0036 | the fall map, precipitation, wet and snow shading | 0.8 ms |
| 0037 | stars, sky bodies, the aurora, the night-light map | 0.3 ms |

Plan 0062's entities already read 0.5 to 2.2 ms on the same line (RTX, 4 to 16 walkers, accepted by the owner
2026-11-16), so the shares exceed it by construction on a scene that has both, and M8's fog and game work have nothing
left of it; the profiles arbitrate (Decision, Profiles). The floor is two to three times slower than the dev box (a
projection; the card is not on hand), so the RTX reading must stay under about 0.35 to 0.5 ms for this plan's share to
hold. The slow adapter's outdoor frame reads 37.5 to 45.8 ms against 16.6 before this plan (Plan 0032 Phase 7), so its
reading is recorded against Portable's 33.3 ms line, not Floor's, and not gated. A miss is recorded with the profile
that was measured.

## Risks & open questions

- **f32 precision near a 6360 km planet.** Positions measured from the planet's centre lose about 0.4 m. Every cloud and
  segment computation is camera-relative with the planet centre as an offset; Phase 1's GPU probe against the CPU
  reference checks it.
- **Terrain that pierces the shell.** One front depth per cloud texel cannot clip a cloud around a peak inside it
  (ADR-0030, Negative). The testbed's terrain stays below 1.5 km; a consumer with mountains into the clouds needs a
  per-pixel march end, a followup.
- **Ghosting on fast turns and cuts.** The one-in-four update reveals a screen edge at a quarter of its pixels.
  Reprojection makes slow turns safe; a cut (teleport) resets history, and its first frames show the spatial fill. Phase
  8 judges it.
- **FSR 2 and the sky.** FSR 2 accumulates misses by direction, so wind or a low update mode can smear cloud edges; the
  reactive term of Phase 4 is the first answer. If the owner sees it, a followup gives the upscaler the cloud's mean
  depth for reprojection.
- **A shadow edge under the blend.** Where the key light stays on the direct target, its blend trails a moving edge by
  about three frames (Phase 6, bar 4), and the mask releases FSR 2's history there. Whether it shimmers at storm wind is
  Phase 8's to see; the knob is the shadow map's own temporal filter, a followup.
- **`E_sky` under a changing `cloud_sky`.** Phase 6's reading and its stop rule cover it.
- **Lavapipe cost.** Generating 2.4 million noise texels and marching 14 400 cloud rays for 16 frames takes seconds per
  test; the times in the phases are estimates. The noise is generated once per test binary where the harness allows, and
  the far-field goldens use the smallest clip radius.
- **Names at the base.** Where `dev` finds a different name at the base commit, the tree wins and the log says so; a
  missing mechanism (the one place the key light's visibility is computed, the `E_sky` reduction) is an architect
  amendment, not a workaround.
- **Brief 5e's open end.** The haze alone toward the sun in the canyon is shot for the first time by 5e; if it fails
  for warmth, the haze's light is the next amendment's. Brief 5d's owner questions (answered) are in the readings log.
- **Cloud self-shadowing range.** The cone march reaches 1.2 km; a cloud's base under a tower deeper than that is lit as
  if the tower's top were thin. Nubis accepts it; Phase 8 judges it at sunset.

## What this plan does NOT do

- **Plan 0032:** the transmittance, multi-scattering and sky-view LUTs, the sun, the moon, time of day, the directional
  sample, the sky ray and the outdoor testbed source. This plan reads them, multiplies the key light and swaps the
  `E_sky` reduction's source.
- **The probe volume and the baked store.** No cloud, sky or sun term enters either (ADR-0043, ADR-0046). A sunlight or
  sky bounce is the backlog's per-source indirect entry.
- **Plan 0033:** the far field. This plan clips the march against its hits and applies the aerial perspective and the
  media to them.
- **Plan 0034:** water. Reflections of the sky do not show clouds here; `cloud_sky` is there for a followup to read.
  This plan reads nothing of Plan 0034.
- **Plan 0036:** rain, snow, wind effects, wet surfaces, snow cover, lightning and the weather state that drives
  `CloudWeather`. The weather map's G channel is the one it drives.
- **Shadowed or local mist:** no shaft through the trees, no lamp cone, no bank in one valley, no mist dimming the sun
  on the ground: that is a lit froxel volume, M8's. The media are cosmetic and client-side.
- **M8 and smoke:** the local fog, dust and smoke volume. This plan fixes the composite rule and the slot, not the grid.
  The owner's smoke and valley fog (2026-12-02), a game-writable local media volume sampled at the M8 slot, is the
  backlog's "Smoke and valley fog" entry with an ADR owed beside ADR-0030; the shell stays the sky's, its noise and 2D
  weather map unchanged (the clouds review's question 3: no grid for the sky).
- Light shafts through cloud gaps, cumulonimbus anvils, cloud-to-cloud shadows beyond the cone march, clouds below the
  camera's ground (fog banks in valleys), and any server-side or deterministic cloud state: clouds are cosmetic and
  client-side.
- Any `svet-world` change: this plan touches `svet-render` and the fly-through only.

References worth an annotated entry in `docs/references/` (not added by this plan): Schneider and Vos 2015 (Horizon
Zero Dawn's cloudscapes), Schneider 2017 (Nubis), Hillaire 2016 (Frostbite's sky and clouds), Wrenninge, Kulla and
Lundqvist 2013 (Oz). Hillaire 2020 and 2015 are in [the media reference](../../references/aerial-perspective-and-mist.md).

## What this removes

Briefs 5c, 5d and 5e (done; their lists and budget readings are in the log): the far fit whole, the height-fog term,
the slice count, the `lake` preset, the haze steps, the `saturate(8 x)` ramp. The cloud phases are new work and remove
nothing. Brief 5f: the arms no default uses (`--aerial S`, `--mist D,F[,B]`, the `aerial` entry's physical step) with
the code only they reach, a guess of 60 to 120 fly-through lines. Brief 5g removes nothing (two images). The five caps
the branch is over (flags, settings rows, WGSL, two crates' lines) stay over; the part review proposes the raise.

## Amendments

An amendment rewrites its phase in place and leaves a row here; its reasoning is in the readings log.

| date | who | phase | what changed |
|---|---|---|---|
| 2026-11-10 | architect (review pass) | 2, 5, 6, Budgets | The shadow's now-and-then pair; `cloud_sky` gets a reading and a stop rule, no pair; `cloud_light.wgsl`; seven cone samples; the weather map's channels; the 1.0 / 0.8 / 0.3 ms split; the disc bar's 12.5 to 40 degrees; the meter bar; no key named; after Plan 0034. |
| 2026-11-10 | owner | all | Phases 1 to 7 are exploration; image tests are readings until Phase 9. |
| 2026-11-13 | architect | Files touched | Plan 0045 split the files the phases named; folded into "The tree's names". |
| 2026-11-17 | architect (re-read at 3b3986d0) | all, 6 | The tree's names and Files touched; settings and menu entries; `E_sky` reads `cloud_sky` (Plan 0086); bars 3, 4, 6 and 8 of Phase 6 restated; headroom 2.6 ms; the soak line 10 s; bar 5 of Phase 5 in a new file. |
| 2026-11-17 | owner | Decision, 6 | Both questions answered as recommended: the shadow at the read, after the history (not inside `key_sample` before it); the clouds whole, scaled by profile (not Portable without clouds, not the clouds cut to a later plan). |
| 2026-11-28 | architect (target look, ADR-0090) | 5 | Phase 5 split into briefs 5a (first), 5a-w and 5b; aerial on in every profile; Rich's candidates. |
| 2026-12-02 | owner (video reviews) | 5a, 1, 7, 8 | "All recommended" on [the landscapes review](../../reviews/2026-12-02-micro-voxel-landscapes-look.md)'s "the view's end" and [the clouds and weather review](../../reviews/2026-12-02-micro-voxel-clouds-and-weather-look.md)'s question 2: the fog fitted to the far limit; the low cloud deck preset; smoke and valley fog to the backlog. |
| 2026-12-04 | owner | 5a, 5c, 5a-w | The window's verdict on 5a: "it doesn't look right at all", far fit "all not good", "it's transparency, not haze". The far fit leaves; brief 5c adds a distance haze and a ground mist as lit media the owner tunes, against three photographs; bars 7 and 8 leave with the far fit. |
| 2026-12-04 | owner | 5a-w, 5d | Run 2's verdict: the dawn mist and haze 1000 kept, "tied to time and optional"; the bug "haze is visible inside cave or over the walls". Brief 5d adds the enclosure weight, the sun curve, the defaults, and removes the unpicked presets. |
| 2026-12-05 | orchestrator (stills by eye, the window waived) | 5d, 5e | 5d's cave, dawn and noon pass; the canyon fails against the owner's photo (a cold flat wash: the default mist) and the tunnel shows a checker (the hit's share times 8). Brief 5e keeps the default mist to the forest scene and makes the hit's share a ramp. |
| 2026-12-05 | owner | 5e, 5f, 5g | 5e's stills pass: "haze and mist also good"; "add some of this misty forest and sunrise into readme pics". Brief 5f readies the set for main (a golden, the unpicked arms out, the budgets), a part review and the merge follow, brief 5g adds the two README stills on main. |
| 2026-12-05 | architect (part review) | Decision, Interface | The media's uniform words are `haze` and `mist` (not `fog`, `far_fit_start`); the mist sits between the aerial perspective and the clouds. |

## Implementation log

> Written by `dev`: one row per phase as its commit lands, then the close block. **The phases
> above are the contract. This section records what happened.** Observations, never conclusions:
> no pass list, no self-assessment. Deviations and unmet done-whens are **always** disclosed.
> Keep it shorter than `## Implementation phases`. Readings, gate counts, attempts, sweeps and
> resume notes go to the plan's readings log, `docs/plans/logs/0035.md` (started from
> `templates/readings-log.md`), and this section links it once it exists.

| phase | owner | state | commit |
|---|---|---|---|
| 5 brief 5a: aerial perspective, the media section, the far fit ([log](../logs/0035.md)) | dev | done | e89c4842 |
| 5 brief 5c: the two media, the far fit removed ([log](../logs/0035.md)) | dev | done; deviations: the setting `aerial` one bool, the mist entry on the look page, `--mist`'s B over the scene's level and taken at start-up, the mist's light model, flythrough lines +115, the runner's haze arms retuned (log) | a13a8219 |
| 5 brief 5a-w: the owner's look | human | run 1 rejected 5a's look (2026-12-04); run 2 (2026-12-04, [log](../logs/0035.md)): haze kept at x1000; "mist in run 4, for forest was good" (dawn 30/km 8 m); not said: the lake mist, whether outdoor starts with a medium on | |
| 5 brief 5d: the enclosed camera, the media by the sun, the defaults ([log](../logs/0035.md)) | dev | done; the owner waived the window (2026-12-04), the orchestrator reviews the rehearsal's stills; deviations: the row names only non-default media, the share in the entries' words (banner rows), `hud/modes.rs` and `tests/menu.rs` touched, the box test's floor arm at its own exposure (log) | a4da0bc5 |
| 5 brief 5e: the mist is the forest's, the hit's share is a ramp ([log](../logs/0035.md)) | dev | done; X0 1/8 (the cap); the owner passed the stills (2026-12-05); deviations: the mist test in `cli/tests/outdoor.rs`, the tunnel test with the light history on and 4 sky rays, the crown pose faces the trunk (log) | 82a478d3 |
| 5 brief 5f: the pick as a golden, the arms that expire, the budgets ([log](../logs/0035.md)) | dev | done; main merged first (eedd278d); deviations: `toggles.rs` touched (the merge put it over the file-size cap), flythrough code lines -53 (under the guess), the tip's whole gpu run stopped past 20 min, the named binaries run (log) | committed with this row |
| 5 brief 5g: the README's dawn pictures (on main) ([log](../logs/0035.md)) | dev | done; the owner's picks sunrise 06:20, mist-forest `--spawn grove`; castle, lamp-cave, canopy, skylight, dig and chapel re-shot in the same hold; tolerances from six renders, four raised by the guide's rule (log) | committed with this row |
| 1: The shell, a flat layer, and its front depth | dev | not built; moved to the clouds' plans at the close | |
| 2: Seeded noise, the weather map, the density and the weather input | dev | not built; moved to the clouds' plans at the close | |
| 3: Light: cone march, octaves, phase, ambient, moon | dev | not built; moved to the clouds' plans at the close | |
| 4: Half resolution, update modes, reconstruction, camera in the layer | dev | not built; moved to the clouds' plans at the close | |
| 5: Aerial perspective in the composite, the media rule and the meter | dev | the briefs above, done; brief 5b (the cloud slot) not built, moved to the clouds' plans at the close | |
| 6: Cloud shadow on the directional sample, the sky ray under clouds | dev | not built; moved to the clouds' plans at the close | |
| 7: Presets, goldens, readings on both adapters | dev | not built; moved to the clouds' plans at the close | |
| 8: The owner's windowed check | human | not run; moved to the clouds' plans at the close | |
| 9: The picks as tests | dev | not built; moved to the clouds' plans at the close | |

### Notes

- Phase 4: the composite binds 16 of 16 sampled textures and 13 of 13 storage buffers at the default limits; the cloud buffer has no slot.

### Close triggers

_(Facts for the architect. No recommendations, and no suggested version bump.)_

- **What shipped:** feature / fix-only / docs-chore-only
- **Public API changed:** types, traits, functions, shader interfaces, config (list them, or none)
- **Budget readings:** each `nfr.md` figure touched, with its measured value, machine and commit
- **Gate at the tip:** the commands run (build, nextest, doctests, clippy, fmt, deny), exit codes, test counts
- **Outstanding `human` phases:** which, or none

## Followups

- A per-pixel march end for terrain that pierces the cloud layer (Risks).
- Upscaler reprojection of sky and cloud pixels by the cloud's mean depth, if Phase 8 sees
  shimmer (Risks).
- A temporal filter on the shadow map, if Phase 8 sees a shadow edge shimmer (Risks).
- Clouds in Plan 0034's water reflections, through `cloud_sky_radiance(d)`.
