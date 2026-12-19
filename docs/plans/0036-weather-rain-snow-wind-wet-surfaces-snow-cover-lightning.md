# 0036: Weather: rain, snow, wind, wet surfaces and snow cover, lightning

> **Status:** approved (2026-10-22)
> **Created:** 2026-10-22
> **Milestone:** M10: Outdoors in [`docs/roadmap.md`](../roadmap.md)
> **Related ADRs:** [ADR-0031](../adrs/0031-weather-is-cosmetic-client-state-rendered-against-a-fall-map.md) (proposed
> with this plan), ADR-0029 (Plan 0034's liquid Fresnel, which a puddle reuses), ADR-0030 (Plan 0035's clouds, which
> this plan drives), ADR-0018, ADR-0033, ADR-0034, ADR-0043, ADR-0044, ADR-0046, ADR-0055, ADR-0061, ADR-0070, ADR-0090
> **Source:** the owner's answers of 2026-10-22 (weather driven by the game through a small API, cosmetic client-side,
> no wall clock), 2026-11-03 (snow cover) and 2026-12-02 (haze).
> **Starts after:** [Plan 0037](0037-night-sky-stars-moon-phases-sky-bodies-and-aurora.md) closes and merges (owner,
> 2026-11-17). **The base commit** in every bar is main after that merge.
> **Paths:** the names below are the tree's at main 3b3986d0 (2026-11-17; under `crates/svet-render/src/` or
> `apps/flythrough/src/` unless a path says otherwise). `dev` re-reads them at the base commit and the tree's names win;
> an older name maps through "Where things moved" in [Plan
> 0045](done/0045-structure-pass-split-the-mega-files-share-the-fixtures.md).
> **Re-read owed before the go (architect):** against Plans 0033 to 0035 and 0037 as closed, after Plan 0035's brief 5a
> has shown the aerial volume. It assigns the weather haze its phase and picks its form (Decision), and adds the
> cost-per-profile table to Budgets.

## TL;DR

The game sets a `WeatherState`: rain and snow rates, a wind vector, wetness and snow-cover levels, a haze level, cloud
coverage and a lightning rate. It advances a `Weather` toward that state with its own ticks. The renderer traces a
**fall map** through the mirror and the far field: a grid at 0.2 m around the camera whose texels hold the height where
something falling along the wind-slanted fall direction first meets solid ground. Rain streaks and snowflakes are
stateless particles in a box around the camera, hidden below the map and drawn after the upscaler. Wetness, puddles in
closed basins and snow cover recolour only the faces the map calls open to the sky. Lightning is a seeded event the game
hears through `Weather::step`, plus a flash in the composite that lights the open faces and the clouds, stays out of the
exposure meter and is in the upscalers' change mask.

## Context & problem

Plans 0032 to 0035 give a sky, a far field, liquids and clouds; nothing yet makes it rain. The first consumer is
underground (`project-context.md`), so the weather property that matters most is the negative one: a cave stays dry and
dark while a storm rages at its mouth.

Facts the design rests on:

- A full-walk ray costs about 0.9 ms per million at 1080p on the dev box (Plan 0015; the reading is in
  [`docs/nfr/02-frame-budget.md`](../nfr/02-frame-budget.md)). The fall map's per-frame cap of 64 tiles x 1024 texels =
  65 536 rays projects to about 0.06 ms there, a guess until Phase 6 reads it. A full rebuild of 1 048 576 rays takes 16
  frames at that cap.
- A chunk is 64 voxels (6.4 m) on an edge (`coords.rs`). At 2 voxels per texel, a 32-texel tile is one chunk column, so
  a streamed or edited chunk marks whole tiles. 32 x 32 tiles cover 204.8 m, the fly-through's full-detail radius
  `r_full` 16 (102.4 m) on each side of the camera.
- The world is z-up. The hit buffer holds each pixel's position and `t` and its shading normal and material. The
  composite multiplies a hit's albedo by an albedo-free irradiance (the baked store's emissive plus Plan 0058's direct
  target), so changing the albedo there touches no light history and no baked value.
- The material table carries `roughness` (`material.rs`; lane 3 of the GPU row, which no shader reads today), used here
  as the porosity proxy for wet darkening (Lagarde, "Water drop 3b: physically based wet surfaces", 2013). No new
  material column. Every fly-through row is 1.0 but `castle iron` (0.5), so the darkening is full on every outdoor row.
- The lighting base (ADR-0043, ADR-0046, Plan 0032): the probes carry the lamp's bounce only, the baked store is
  emissive only and takes no per-frame term, and sun and sky light live in the direct target. Weather adds nothing to
  any of the three.

## Decision

The decision is ADR-0031, built in `svet-render`:

- **`weather` module, CPU only, no `wgpu` types:** `WeatherState`, `Weather`, `WeatherEvent` and a `Pod`
  `WeatherUniform`. It lives in `svet-render` because it is cosmetic client state: a game whose weather is gameplay owns
  the schedule in its own deterministic logic (risk 10) and hands this module targets and strikes.
- **`FallMap`** (Phase 2): two `rg32float` maps traced and closed by `fall_map.wgsl`.
- **`weather.wgsl`:** `sky_open`, `wet`, `snow_cover` and `puddle`, read by `composite.wgsl`. `sky_open(p, n)` is the
  shelter test: 1 where the point is open to what falls, 0 under cover. It is not the camera's exposure
  (`exposure_now()`), and no function of this plan is named `exposure`.
- **`precip.wgsl`:** instanced quads with no vertex buffer, drawn at output resolution after the frame's last colour
  pass and before the HUD, so no particle passes through the upscaler's history.
- **Puddles reflect through Plan 0034's code** (`ReflectionMode::Sky`): one implementation for standing water, whoever
  draws it.
