# 0224: Notre-Dame glass optics, day bounce and uplights

> **Status:** in-progress
> **Created:** 2026-12-30
> **Milestone:** M10 in `docs/roadmap.md`
> **Related ADRs:** ADR-0023, ADR-0046, ADR-0070, ADR-0121, ADR-0131, ADR-0132, ADR-0136
> **Runs:** after Plans 0223, 0218 and 0220 on the GPU Look & Lighting track

## TL;DR

We fix the three lighting and optical defects identified in [`2026-12-30-notre-dame-pre-fire-audit.md`](../../reviews/2026-12-30-notre-dame-pre-fire-audit.md) (Gaps 2, 17–18; Reference Photos `01`, `03`, `05`, `06`, `07`, `08` and `window 0209`): replace `hit.wgsl::glass_reflected`'s `~45 %` Lambertian rainbow-sticker exterior reflection with physically grounded dielectric Fresnel + subtle weathered dust so stained glass reads dark slate from sunny exteriors while glowing jewel-bright indoors, eliminate `64`-voxel (`3.2 m`) gallery-wall chunk bands on roofed interior surfaces in `store_read.wgsl::store_sky_fallback` and scale `--source notre-dame`'s `5 cm` `ProbeVolume` reach (`3.2 m -> 24.0 m` across the `51.2 m` `32^3` grid) + downward-vault skylight bounce so daytime pale-blonde *pierre de Lutèce* vaults glow evenly from floor to `33 m` gilded bosses (`08`, `03`), and recess shielded **`2050 K` golden-amber architectural uplights** (`nd-uplight-amber`) into pier-capital collars and tribune sills alongside `2050 K` side-arcade chandeliers and dusk-scaled **`2200 K` Parisian exterior floodlights** (`nd-facade-flood`, driven via `Frame::set_emission_scale` with `+0` knobs), finishing by refreshing `notre-dame.webp` and unfrozen `notre-dame-nave.webp`.

## Context & decision

Auditing `notre-dame.webp`, `notre-dame-nave.webp` and `plan-0179/05` against Photos `01`–`08` pinpointed exact shader and rig causes:
1. **Exterior rainbow-sticker glass ([ADR-0121](../../adrs/0121-translucent-glass-transmits-coloured-daylight-and-reflects-sky-and-store-light.md)):** `hit.wgsl:257-263` (`glass_reflected`) multiplies `(0.20 + 0.34 * m_opacity) * e_sky + (0.12 + 0.20 * m_opacity) * e_sun_front` by `m_albedo`, giving exterior stained glass `~45 %` diffuse sky and `~26 %` sun reflectance instead of dark dielectric glass over a dim interior (`01`, `05`).
2. **Pitch-black daytime `33 m` vaults & `64`-voxel gallery chunk bands ([ADR-0023](../../adrs/0023-indirect-light-from-a-scrolling-probe-volume.md), [ADR-0070](../../adrs/0070-sky-light-is-baked-visibility-coloured-at-read-with-a-long-history-ray-where-stale.md)):** `light.wgsl:225` (`sky_ray`) returns `0.0` for `d.z <= 0.0`, baking `sky_vis == 0.0` on all downward-facing `33 m` sexpartite vaults (`nf.z < 0`); meanwhile `flythrough` left `--source notre-dame` (`0.05 m`) at `10 cm` voxel defaults (`probe_spacing = 16` = `0.8 m`, `lamp_reach = 64` = **`3.2 m`**!), causing `probe_gather.wgsl:112` to cull 100 % of `interior_lights` before reaching the floor or `33 m` vaults while `vault_fill` (`SHADOWS` off) leaked direct point light through walls; and `store_read.wgsl:340-355` (`store_sky_fallback`) pasted exterior-contaminated `store_summary_sky` across unbaked / `> 64 m` (`> ACTIVE_BAKE_RADIUS = 20`) interior chunks as `64`-voxel grey bands.
3. **`~3400 K` pale-ivory night lighting (`window 0209`):** `notre_dame.rs:23` (`CHANDELIER_COLOR = [1.0, 0.76, 0.52]`, `B/R = 0.52`) and `nd-candle-flame` (`B/R = 0.49`) sit near `3400 K` ivory with zero pier-capital/tribune-sill golden-amber uplights (`06`, `08`) and zero Parisian exterior floodlights.

