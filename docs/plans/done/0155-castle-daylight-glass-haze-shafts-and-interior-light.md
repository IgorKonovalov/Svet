# 0155: Castle daylight glass, haze shafts and interior light

> **Status:** done, 2026-12-21 (passed close review)
> **Created:** 2026-12-19
> **Milestone:** M9 in `docs/roadmap.md`
> **Related ADRs:** ADR-0030, ADR-0047, ADR-0070, ADR-0090, ADR-0118, ADR-0121, ADR-0122
> **Runs:** Phase 1 runs in parallel with Plan 0156 Phase 1; Phases 2–6 run on the GPU lock after Plan 0156's near 3D sun walk merges (owner 3a, 2026-12-19)

## TL;DR

Resolve the castle's root lighting defects in the engine rather than by scene settings: replace self-lit opaque stained glass with daylight-transmitting `TRANSLUCENT` panes that project coloured sun patches indoors and stay dark with a subtle sky reflection from outside ([ADR-0121](../../adrs/0121-translucent-glass-transmits-coloured-daylight-and-reflects-sky-and-store-light.md)), shadow-gate aerial haze in-scatter so sunlit glow stops leaking through solid fortress walls and closed church roofs while forming volumetric shafts through windows, and eliminate dawn interior blotches, window-reveal stripes and `castle_sun_nave_golden`'s unbaked sky-ray fireflies (`pair.wgsl::pair_step`).

## Context & decision

Plan 0120's window (2026-12-08) and the 2026-12-19 full soak identified four engine-level lighting defects in `--source outdoor --castle` (`~/Work/svet-live-archive/owner-stills/plan-0120/` and `live/castle-check/`):
1. **Self-lit glass (`0120-dusk-glass-glow-outside.png`, `0120-glass-flat-panel-outside.png`):** `apps/castle/assets/materials.txt` defines `castle glass*` as opaque emitters (`emission 1.8 ...`), glowing like neon panels at dusk; [ADR-0121](../../adrs/0121-translucent-glass-transmits-coloured-daylight-and-reflects-sky-and-store-light.md) switches them to `TRANSLUCENT` rows with opacity-weighted RGB transmittance, baked-sky Fresnel reflection, and `walk.saw_translucent`-gated coloured sun projection.
2. **Unshadowed haze leaking through walls and roofs (`0120-haze-glow-through-wall.png`, `0120-haze-glow-inside-church.png`, `sun-glow-through-mountain.png`):** `sky_aerial.wgsl` integrates unshadowed Mie sun scatter across every froxel slice, and `composite.wgsl::open_weight` (`max(open_hit, open_cam_view)`) pastes exterior sunlit haze onto indoor walls whenever `open_hit > 0.125` or the camera stands near a doorway.
3. **Unbaked dark-interior sky-ray fireflies (`castle_sun_nave_golden`), dawn vault blotches (`0120-dawn-apse-blotchy-light.png`) and side-window reveal stripes:** After Plan 0145 Phase 8 (ADR-0118), covered unbaked walls trace 1 cosine sky ray/pixel. In `pair.wgsl::pair_step` (lines `136–147`), a dark roofed wall (`r = 0`, `seed_age = SEED_COLUMN = 2`) updates short mean `b` unclamped, skips `FIREFLY_K` while `n0 <= SKY_SHORT` (`8`), clamps against post-spike `max(r, b) = 0.125` once `n0 > 8`, and collapses `n` to `SKY_FALL_MIN = 2` on `!in_band`, turning rare rays through clerestory slits into bright blue fireflies under high indoor auto-exposure.

Phase 1 runs a diagnostic spike at the castle poses to separate dawn apse blotches, window stripes and unbaked nave fireflies before locking Phase 4's indirect fix. Phase 2 implements ADR-0121's daylight glass, Phase 3 shadows aerial haze to produce true light shafts without wall/roof leaks, Phase 4 fixes `pair_step` fireflies and dawn blotches, Phase 5 runs one dawn/noon/dusk Linux window, and Phase 6 re-blesses `castle_sun_nave_golden` and refreshes the castle README stills (`+0` permanent knobs).