- **The flash** is a cone light in the composite (Phase 5), plus a glow term this plan adds to Plan 0035's cloud march.
- **The weather haze (owner, 2026-12-02: the weather thickens the haze, in every profile; [the clouds and weather
  review](../reviews/2026-12-02-micro-voxel-clouds-and-weather-look.md), question 1).** `WeatherState.haze`, 0 to 1,
  steps toward its target by the rain rate's linear rule. The weather uniform carries it, and Plan 0035's `media`
  section applies it at the near slot (after the clouds, where that plan's Decision puts M8's term). Its visibility
  floor is the render setting `weather.haze_visibility_m` (`Live`, 150 m to start): at `haze` 1 the extinction is `beta
  = 3.912 / 150 = 0.02608` per metre, so transmittance falls to 2 % at 150 m (Koschmieder's contrast threshold); `haze`
  scales `beta` linearly, so 0.5 is a 300 m view. **The form is the re-read's to fix.** Recommended: an analytic
  homogeneous term per pixel, exact at any distance: `T_w = exp(-beta t)`, `c = c T_w + A (1 - T_w) ex`, with `A` the
  in-scattered colour (the sky's ambient over the upper hemisphere, Plan 0035's `cloud_ambient` reduction, times an
  albedo near 1), and a height falloff weighed beside Plan 0035's Rich height-fog term. The alternative, scaling the
  aerial volume's Mie and height-fog density, cannot carry a dense haze near the camera: its quadratic slices end at
  31.25, 125, 281 and 500 m, and at this `beta` the transmittance is 0.443 at 31.25 m and 0.038 at 125 m, so a linear
  read at 78 m gives 0.240 where the true value is 0.130. If the ADR owed for local media (the backlog's "Smoke and
  valley fog", owner, 2026-12-02) lands first, this term is one source of its volume, not a second mechanism; the
  re-read checks. The phase that applies it lands `the_weather_haze_meets_its_visibility` (`gpu_weather.rs`, about 2 s),
  a probe of the media function at `haze` 1, visibility 150 m, input radiance 1, `A` 0: `T_w` reads 0.14142 at 75 m and
  0.02000 at 150 m within 1e-3 (`exp(-1.956)`, `exp(-3.912)`); at `haze` 0.5, 0.14142 at 150 m.

The game hears strikes as events, and nothing in `svet-audio` changes. No weather term enters the bake's source or
bindings, the probe volume's gather, the direct target, or the sky's visibility and `E_sky` (ADR-0070, Plan 0086); the
fall map walks the mirror as the sky's rays do.

Rejected alternatives are ADR-0031's. This plan also rejects simulated particle buffers: they need a state buffer, a
simulation dispatch and a respawn rule, where hashed positions wrapped in a box need none of them and give the same
look. And the flash is not an entry of ADR-0044's light list (`Light`, `MAX_LIGHTS` 16 in `frame/lights.rs`): a list
light is a point or a cone with a reach of `sqrt(intensity / floor)` from its position, blended in the direct target
over about eleven frames. A strike is kilometres away, directional, and over in a third of a second, so the direct
target's blend would smear it and its reach would not arrive.

## Architecture diagram

```mermaid
flowchart LR
    subgraph game [the consumer]
        G[set_target, step ticks,\nstrike] --> EV[WeatherEvent::Lightning\nthunder is the game's]
    end
    subgraph render [svet-render]
        W[Weather\nCPU, no clock] --> U[(WeatherUniform\nflash now and then)]
        ED[edit boxes, synced chunks,\nscroll, slant change] --> FM[fall_map.wgsl\ntrace, close]
        FM --> MAP[(fall map\nrg32float x2)]
        MAP --> CO[composite\nwet, puddles, snow,\nveil, flash after the meter]
        LQ[Plan 0034\nliquid Fresnel, Sky mode] --> CO
        U --> CO
        U --> CL[Plan 0035 clouds\ncoverage, wind, glow]
        U --> UPM[upscaler change mask\nflash pair]
        CO --> UP[FSR 2] --> PR[precip.wgsl\nstreaks, flakes\nhidden below the map] --> HUD[HUD]
        UPM --> UP
        MAP --> PR
    end
    G --> W
    W --> EV
```

## Interfaces this plan relies on

- **Plan 0032**, its section "Interface for Plans 0033 to 0037", as written: `Sky`, `Sky::uniform(L)` and
  `Frame::set_sky`; `sky_radiance(d)`, linear and not pre-exposed; the key light's `none` state; the exposure convention
  (absolute radiance times `exposure_now()` once, where it enters a pre-exposed target; anything added to the
  composite's `c` is metered); the change rule (a later term adds its own now-and-then pair and raises neither lighting
  bit); the bake takes no weather term; `--source outdoor` and `--spawn`. Plan 0032 offers no scalar sky irradiance and
  no per-pixel key-light visibility, and this plan asks for neither.
- **Plan 0033:** the far field is walked through `march`, and a caller states the origin its level rule measures from
  (the walk-scope variables set around `march`: "takes the far field", the level origin). The fall map's `trace` sets
  them per texel with the texel's own column, so a ray from high above a near column is not held at a coarse level. If
  Plan 0033 closes with no per-caller origin, `trace` runs two walks per texel (the far field down to the full-detail
  sphere, then a fresh near walk), and `dev` records which in the log.
- **Plan 0034**, which precedes this plan: the liquid pass's Fresnel reflection with `ReflectionMode { Trace, Sky, Off
  }` (in `liquid.wgsl`), and the hit flags for a refracted hit and an under-liquid hit (`HIT_REFRACTED` and
  `HIT_UNDER_LIQUID`, bits 10 and 11 of the record's payload; the names in the tree win). If its Fresnel and sky-mode
  functions are not callable from the composite, Phase 4 moves them to a shared source file, a move with no change.
- **Plan 0035**, its section "What Plans 0036 and 0037 may rely on": `CloudWeather` (coverage, precipitation, wind) and
  `Clouds::set_weather` (a per-frame input, in `NOT_SETTINGS` there) are the one input this plan drives. Its weather
  map's G channel is precipitation, driven through `CloudWeather::precipitation`; this plan supplies no map of its own
  (its rates are one value over the view). The map has no glow slot, so this plan adds the glow to the cloud march
  itself, as a uniform term. Its change rule says a flash is its own term, which Phase 5 builds. Its `media` section is
  where the haze is applied. Plan 0035 owns the table that allots section 2's Headroom line (Budgets).

## Implementation phases

Each phase ships as its own commit. `dev` implements all phases in one session with no review between phases. The
architect reviews once at the end, in a fresh session.

**Exploration (owner, 2026-11-10; lane rules 2b).** Phases 1 to 6 are exploration, and the owner's window in Phase 7 is
their gate. Each lands its CPU tests of data, determinism and API. Every test it names that judges the image (goldens,
pixel floors, stillness, difference bars) runs first as a reading (`live/`, a `mod reading` or the strip tool) in the
readings log, and is written as a test in Phase 8 against the picks. The bars stand.

**Goldens.** Every golden this plan adds is a synthetic scene blessed on lavapipe at 320 x 180 under the harness's floor
(at most 0.1 % of pixels differ by more than 2/255), and lives in `apps/flythrough/tests/gpu_weather.rs` with
`assert_golden` from `tests/support/mod.rs` (`gpu_golden.rs` is near its line cap). Every existing golden stays
byte-identical while no weather is set, and each phase's test run asserts it.

**Tests and tiers.** A phase gates on `node scripts/test-changed.mjs --profile quick` and, for a render phase,
`--profile gpu --binaries <names>` with the `gpu_*` binaries it names, under the perf lock; the tip gates on `cargo
nextest run --profile gate`. CPU bars are unit tests in `weather.rs` and the fly-through's `Modes` tests, in the quick
tier. **Every wall time below is an estimate on lavapipe: nothing was run.** `dev` reads each with `node
scripts/test-times.mjs`; a test over 10 s there (60 s on CI; `docs/nfr.md` section 7) is born `#[ignore = "soak"]`, and
the phase keeps a smaller variant of the same claim in the gate. A number a bar only logs is printed by the test that
asserts beside it; a measurement that asserts nothing is `#[ignore]`d inside a `mod reading`; a reading taken by running
the fly-through is a run, not a test. `docs/plans/logs/0036.md` starts from an existing log's shape.

**Slots, bits, settings and entries.** This plan names no binding slot or flag bit: each addition takes the next free
one, read from the tree at the phase's start. Every `pub fn set_*` the plan adds is a `RenderSettings` row or in
`NOT_SETTINGS`, or `every_setter_is_a_setting_or_an_input` fails (ADR-0055). The preset cycle and the forced strike are
`Press::Menu` entries of `toggles.rs` (a toggle and an action, group `Lighting`), with no key (ADR-0061); `--keys` lists
them, Plan 0080's `every_toggle_and_action_is_an_entry` and `the_source_reads_no_key_the_tables_miss` pass, and
`docs/flythrough.md` names them.

### Phase 1: The weather state, its ticks, and an unoccluded cover
- **Owner skill:** dev
- **What:** the `weather` module (`WeatherState`, `Weather::new(seed, ticks_per_second)`, `set_target(state,
  over_ticks)`, `step(ticks, &mut Vec<WeatherEvent>)`, `strike`, `current`, `uniform(tick_fraction)`);
  `Frame::set_weather` (a per-frame input, in `NOT_SETTINGS`); `weather.wgsl`'s `wet` and `snow_cover` applied in the
  composite with `sky_open` fixed at 1 (no map yet); the fly-through's `--weather clear|rain|storm|snow|blizzard`
  presets, defined in the testbed, and a menu toggle cycling them, whose `get` is the banner's word.
  - **Settings.** `RenderSettings` gains `weather.fall_tiles: u32` (`Live`) and `weather.particles: f32` (a scale on
    both counts, `Live`), each a `FIELDS` row with a `with_test_value` arm, a `PROFILE_PICKS` row (Portable `fall_tiles`
    16 and `particles` 0.5, the Budgets' levers) and the fly-through's `render_settings()`.
  - **The wind to Plan 0081.** `WeatherState.wind` goes to `Frame::set_detail_wind(wind / voxel_size)`
    (`GpuWorld::voxel_size()`, metres per voxel) whenever the state changes; the sway's response is the style's. A unit
    test asserts the conversion.
- **Files touched:** new `crates/svet-render/src/weather.rs` (CPU), new `frame/weather.rs` (the GPU state, on
  `frame/sky.rs`'s pattern), new `shaders/weather.wgsl`, `composite.wgsl`, `frame/mod.rs`, `settings.rs` (the rows,
  `NOT_SETTINGS`), `lib.rs`; the fly-through's `cli/outdoor.rs` (`--weather` beside `--trees`; `cli/flags.rs` is near
  its line cap), `cli/settings.rs`, `cli/tests.rs`, `toggles.rs`, `run/frame.rs` (`Weather::step` with the frame's
  ticks, the wind hand-off), a new module for the weather's banner words (`hud/modes.rs` is at 1197 of 1200 lines; its
  `Modes` tests likewise), new `apps/flythrough/tests/gpu_weather.rs`.