We fix `glass_reflected` and roofed `store_sky_fallback` in WGSL, scale `--source notre-dame`'s default `probe_spacing` to `32` (`1.60 m` metric parity) and `lamp_reach` to `480.0` (`24.0 m` inside the existing `32^3` = `51.2 m` `ProbeVolume`, `+0 B` VRAM) alongside lateral-to-ceiling skylight bounce, and recess two separate shielded emissive rows — interior `nd-uplight-amber` (`~2050 K`, `B/R ~ 0.16`) on pier capitals and tribune sills, and exterior `nd-facade-flood` (`~2200 K`, `B/R ~ 0.21`) in exterior facade/buttress/Sacristy/*flèche* troughs — whose `best_material` records never overlap across `24`-voxel outer walls so `Frame::set_emission_scale` turns exterior floodlights completely off (`0.0`) in daytime and ramps them smoothly on at dusk/night (`+0` knobs). Rejected: exceeding `MAX_LIGHTS = 16` with hundreds of analytic spot lights (adds per-pixel shadow-ray cost across `1080p` when `bake::Store` already ray-traces static architectural luminaires at `60.8 m` reach for `0` per-frame shadow rays).

## Implementation phases

Each phase ships as one commit with one `**Owner skill:**` (`dev` or `human`). **Phase 1 is a
walking skeleton**, observable in a test or `flythrough`.

### Phase 1: Dielectric exterior stained-glass reflectance and roofed `store_sky_fallback` de-banding
- **Owner skill:** dev
- **What:** Reduce front-face `e_sky` and `e_sun_front` diffuse pigment scatter in `hit.wgsl::glass_reflected` to physical weathered-glass dust while preserving dielectric `F0 = 0.04` Fresnel, `e_local` candle scatter and interior `backlit` sun transmission, and gate `store_read.wgsl::store_sky_fallback` on roofed interior points (`!above_column`) so exterior chunk summaries never band interior gallery walls.
- **Files touched:** `crates/svet-render/src/shaders/hit.wgsl`, `crates/svet-render/src/shaders/store_read.wgsl`, `crates/svet-render/tests/gpu_glass.rs`, `apps/flythrough/tests/gpu_notre_dame.rs`.
- **Done when:** On lavapipe: (a) in `gpu_glass` / `gpu_notre_dame`, sunlit exterior West Rose / lancet glass panes over a dark interior render `< 0.22 * adjacent_sunlit_limestone_luma` (dark dielectric charcoal-slate with crisp lead cames & pale tracery, no rainbow blowout) while interior views looking outward through the same panes render `> 3.5x` surrounding shadowed interior wall luminance and `south-rose` floor RGB + `north-rose` cobalt reveal tests still pass; and (b) on an unbaked / summary-only enclosed nave gallery wall whose `64^3` chunk touches an exterior roof face, `store_sky_fallback` chunk-boundary step contrast drops `< 1.15x` (`0` bright `64`-voxel grey bands).

