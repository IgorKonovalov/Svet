# 0214: Showcase cavern, translucent emission and cave water

> **Status:** approved 2026-12-30
> **Created:** 2026-12-30
> **Milestone:** M10 in `docs/roadmap.md`
> **Related ADRs:** ADR-0025, ADR-0029, ADR-0121, ADR-0131, ADR-0133, ADR-0134, ADR-0141, ADR-0146

## TL;DR

We unify `MaterialFlags::TRANSLUCENT` Beer-Lambert optics with volumetric slab self-emission and air-exposed `LightSample` extraction, gate `liquid.wgsl` sky/glint reflections and submerged Snell's-window fallbacks by `sky_vis` + `above_column` so underground lakes stop reflecting daytime blue sky, and rebuild `--source showcase` (`hall` / `chasm` / `crystals` / `grove`) from its dark M2/M3 grey box into a pure-integer pale-limestone Vvardenfell / John Lin *Crystal Islands* megacave (`0.78–0.84` pink-cream stone, eight translucent-emissive sugar-speckled crystal prism hues, metallic ore veins, carved ruin arches, a dark rippled chasm lake, giant bioluminescent `apps/flora` fungi and live `Spores`/`Drip` `WeatherZone`s), first observable in a headless lavapipe translucent-emissive golden + `liquid` cave-reflection test and in `flythrough --source showcase`.

## Context & decision

Three tightly coupled gaps hold back subterranean scenes (`docs/nfr.md` §§2, 3, 6). First, `hit.wgsl::translucent_march` (`ADR-0121`, `ADR-0131`) ignores `emission_of(c.material)` while `gpu_world/emitters.rs::scan_masks` (`ADR-0025`) treats `TRANSLUCENT` bricks as `!opaque`, so semi-transparent crystals and stained glass cannot self-glow along their marched thickness or emit candidate `LightSample`s without internal face explosion. Second, `liquid.wgsl` (`ADR-0029`, `ADR-0146`) multiplies diffuse `e_surf_sky` by `liquid_surface_sky_vis(p_s)` (`0.0` underground) yet leaves specular `liquid_sky_and_glint` (`WATER_REFL_SKY` and missed `!trace_res.found` grazing marches) plus submerged Snell's-window `sky_out` and `e_amb_surf` unattenuated, painting daytime sky and sun glint onto pitch-black cave pools. Third, `apps/flythrough/src/showcase/` still uses dark `0.36–0.42` rock and `3` flat neon stripes that swallow multi-hue bounce (`docs/reviews/2026-11-20-crystal-islands-look.md`).

We integrate exact slab emission `(1 - T_seg) * colored_emission` per segment inside `translucent_march` (`+0 B` VRAM, reusing `layer_out` `Rgba16Float`) with energy-neutral emissive `speckle_factor` modulation (`mean 1.0`) and air-only (`!occupied`) emitter boundary scanning for `!opaque && emissive` bricks; gate above- and below-water sky/glint terms by `sky_vis` and reflection-endpoint `above_column` (`ADR-0128` parity); and rebuild `ShowcaseSource` in `apps/flythrough/src/showcase/` (`palette.rs` extracted so `scene.rs` shrinks below `1,196` lines) using pure-integer `i64`/`u128` math, `crystals/prism.rs` faceted prisms, stamped `apps/flora::fungi`, a subterranean lake and default `Spores`/`Drip` zones. Rejected: additive unattenuated post-hit emission on glass (ignores optical path thickness and blows out thin panes); tracing an extra upward sky-shadow ray per cave water pixel (redundant when `bake::Store` `sky_vis` and `above_column` are already bound); float SDFs in `ShowcaseSource` (violates integer determinism and brick-bounds parity).

### Recommended choices taken (for owner morning review)
- **Translucent emitter boundary rule:** opaque emitters keep `!opaque` neighbor exposure (so opaque lamps behind glass panes still emit `LightSample`s); translucent emitters (`!opaque && emissive`) emit `LightSample`s strictly on faces adjacent to `AIR` (`!occupied`), preventing internal crystal-voxel sample explosion.
- **Showcase geometry & compatibility:** widen `SHOWCASE_CHUNKS` to `[18, 16, 8]` (`115.2 x 102.4 x 51.2 m`), keep deterministic integer generation + `hall` / `chasm` / `crystals` shot names (`grove` added), and set `-1.2 EV` showcase exposure compensation so `0.78–0.84` pale limestone holds moody multi-colour crystal bounce gradients without clipping.
- **Knobs:** `+0` flags and `+0` `RenderSettings` rows.