- **Done when:**
  - *Transitions.* `a_target_is_approached_linearly_from_the_current_value`, a unit test in `weather.rs` (under 1 s). A
    `Weather` at rain 0 given `set_target(rain 1.0, 600)` reads rain exactly 0.5 after `step(300)`, 1.0 after
    `step(300)` more, and 1.0 after 300 further ticks. A new target set mid-transition starts from the current value: at
    rain 0.5, `set_target(rain 0.0, 100)` then `step(50)` reads 0.25.
  - *Strike schedule.* `the_strike_schedule_does_not_depend_on_the_step_size`, a unit test (under 1 s). Two `Weather`s
    with seed 7 at 60 ticks per second and 60 strikes per minute, one stepped 36 000 x 1 tick and one 360 x 100 ticks,
    report identical event lists (tick, direction, distance, intensity). Their count lies in 600 +/- 100, which is 4.1
    standard deviations of the binomial with n 36 000 and p 1/60 (mean 600, sd 24.3). Seed 8 gives a different list.
    Lightning rate 0 gives no events. `strike` reports its event at the next `step`.
  - *Haze.* `haze_steps_with_the_weather`, a unit test in `weather.rs` (under 1 s): `haze` 0 given `set_target(haze 1.0,
    600)` reads 0.5 after `step(300)` and 1.0 after 300 more.
  - *Cover.* `full_cover_reads_the_snow_albedo_and_full_wetness_the_wet_one` in `gpu_weather.rs` (about 5 s). At 320 x
    180, a flat floor of material albedo 0.5 and roughness 1 is viewed from above in the albedo view. With snow cover 1
    every floor pixel reads the snow albedo `[0.90, 0.90, 0.92]` within 2/255 as the albedo view stores it (linear
    albedo, no 2.2 encoding). With wetness 1 and no snow it reads `0.5 x (1 - 0.45 x 1 x 1) = 0.275` within 2/255.
  - *Off is off.* `default_weather_changes_no_pixel` (about 5 s): with `WeatherState::default()` (`haze` 0 included) the
    shaded frame is byte-identical to the frame with no weather set, so the existing goldens are unchanged.
  - *Banner.* `the_weather_banner_names_each_preset`, a `Modes` test (under 1 s): each activation of the preset entry
    changes the banner to `weather: <preset>`, cycling through the five presets and back.

### Phase 2: The fall map
- **Owner skill:** dev
- **What:** `FallMap`, created only when weather is enabled, from a `FallMapConfig { tiles_per_side: 32,
  tiles_per_frame: 64 }` (the defaults; the tests below use 8 tiles a side so they stay in the gate), with:
  - two maps (active and building), each with a slant `s` (quantized to multiples of 1/8 per axis, `|s|` capped at
    0.625) and an origin in tiles, so that texel `(i, j)` covers the column whose fall line meets `z = 0` at `(2 i, 2
    j)` voxels from the origin times 64, addressed toroidally;
  - **the fall convention, used everywhere in this plan.** Something falling moves along `d = normalize(s_x, s_y, -1)`:
    it gains `s` voxels horizontally per voxel it descends. So the fall line through the ground point `(x, y, 0)` is at
    `(x - s_x z', y - s_y z')` at height `z'`, and a roof shelters the ground downwind of itself. `s` is the wind over
    the fall speed, quantized;
  - the `trace` entry. Each texel's ray falls along `d` from the top of the far field's coarsest level above its column,
    through the far field and the mirror ("Interfaces", Plan 0033), and stores the top `z` of the first solid voxel,
    translucent included. A ray that leaves the world stores the sentinel `-3.0e38`;
  - per-frame tile selection on the CPU, up to `tiles_per_frame` in this order: edit tiles (from `Frame::invalidate`'s
    box projected along `s`), scrolled-in tiles, tiles of chunks `GpuWorld::sync` wrote this frame, then rebuild tiles;
    nearest the camera first within each class;
  - a slant change, which starts a rebuild into the building map. The readers switch to it when its last tile lands, and
    until then edits mark both maps;
  - `fall_map.wgsl`'s `close` entry over each traced tile and its eight neighbours: the g channel is the red channel's
    max over 17 x 17 texels followed by the min over 17 x 17;
  - an accessor for the chunks a sync wrote (a `Vec<ChunkCoord>` the sync fills and the frame drains): `GpuWorld::sync`
    returns `SyncStats` and lists no chunks today.
- **Files touched:** new `crates/svet-render/src/fall_map.rs`, new `shaders/fall_map.wgsl`, `gpu_world/mod.rs` (the
  written-chunks accessor), `frame/mod.rs`, `frame/encode.rs`, `lib.rs`, `gpu_weather.rs`.