### Phase 2: Metric `5 cm` `ProbeVolume` reach and pale-blonde daytime nave & `33 m` vault bounce
- **Owner skill:** dev
- **What:** Scale `--source notre-dame`'s default `probe_spacing` (`32` voxels = `1.60 m`) and `lamp_reach` (`480.0` voxels = `24.0 m` inside `32^3` `ProbeVolume`), couple lateral glazed `bake::Store` skylight into downward-facing interior vault bounce, align analytic `interior_lights` with [Plan 0223](0223-notre-dame-gothic-elevation-checkerboard-nave-and-sanctuary.md)'s side-arcade chandeliers, and tune pale-blonde interior stone bounce.
- **Files touched:** `apps/flythrough/src/notre_dame.rs`, `apps/flythrough/src/cli/parse.rs`, `crates/svet-render/src/shaders/store_read.wgsl`, `apps/notre-dame/assets/materials.txt`, `apps/notre-dame/src/vaults.rs`, `apps/notre-dame/src/piers.rs`, `apps/flythrough/tests/gpu_notre_dame.rs`.
- **Done when:** In `gpu_notre_dame` on lavapipe at `--time 14:00` (`--shot nave`, headlamp off), settled `33 m` sexpartite vault web pixels (`z > 560`) render warm creamy-blonde limestone (`mean_luma >= 0.28 * lower_pier_mean_luma` and `mean_luma > 28.0 / 255.0`, eliminating the `< 8 / 255` pitch-black ceiling), `0` `interior_lights` sit inside solid voxels, and `--source notre-dame` defaults report `probe_spacing == 32` (`1.60 m`) and `lamp_reach == 480.0` (`24.0 m`) without affecting `10 cm` scenes.

### Phase 3: Shielded `2050 K` pier-capital & tribune-sill uplights and dusk-scaled Parisian exterior floodlights
- **Owner skill:** dev
- **What:** Shift `nd-candle-flame` and `CHANDELIER_COLOR` to `2050 K` golden amber (`B/R ~ 0.17`), recess shielded `nd-uplight-amber` architectural luminaire strips into pier-capital collars and tribune sills behind the `garde-corps`, and recess exterior `nd-facade-flood` (`2200 K`) troughs along the West Facade, flying buttresses, Sacristy and *flèche* driven per frame via `Frame::set_emission_scale`.
- **Files touched:** `apps/notre-dame/assets/materials.txt`, `apps/notre-dame/src/lib.rs`, `apps/notre-dame/src/piers.rs`, `apps/notre-dame/src/vaults.rs`, `apps/notre-dame/src/facade.rs`, `apps/notre-dame/src/buttresses.rs`, `apps/notre-dame/src/fleche.rs`, `apps/notre-dame/tests/cpu/sculptures.rs`, `apps/notre-dame/tests/cpu/determinism.rs`, `apps/flythrough/src/notre_dame.rs`, `apps/flythrough/src/run/frame_prepare.rs`, `apps/flythrough/tests/gpu_notre_dame.rs`.
- **Done when:** (a) Linear chromaticity of `CHANDELIER_COLOR`, `nd-candle-flame` and `nd-uplight-amber` satisfies `0.48 <= G/R <= 0.60` and `0.14 <= B/R <= 0.22` (`~2000–2150 K` golden amber); (b) in `gpu_notre_dame` at `--time 20:30` and `22:00` (`--lamp off`), settled `--shot nave` illuminates both engaged colonnette shafts (`z in 240..480`) and `33 m` sexpartite vaults (`z > 560`) with golden-amber light (`R_lin > 2.4 * B_lin`, `vault_mean_luma > 22.0 / 255.0`), while settled `--shot parvis` illuminates the West Facade masonry (`facade_mean_luma > 20.0 / 255.0`, `R_lin > 2.0 * B_lin`); and (c) at `--time 12:00` noon, `Frame::emission_scale(rows.facade_flood) == 0.0` so `0` glowing floodlight strips appear in daylight (`238 <= 256` total standalone rows).