## Implementation phases

Each phase ships as one commit with one `**Owner skill:**` (`dev` or `human`). **Phase 1 is a
walking skeleton**, observable in a test or `flythrough`.

### Phase 1: Beer-Lambert translucent self-emission and air-exposed emitter extraction
- **Owner skill:** dev
- **What:** Integrate Beer-Lambert slab self-emission (`(1 - T_seg) * emission`) inside `hit.wgsl::translucent_march`, apply energy-neutral `speckle_factor` to emissive rows in `color.wgsl` and `composite.wgsl`, and teach `gpu_world/emitters.rs::scan_masks` to emit `LightSample`s on `TRANSLUCENT` emissive faces exposed strictly to `AIR`.
- **Files touched:** `crates/svet-render/src/shaders/hit.wgsl`, `crates/svet-render/src/shaders/color.wgsl`, `crates/svet-render/src/shaders/composite.wgsl`, `crates/svet-render/src/gpu_world/emitters.rs`, `crates/svet-render/tests/gpu_glass.rs`.
- **Done when:** In `gpu_glass` on lavapipe, a `TRANSLUCENT` (`optical_density = 2.5`) emissive (`[0.0, 6.0, 8.0]`) prism slab in an unlit dark room transmits a lit background marker (`> 15%` background contrast), glows thicker along grazing/long chords than thin edges (`center_luma > 1.35 * thin_edge_luma`), illuminates an adjacent matte white wall (`wall_luma > 4.0 * unlit_control`), and an `8x8x8` solid translucent-emissive block emits `LightSample`s on its `6` outer air-facing sides only (`0` internal interface samples; opaque-behind-glass control unchanged to the unit).

### Phase 2: Sky-visibility gating on underground and roofed water
- **Owner skill:** dev
- **What:** Gate above-water `liquid_sky_and_glint` in `liquid.wgsl` by `sky_vis` (`WATER_REFL_SKY`) and `max(sky_vis, endpoint_open)` on missed reflection rays (`above_column(trace_end)`), and gate submerged Snell's-window sky exits and `e_amb_surf` fallbacks by `liquid_surface_sky_vis(p_s)` so enclosed cave pools reflect local store irradiance instead of open sky.
- **Files touched:** `crates/svet-render/src/shaders/liquid.wgsl`, `crates/svet-render/src/shaders/liquid_optics.wgsl`, `crates/svet-render/tests/gpu_water.rs`.
- **Done when:** In `gpu_water` on lavapipe at `12:00` bright noon sun, an enclosed stone-vault pool (`sky_vis == 0`) with zero cave lamps renders near-black above and below water (`mean_luma < 0.015`, `0` sun-glint pixels `> 0.10` across `Floor` and `Rich`), adding a cyan crystal lamp above the cave pool raises reflected water blue-green radiance `> 3.0x` dark control, and open-air `ruins` lake control mean luminance stays within `+-2%`.

### Phase 3: Integer Showcase Cavern 2.0 pale-limestone megacave and palette
- **Owner skill:** dev
- **What:** Rebuild `apps/flythrough/src/showcase/` (`SHOWCASE_CHUNKS = [18, 16, 8]`, `showcase/palette.rs`) using pure-integer `i64`/`u128` field math: pale `0.78–0.84` pink-cream limestone vault, eight translucent-emissive sugar-speckled crystal prism hues with bright tips, metallic ore seams, carved ruin arches and a rippled subterranean chasm lake.
- **Files touched:** `apps/flythrough/src/showcase/mod.rs`, `apps/flythrough/src/showcase/field.rs`, `apps/flythrough/src/showcase/palette.rs`, `apps/flythrough/src/showcase/source.rs`, `apps/flythrough/src/showcase/tests.rs`, `apps/flythrough/src/crystals/prism.rs`, `apps/flythrough/src/scene.rs`, `apps/flythrough/assets/materials.txt`.
- **Done when:** `showcase::tests` proves `0` floats in `showcase/field.rs`, exact brick-bounds vs voxel-by-voxel parity across all `[18, 16, 8]` chunks, bit-identical deterministic chunk hashes across repeated 4-thread builds, `>= 8` distinct active translucent-emissive crystal material rows plus `LIQUID` lake and `metallic > 0` ore rows present, and `scene.rs` line count drops below `1,180` (`<= 1,200` cap).