- **Done when:** in `gpu_weather.rs`, the test world has a flat ground whose top is `z = 0` and a roof slab `z` in `[40,
  48)` over `x, y` in `[0, 128)`. Each test below is about 3 to 5 s at 8 tiles a side. Readback shows:
  - *Vertical fall.* `a_vertical_fall_reads_the_roof_and_the_ground`. `s = 0`: every texel whose column centre lies
    inside the roof's footprint reads 48.0, every texel at least 2 texels outside it reads 0.0, and a texel over a
    column with nothing under it reads the sentinel.
  - *Slanted fall.* `a_slanted_fall_shelters_the_ground_downwind_of_the_roof`. `s = (0.5, 0)`. By the convention the
    ground point `x` is under the roof when `x - 0.5 z'` lands in `[0, 128)` for some `z'` in `[40, 48)`, which is `x`
    in about `[20, 152)`. `sky_open` calls the ground points at `x = 30` and `x = 140` covered and those at `x = 10` and
    `x = 160` open, each at least 8 voxels from an edge of that interval. (`x = 10` lies under the roof's footprint and
    is rained on; `x = 140` lies outside it and is dry.)
  - *Edit.* `an_edit_opens_the_map_under_its_box_only`. A radius-8 carve centred at `(64, 64, 44)` cuts a full-depth
    hole where `dx^2 + dy^2 <= 64 - 16 = 48`. After the edit's next frame, with vertical fall, every texel whose column
    centre lies within 6 voxels of `(64, 64)` reads 0.0, and the texels of tiles the edit's box did not reach read back
    bit-for-bit as before.
  - *Scroll.* `a_scroll_keeps_the_tiles_that_stay`. At 8 tiles a side, a camera move of 3 chunks along `x` leaves the 5
    x 8 tiles that stay bit-for-bit unchanged, and the 24 entering tiles are traced in the next frame.
  - *Slant change.* `a_slant_change_switches_maps_when_the_rebuild_lands`. At 8 tiles a side and 4 tiles a frame, the
    readers keep the old map for the 16 frames the rebuild's 64 tiles take, and read the new one on the frame after.
  - *Close.* `a_closed_basin_reads_its_depth`. A 20 x 20-voxel, 1-voxel-deep depression in the ground (no roof) reads
    closed minus height 1.0 at its centre (the 17-texel, 3.4 m window spans it), and a flat ground reads exactly 0.
  - *The default size.* `the_default_map_fills_in_sixteen_frames`, born `#[ignore = "soak"]` (about 30 to 60 s: 1 048
    576 full-walk rays on lavapipe): at the default config the first fill's 1024 tiles land in 16 frames, a 3-chunk
    scroll leaves 29 x 32 tiles unchanged and traces the 96 entering ones within 2 frames. The 8-tile tests above are
    its gated variant.