## Implementation phases

### Phase 1: Castle dawn blotch, window-smear and nave-firefly attribution spike
- **Owner skill:** dev
- **What:** Build a test-only diagnostic rig splitting `composite`, `direct`, `sky`/pair, `store` and `aerial` at dawn `apse`/`nave` (`06:30`), dusk `skyline`/`approach` (`18:30`) and noon `castle_sun_nave_golden`, logging the exact sources of dawn vault blotches, side-window stripes and unbaked `pair_step` sky fireflies in `docs/plans/logs/0155.md`.
- **Files touched:** `apps/flythrough/tests/gpu_castle_golden.rs`, `docs/plans/logs/0155.md`
- **Done when:** `docs/plans/logs/0155.md` records per-term luminance, variance and outlier pixel counts across all five poses (with both current emitting glass and trial `TRANSLUCENT` glass), naming whether window stripes vanish once glass stops self-emitting and quantifying `pair_step` firefly spikes, with `+0` CLI flags.

### Phase 2: Daylight-transmitting stained glass (ADR-0121)
- **Owner skill:** dev
- **What:** Implement ADR-0121 across `hit.wgsl`, `sky_light.wgsl`, `light.wgsl`, `shade.wgsl`, `bake.wgsl` and `apps/castle`: opacity-weighted RGB `glass_tint`, baked-sky Fresnel reflection on exterior panes, `walk.saw_translucent`-gated coloured RGB sunlight transmission, and converting `castle glass*` to non-emitting `TRANSLUCENT` rows.
- **Files touched:** `crates/svet-render/src/shaders/hit.wgsl`, `crates/svet-render/src/shaders/sky_light.wgsl`, `crates/svet-render/src/shaders/light.wgsl`, `crates/svet-render/src/shaders/shade.wgsl`, `crates/svet-render/src/shaders/bake.wgsl`, `crates/svet-render/tests/gpu_translucent.rs`, `apps/castle/assets/materials.txt`, `apps/castle/src/palette.rs`, `apps/castle/tests/cpu/church.rs`
- **Done when:** `apps/castle/tests/cpu/church.rs` asserts all six `castle glass*` rows carry `MaterialFlags::TRANSLUCENT` and `emission == [0.0; 3]`; in `gpu_translucent` (`< 7 s` on lavapipe), noon sunlight through a red pane tints the floor behind it (`R > 2.5 * G` and `R > 2.5 * B`), midnight exterior glass without torches reads `< 3/255` instead of glowing, and daytime exterior glass reflects nonzero sky Fresnel sheen while rays crossing zero `TRANSLUCENT_BIT` bricks execute `0` `tlookup` steps.

### Phase 3: Shadowed aerial haze and window light shafts
- **Owner skill:** dev
- **What:** Gate aerial haze Mie sun in-scatter and indoor media application (`sky_aerial.wgsl`, `composite.wgsl`) against column roofs and `sun_term` / near key-light shadows (tinted by `TRANSLUCENT` glass along lit beams), stopping sunlit glow through solid walls and closed roofs while forming shafts through openings.
- **Files touched:** `crates/svet-render/src/shaders/sky_aerial.wgsl`, `crates/svet-render/src/shaders/composite.wgsl`, `crates/svet-render/src/frame/sky.rs`, `crates/svet-render/src/frame/compose.rs`, `apps/flythrough/tests/gpu_aerial.rs`, `docs/plans/logs/0155.md`
- **Done when:** In `gpu_aerial` (`< 9 s` on lavapipe), a solid wall or mountain blocking a 10-degree sun reduces haze Mie sun glow on the shadowed wall face to within `2/255` of `--aerial off`, a closed-roof room interior takes zero unshadowed exterior haze glow, and a roof/wall window aperture under a slant sun beam shows measurable in-scattered shaft luminance along the lit ray segment over the shadowed air beside it.

