# 0167: Endless crystal cave and hue-keeping tone map

> **Status:** done 2026-12-29 (accepted; hue-keeping luminance-shoulder tone map locked across all display passes + endless 7-hue Naica crystal cavern shipped, +0 knobs)
> **Created:** 2026-12-19
> **Milestone:** M2 and M7 in `docs/roadmap.md`
> **Related ADRs:** ADR-0025, ADR-0033, ADR-0046, ADR-0083, ADR-0096
> **Runs:** Look / Demo track, after Look Polish (`0153`–`0156`) and `0146` (or whenever a look window is free)

## TL;DR

Build an endless streamed multi-hue crystal-cave scene (`--source crystals`, scattering the seven glowing crystal cluster rows—crystal, amethyst, ember, jade, citrine, rose, sapphire—through a cavernous streamed subterranean network as a high-emitter stress test and showcase), and pair it with a hue-preserving luminance-shoulder tone map trial so overlapping intense coloured lights desaturate gracefully toward white at their core while preserving rich chromatic hues instead of per-channel RGB clipping.

## Context & decision

Today `--source cave` streams infinitely with only orange ore veins, while the seven-hue crystal clusters sit inside `--source showcase`'s bounded 72 m hall; whenever two bright coloured lights or beacons overlap under auto-exposure's `+4 EV` ceiling, per-channel tone-map clipping shifts hues (e.g. cyan/amber clipping to flat white with harsh fringes, `docs/backlog/next-up.md`). Scattering all seven crystal hues through an endless streamed cave creates the ideal visual testbed and `docs/nfr.md` bake/emitter stress reading to judge a hue-keeping display operator (such as AgX-like or Oklab/ICtCp luminance-shoulder desaturation) in one live window.

- **Rejected:** adding a new CLI flag for the crystal cave (`--source crystals` extends existing `--source` with `+0` flag growth).
- **Rejected:** changing pre-exposed HDR `LightStore` or `Bloom` buffers (hue preservation belongs strictly in the final display tone-mapping operator in `composite.wgsl` / `fsr2/rcas` tone output).

## Implementation phases

### Phase 1: Streamed 7-hue `--source crystals` scene, flight path and emitter stress reading
- **Owner skill:** dev
- **What:** Add `--source crystals` (`RunMode::Crystals`) in `apps/flythrough` (streaming wide caverns populated with seeded seven-hue emissive crystal clusters in `crystals.rs` and a deterministic air-checked camera path) and log `BakeQueue` drain, `lights.rs` range churn and frame timings in `docs/plans/logs/0167.md`.
- **Files touched:** `apps/flythrough/src/crystals.rs`, `apps/flythrough/src/{lib,scene,setup}.rs` (keep `scene.rs` and `setup.rs` `< 1,200` lines; `scene.rs` is at `1,196` lines so crystal helpers live in `crystals.rs`), `apps/flythrough/src/path/`, `apps/flythrough/src/cli/{outdoor,flags,mod,run_mode,parse,settings}.rs`, `apps/flythrough/src/run/{loading,still,switch}.rs`, `apps/flythrough/tests/cpu/{determinism,path}.rs`, `docs/plans/logs/0167.md`
- **Done when:** `crystals` chunk generation is integer-only and deterministic (`tests/cpu/determinism.rs` and `check-determinism.mjs`, `< 2 s`), its camera path flies 100% in air (`tests/cpu/path.rs`, `< 2 s`), and `docs/plans/logs/0167.md` records RTX 3080 emitter counts, `light place` p99, bake drain rate and GPU pass times (`+0` CLI flags, `scene.rs` and `setup.rs < 1,200` lines).