### Phase 4: Vvardenfell bioluminescent fungi, cave weather zones and shots
- **Owner skill:** dev
- **What:** Stamp seeded `apps/flora::fungi` (`GiantMushroom`, `ShelfCluster`, `CoralClub`, `GobletCup`) into `ShowcaseSource`, attach default subterranean `Spores`/`Drip` `WeatherZone`s and cavern froxel `MediaVolume`s on `--source showcase`, update `hall`/`chasm`/`crystals`/`grove` shots and `--path cave`, and record RTX 3080 budget readings.
- **Files touched:** `apps/flythrough/src/showcase/mod.rs`, `apps/flythrough/src/showcase/source.rs`, `apps/flythrough/src/setup.rs`, `apps/flythrough/src/shots.rs`, `apps/flythrough/tests/cpu/determinism.rs`, `docs/nfr.md`, `docs/nfr/02-frame-budget.md`, `docs/plans/logs/0214.md`.
- **Done when:** `--source showcase --shot hall|chasm|crystals|grove` renders with zero solid-embedded camera spawns, `apps/flythrough/tests/cpu/determinism.rs` pins the new `showcase` world hash, active default `Spores` + `Drip` `WeatherZone`s step deterministically on `--source showcase`, and exclusive RTX 3080 Laptop 1080p settled `Floor` and `Rich` `gpu` p50 on `showcase` (`hall`, `chasm`, `grove`) plus ABBA `ruins lake` `liquid` control all hold `<= 16.6 ms` (`hit.wgsl` + `liquid.wgsl` control delta within noise `< 0.05 ms`).

### Phase 5: Owner look window on Showcase Cavern 2.0
- **Owner skill:** human
- **What:** Run a Linux RTX window check across `--source showcase --shot hall|chasm|crystals|grove` (`Rich` 1080p) verifying pale-limestone multi-hue crystal bounce, volumetric translucent crystal glow, dark cave-lake reflections without sky/sun leaks, giant glowing fungi and drifting `Spores`/`Drip` ambience.
- **Files touched:** `docs/plans/logs/0214.md`.
- **Done when:** Owner signs off in-window on the pale-limestone multi-colour bounce gradients, sugar-speckled translucent crystal prisms, subterranean lake reflections (`0` blue-sky / sun-glint leak), Vvardenfell giant mushroom grove and `Spores`/`Drip` atmosphere across all four shots.

## Data shapes

```wgsl
// illustrative: hit.wgsl::translucent_march slab self-emission step
let t_seg = pow(material_glass_tint(c.material), vec3<f32>(eff_seg));
if (lit) {
    let em = emission_of(c.material);
    if (any(em > vec3<f32>(0.0))) {
        let sp = material_emissive_speckle(c.material, entry_voxel, entry_footprint_px);
        out.reflected += out.transmit * (vec3<f32>(1.0) - t_seg) * em * sp;
    }
}
out.transmit *= t_seg;
```

```rust
// illustrative: emitters.rs air-only face exposure for translucent emitters
// Opaque emitter: exposed against !opaque (preserves lamps behind glass).
// Translucent emitter (!opaque && emissive): exposed strictly against !occupied (AIR).
let exposed_neighbor = if mat_is_opaque { !neighbor_opaque } else { !neighbor_occupied };
```

## Budgets