### Phase 3: Rain and snow particles, wind, and the cave mouth
- **Owner skill:** dev
- **What:** `precip.wgsl`, an instanced render pass on the output target after the frame's last colour pass:
  - **The pass.** It draws after whichever pass the base's list ends with before `exposure` (`fsr2 rcas` under FSR 2
    with sharpening on, the Floor default, `fsr2.sharpness` 0.5; `fsr2 tone` with it off; `sharpen` under `own`). It is
    the first render pipeline in `frame/`, with its own layout (the hit buffer, the fall map, the uniform, the output):
    group 0's `world_layout` is compute-only. The output (`rgba8`, `STORAGE | TEXTURE | COPY_SRC`) gains
    `RENDER_ATTACHMENT`.
  - **Rain** is `round(rain x 32 768)` streaks in a 24 x 24 x 16 m box. Each is a 2-pixel-wide quad from `p` to `p - v
    t_shutter`, with velocity `v = (wind, -9 m/s)`.
  - **Snow** is `round(snow x 24 576)` flakes in a 20 x 20 x 12 m box, falling at 1 m/s with the wind plus a per-flake
    sway whose phase is hashed from the index.
  - **Positions.** `p_i = box_min + fract((hash3(i) + offset_i - box_min) / box) x box`. Here `offset` is the fall
    offset `Weather::step` integrates per tick, which keeps the particles still in the world when the camera turns.
  - **Occlusion.** A particle is dropped when its centre is below the active map's height at its column. A fragment is
    discarded when its distance is beyond the hit buffer's `t` at the internal pixel under it.
  - **Shading.** A particle's radiance is a fixed fraction of the mean of `sky_radiance(up)` and `sky_radiance` toward
    the horizon in the view's azimuth (a direction with `d.z` just above 0: under `Sky::uniform` it returns 0 for `d.z
    <= 0`), plus the flash, times `exposure_now()`. The pass draws after the tone pass, so the fragment applies the tone
    curve that pass applies. It is a stand-in for the sky's irradiance, which Plan 0032 does not offer as a scalar;
    Phase 7's eye is its bar.
  - **Veil.** In the composite, rain adds a distance veil toward the horizon radiance: `rain x (1 - exp(-max(t - 12 m,
    0) / 150 m)) x 0.35` of `sky_radiance(horizon) x exposure_now()`, applied only at hits the map calls open. It is
    scene radiance and is metered.
  - **Wind** slants the map (Phase 2's quantized `s`) and the particles.
- **Files touched:** new `shaders/precip.wgsl`, new `crates/svet-render/src/precip.rs`, `weather.rs`, `composite.wgsl`,
  `frame/encode.rs` and `frame/pipelines.rs` (the pass), `frame/targets.rs`, `gpu_weather.rs`.
- **Done when:** the test world is the cave-mouth scene: a hill 128 x 128 x 64 voxels with a 16 x 16-voxel tunnel 48
  voxels long into its `-y` face, the camera 40 voxels inside looking out, under `Sky::uniform(1.0)`.
  - *Dry inside.* `rain_falls_outside_the_tunnel_and_never_inside` (about 8 s). At rain 1, no wind, wetness 0 and snow
    cover 0, the precip pass's coverage, read back from a coverage-only debug target, has zero covered pixels among the
    pixels whose hit lies inside the tunnel (more than 4 voxels in from the mouth's plane), at least one covered pixel
    among the pixels whose hit lies outside, more covered pixels at rain 1 than at rain 0.25, and none at rain 0. The
    same frame index and tick render byte-identical coverage twice.
  - *Wind.* `streaks_lean_with_the_wind` (about 5 s). With wind `(6, 0)` m/s the mean streak direction on screen is
    non-vertical and tilts the way `+x` projects.
  - *Golden.* `weather_cave_mouth.png` is blessed at rain 1 and wetness 0 after 64 frames (about 20 s). If it reads over
    10 s it is marked soak, and the gate keeps the same golden name rendered after 16 frames, which the particles
    (stateless) and the 8-tile map allow. Phase 4 re-blesses it with wetness 1; the changed pixel count is printed by
    the golden test.

### Phase 4: Wet surfaces, puddles and snow cover under the map
- **Owner skill:** dev
- **What:**
  - **Shelter.** `sky_open(p, n)` compares `p + n x 0.2 m` against the active map with four `textureLoad`s, a 2 x 2
    weight and a 0.25 m bias. It is 1 outside the map, so beyond 102.4 m the cover follows the normal alone.
  - **Wetness.** `wet` darkens the albedo by `1 - 0.45 w porosity`, with `w = wetness x sky_open x (0.5 + 0.5 max(n.z,
    0))` and porosity the material's roughness. A wet face that is not a puddle gets the darkening and no added
    reflection.
  - **Puddles.** `puddle` covers the near-horizontal faces (`n.z > 0.9`) where closed minus height exceeds `0.2 + 2.0
    (1 - wetness)` voxels. It sets the albedo factor to 0.3 and adds Plan 0034's liquid Fresnel reflection in
    `ReflectionMode::Sky` for a flat surface, times `sky_open`: the same function the liquid pass calls, with no ray
    traced. In rain the normal is bent by procedural ripples whose density follows the rain rate.
  - **Snow cover.** `snow_cover = saturate(1.6 cover - 3.0 (1 - n_g.z) - 0.25 noise) x sky_open`, with `noise` a value
    noise in `[0, 1]` at 0.5 m and `n_g` the cover's normal (below). At cover 1 it saturates at every noise value on an
    open face up to 27.9 degrees (`3.0 (1 - cos t) <= 0.35`). It is 0 at every noise value on a face of 62.2 degrees or
    steeper (`3.0 (1 - cos t) >= 1.6`). On a flat face it saturates at `cover >= 1.25 / 1.6 = 0.78125`. It blends the
    albedo toward `[0.90, 0.90, 0.92]` and the roughness toward 0.6.
  - **The cover's normal (owner, 2026-11-03).** On the default honest cubes the shading normal is an axis normal near
    the camera, so a slope is treads and risers. `snow_cover` reads the 27-count gradient around the hit voxel (the
    input of `walk.wgsl`'s `gradient27_normal`) for `n_g` alone; the shading normal does not change, and `sky_open`,
    `wet` and `puddle` keep it, so `wet` on a hillside is full on treads and half on risers, for Phase 7's eye. The
    record's payload bits are spoken for, so the gradient is not carried from the hit pass: the composite composes
    `mirror.wgsl` (today its modules are common, hitrec, the sky's and its own; group 0 already binds the pools in every
    frame pass) and reads the 27 counts itself, only where snow cover is above 0, so a frame with no snow pays nothing.
    `walk.wgsl` and the bake's source are untouched.
  - **Why 3.0 and 0.25.** A floor-rasterised 15-degree stair reads 0, 18.4 and 26.6 degrees through that gradient, not
    15; it reads 26.6 (`g = (3, 0, -6)`, `n_g.z = 0.8944`) on the column before each riser, about a quarter of the open
    columns. There the rule gives `1.6 - 0.3167 - 0.25 noise`, at least 1.033, so the whole slope saturates. A 70-degree
    cliff reads 63.4 degrees or steeper (`n_g.z <= 0.4472`), where the rule gives at most `1.6 - 1.658 = -0.058`, so the
    cliff takes none.
  - **Exclusions.** Translucent layers, emissive hits, liquid surfaces, Plan 0034's refracted and under-liquid hits and
    entity hits (`rec.entity`, `HIT_ENTITY`: the fall map never shelters an entity, so it stays dry) take none of it: a
    lake's floor is not rained or snowed on through the water.
  - **Bounce.** With `Lighting::lamp_bounce` on, the lamp channel's probe hits use the weathered albedo, so a lamp over
    snow bounces as snow. The probes take no other weather term.
- **Files touched:** `weather.wgsl`, `composite.wgsl`, `probe_update.wgsl`, `liquid.wgsl` or the shared module Plan
  0034's Fresnel and sky-mode functions move to, `gpu_weather.rs`.
- **Done when:** in `gpu_weather.rs`, in the albedo view unless a bar says otherwise:
  - *Cave mouth.* `the_tunnel_floor_stays_dry_in_the_rain` (about 8 s). At wetness 1, every pixel whose hit is inside
    the tunnel and more than 0.5 m from the drip line reads the albedo it reads with weather off, exactly. At least 90 %
    of the outside ground's pixels read the wet `0.275` within 2/255; the test prints the share.
  - *Puddles.* `a_basin_is_a_puddle_only_when_wet_enough` (about 5 s). A 20 x 20-voxel, 1-voxel-deep open depression
    reads the puddle factor (`0.5 x 0.3 = 0.15` within 2/255) at its centre at wetness 1. At wetness 0.5 its threshold
    is `0.2 + 1.0 = 1.2` voxels, deeper than the 1-voxel depression, so it is not a puddle and reads `0.5 x (1 - 0.45 x
    0.5) = 0.3875`.
  - *One reflection.* `a_puddle_reflects_the_sky_by_the_liquid_fresnel` (about 5 s). In the shaded view under
    `Sky::uniform(1.0)`, exposure pinned at 1, lamp off, the puddle's centre pixel minus the same pixel with the
    reflection switched off equals Plan 0034's Fresnel factor for the view angle, computed on the CPU from that plan's
    formula, within 2/255. A dry floor and a wet non-puddle floor add nothing.
  - *Snow hillside.* `snow_lies_on_the_slope_and_not_on_the_cliff_or_under_the_overhang` (about 8 s). The test world has
    a 15-degree slope, a 70-degree cliff and an overhang 1.6 m above part of the slope, at snow cover 1. Open slope
    pixels read the snow albedo within 2/255. Cliff pixels read rock within 2/255. Slope pixels under the overhang more
    than 0.5 m from its drip line read rock exactly.
  - *Liquids.* `weather_leaves_liquid_hits_alone` (about 5 s). At wetness 1 and snow cover 1, a pond's surface pixels
    and the floor pixels seen through it read what they read with weather off, exactly.
  - *Bounce.* `the_lamp_bounce_is_brighter_over_snow` (about 10 s). With the lamp and `lamp_bounce` on, the gathered
    bounce at a wall pixel beside an open flat floor is higher at snow cover 1 than at cover 0 (albedo 0.9 against 0.5);
    the test prints both.
  - *The lamp furnace.* `the_lamp_furnace_reads_its_albedo_times_the_direct_mean` (`gpu_indirect.rs`, soak-marked)
    passes with weather off, run once at this phase by name: `cargo nextest run -p flythrough --profile soak
    --run-ignored only -E 'test(=the_lamp_furnace_reads_its_albedo_times_the_direct_mean)'`. It is not a gate;
    `default_weather_changes_no_pixel` is the gated form of the same claim.
  - *Goldens.* `weather_snow_hillside.png` is blessed (about 15 s), and `weather_cave_mouth.png` is re-blessed with
    wetness on.

### Phase 5: Lightning, and the clouds take the weather
- **Owner skill:** dev
- **What:**
  - **Envelope.** `WeatherUniform` carries the active strike's direction and `flash(dt)` for this frame and for one
    frame older: two to four return strokes hashed from the strike, the first at `dt = 0`, the others within 250 ms,
    each `exp(-(dt - t_k) / 30 ms)`, scaled by the intensity and by `clamp(2 km / distance, 0.2, 1)`.
  - **Flash light.** The composite adds `flash x L_f x sky_open x max(n . l, 0) x Omega x exposure_now()` to a hit's
    irradiance. It is a cone of half-angle 30 degrees toward the strike, so `Omega = 2 pi (1 - cos 30) = 0.842` sr.
    There is no shadow ray toward the strike.
  - **The meter.** The composite takes the pixel's meter term (`meter_of(c / ex)`) before the flash is added and stored,
    so a strike on the ground does not move the auto exposure. The clouds' glow is part of the clouds' radiance and is
    metered; this phase's reading and stop rule cover it.
  - **The upscalers.** The change and reactive mask of every upscaler in the tree at the base commit (`fsr2/input.wgsl`
    `light_changed`; `upscale.wgsl` `up_light_changed` if the `own` upscaler is still there) evaluates the flash term at
    the pixel under `flash` now and `flash` one frame older, on the `lights.old` pattern, with the same `sky_open` and
    normal, and marks the pixel when the two differ past the mask's thresholds. A sheltered pixel is never marked, so it
    keeps its history through a storm. The flash raises neither `LIGHTING_LIGHTS_CHANGED` nor
    `LIGHTING_EMISSION_CHANGED`, and it is not in the direct target.
  - **Clouds.** `Clouds::set_weather` takes a `CloudWeather` with `cloud_coverage` as its coverage, the larger of the
    rain and snow rates as its precipitation and the wind as its wind. The cloud march gains one glow term this plan
    adds: centred on the strike point at the shell's base altitude, scaled by `flash`.
  - **Sound.** The fly-through prints each `WeatherEvent` to stdout, and a menu action forces a strike, with the banner
    showing `lightning`. No sound plays: thunder is a consumer's.
- **Files touched:** `weather.rs`, `frame/weather.rs`, `weather.wgsl`, `composite.wgsl`, `fsr2/input.wgsl` (and
  `upscale.wgsl`), Plan 0035's cloud shader and params (the names in the tree), the fly-through's `toggles.rs`,
  `run/frame.rs` and the banner's module, `gpu_weather.rs`.
- **Done when:**
  - *Envelope.* `the_flash_envelope_peaks_at_the_strike_and_dies_in_a_second`, a unit test in `weather.rs` (under 1 s).
    `flash(0)` reads the strike's scaled peak, `flash` reads 0 before the strike, and `flash(1 s)` reads under 1e-3 of
    the peak, since after the last stroke at 250 ms, `exp(-750 / 30) = 1.4e-11`.
  - *Flash light.* `a_zenith_strike_lights_open_ground_and_no_tunnel_pixel` (about 5 s). The cave-mouth scene with no
    `Sky` set, the lamp off, lamp bounce off, the filter off, the identity tone map, exposure pinned at 1, a forced
    zenith strike of intensity 1 at 2 km or nearer (so its scale is 1), the frame at the strike's tick (`flash = 1`),
    and `L_f` set so that `L_f x Omega = pi`. An open flat ground pixel of albedo 0.5, dry, reads `0.5` linear, encoded
    `0.5^(1/2.2) = 0.73`, 186/255 within 2/255. Every tunnel pixel more than 0.5 m from the drip line reads 0. With
    exposure pinned at 2 and intensity 0.5 the ground pixel reads the same 186/255.
  - *Meter.* `a_strike_on_the_ground_is_not_metered` (about 5 s). Clouds off, auto exposure on, `Sky::uniform(0.5)`: the
    meter tiles read back on the strike's frame are bit-equal to those of the same frame with no strike.
  - *Mask.* `the_flash_marks_open_ground_and_no_sheltered_pixel` (about 8 s). Under FSR 2 at 1.5, on the strike's frame
    and on the frame after, every open ground pixel is marked changed and reactive and no tunnel pixel more than 0.5 m
    from the drip line is; two frames with no strike mark neither.
  - *Coverage hand-off.* `cloud_coverage_reaches_the_clouds_next_frame` (about 3 s). With clouds on, a cloud-coverage
    change of 0.2 to 0.9 reaches Plan 0035's coverage parameter in the next frame's uniform.
  - *Banner.* `the_strike_key_shows_lightning`, a `Modes` test (under 1 s).
  - *Golden.* `weather_lightning.png` is blessed at the strike's peak frame with clouds on (about 20 s; soak if over 10
    s, the *Flash light* bar being its gated form).
  - *Reading and stop rule.* `reading::a_strike_under_clouds_moves_the_exposure_by` prints the largest change of the
    exposure state over the 120 frames after a forced overhead strike at overcast, auto exposure on. If it is over 5 %,
    `dev` stops for an architect amendment (the meter holds its target while a flash is live, or the glow is scaled)
    before Phase 6.

### Phase 6: The switches, the HUD and the readings
- **Owner skill:** dev
- **What:** HUD rows for the fall map's and the precip pass's GPU time, the tiles traced this frame and the current
  state (`rain 0.80 snow 0.00 wind 6.0,0.0 wet 0.62 cover 0.00`); `--wind X,Y` and `--fall-tiles N` (tiles a frame);
  `FRAME_PASSES` gains the two passes; the autopilot prints their p50 and p99 and the map's bytes in
  `Frame::frame_bytes`; the readings below on both adapters of `docs/nfr.md` section 1.
  - The HUD row follows `SkyRow`'s model. The fall map's two passes go before `upscale`
    (`fsrs_passes_close_the_frame_passes` in `fsr2/mod.rs` pins the tail). The runs' base is the outdoor frame as Plan
    0032 Phase 7 read it (5.1 to 5.6 ms RTX, 37.5 to 45.8 ms RENOIR at 1080p), re-read at the lane's start.
- **Files touched:** the fly-through's `cli/outdoor.rs`, `cli/tests.rs`, `hud/stats.rs`, `run/hud_feed.rs`;
  `frame/encode.rs` (1193 of 1200 lines at the re-read), `frame/mod.rs`; `docs/flythrough.md` (flags, entries),
  `docs/nfr/02-frame-budget.md` and `docs/nfr/03-memory.md` (the readings), `docs/plans/logs/0036.md`.
- **Done when:**
  - *VRAM.* `the_fall_map_costs_its_bytes_only_when_weather_is_on` (about 3 s): `frame_bytes` rises by `2 x 1024 x 1024
    x 8 = 16 777 216` B plus the uniform and the tile list (under 1 KiB) with weather enabled, and by 0 with weather
    off.
  - *HUD.* `the_hud_weather_row_reads_the_state`, a text test (under 1 s): the row shows the state string above for a
    fixed `WeatherState`.
  - *Dev box (a run).* In the storm preset (rain 1, wind 6 m/s) at `--source outdoor --spawn outside`, 1080p output, FSR
    2 at 1.5, the fall map plus the precip pass plus the composite's rise over weather off read at most 0.8 ms in all
    (median of the last 30 of 300 frames, three runs, per-pass timestamps).
  - *Snow (a run, a reading, no bar).* The same run in the snow preset records the cover's gradient cost and names the
    pass that pays it.
  - *Full rebuild (a run).* The fall map's p99 under a forced slant change every 120 frames is recorded.
  - *Haze (runs, a reading).* The haze term's cost on both adapters, at its profile (a guess: one `exp` per pixel, under
    0.05 ms on the RTX).
  - *Slow adapter (runs, no bar).* The same readings on the slow adapter, recorded against Portable's 33.3 ms line, and
    again at `--fall-tiles 16`.
  - *Settled view (a run).* At the cave spawn with weather off, the march and frame readings match the base commit's
    within run noise.

### Phase 7: The owner's windowed check
- **Owner skill:** human
- **What:** on Linux (owner, 2026-11-15), the owner flies the outdoor source through each preset, stands in a cave mouth
  in the storm, digs a hole in a roof in the rain, walks out into snow, and forces strikes. The verdict covers:
  - the drip line's softness at 0.2 m;
  - the streak density and look, and the particles' stand-in shading;
  - snow on slopes, on the honest cubes the default is;
  - a puddle at the cave mouth that mirrors sky where rock stands (risk 2);
  - wet ground with no sheen and no sun glint (risk 9);
  - the flash under FSR 2: any trail or shimmer after a strike;
  - whether the flash needs a shadow ray (risk 1);
  - snow and storm with the haze and without it, and the visibility floor.
- **Files touched:** this plan's log; ADR-0031's Outcome at the close.
- **Done when:** the owner's verdict and the flash-shadow choice are recorded in the log.

### Phase 8: The picks as tests

- **Owner skill:** dev
- **What:** the image tests, goldens and bars Phases 1 to 6 name, written now with the values the Phase 7 window
  settled, and the readings they replace cited from the log.
- **Files touched:** the `gpu_*` test files and `golden/` images Phases 1 to 6 name, `docs/plans/logs/0036.md`.
- **Done when:** every image test Phases 1 to 6 name exists, asserts the picked value or the bar the plan states (a bar
  the window moved says so in the log, with the owner's words), and passes in the gpu tier under the lock; each one over
  10 s on lavapipe is `#[ignore = "soak"]` and passes once by name. A test for a mechanism the window dropped is not
  written, and the log names it.