### Phase 4: Owner day, golden-hour and `2050 K` evening window across Reference Photos `01`–`08`
- **Owner skill:** human
- **What:** Inspect `--source notre-dame --shot parvis|colonnade|east-apse|chimera-roof|nave|tribune|organ|choir` and `--path notre-dame --path-mode tour` on Linux RTX (`Floor` and `Rich` 1080p) across daytime (`10:30`, `14:00`), golden hour (`17:30`) and evening/night (`20:30`, `22:00`) against Reference Photos `01`–`08`.
- **Files touched:** `docs/plans/logs/0224.md`.
- **Done when:** Owner signs off on the dark dielectric exterior stained glass (`01`, `05`), luminous pale-blonde daytime nave vaults & open checkerboard floor (`08`, `03`), rich `2050 K` golden-amber evening pier/tribune/vault uplighting (`06`), warm Parisian night floodlit West Facade & buttresses, and `60 fps` flight smoothness.

### Phase 5: Refresh `notre-dame.webp` & `notre-dame-nave.webp`, bless goldens and log RTX NFR standings
- **Owner skill:** dev
- **What:** Move `notre-dame-nave.webp` out of `"frozen"` into live `docs/images/shots.json` alongside updated full-elevation `notre-dame.webp`, shoot and verify both WebP gallery stills on RTX 3080 Laptop, bless `gpu_notre_dame_golden` on lavapipe, and record settled `Floor` / `Rich` RTX NFR §2/§3/§5/§7 standings.
- **Files touched:** `docs/images/shots.json`, `docs/images/notre-dame.webp`, `docs/images/notre-dame-nave.webp`, `scripts/sync-site.mjs`, `apps/flythrough/tests/gpu_notre_dame_golden.rs`, `apps/flythrough/tests/golden/notre_dame_north_rose.png`, `docs/nfr.md`, `docs/nfr/02-frame-budget.md`, `docs/backlog.md`, `docs/plans/logs/0224.md`.
- **Done when:** `node scripts/shoot-images.mjs --check` and `ci-cheap.mjs` (`23/23`) pass with refreshed `notre-dame.webp` and live unfrozen `notre-dame-nave.webp` (`<= 300 KB` each), `gpu_notre_dame_golden` passes at `0.0000 %` on lavapipe (`soak-one` green on `parvis_full_golden` and `nave_full_golden`), and exclusive RTX 3080 Laptop `Floor` and `Rich` 1080p settled `gpu` p50 across `parvis`, `nave` (`14:00` and `20:30`) and `east-apse` all hold `<= 16.6 ms`.

## Data shapes

```rust
// illustrative: apps/flythrough/src/notre_dame.rs (zero-knob sun_z emission scales)
pub fn architectural_emission_scales(sun_z: f32) -> (f32, f32) {
    // Interior pier-capital & tribune-sill 2050 K uplights: 0.45 warm architectural accent in
    // daytime visitor hours (Photo 08), ramping smoothly to 1.0 golden-amber wash at dusk/night (Photo 06).
    let night_w = smoothstep(0.06, -0.08, sun_z);
    let interior_uplight = 0.45 + 0.55 * night_w;
    // Exterior Parisian 2200 K facade/buttress/fleche floodlights: 0.0 in daylight, 1.0 at dusk/night.
    let exterior_flood = smoothstep(0.03, -0.06, sun_z);
    (interior_uplight, exterior_flood)
}
```

## Budgets

- **Frame budget (`docs/nfr.md` §2, discrete RTX 3080 Laptop 1080p, `ADR-0136`):** `hit.wgsl::glass_reflected` changes two scalar constants (`0` extra instructions); `store_read.wgsl::store_sky_fallback` adds one `above_column` tap strictly on unbaked fallback pixels; `probe_spacing = 32` (`1.60 m`) keeps the exact `32^3` `ProbeVolume` dispatch count unchanged; and `nd-uplight-amber` / `nd-facade-flood` bake into `bake::Store` (`0` extra analytic lights beyond `16 <= MAX_LIGHTS`). Settled 1080p `Floor` and `Rich` `gpu` p50 must hold `<= 16.6 ms` across `parvis`, `nave` (day & `20:30` night) and `east-apse`.
- **VRAM & RAM (`docs/nfr.md` §3):** `+0 B` `ProbeVolume` or `GpuWorld` buffer growth (`32^3` probe ceiling unchanged; `238 <= 256` standalone materials); settled `r_full = 32, r_lod = 34` stays `<= 3.0 GB` VRAM and `<= 4.0 GB` RAM.