- **Frame budget (`docs/nfr.md` §2, discrete RTX 3080 Laptop 1080p):** `translucent_march` adds one `any(em > 0)` branch on already-marched translucent segments (`0` cost on opaque/non-emissive glass), and `liquid.wgsl` reuses already-fetched `sky_vis` + one `above_column(trace_end)` tap on missed reflection traces (`expected delta < +0.03 ms`, within noise). Settled `--source showcase` (`hall`, `chasm`, `crystals`, `grove`) `Floor` and `Rich` `gpu` p50 must hold `<= 16.6 ms` (expected `4.5–8.5 ms` Floor, `6.0–11.0 ms` Rich). Measured via `flythrough --headless --source showcase --shot hall|chasm|crystals|grove --render 1920x1080 --adapter NVIDIA --profile floor|rich` under `perf-lock.sh exclusive`, plus ABBA `ruins lake` `liquid` control.
- **VRAM & RAM (`docs/nfr.md` §3):** `+0 B` render targets or uniform buffers (`layer_out` is already `Rgba16Float`); `[18, 16, 8]` `ShowcaseSource` (`2,304` chunks) + shared `apps/flora::fungi` prefabs stay well under `0.60 GB` VRAM and `<= 1.5 GB` RAM.
- **Startup (`docs/nfr.md` §7):** `--source showcase` warm time-to-first-frame stays `<= 2.0 s` (`1,646 ms` baseline).

## Risks & open questions

- **Internal crystal sample explosion in `emitters.rs`:** If adjacent voxels of two different translucent-emissive crystal rows (e.g. core vs outer prism sheath) emitted `LightSample`s against each other, large clusters would saturate the chunk's `LightSample` cap internally. Testing `!neighbor_occupied` (`AIR`-only exposure for `!opaque && emissive` rows, while keeping opaque core rows opaque so their tips emit through the translucent sheath) bounds samples strictly to external crystal-to-air surfaces.
- **Cave-mouth water transitions:** Partially open grottoes where a reflection ray exits an overhang toward real sky must still catch sky light on `CoarseTrace`/`FullTrace`. Using `max(sky_vis, select(0.0, 1.0, trace_rd.z >= -0.05 && above_column(trace_end)))` on missed reflection marches preserves bright cave-mouth reflections while keeping sealed vaults at `0.0`.
- **Near-cap files (`check-file-size.mjs <= 1,200` lines):** `composite.wgsl` (`1,169`), `scene.rs` (`1,196`) and `setup.rs` (`1,166`) sit near the 1,200-line ceiling; move showcase material constants and registration into `apps/flythrough/src/showcase/palette.rs` and keep the emissive speckle helper in `color.wgsl`.

## What this plan does NOT do

- Does not add multi-bounce SHARC radiance caching or indoor portal-guided `bake::Store` sampling (separate items in `docs/backlog/look-and-light.md`).
- Does not extract `LightSample`s from `Brick::Uniform` `8x8x8` solid emissive bricks (`A Uniform emitter brick gives no light samples` in `docs/backlog/look-and-light.md`; crystal prisms are `Brick::Full` surface geometry).
- Does not add flowing underground rivers or vertical waterfall risers (`Water 2` in `docs/backlog/look-and-light.md`).

## What this removes

- Removes the legacy M2/M3 `16 x 12 x 6` dark-grey box hall geometry and 3-stripe flat neon palette in `apps/flythrough/src/showcase/{field,mod}.rs`, replacing them in place with the `[18, 16, 8]` pale-limestone megacave and `showcase/palette.rs` (moving showcase palette boilerplate out of `apps/flythrough/src/scene.rs`).

**Knob growth:** none (`+0` `flythrough` flags, `+0` `RenderSettings` rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Beer-Lambert translucent self-emission and air-exposed emitter extraction | dev | not started |
| 2: Sky-visibility gating on underground and roofed water | dev | not started |
| 3: Integer Showcase Cavern 2.0 pale-limestone megacave and palette | dev | not started |
| 4: Vvardenfell bioluminescent fungi, cave weather zones and shots | dev | not started |
| 5: Owner look window on Showcase Cavern 2.0 | human | not started |

### Notes

### Close triggers

- **Public API changed:** none (`svet-render` shader/emitter internals and `apps/flythrough` showcase scene only)
- **Budget readings:** `docs/nfr.md` §2 (`showcase` Floor/Rich 1080p `gpu` p50 + `ruins lake` `liquid` ABBA control), §3 (`showcase` mirror/targets VRAM), §7 (`showcase` startup) on RTX 3080 Laptop + Ryzen 9 5900HS
- **Tip check:** pending
- **Outstanding `human` phases:** Phase 5

## Followups