## Data shapes

```rust
// illustrative: the game-facing API (svet-render::weather, no wgpu types)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WeatherState {
    pub rain: f32,                 // 0..1 of the heaviest rain; rain and snow together are sleet
    pub snow: f32,                 // 0..1 of the heaviest snowfall
    pub wind: [f32; 2],            // m/s in the world's x and y; slants particles and the fall map
    pub wetness: f32,              // 0..1 surface wetness the faces approach
    pub snow_cover: f32,           // 0..1 surface snow cover
    pub cloud_coverage: f32,       // 0..1, handed to Plan 0035's clouds
    pub haze: f32,                 // 0..1 of the extinction at weather.haze_visibility_m
    pub lightning_per_minute: f32, // expected strikes per minute of ticks; 0 = only forced ones
}
pub enum WeatherEvent {
    Lightning { tick: u64, direction: [f32; 3], distance_m: f32, intensity: f32 },
}
impl Weather {
    pub fn new(seed: u64, ticks_per_second: u32) -> Self;
    pub fn set_target(&mut self, target: WeatherState, over_ticks: u32); // linear from current
    pub fn step(&mut self, ticks: u32, events: &mut Vec<WeatherEvent>);  // caller reuses the Vec
    pub fn strike(&mut self, direction: [f32; 3], distance_m: f32, intensity: f32);
    pub fn current(&self) -> &WeatherState;
    pub fn uniform(&self, tick_fraction: f32) -> WeatherUniform;        // what Frame::set_weather takes
}
// strike at tick t when svet_world::hash::SplitMix64(seed ^ t) >> 32 < threshold(rate, tps)
```