## Risks & open questions

- **Preventing `BakeQueue` emitter-candidate bloat from architectural uplight strips:** Do not paint continuous `100`-voxel emissive lines; place compact `2 x 2`-voxel (`10 x 10 cm`) `nd-uplight-amber` / `nd-facade-flood` luminaire pucks spaced every `28–36` voxels behind a `3`-voxel stone shielding lip (`1–2` exposed air faces per puck), keeping emitter `LightSample` counts per chunk comparable to existing chandeliers (`pool_full == 0`, `BAKE_SE = 0.5`).
- **Disjoint `best_material` domains for `Frame::set_emission_scale`:** Because `bake::Store` records one `best_material` (`tail & 0xFFFFu`) per cell, keep `nd-facade-flood` pucks strictly outside the `>= 24`-voxel (`1.2 m`) outer cathedral perimeter walls and roof sheathing so exterior stone cells bind `rows.facade_flood` (`0.0` in daytime) while interior cells bind `rows.uplight_amber` or `rows.candle_flame`.
- **Coordination with [Plan 0220](0220-small-residency-settle-device-lost-and-knob-cleanup.md) (`LightHooks` gating):** `gpu_notre_dame.rs` uses `svet_render::test_support` (`LightHooks`), which `Plan 0220` Phase 3 retains under `test-support`; rebase cleanly after `0220` merges.

## What this plan does NOT do

- Does not build a general world-space multi-bounce SHARC radiance cache across all scenes (tracked separately in `docs/backlog/look-and-light.md`).
- Does not add new CLI flags, `RenderSettings` rows or `Lighting` struct fields (`+0` knobs).

## What this removes

- Removes the unphysical `0.45 * e_sky + 0.26 * e_sun_front` rainbow-sticker front scatter in `hit.wgsl::glass_reflected`, removes unshadowed wall-leaking `3400 K` ivory lighting constants in `apps/flythrough/src/notre_dame.rs`, and removes `notre-dame-nave.webp` from `"frozen"` in `docs/images/shots.json` (making it a reproducible live gallery target).