### Phase 2: Hue-keeping tone-map shoulder trial arm
- **Owner skill:** dev
- **What:** Implement a hue-preserving high-luminance shoulder operator identically across `composite.wgsl::display`, `fsr2/{tone,rcas}.wgsl` and post-upscale display passes (via a shared `tone_map.wgsl` helper) alongside the current per-channel curve, verifying chroma angle preservation on overlapping `600`-intensity coloured point lights and multi-hue crystal clusters.
- **Files touched:** `crates/svet-render/src/shaders/tone_map.wgsl`, `crates/svet-render/src/shaders/composite.wgsl` (kept `< 1,200` lines; currently `1,188`), `crates/svet-render/src/shaders/fsr2/{tone,rcas}.wgsl`, `crates/svet-render/src/shaders/{lightning,precip,rubble_draw}.wgsl`, `crates/svet-render/src/frame/compose.rs`, `crates/svet-render/src/fsr2/pipelines.rs`, `crates/svet-render/tests/gpu_color.rs`, `docs/plans/logs/0167.md`
- **Done when:** `gpu_color` (`< 5 s` on lavapipe) verifies monotonic luminance mapping, `< 5` degrees hue-angle skew across `0.1x..32x` exposure on primary and secondary RGB mixes, neutral-grey invariance (`R == G == B`), and `<= 1` LSB parity between `UpscalerChoice::Fsr2` (`fsr2/tone.wgsl` and `fsr2/rcas.wgsl`) and `Off` (`composite.wgsl::display`); contact sheets comparing current vs hue-keeping tone mapping on `crystals`, `showcase` (`hall`), `cave` (`ore_beacon`) and `ruins` (`09:00`, `17:30`) are logged.

### Phase 3: Owner window on `--source crystals` and hue-keeping tone map
- **Owner skill:** human
- **What:** Fly `--source crystals`, `--source showcase` (overlapping dropped coloured lights `1..6`) and `--source outdoor --castle` in a live Linux window comparing current vs hue-keeping tone mapping.
- **Files touched:** `docs/plans/logs/0167.md`
- **Done when:** The owner picks the final tone-map curve and reviews `--source crystals` morphology in `docs/plans/logs/0167.md`.

### Phase 4: Lock hue-keeping tone map and rework `crystals.rs` to Naica habits
- **Owner skill:** dev
- **What:** Make hue-keeping luminance-shoulder the sole shipped tone map (removing `ACES` and the temporary `LightHooks`/`SVET_TONE_MAP`/`Tab` trial toggle), and rework `crystals.rs` from uniform `64^3` cones to faceted Naica mega-beams (`6–13 m`), dense radiating rosettes and vein-gated bare host-rock zones.
- **Files touched:** `crates/svet-render/src/shaders/{tone_map,composite,lightning,precip,rubble_draw}.wgsl`, `crates/svet-render/src/shaders/fsr2/{tone,rcas}.wgsl`, `crates/svet-render/src/frame/settings.rs`, `crates/svet-render/src/frame/settings/hooks.rs`, `crates/svet-render/tests/gpu_color.rs`, `apps/flythrough/src/{app,crystals,toggles}.rs`, `apps/flythrough/src/hud/modes.rs`, `apps/flythrough/src/path/`, `apps/flythrough/tests/cpu/{determinism,path}.rs`, `docs/plans/logs/0167.md`
- **Done when:** Only the hue-keeping tone map remains (`check-budgets.mjs` `+0` knobs, `gpu_color` passes `< 5 s` on lavapipe); `crystals.rs` is pure integer (`check-determinism.mjs` exit 0), passes determinism + `100%` air tour path + multi-scale beam/rosette/bare-rock habit tests (`< 2 s`), holds RTX `light place` p99 `<= 2.0 ms`, and logs exploration stills.

### Phase 5: Owner re-check window on Naica `--source crystals` morphology
- **Owner skill:** human
- **What:** Fly `--source crystals --path crystals --path-mode tour` in a live Linux window to verify non-uniform faceted Naica mega-beams, dense rosettes and bare fractured host-rock stretches under the locked hue-keeping tone map.
- **Files touched:** `docs/plans/logs/0167.md`
- **Done when:** The owner approves the non-uniform `--source crystals` formation variety and spacing in `docs/plans/logs/0167.md`.