### Phase 4: Unbaked-nave sky firefly clamp and dawn interior indirect stability
- **Owner skill:** dev
- **What:** Fix `pair.wgsl::pair_step` so covered unbaked dark-interior walls clamp single-sample `1.0` sky outliers against prior history / neighborhood bounds without `!in_band` age collapse (`castle_sun_nave_golden`), and fix the dawn vault blotch and any residual side-window stripe mechanism identified by Phase 1.
- **Files touched:** `crates/svet-render/src/shaders/pair.wgsl`, `crates/svet-render/src/shaders/temporal.wgsl`, `crates/svet-render/src/shaders/atrous.wgsl`, `crates/svet-render/tests/gpu_sun.rs`, `apps/flythrough/tests/gpu_no_record.rs`, `docs/plans/logs/0155.md`
- **Done when:** At `castle_sun_nave_golden`'s pose (`bake_around(..., 1, 64)`, 64 frames on lavapipe), the unbaked dark center wall under the rose window exhibits `0` isolated blue firefly pixels (`> 3x` local `5x5` median luminance) while preserving smooth convergence on open outdoor slopes (`gpu_no_record` and `gpu_sun` `< 9 s` on lavapipe), and dawn `apse` vault mottling variance drops in Phase 1's metric table.

### Phase 4b: Eliminate 8-voxel interior wall shadow blobs and polish morning stained-glass light and shafts
- **Owner skill:** dev
- **What:** Fix the two visual defects identified in the owner's Phase 5 window (`owner-stills/plan-0155/0155-p5-{run1-dawn-blotches-and-grey-light,run6-uneven-shadow-blobs}.jpg`) against the three archived stained-glass references (`owner-stills/plan-0155/ref-stained-glass-{morning-light,god-rays,cathedral-floor}.jpg`): (1) diagnose and eliminate the 8-voxel-aligned pitch-black and light/dark `bake::Store` shadow blobs across flat interior church walls (Runs 1 and 6 — check why adjacent 8-voxel brick cells read `0.0` or swing wildly on walls sharing a brick with buttresses/ribs/recesses or narrow sky openings, and fix cleanly in `bake`/`store_read`/`bake.wgsl` without breaking `gpu_castle_golden` or bake cost); (2) upgrade morning/daylight stained-glass interiors toward the three references: richer tonal stained-glass transmittance (no clipped flat neon polygons, keep exterior dusk dark and cave crossing Run 7 unchanged), visibly coloured volumetric shafts pouring through stained-glass lancets/rose windows (while keeping RTX Floor `sky_aerial` within budget), softer natural stained-glass projection falloff (sun-disc/frosted scatter instead of harsh razor-sharp voxel rectangles), and warm coloured bounce/reveal spill so morning interiors feel sunlit rather than cold grey stone.
- **Files touched:** `crates/svet-render/src/bake/`, `crates/svet-render/src/shaders/{bake,store_read,hit,light,shade,sky_aerial,composite,common}.wgsl`, `apps/castle/assets/materials.txt`, `crates/svet-render/tests/gpu_translucent.rs`, `apps/flythrough/tests/gpu_aerial.rs`, `docs/plans/logs/0155.md`
- **Done when:** Re-rehearsed Runs 1, 2 and 6 (`live/rehearse-0155-4b/`) show smooth interior stone walls with zero 8-voxel pitch-black zig-zag blobs (`0155-p5-run6`), richer non-neon morning/noon stained glass with coloured volumetric shafts and softer glowing wall/floor colour patches, warm sunlit reveals, and Run 5 (`dusk-approach`), Run 7 (`cave-crossing`) and Run 8 (`tunnel-mouth`) preserved; all `gpu_translucent`, `gpu_aerial`, `gpu_sun`, `gpu_no_record`, `gpu_shader_portability` tests pass on lavapipe (`SVET_REQUIRE_SOFTWARE_ADAPTER=1`) and RTX (`NVIDIA 615.78.08`); `ci-cheap.mjs` (`22/22`) passes; and `live/session0155.sh` is rebuilt and staged for a short Runs 1/2/6 Phase 5 re-check.

