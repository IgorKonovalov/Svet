# 0227: Castle courtyard cypresses, marble braziers and hearth firelight

> **Status:** approved 2026-12-31
> **Created:** 2026-12-31
> **Milestone:** M10 in `docs/roadmap.md`
> **Related ADRs:** ADR-0032, ADR-0065, ADR-0129, ADR-0133
> **Runs:** beside Plan 0221 and Plan 0222

## TL;DR

Reshape the crusader fortress's processional-way cypresses and braziers (`apps/castle`) and warm its night firelight (`svet-runtime`, `apps/flythrough`): replace `1.0 m` `2x2` pale `PALM_BARK` cypress posts and dark `IRON` stands with `0.45 m` rounded `+`-cross dark `BASALT` stems under fluted deep-evergreen (`0.012 0.072 0.038`) crowns with `2.5 cm` conifer needle fringes and carved octagonal `FLOOR_WHITE` marble tazza pedestals cradling `IRON` firebeds, remove `STONE`/`LIMESTONE` swamp-vine hosts (`BUG-0002`), and pair `~2000 K` Rec. 709 golden-amber coupled firelight with Notre-Dame's Purkinje `NightTint` threshold (`0.006..0.025`) so dusk/night courtyard masonry glows warm golden-amber instead of cold salmon-pink. Pre-verified headlessly on RTX at `20:30` and `08:30` (`v3` scout).

## Context & decision

On `main`, four scene and lighting choices make the dusk/night `--castle` courtyard showcase read artificial: (1) `castle cypress` (`0.07 0.17 0.08`) reflects more red than green under warm firelight and is registered in `broad` leaf cards rather than `needle` tufts, washing the lower crown khaki-yellow; (2) `cypress()` stamps a `1.0 m` `2x2` pale `PALM_BARK` block (`0.42 0.32 0.22`) below an abrupt `w = 10` horizontal foliage shelf; (3) `way_lanterns()` builds plain `IRON` posts that merge into darkened trunks; and (4) `NightTint::default()` (`none_above = 0.30`, ADR-0032) mixes cool scotopic blue (`[0.68, 0.92, 1.48]`) across all brazier-lit flagstones (`y_scene ~ 0.02..0.20`) while `ThermalEmitter` starves green (`G/R = 0.35`), turning orange hearth light dusty salmon-pink. Meanwhile `foliage_materials_for` registers clean Gothic `STONE` and `LIMESTONE` as dangling swamp-vine hosts (`BUG-0002`).

We fix all items with zero WGSL changes, zero new material rows, and `+0` knobs: sculpt rounded `+`-cross `BASALT` cypress bases (`w < 5`) with irregular drooping `w = 4..=5` skirts and fluted crowns at `[0.012, 0.072, 0.038]` (`needle` fringes), carve chamfered octagonal `FLOOR_WHITE` white-marble brazier pedestals with recessed `2x2` `IRON` firebeds (`w = 13`), drop `STONE`/`LIMESTONE` from `vine_hosts`, shift `ThermalEmitter` coupled firelight to `~2000 K` Rec. 709 golden-amber (`blackbody_tint((mod_temp_k * 0.88).max(1950.0))` with `c[2] *= 0.42`), raise castle courtyard/gate intensities to `220.0` / `175.0` (`light_bounce: true`), and share `notre_dame::night_tint` (`0.006..0.025`) when `--castle` is active.

- **Rejected:** Adding chromaticity-gating branches inside `night.wgsl::apply_night_tint` — violates ADR-0032's luminance-only `log10(Y)` contract tested by `gpu_night` when `NightTint`'s `full_below`/`none_above` bounds already solve candle/firelit stone in `notre_dame::night_tint`.
- **Rejected:** Adding new `castle bark` or `castle marble` rows to `apps/castle/assets/materials.txt` — `BASALT` (`0.18 0.17 0.16`) and polished Cosmatesque `FLOOR_WHITE` (`0.85 0.83 0.78, roughness 0.24`) already exist in the 32-row castle palette.

## Implementation phases

### Phase 1: Mediterranean cypresses, white-marble braziers and castle foliage hosts
- **Owner skill:** dev
- **What:** Replace `apps/castle`'s `2x2` `PALM_BARK` cypress posts and `IRON` braziers with `0.45 m` rounded `+`-cross `BASALT` stems under fluted `[0.012, 0.072, 0.038]` crowns and chamfered octagonal `FLOOR_WHITE` marble tazza pedestals cradling `IRON` firebeds, move `castle::CYPRESS` to `needle` fringes, and remove `STONE`/`LIMESTONE` swamp-vine hosts (`BUG-0002`).
- **Files touched:** `apps/castle/assets/materials.txt`, `apps/castle/src/dressing.rs`, `apps/castle/tests/cpu/fortress.rs`, `apps/flythrough/src/run/tables.rs`
- **Done when:** `castle::material_file()` parses `"castle cypress"` albedo `[0.012, 0.072, 0.038]`; each processional-way cypress (`u = -116 + 28 * k`) writes `BASALT` in its `+`-cross base (`w < 5`), zero `PALM_BARK`, drooping `CYPRESS` skirt voxels at `w = 4..=5`, and continuous spire voxels to `top`; each brazier (`u = -102 + 28 * k`) writes chamfered octagonal `FLOOR_WHITE` courses (`w in {0, 11, 12, 14}`), a `2x2` `FLOOR_WHITE` shaft (`w in 1..=10`), and a `2x2` `IRON` firebed at `w = 13` under unchanged `BrazierAnchor` `[u + 1, v + 1, 15]`; and `foliage_materials_for(RunMode::Outdoor, Some(stone))` places `castle::CYPRESS` in `needle` (absent from `broad`) and leaves `castle::STONE` and `castle::LIMESTONE` absent from `vine_hosts` (`BUG-0002`).