### Phase 6: Re-bless lavapipe goldens and file RTX 3080 NFR §2 readings
- **Owner skill:** dev
- **What:** Re-bless affected lavapipe goldens (`gpu_golden`, `gpu_bloom_golden`, `gpu_crystals_golden`, plus any scene goldens shifted by the hue-keeping default) under `SVET_REQUIRE_SOFTWARE_ADAPTER=1`, and record RTX 3080 `--source crystals` stress and tone-map NFR §2 readings.
- **Files touched:** `apps/flythrough/tests/gpu_crystals_golden.rs`, `apps/flythrough/tests/golden/`, `crates/svet-render/tests/golden/`, `docs/flythrough.md`, `docs/nfr.md`, `docs/nfr/02-frame-budget.md`, `docs/plans/logs/0167.md`
- **Done when:** Every lavapipe `gate` and `gpu_bloom_golden` test passes (`<= 10 s` per gate test, `ci-cheap.mjs` exits 0), `gpu_crystals_golden` pins the approved Naica cavern, and RTX 3080 `--source crystals` emitter stress figures are recorded in `docs/nfr.md` §2.

## Data shapes

No public `crates/*` structs change; `flythrough`'s `RunMode` enum (`cli::SOURCES`) gains `Crystals`.

## Budgets

- **`docs/nfr.md` §2 Upscale/tone/post (`<= 3.0 ms` RTX Floor) & `light place` p99 (`<= 2.0 ms`):** Hue-keeping shoulder arithmetic adds `<= 8` FMA/ALU ops per output pixel (`~0.00 ms` measurable delta on RTX 3080), while `--source crystals` stress-tests Plan 0151's 1D sliding-window emitter-range eviction under dense 7-hue emitters.

## Risks & open questions

- **Outdoor daylight sky and sunset saturation shifts:** Test `ruins` and `castle` at noon and dusk in Phase 2's contact sheet alongside `crystals` so the shoulder roll-off preserves Hillaire sky gradients without over-desaturating warm sunsets.

## What this plan does NOT do

- Does not raise `MAX_LIGHTS` (`16` dynamic analytic lights; crystal clusters use `LightStore` + `ADR-0025` candidate tables, which have no 16-light cap).

## What this removes

- Removes per-channel RGB hue skew on bright overlapping coloured lights (if the hue-keeping arm wins Phase 3) and removes the losing tone-map arm before close.