### Phase 4c: Noise-free stained-glass projections, smooth dialed-back shafts, and doorway/oculus mist continuity
- **Owner skill:** dev
- **What:** Fix three visual artifacts from the Phase 4b window (`owner-stills/plan-0155/0155-p5-4b-*.jpg`): replace random frosted-glass sun taps in `sky_light.wgsl` with a fixed deterministic cross; fix `composite.wgsl::open_weight` / mist gating so doorways don't flood interiors and oculus floors don't pop white; clamp shaft marches to `t_hit`, dial down indoor dust/chroma, and remove the `4x4` Bayer plaid.
- **Files touched:** `crates/svet-render/src/shaders/{sky_light,sky_aerial,composite}.wgsl`, `crates/svet-render/tests/gpu_translucent.rs`, `apps/flythrough/tests/gpu_aerial.rs`, `docs/plans/logs/0155.md`
- **Done when:** Re-rehearsed stills (`live/rehearse-0155-4c/`) at `11:30` nave patches, `07:30` lancet shafts, dusk doorway outside/inside and porphyry oculus show zero confetti grain, zero Bayer plaid, subtle smooth shafts, and continuous doorway/oculus mist with neutral-or-faster RTX Floor GPU time; lavapipe + RTX GPU tests (`gpu_translucent`, `gpu_aerial`, `gpu_sun`, `gpu_no_record`, `gpu_shader_portability`) and `ci-cheap.mjs` (`22/22`) pass.

### Phase 5: Owner castle window across dawn, noon and dusk
- **Owner skill:** human
- **What:** Rehearse a dawn/noon/dusk castle sheet (`scripts/rehearse-window.mjs`) and run one live Linux window (`--source outdoor --castle` across `apse`, `nave`, `crossing`, `ward`, `approach`, `skyline`, plus cave `--castle-shot crossing` and tunnel mouth) verifying glass, shafts, closed-hall provisional sky glow and interior light.
- **Files touched:** `docs/plans/logs/0155.md`
- **Done when:** Rehearsal sheet cells pass automated sanity checks and the owner confirms in the live Linux window that stained glass looks like daylight-backed glass from inside and dark sky-reflecting glass from outside, sunlit haze and closed-hall provisional sky glow no longer leak indoors, light shafts read naturally, and dawn interiors and cave mouth are clean.