```text
fall map: 2 x rg32float 1024 x 1024 (r: top z of first solid along d, voxels; g: closed r)
          texel = 2 voxels (0.2 m); tile = 32 x 32 texels = one chunk column; 32 x 32 tiles
          per map: slant s (k/8, |s| <= 0.625), origin in tiles, dirty mask 1024 bits
          read by four textureLoads and a 2 x 2 weight; rg32float is not filterable
tile list: up to 64 u32 per frame; trace + close dispatches over those tiles
precip:    no buffers; instance i -> hash3(i), offset from WeatherUniform; draw(6, n)
uniform:   the state, the fall offset, the strike direction, flash now and flash one frame older
```

The composite's order for a hit: weathered albedo (wet, puddle, snow), times the irradiance; plus the puddle's
reflection and the veil; the meter term is taken; then the flash is added. Absolute terms (the reflection, the veil, the
flash) are multiplied by `exposure_now()` once.

## Budgets

| `docs/nfr.md` figure | line | projection (every figure a guess until Phase 6) | how the close measures it |
|---|---|---|---|
| Section 2, Headroom (entities, volumetrics, game work) | 2.6 ms (Plan 0069's close; Plan 0062's entities read 0.5 to 2.2 ms on it), of which this plan's share is 0.8 ms by the allotment table in Plan 0035's Budgets (a proposal until measured; that plan's owner question 2 says how the profiles arbitrate the line) | dev box, storm: fall map 0.05 to 0.15 ms (65 536 rays), precip 0.2 to 0.5 ms (fill-bound), composite terms under 0.15 ms; bar 0.8 ms in all. Slow adapter: 3 to 10 times that, so the share is projected missed there; a reading against Portable's 33.3 ms line (its outdoor frame reads 37.5 to 45.8 ms against 16.6 before this plan, Plan 0032 Phase 7), and `weather.fall_tiles` and `weather.particles` are what Portable turns down | Phase 6's runs, storm preset, outdoor spawn, 1080p output, FSR 2 at 1.5, three runs, both adapters |
| Section 2, the cover's gradient, read in the composite (this plan's Headroom share) | as left | under snow only: at most about the +1.6 ms Plan 0055 read for a whole-frame `gradient27` (RTX 3080 Laptop, showcase pose; the reading is in `docs/nfr/02-frame-budget.md`). A reading, no bar: the snow preset is not held to the 0.8 ms share | Phase 6's snow run on both adapters, which names the pass that paid |
| Section 2, Upscale, tone map, post | 1.5 ms, already over under the FSR 2 default (the readings are in `docs/nfr.md` section 2) | the mask's flash pair adds one map read per pixel on flash frames; the precip pass is reported on its own row, not in this line | the upscaler's rows at the same runs; the reading is the rise over weather off |
| Section 2, Streaming, upload, light extraction | 1.0 ms | the per-frame tile bookkeeping (bit sets over the synced chunks, a sort of at most 1024 tiles), under 0.02 ms | the autopilot's render-thread timers, weather on against off |
| Section 3, Everything else in VRAM | 1.5 GB | +16 777 216 B (two maps), under 1 KiB of uniforms | `frame_bytes` (Phase 6's test) |

The ledger's "weather" row in `docs/nfr/02-frame-budget.md` (0.25 to 0.8 ms RTX, budgeted) is a projection; the close
replaces it with Phase 6's readings. **Cost per profile (ADR-0090):** the re-read adds the form each profile applies
(Portable, Floor, Plan 0112's Rich) with its reading on that profile's card; until then this plan's forms are its Floor
values.

## Risks & open questions

1. **The flash has no shadow.** `sky_open` gates it, but a hill between the strike and a valley does not. Options for
   the owner at Phase 7: (a) keep it, at no cost; (b) one shadow ray toward the strike on flash frames, which makes the
   flash a directional sample in the light pass on Plan 0032's key-light path and needs a history rule there for a third
   of a second of light; (c) trace the strike direction as a second slant into the fall map's building buffer when a
   strike lands (one 16-frame rebuild, so the shadow arrives late). This plan builds (a).
2. **A puddle mirrors the sky only.** `ReflectionMode::Sky` traces nothing, so a puddle at a cave mouth or under a cliff
   shows sky where rock stands in the reflected direction; ADR-0031 records why a puddle takes it anyway. If Phase 7
   sees it, puddle pixels route through the liquid pass's traced reflection, an amendment.
3. **The flash and the upscaler.** A frame-wide light step is what temporal upscalers ghost on. Phase 5's mask test
   holds the mark, and Phase 7 the look; no bar measures a trail.
4. **The clouds' glow is metered**, so a strike overhead can move the auto exposure. Phase 5 reads it and stops over 5
   %.
5. **The sky beyond the far field's top.** A column whose ray starts in air reads as open sky. A deep cave under an air
   pocket above that extent would get rain. ADR-0031 records it, and the game sets the rates for such places.
6. **Slant quantization.** The slant moves in steps of 1/8 (about 7 degrees near vertical). A gusting wind flips the map
   no faster than one rebuild every 16 frames. The old map stays valid meanwhile, so the error is a drip line about 7
   degrees off, never rain in a cave.
7. **Shadow-map acne.** The 0.25 m bias and the 0.2 m normal offset are guesses. Phase 4's 0.5 m margin from the drip
   line keeps the done-whens away from them; Phase 7's eye judges.
8. **The snow rule's margins are thin.** The slope saturates by 0.033 and the cliff clears zero by 0.058, on the
   gradient readings of Phase 4 (26.6 and 63.4 degrees). If the snow-hillside test finds another reading on either face,
   `dev` stops for an architect amendment of the two constants.
9. **Wet ground has no sheen and no sun glint.** A glossy lobe needs the key light's per-pixel visibility, which Plan
   0032 does not write out, and a second reflection model beside Plan 0034's. Followup.
10. **If weather becomes gameplay.** The game owns the schedule in its deterministic logic (its ticks, its seed, its op
    log or messages). It sets `lightning_per_minute` to 0 and calls `strike` from its own decisions. It answers "is this
    spot sheltered?" from `svet-world` (a raycast up, or the coarse grid), never from the fall map. A headless server
    that wants this module's strike ticks would link `svet-render`, and so `wgpu` (Followups).
11. **Determinism.** Nothing touches `svet-world`. The strike schedule is integer-hashed, so the same seed gives the
    same strike ticks on every client; the rest is f32 and cosmetic.
12. **Adapter features.** `rg32float` storage textures with write access are in WebGPU's core list, read by
    `textureLoad` only. No new feature, and nothing branches on the backend.
13. **Threading.** None: every pass is on the frame's encoder; `Weather::step` runs where called.

## What this plan does NOT do

- **Sky, sun, moon and time of day:** Plan 0032. **The far field:** Plan 0033. **Liquid surfaces, their reflections and
  absorption:** Plan 0034. **Aerial perspective and the clouds themselves:** Plan 0035. This plan hands values to Plan
  0035 and draws nothing in the sky but the flash's glow term.
- **Snow or water as matter:** no voxels are written, no snow drifts, no collision, no flowing water (the later
  flowing-liquids plan).
- **Wind on liquids.** `LiquidParams` is the game's to set, and a game may set its waves from the same wind it hands
  `WeatherState`; no phase here does it.
- **Rain audio:** the rain hiss, its occlusion indoors, and drops on materials are a followup for `svet-audio`.
  **Thunder** is the game's sound, fed by `WeatherEvent`.
- **Splashes, drips from ledges, rain rings on liquid surfaces, a visible lightning bolt, wind on vegetation or
  entities, a wet sheen or sun glint, a per-place rain rate:** followups.
- **The flash in the probe volume, the baked store or the direct target:** the flash is direct light in the composite
  only.
- **A gameplay weather schedule or a shelter query:** the consumer's (risk 10).

## Owner answers

1. **Snow cover on cubes (owner, 2026-11-03).** "the main thing that I care about for now is a stable image without any
   flicker or aliasing artiacts. we move towards this image by any means possible, considering performance of course.
   all other things doesnt really matter as of now, so just go with recommended" So the recommended option: the 27-count
   gradient for the cover only, at a cost only under snow (Phase 4; Budgets).
2. **The order (owner, 2026-11-10).** Plans 0060, 0061, 0058, 0044, 0045, then M10; the outdoor plans stay approved
   through the review pass.
3. **Snow on Plan 0081's layer is a followup, not a phase here (owner, 2026-11-17, the recommended option).** At cover 1
   the blades read green on white ground, which Phase 7 sees; a style swap at cover 1 (the white `Cap` set 0081 named)
   is one small phase there.
4. **Plan 0037 runs before this plan (owner, 2026-11-17, the recommended option).**
5. **The weather thickens the haze, in every profile (owner, 2026-12-02, "all recommended").** Decision, the weather
   haze.
6. **Architect calls of the 2026-11-10 pass** (the owner was away; each takes the recommended option and is his to
   overturn): the snow constants (Phase 4), the puddle's sky-only reflection (risk 2), no sheen on wet faces (risk 9),
   the flash after the meter, in the mask by its own pair and not a list light (Phase 5, Decision), the lamp-only
   bounce, the 0.8 ms bar, the fall map's tile count, the particles' stand-in shading, no weather map.

## Amendments

An amendment rewrites its phase in place and leaves a row here; its reasoning is in the readings log.

| date | who | phase | what changed |
|---|---|---|---|
| 2026-11-10 | architect (review pass), owner (test cost) | all | The eleven calls of owner answer 6; Phases 1 to 6 are exploration and their image tests are written in Phase 8. |
| 2026-11-13 | architect | Files touched | Plan 0045 split the files the plan named; paths read through its "Where things moved". |
| 2026-11-17 | architect (re-read at main 3b3986d0), owner | all | The tree's names and paths; the cover's normal read in the composite; entity hits excluded; settings rows and menu entries; the wind to Plan 0081; Headroom 2.6 ms; the soak line 10 s; Plan 0037 first; snow on the detail layer a followup. |
| 2026-11-28 | architect | Budgets | A cost-per-profile table is owed at the re-read (ADR-0090). |
| 2026-12-02 | owner (video reviews) | Decision, 1, 6, 7 | The weather haze: `WeatherState.haze`, `weather.haze_visibility_m`, its bars; form and phase at the re-read. |
| 2026-12-03 | architect (Plan 0125 names) | 1 | `metres_per_voxel` is `GpuWorld::voxel_size()`. |

## Implementation log

> Written by `dev`: one row per phase as its commit lands, then the close block. **The phases above are the contract.
> This section records what happened.** Observations, never conclusions: no pass list, no self-assessment. Deviations
> and unmet done-whens are **always** disclosed. Keep it shorter than `## Implementation phases`. Readings, gate counts,
> attempts, sweeps and resume notes go to the plan's readings log, `docs/plans/logs/0036.md` (started from
> `templates/readings-log.md`), and this section links it once it exists.

| phase | owner | state | commit |
|---|---|---|---|
| 1: The weather state, its ticks, and an unoccluded cover | dev | not started | |
| 2: The fall map | dev | not started | |
| 3: Rain and snow particles, wind, and the cave mouth | dev | not started | |
| 4: Wet surfaces, puddles and snow cover under the map | dev | not started | |
| 5: Lightning, and the clouds take the weather | dev | not started | |
| 6: The switches, the HUD and the readings | dev | not started | |
| 7: The owner's windowed check | human | not started | |
| 8: The picks as tests | dev | not started | |

### Notes

_(Deviations from the plan, with the commit, stated without justification. Done-whens not satisfiable as stated, and
what was done instead. Followups noticed and not acted on. One line each. Empty is fine.)_

### Close triggers

_(Facts for the architect. No recommendations, and no suggested version bump.)_

- **What shipped:** feature / fix-only / docs-chore-only
- **Public API changed:** types, traits, functions, shader interfaces, config (list them, or none)
- **Budget readings:** each `nfr.md` figure touched, with its measured value, machine and commit
- **Gate at the tip:** the commands run (build, nextest, doctests, clippy, fmt, deny), exit codes, test counts
- **Outstanding `human` phases:** which, or none

## Followups

- Relative humidity as the haze's driver (time-of-day humidity curve, aerosol growth, boundary-layer top and dawn
  valley pooling driving `WeatherState.haze`; folded from backlog into the weather/clouds redraft 2026-12-19).
- Rain audio in `svet-audio`: a hiss bed whose level follows the rain rate and the listener's shelter, read on the CPU
  as an upward ray fan through the material table (ADR-0015's way).
- Rain rings on Plan 0034's liquid surfaces, splashes on open ground, drips at drip lines.
- Snow on the detail layer: a style swap to a white `Cap` set at cover 1 (owner answer 3), and wet entities (Phase 4
  keeps an entity dry).
- A wet sheen and the sun's glint on wet faces, once the light pass writes the key light's visibility where the
  composite can read it.
- A per-place rain rate, read from a supplied weather map's G channel.
- A visible lightning bolt (a midpoint-displaced polyline from the strike's seed).
- The CPU-only `weather` state in a crate without `wgpu`, if a consumer's server wants it.
- The references worth adding to `docs/references/`: Tatarchuk, "Artist-Directable Real-Time Rain Rendering in City
  Environments" (SIGGRAPH 2006 course); Lagarde, "Water drop" series (2012 to 2013); Ohlsson and Seipel, "Real-time
  Rendering of Accumulated Snow" (SIGRAD 2004), the exposure-map-plus-normal method this plan's snow cover follows.