**Knob growth:** none (`+0` `flythrough` flags, `+0` `RenderSettings` rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Dielectric exterior stained-glass reflectance and roofed `store_sky_fallback` de-banding | dev | done (logged `shade.wgsl::shade_store_face` summary-sky reflection gate + `gpu_notre_dame/optics.rs` submodule split) |
| 2: Metric `5 cm` `ProbeVolume` reach and pale-blonde daytime nave & `33 m` vault bounce | dev | done (logged `determinism.rs` pin update for pale-blonde vault/pier skins) |
| 3: Shielded `2050 K` pier-capital & tribune-sill uplights and dusk-scaled Parisian exterior floodlights | dev | done (logged same-crate placement/light-radius/QA fixes + `optics.rs` `target_px` fix) |
| 4: Owner day, golden-hour and `2050 K` evening window across Reference Photos `01`–`08` | human | done (2026-12-31, `live/session1.sh` signed off) |
| 5: Refresh `notre-dame.webp` & `notre-dame-nave.webp`, bless goldens and log RTX NFR standings | dev | done (owner 3%-quota directive deferred exclusive RTX NFR §2/§3/§5/§7 sweep to Plan 0221; added flagship Fungal-Grove Hero Curtain plates) |

### Notes

- **Phase 1 same-crate sub-bug & file-size split (`shade.wgsl`, `gpu_notre_dame/optics.rs`):** Mirror-symmetric testing across pier seam `x = 576` (`[8, 2, 6]` vs `[9, 2, 6]`) exposed the specular counterpart of the `64`-voxel gallery band in `crates/svet-render/src/shaders/shade.wgsl::shade_store_face` (`1.440x` step contrast when `shade_env_radiance` fell back from `loc.cell` to `loc.summary` on upward reflection rays inside roofed gallery chunks touching the `z = 428` exterior roof terrace); gating `from_summary` sky fallback on the existing `open_col = above_column(q_env)` tap (`0` added `above_column` loops, call-graph peak `199 <= 200`) dropped the `x = 576` seam contrast from `1.440x` to `1.090x < 1.15x` on lavapipe. Split Phase 1–3 Notre-Dame optical test helpers into `apps/flythrough/tests/gpu_notre_dame/optics.rs` so `gpu_notre_dame.rs` stays `< 1,200` lines.
- **Phase 2 determinism pin refresh (`apps/notre-dame/tests/cpu/determinism.rs`):** Dressing exposed `33 m` vault soffits and cylindrical arcade pier drum skins in `rows.ashlar_pale` (`vaults.rs`, `piers.rs`) moved the `1T == 4T` chunk hashes in `determinism.rs`; updated the pinned vectors inside Phase 2 (`33/33` `notre-dame::cpu` tests green).
- **Phase 3 same-crate sub-bugs & QA field-test fixes (`notre-dame`, `flythrough`):** (1) Placed exposed `nd-uplight-amber` pucks in `tribunes.rs::engaged_colonnettes_at` (which intercepts colonnette voxels before `vaults.rs`), unburied clerestory-sill / West Rose balustrade / *flèche* pucks with `z + 1 == AIR` assertions in `sculptures.rs`, and added front-facing West buttress-cheek (`facade.rs`) + flush Parvis in-ground (`island.rs`) `nd-facade-flood` pucks + Sacristy cornice floods (`sacristy.rs`, `ashlar.rs` row count `238 <= 256`). (2) Wired profile-aware `notre_dame::default_light_radius` (`24` chunks = `76.8 m` on `Floor`+, `12` on `Portable`; `+0` knobs) in `apps/flythrough/src/cli/parse.rs` so distant West Facade and vault emitters upload at `5 cm` scale, tightened `night_tint` to `[0.001, 0.006]` so Purkinje blue shift leaves `2050 K`/`2200 K` stone washes pure amber, raised Nave daytime bounce fills to `z = 360.5`, and fixed `optics.rs::target_px` half-scale coordinate mapping. (3) Folded the 4 same-crate QA field-test fixes (`towers.rs`/`lib.rs` `BUG-0019` distant belfry louver recesses in `macro_surface`/clip `L1..L4`, `landmarks.rs` Square Jean-XXIII dry-land tree placements, `island.rs` open Seine off the eastern prow tip, `sculptures.rs` 6-face-connected `chimera` wing tips) with CPU assertions in `masonry.rs`/`sculptures.rs` and refreshed `determinism.rs` pins.

### Close triggers

- **Public API changed:** 2 appended material rows (`nd-uplight-amber`, `nd-facade-flood`) in `notre_dame::ROW_NAMES` / `Rows`
- **Budget readings:** `docs/nfr.md` §2 (`Floor` & `Rich` 1080p settled `gpu` p50 across `parvis`, `nave` `14:00`/`20:30` & `east-apse`), §3 (`r_full = 32` VRAM/RAM), §5 (`--path notre-dame` flight sync p99) and §7 (warm startup) on RTX 3080 Laptop + Ryzen 9 5900HS
- **Tip check:** `scripts/lane.sh tip` exit 0 at `4fa6b0fef` (`7/7` sole tests, `24/24` cheap steps, `cargo doc -D warnings`; ready for Phase 4 `human`)
- **Outstanding `human` phases:** none (Phase 4 signed off 2026-12-31 via combined `live/session1.sh`)

## Followups