### Phase 2: Golden-amber hearth firelight and castle night-tint threshold
- **Owner skill:** dev
- **What:** Shift `ThermalEmitter` coupled firelight chromaticity to `~2000 K` Rec. 709 golden-amber (`blackbody_tint((mod_temp_k * 0.88).max(1950.0))` with `c[2] *= 0.42`), raise castle courtyard brazier and gate-torch intensities to `220.0` / `175.0` (`light_bounce: true`), and apply `notre_dame::night_tint` (`0.006..0.025`) whenever `--castle` is active.
- **Files touched:** `crates/svet-runtime/src/media.rs`, `crates/svet-runtime/tests/media.rs`, `apps/flythrough/src/lights.rs`, `apps/flythrough/src/run/tables.rs`, `apps/flythrough/src/run/frame_prepare.rs`, `apps/flythrough/tests/gpu_castle_golden.rs`
- **Done when:** `ThermalEmitter` (`peak_temp_k = 2950.0`) samples coupled `Light.color` with `R == 1.0`, `G in [0.46, 0.54]`, and `B in [0.04, 0.09]`; `castle_thermal_emitters` outputs `CourtyardBrazier` (`light_intensity = 220.0, light_bounce = true`) and `GateTorch` (`light_intensity = 175.0, light_bounce = true`); and on lavapipe (`<= 10 s`), `gpu_castle_golden::castle_dusk_courtyard_braziers_fire_smoke_and_bounce` passes with `on_core[0] > on_core[1] > on_core[2]`, `on_core_y > off_core_y + 0.15`, `on_smoke_y < 0.85 * off_smoke_y`, and `on_stone[0] > off_stone[0] + 0.04` with `on_stone[0] > on_stone[1] > on_stone[2]`, while `castle_gate_golden` passes at `0.0000 %` diff.

## Data shapes

No new public types, buffers, or material rows. Illustrative `way_lanterns` voxel predicate:

```rust
// illustrative
match pw {
    0 | 11 | 12 => (!corner).then_some(FLOOR_WHITE),
    1..=10 => (!rim).then_some(FLOOR_WHITE),
    13 => (!corner).then_some(if rim { FLOOR_WHITE } else { IRON }),
    14 => (rim && !corner).then_some(FLOOR_WHITE),
    _ => None,
}
```

## Budgets

- **`docs/nfr.md` §2 & §3 (frame time & VRAM):** `+0 B` GPU buffers, `+0` passes, `+0` WGSL instructions (`GateTorch` `light_bounce: true` reuses the already-active `ProbeVolume` from `CourtyardBrazier` within the existing `14 <= 16 = MAX_LIGHTS` cap). Scout RTX 3080 Laptop reading (`--profile rich --render 1920x1080 --source outdoor --castle --castle-shot approach --time 20:30`): `march GPU p50 = 14.25 ms <= 16.6 ms` (`base = 14.15 ms`). Verify lavapipe `gpu_castle_golden` test runtime stays `<= 10 s` at close.

## Risks & open questions

- **Determinism (`apps/castle`):** All `cypress()` and `way_lanterns()` geometry remains pure 32/64-bit integer and `hash3` math, guarded by `the_castle_generator_holds_no_floating_point`.
- **Palette coverage:** `PALM_BARK` remains used by `fortress::palms()`, and `IRON` remains used by portcullises, bars, chains, and the `w = 13` brazier firebed (`every_index_maps_to_a_row_and_every_row_is_used`).
- **Cave hall golden (`castle_gate_golden`):** `Fortress::Hall` has neither outer-ward cypresses nor `way_lanterns()`, and runs under `--source cave` (`sky = None`), keeping `castle_gate_golden` bit-identical.

## What this plan does NOT do

- Does not change `froxel.wgsl`, `thermal_draw.wgsl`, or `night.wgsl`.
- Does not replace `apps/castle` trees with `apps/flora` procedural multi-row conifers or re-shoot README gallery stills (`docs/images/shots.json`).

## What this removes

- Removes the `1.0 m` `2x2` `PALM_BARK` cypress post, flat `w = 10` crown shelf, and full-`IRON` brazier post/box in `apps/castle/src/dressing.rs`.
- Removes `castle::CYPRESS` broadleaf-card classification and `castle::STONE` / `castle::LIMESTONE` swamp-vine host registration (`BUG-0002`) in `apps/flythrough/src/run/tables.rs`.

**Knob growth:** `none` (`+0` flags, `+0` `RenderSettings` rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Mediterranean cypresses, white-marble braziers and castle foliage hosts | dev | not started |
| 2: Golden-amber hearth firelight and castle night-tint threshold | dev | not started |

### Notes

### Close triggers

- **Public API changed:** none
- **Budget readings:** lavapipe `gpu_castle_golden::castle_dusk_courtyard_braziers_fire_smoke_and_bounce` runtime `<= 10 s`
- **Tip check:** pending
- **Outstanding `human` phases:** none

## Followups