### Phase 6: Re-bless castle goldens, refresh README stills and record NFR readings
- **Owner skill:** dev
- **What:** Remove temporary Phase 1 hooks, accept ADR-0121, re-bless `castle_sun_nave_golden`, `castle_sun_ward_golden`, `castle_gate_golden`, `cutaway_level_golden`, `portable_profile_golden` and `translucent` goldens on lavapipe, refresh `castle*.webp` (`shoot-images.mjs --check`), and record RTX 3080 and RENOIR NFR §2 timings.
- **Files touched:** `apps/flythrough/tests/goldens/`, `crates/svet-render/tests/goldens/`, `docs/images/castle.webp`, `docs/images/castle-skyline.webp`, `docs/images/castle-candles.webp`, `docs/images/shots.json`, `docs/adrs/0121-translucent-glass-transmits-coloured-daylight-and-reflects-sky-and-store-light.md`, `docs/adrs/README.md`, `docs/nfr.md`, `docs/nfr/02-frame-budget.md`, `docs/plans/logs/0155.md`, `docs/backlog/look-and-light.md`, `docs/backlog.md`
- **Done when:** All tests in `gpu_castle_golden` (including previously held `castle_sun_nave_golden` soak), `cutaway_level_golden` (committed byte match) and `gpu_translucent` pass at `0.0000 %` on `SVET_REQUIRE_SOFTWARE_ADAPTER=1` lavapipe; `node scripts/shoot-images.mjs --check` passes (`11/11`); RTX 3080 Floor (`1920x1080`) frame cost stays within `docs/nfr.md` §2 Lighting (`<= 4.0 ms`), Denoise (`<= 2.0 ms`) and Post (`<= 3.0 ms`) budgets (and Rich shaft march within Rich's `6.0 ms` rich-forms budget); RENOIR night cells are filed or queued; and workspace gate + `ci-cheap.mjs` (20/20) exit 0.

## Data shapes

```wgsl
// illustrative: opacity-weighted per-voxel glass tint (ADR-0121, hit.wgsl)
fn glass_tint(albedo: vec3<f32>, opacity: f32) -> vec3<f32> {
    let c = clamp(albedo, vec3<f32>(0.02), vec3<f32>(0.98));
    let density = mix(0.25, 1.25, clamp(opacity, 0.0, 1.0));
    return pow(c, vec3<f32>(density));
}
```

## Budgets

- **`docs/nfr.md` §2 Lighting (`<= 4.0 ms` Floor), Denoise (`<= 2.0 ms` Floor), Post (`<= 3.0 ms` Floor) & Rich forms (`<= 6.0 ms` Rich):**
  - `walk.saw_translucent`-gated `tlookup` runs `0` extra steps on rays crossing no `TRANSLUCENT_BIT` brick (`0.00 ms` on outdoor forest/hills/ruins) and `<= 4` voxel segments inside glazed church bays.
  - Shadowed aerial haze / shaft integration uses coarse froxel / quarter-res slices on `Floor`/`Portable` (`<= 0.15 ms` RTX Floor) and finer ray steps on `Rich` (ADR-0090, inside Rich's `6.0 ms` rich-forms budget), measured by 2-pair interleaved ABBA on RTX 3080 Laptop (Floor & Rich, forest, ruins, castle `approach` & `nave`) and one RENOIR Portable/Floor night batch.
- **`docs/nfr.md` §3 Memory:** `<= 4 MB` transient froxel/shaft target if needed (or `0 B` reusing `aerial_out` atlas), `+0 B` world/mirror VRAM.

## Risks & open questions

- **Cave castle stained glass with no sky (`castle-candles.webp`, `castle_gate_golden`):** In cave `--castle` (`sky` off), `TRANSLUCENT` stained glass receives no daylight from behind; interior candles and torches still reflect off `glass_reflected` (`lights_on_glass` + baked interior emissive store) and transmit any backing torch/alcove light. Phase 1 and Phase 5 explicitly check cave `--castle-shot crossing` (`castle-candles.webp`) so cave stained glass stays readable!
- **Over-clamping real step transitions in `pair_step`:** Clamping `sc` against prior `hp.x` when `hp.x ~ 0` must still allow genuine newly uncovered faces (camera motion or dig, where history resets or spatial neighbors also rise) to converge; gating the tight dark-prior firefly clamp on accepted static history where spatial neighbors also read low preserves fast motion response.

## What this plan does NOT do

- Does not add volumetric cloud decks or projected cloud shadow maps (`ADR-0030` clouds 1 plan).
- Does not add game-writable local smoke or valley-fog density volumes (`docs/backlog/look-and-light.md`, M8).
- Does not add a coarse far-field path for stamped `--castle` (`docs/backlog/world-and-streaming.md`, world lane #2).

## What this removes

- Removes constant self-emission (`emission 0.3..1.8`) from all six `castle glass*` rows in `apps/castle/assets/materials.txt` and `apps/castle/tests/cpu/church.rs`'s opaque-emitter glass assertion.
- Removes unshadowed exterior `aerial_at` paste on enclosed indoor hits in `composite.wgsl` and retires any temporary Phase 1 diagnostic hooks in Phase 6.

**Knob growth:** `+0` flags, `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-19 | architect | Runs, 5–6 | Sequence Phases 2–6 after Plan 0156's near 3D sun walk (owner 3a); fold closed-hall sky-glow / `cave_mouth` window check and `cutaway_level.png` byte re-bless. |
| 2026-12-20 | orchestrator (owner) | 4b / 5 | Recorded owner Phase 5 window verdict (Runs 2/4/5/7/8 passed, Run 7 cave hero noted for Plan `0157` README) and added Phase 4b to fix 8-voxel interior wall shadow blobs (`0155-p5-run{1,6}`) and polish morning stained-glass light, coloured shafts and softer wall/floor projections against `owner-stills/plan-0155/ref-stained-glass-*.jpg`. |
| 2026-12-20 | orchestrator (owner) | 4c / 5 | Added Phase 4c from Phase 4b live window (`0155-p5-4b-*.jpg`): deterministic frosted-glass sun taps (zero confetti), continuous doorway/oculus mist gating in `composite.wgsl`, and smoother dialed-back `t_hit`-clamped shafts without `4x4` Bayer plaid. |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Castle dawn blotch, window-smear and nave-firefly attribution spike | dev | done |
| 2: Daylight-transmitting stained glass (ADR-0121) | dev | done |
| 3: Shadowed aerial haze and window light shafts | dev | done |
| 4: Unbaked-nave sky firefly clamp and dawn interior indirect stability | dev | done |
| 4b: Eliminate 8-voxel interior wall shadow blobs and polish morning stained-glass light and shafts | dev | done |
| 4c: Noise-free stained-glass projections, smooth dialed-back shafts, and doorway/oculus mist continuity | dev | done |
| 5: Owner castle window across dawn, noon and dusk | human | done |
| 6: Re-bless castle goldens, refresh README stills and record NFR readings | dev | done |

### Notes

- **Phase 1 attribution (`docs/plans/logs/0155.md`):**
  - Side-window reveal stripes are `100%` baked `store_emissive` from self-emitting `castle glass*` rows (`dawn_apse` `em_chroma 0.0339 -> 0.0030`, `dawn_nave 0.0824 -> 0.0003` under trial `TRANSLUCENT` glass); no residual denoise/history stripe term.
  - Dawn `apse` vault blotches are `98.5%` `store_sky` (`SKY_BAKE_RAYS = 256` / `SKY_FAR_RAYS = 64` cap in `bake/record.rs` & `bake/job_loop.rs`, bilinearly interpolated via `store_tap`, `passes_filter = 100%` bypassing `atrous`: `filter=on` vs `filter=off` bit-identical to 4 decimals); Phase 4 dawn-vault fix lives in baked sky visibility sampling/smoothing rather than `atrous`.
  - `castle_sun_nave_golden` dark center wall (`SVET_REQUIRE_SOFTWARE_ADAPTER=1` lavapipe, `320x180`, 64 frames): `223` isolated `> 3x` median blue fireflies (`emit`) / `1,063` (`trans`), traced to single `s = 1.0` rays landing at `n0 <= SKY_SHORT (8)` (skipping `FIREFLY_K`, `total age drops = 0`) leaving `r ~ 1/66 = 0.0152` locked in by low `moments` variance `v = 0.0004..0.0008` in `atrous`.
  - Cave `--castle-shot crossing` under trial `TRANSLUCENT` glass drops windows to near-black voids (`disp 0.952 -> 0.071`, `glass_reflected = 0.0000`) with `HIT_TRANSLUCENT` over-set on air-grazing `walk.saw_translucent` rays (`hit.wgsl:281-285`); Phase 2 should gate `HIT_TRANSLUCENT` on `entered` and check cave glass readability (rough-glass diffuse scatter or backing torches).
  - Phase 1 stops cleanly here pending Plan 0156's near 3D sun walk merge into `main` (owner 3a).
- **Phase 2 deviations:** Shared `glass_tint`/`material_glass_tint` placed in `common.wgsl` and `translucent_transmit` in `walk.wgsl` so `hit.wgsl`, `sky_light.wgsl`, `light.wgsl`, and `bake.wgsl` share one path; `sun_half.wgsl` updated for RGB transmittance; `frame/compose.rs`, `frame/marcher.rs`, `frame/encode_binds.rs` bind `sky_e` into `hit.wgsl`; `crates/svet-assets/tests/cpu/materials.rs` updated for `castle glass` `TRANSLUCENT` + zero emission; `HIT_TRANSLUCENT` gated on `glass.entered` and opacity-weighted rough-glass scatter of local/store light added to `glass_reflected` for cave/candle readability.
- **Phase 3 deviations:** Added `body_scatter_split` in `sky_atmosphere.wgsl`, `SHAFT_MAX_M` (`64 m`) and slice-0 linear distance interpolation in `sky.wgsl`, and a quarter-res `Rgba16Float` transient `SkyLuts::shaft` target (`<= 1.04 MB`, capped `480x270`) bound at `composite` binding 16 via `frame/pass_specs.rs`, `frame/upscale.rs`, `frame/output_binds.rs`, and `frame/mod.rs`, with per-profile `SHAFT_STEPS` specialization (`6` Portable / `8` Floor / `20` Rich, `+0` knobs).
- **Phase 4 deviations:** Per Phase 1's attribution (`dawn_apse` vault mottling is `98.5%` `store_sky`, bypassing `atrous`), added R2 low-discrepancy sky hemisphere stratification in `bake.wgsl` and a 3D binomial-variance bilateral sky smooth (`smooth_block_sky`) in `bake/record.rs` + `bake/job_loop.rs`; `temporal.wgsl` needed no edits (`pair.wgsl::pair_step` + `atrous.wgsl::variance` Bernoulli variance floor hit `0` dark-wall fireflies while keeping `gpu_no_record` `5/5` green).
- **Phase 4b deviations:** Root-caused `0155-p5-run{1,6}` 8-voxel pitch-black zig-zag blobs to linear `u8` quantization of `visibility_words` (`< 0.5/255 = 0.00196` snapping to `0`, `1/255` jumping to `32/255` display grey under indoor auto-exposure) compounded by Russian-roulette `sky_open` variance and 2-voxel slant attenuation through stained glass; fixed with perceptual `sqrt` sky-byte encoding (`+0 B` VRAM), continuous `f32` `sky_open`, `f32` `sqrt`-space `smooth_block_sky`, and thin-sheet stained-glass skylight transmission in `light.wgsl`. Added `translucent_transmit_dist` in `walk.wgsl`, frosted-glass cone softening in `sky_light.wgsl`, antique glass variation and sunlit backlit scatter in `hit.wgsl`, indoor dust-mote coloured shafts + static 4x4 Bayer (`SHAFT_STEPS` `6/10/18` in `frame/pass_specs.rs`, `3x3` bilateral upsample in `composite.wgsl`), and warm sunlit reveal fill in `store_read.wgsl`; `shade.wgsl` and `common.wgsl` needed no edits.
- **Phase 4c deviations:** None (stayed strictly within `Files touched`, `+0` permanent knobs, `+0 B` world/mirror VRAM, scalar WGSL bit-shifts). Replaced random frosted-glass sun taps in `sky_light.wgsl` with a deterministic 4-tap symmetric cross (`spread = 0.024`); unified `composite.wgsl` `cam_w = smoothstep(0.5, 0.9, cam_open)` with 4-tap upward surround gating for narrow roof openings (`hit_open_weight`) and forward-quadratic exterior-segment clamping into doorways; switched `sky_aerial.wgsl` to `2x2` ordered depth dither matched to an exact parity-cancelling `3x3` separable tent-box bilateral upsample in `composite.wgsl::shaft_at` with dialed-back indoor dust (`0.0010`) and chroma boost (`1 + 0.35 * chroma`).
- **Phase 6 deviations:** Folded in the owner-approved sunset ground-mist wall-bloom fix (`4ecc85cf`, `mirror.wgsl` `column_top_if_loaded`, `sky.wgsl` shared `mist_depth`, near mist direct scatter in `sky_aerial.wgsl::sky_shaft`, `far_mist_sun_gate` in `composite.wgsl`, retiring the sunset-mist backlog item at close) and fixed forest-canopy mist cutouts (`7ee8d159`, 8-sample outdoor-air fraction in `composite.wgsl`). Refreshed all 10 shifted README stills (`shoot-images.mjs --check` `11/11`) and re-blessed all 12 shifted lavapipe goldens plus `gpu_frame`/`gpu_far_field` baselines (`0.0000 %` unblessed). Left `ADR-0121` acceptance, `close-plan.mjs` and backlog retirement for the fresh close reviewer. Disclosed that `sky aerial` reads `1.42-1.93 ms` on RTX Floor (`+1.34-1.85 ms`, over the plan's initial `<= 0.15 ms` estimate) while clearing every §2 Lighting/Denoise/Post/Rich-forms/Frame budget.
- **Close-review fix pass:** Updated stale pre-ADR-0121 glass assertions in `apps/flythrough/tests/gpu_bake/glass.rs` and `crates/svet-render/tests/gpu_mirror.rs`; raised glass `opacity` to `0.75` in `apps/flythrough/tests/gpu_settings_rows.rs` (`fsr2.reactive_translucent` `621 >= 20`) and removed spurious `color.ao_ramp` coupling from `shaft_pass()` in `crates/svet-render/src/frame/sky.rs` (`color.ao_ramp` `0` px inert); verified `flythrough::gpu_aerial::shadowed_shafts::*` sole `N = 1` lavapipe times (`3.80 / 4.34 / 4.28 s < 10 s`); re-shot `docs/images/dig.webp` for Plan `0170`'s red carve ghost silhouette (`shoot-images --check` `11/11`); synced `SHAFT_STEPS` comments (`6 / 10 / 18`) in `sky.rs` and `sky_aerial.wgsl` (`docs/plans/logs/0155.md`).

### Close triggers

- **Public API changed:** none (`crates/*` public surface unchanged; `ADR-0121` extends shader behaviour of existing `MaterialFlags::TRANSLUCENT` and `Material::opacity`)
- **Budget readings:** `docs/nfr.md` §2/§3 & `docs/nfr/02-frame-budget.md` (`8c358dc1` vs `d5c13391`, ROG Zephyrus G15 GA503QS, Ryzen 9 5900HS uncapped, RTX 3080 Laptop `NVIDIA 615.78.08` 24-cell ABBA & `RADV RENOIR` Mesa `26.2.5-arch1.1` 12-cell paired batch): RTX Floor Lighting `1.025-2.833 ms` (`<= 4.0`), Denoise `0.988-1.183` (`<= 2.0`), Post `1.710-2.255` (`<= 3.0`), Rich `sky aerial` `2.452-2.754` (`<= 6.0` rich forms), Rich GPU `8.495-11.529` (`<= 16.6`); `SkyLuts::shaft` `+0.12 MB` Portable / `+0.26 MB` Floor (`<= 4 MB`), `+0 B` world/mirror VRAM
- **Tip check:** exit 0 on `0311bcde` (authoritative close review on merged `main` `e58f5a4a`: workspace gate `2252/2252`, `svet-editor` gate `35/35`, `--sole` gate `7/7`, area soak `16/16`, RTX sanity `45/45`, `shoot-images --no-build --check` `11/11`, `clippy`, `fmt`, doctests, `cargo deny`, `ci-cheap.mjs` `22/22`)
- **Outstanding `human` phases:** none (Phase 5 re-check passed on Linux RTX 3080, 2026-12-20; golden-portal nave shaft hero noted for Plan `0157` README)

## Followups

- Sunset ground-mist Mie bloom through shadowed walls (`owner-stills/plan-0155/0155-p5-4c-sunset-haze-through-wall.jpg`) resolved in Phase 6 (`4ecc85cf`) and retired from the backlog at close.
- `SkyLuts::shaft` (`1.42-1.93 ms` RTX Floor, `1.86-2.60 ms` RADV Portable) and `composite.wgsl`'s outdoor-air mist heuristics are scheduled for full retirement by approved [Plan 0180](../0180-temporal-froxel-volumetrics-valley-fog-and-shafts.md) ([ADR-0133](../../adrs/0133-local-participating-media-use-a-temporal-world-meter-froxel-volume-with-bounded-game-writable-emitters.md), `0.40-0.75 ms` temporal 3D froxel pass).