**Knob growth:** `+0` flags, `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-29 | architect | 1, 2, 4 | Pre-lane drift refresh against `main`: updated `RunMode`/`cli::SOURCES` split modules (`cli/outdoor.rs`, `run/{loading,still,switch}.rs`) and `crystals.rs` so `scene.rs` (`1,196` lines) stays `< 1,200`, included `fsr2/rcas.wgsl` + shared `tone_map.wgsl` + post-upscale `{lightning,precip,rubble_draw}.wgsl` so `composite.wgsl` (`1,188` lines) stays `< 1,200`, prefixed `gpu_crystals_golden`, and replaced `ci-cheap.mjs` `22/22` with exit 0. |
| 2026-12-29 | architect | 3–6 | Owner Phase 3 window picked `tone_map_hue_keeping` and requested non-uniform Naica *Cueva de los Cristales* morphology (faceted crisscrossing mega-beams, dense rosettes and vein-gated bare host-rock zones); split rework + 1-run `crystals` re-check ahead of final lavapipe golden re-bless. |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Streamed 7-hue `--source crystals` scene, flight path and emitter stress reading | dev | done (deviations: `scripts/check-determinism.mjs`, `audio.rs`, `hud/modes/weather.rs`, `cli/tests.rs` updated for `RunMode::Crystals`) |
| 2: Hue-keeping tone-map shoulder trial arm | dev | done (deviations: zero-knob trial wired via `LightHooks::hue_keeping_tone_map` (`LIGHTING_HUE_TONE = 1 << 24`), `SVET_TONE_MAP=hue` in `app.rs` and `Tab -> tone map` debug toggle in `toggles.rs` / `hud/modes.rs`) |
| 3: Owner window on `--source crystals` and hue-keeping tone map | human | done (picked `tone map hue`; requested Naica mega-beam/rosette/bare-rock non-uniformity in `crystals.rs`) |
| 4: Lock hue-keeping tone map and rework `crystals.rs` to Naica habits | dev | done (deviations: cleaned up `LIGHTING_HUE_TONE` / trial toggle plumbing in `crates/svet-render/src/{frame/compose,fsr2/prepare,lightning,precip,rubble}.rs` and `apps/flythrough/src/hud/modes/tests.rs`) |
| 5: Owner re-check window on Naica `--source crystals` morphology | human | done (approved `"much much better"`; Phase 6 switches cored prisms to whole glowing prisms + whole transparent prisms of the same hue growing together in each cluster before blessing goldens) |
| 6: Re-bless lavapipe goldens and file RTX 3080 NFR §2 readings | dev | done (deviations: applied Phase 5 whole-crystal same-hue pairing in `apps/flythrough/src/crystals/`, updated CPU tone-map test helpers in `apps/flythrough/src/test_support/{rigs,settle/mod}.rs` and `apps/flythrough/tests/gpu_ore_golden.rs` from per-channel ACES to `tone_map_hue_keeping`, and updated `determinism::crystals_vector` hashes) |

### Notes

- Phase 4 touched unlisted same-crate files (`crates/svet-render/src/{frame/compose,fsr2/prepare,lightning,precip,rubble}.rs`, `apps/flythrough/src/hud/modes/tests.rs`) solely to remove the Phase 2-3 `LIGHTING_HUE_TONE` / `Tab -> tone map` trial plumbing cleanly with zero dead constants or test drift.
- Phase 6 applied the owner's Phase 5 whole-crystal pairing adjustment in `apps/flythrough/src/crystals/` and aligned `test_support/{rigs,settle/mod}.rs` and `gpu_ore_golden.rs` CPU tone-map reference helpers to `tone_map_hue_keeping`.
- Mode 4 close review (`c605e21ab`) routed post-merge `thermal_draw.wgsl` (`Plan 0181`) through shared `tone_map.wgsl`, updated lavapipe color hashes (`gpu_one_frame`, `gpu_far_field/clip`), scaled `gpu_reload::sky_reloads_and_keeps_old_on_error` below the white shoulder, and aligned `gpu_atoll`, `gpu_notre_dame`, and soak `gpu_golden::showcase_hall_golden_is_lit_by_its_four_ores` to hue-keeping linear invariants (`2,929/2,929` gate + `7/7` `--sole` + `11/11` area soak green on lavapipe).

### Close triggers

- **Public API changed:** none in `crates/*` (`flythrough --source crystals`, `--path crystals`)
- **Budget readings:** `docs/nfr.md` §2 & `docs/nfr/02-frame-budget.md` RTX 3080 Laptop `--source crystals` emitter stress (`light place` p50/p99 `0.545 / 1.001 ms <= 2.0 ms`, `march GPU` `3.553 ms`, upscale/tone/post `1.682 ms <= 3.0 ms`) and `ruins lake 17:30` tone-map/upscale (`1.721–1.727 ms` Floor, `1.742–1.745 ms` Rich)
- **Tip check:** `scripts/lane.sh tip` exit 0 at `6fd7f49e9` (`7/7` `--sole` tests + `24/24` `ci-cheap.mjs`; `62/62` non-bless gate goldens + `4/4` `gpu_bloom_golden` passed on lavapipe)
- **Outstanding `human` phases:** none

## Followups
