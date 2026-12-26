# 0173: Opaque metallic and GGX specular shading

> **Status:** done 2026-12-26 (`Material::metallic`, `LogFile` v6, render-res NDF-filtered GGX `spec` target, directional store/sky reflection and `Rich` glossy march shipped; `ADR-0128` accepted)
> **Created:** 2026-12-19
> **Milestone:** M2 and M10 in `docs/roadmap.md`
> **Related ADRs:** ADR-0128, ADR-0044, ADR-0046, ADR-0065, ADR-0090, ADR-0113, ADR-0125, ADR-0136
> **Runs:** after Look Polish (`0153`–`0157`) and Plan 0158

## TL;DR

Activate `Material::roughness` on the GPU and add `Material::metallic` (`0.0..=1.0`) across `svet-world`, `svet-assets` (`.materials` and `.vox` `_metal`) and `svet-render` ([ADR-0128](../../adrs/0128-opaque-metallic-and-ggx-specular-shading-use-a-dedicated-light-pass-specular-target-and-rich-glossy-reflection-march.md)): `shade.wgsl` writes NDF-filtered GGX list-light glints, directional `bake::Store` / sky reflections, and `Profile::Rich`'s single short glossy reflection march (`roughness <= 0.35`) into a render-res `rgba16float` `spec` target bypassing `atrous`, while `composite.wgsl` enforces `(1 - metallic)` diffuse energy conservation and adds settled sun/moon key GGX. The first thing seen is glinting gold mosaics and ironwork in `--castle-shot crossing` and faceted crystals in `--source showcase --shot hall` (`+0` knobs).

## Context & decision

`Material::roughness` is already staged in `materials[id][0].w` alongside spare floats in `materials[id][2..3]`, yet every opaque hit currently shades as pure matte Lambertian and `.vox` `_metal` imports read as flat paint. Per [ADR-0128](../../adrs/0128-opaque-metallic-and-ggx-specular-shading-use-a-dedicated-light-pass-specular-target-and-rich-glossy-reflection-march.md), we pack `metallic` into `materials[id][2].x`, isolate view-dependent GGX and `Rich` reflection rays in a render-res `spec` target out of `shade.wgsl` so `temporal` and `atrous` neither ghost nor blur sharp highlights, and tune castle gold/iron plus showcase crystals as visible proofs.

## Implementation phases

### Phase 1: `Material::metallic`, `LogFile` v6 row encoding, `.materials`, `.vox` `_metal` and GGX skeleton
- **Owner skill:** dev
- **What:** Add `metallic: f32` to `Material` (bumping `LOG_FORMAT` `5 -> 6` in `Material::encode`/`decode_format` while decoding formats `4` and `5` with `metallic = 0.0`), `.materials`, `.vox` `_metal` (`1.0`) and `materials[id][2].x`; bump `SAMPLED_TEXTURES_NEEDED` by `+1` in `device.rs` and bind render-res `spec` (`rgba16float`) from `shade.wgsl` to `composite.wgsl` for NDF-filtered GGX and `(1 - metallic)` diffuse scaling.
- **Files touched:** `crates/svet-world/src/{material,log}.rs`, `crates/svet-world/tests/cpu/log.rs`, `crates/svet-physics/tests/replay.rs`, `crates/svet-dst/tests/physics.rs`, `crates/svet-assets/src/materials.rs`, `crates/svet-assets/src/rows.rs`, `crates/svet-assets/tests/cpu/materials.rs`, `crates/svet-render/src/device.rs`, `crates/svet-render/src/gpu_world/format.rs`, `crates/svet-render/src/gpu_world/stage.rs`, `crates/svet-render/src/frame/{targets,pass_specs,encode_binds}.rs`, `crates/svet-render/src/shaders/{common,shade,composite}.wgsl`, `crates/svet-render/tests/gpu_metallic.rs`
- **Done when:** `crates/svet-assets/tests/cpu/materials.rs` and `crates/svet-world/tests/cpu/log.rs` (`< 2 s`) round-trip `metallic` in `.materials` and `LogFile` format 6 (`Op::DefineMaterial` + header rows, backward-decoding formats `4` and `5` with `metallic == 0.0`) and map `.vox` `_metal` to `metallic == 1.0`; `SAMPLED_TEXTURES_NEEDED` increases additively by `+1` in `device.rs`; in `gpu_metallic` (`< 7 s` on lavapipe), a matte `roughness = 1.0, metallic = 0.0` wall matches diffuse baseline within `1/255`, a `metallic = 1.0, roughness = 0.2` gold block produces a tinted highlight (`R > G > B`, `> 3x` off-axis luminance) at the mirror angle to an unshadowed spot light, and an occluder drops that highlight to `0`.

### Phase 2: Directional `bake::Store` / sky reflection and `Rich` glossy march
- **Owner skill:** dev
- **What:** Add directional `bake::Store` and open-sky hemisphere reflection along `reflect(d, n)` in `shade.wgsl` so unlit indoor metals never turn black, and under `Profile::Rich` trace one short deterministic glossy reflection ray (`roughness <= 0.35`) shaded from `light_store` and `sky`.
- **Files touched:** `crates/svet-render/src/shaders/shade.wgsl`, `crates/svet-render/src/shaders/light.wgsl`, `crates/svet-render/src/frame/settings.rs`, `crates/svet-render/tests/gpu_metallic.rs`
- **Done when:** In `gpu_metallic` (`< 8 s` on lavapipe), a `metallic = 1.0, roughness = 0.25` block in a closed room lit solely by baked emissive ore reads `> 12/255` tinted radiance on `Floor` (`0` extra rays in `VIEW_STEPS`), and on `Rich` reflects an adjacent cyan emitter column in its mirror half while keeping `0` frame-to-frame pixel drift at a still camera (`FSR 2` off).

### Phase 3: Castle gold/iron and showcase/crystals material tuning and readings
- **Owner skill:** dev
- **What:** Author `metallic` and `roughness` on `apps/castle` gold mosaic, iron grates/doors and polished stone rows plus `apps/flythrough` `showcase` ore and crystal rows, and log RTX 3080 (`Floor`/`Rich` 1080p) ABBA timings and motion stillness readings in `docs/plans/logs/0173.md`.
- **Files touched:** `apps/castle/assets/materials.txt`, `apps/castle/src/palette.rs`, `apps/flythrough/src/showcase/`, `docs/plans/logs/0173.md`
- **Done when:** CPU material-table tests for `castle` and `flythrough` pass (`< 1 s`), and `docs/plans/logs/0173.md` records 2-pair RTX 3080 ABBA (`Floor` and `Rich` at 1080p), frame-target VRAM delta, and FSR 2 slow-pan highlight stability tables across `castle` (`crossing`, `nave`, `approach`) and `showcase` (`hall`).

### Phase 4: Owner window on castle mosaics, ironwork and showcase crystals
- **Owner skill:** human
- **What:** Inspect `--castle-shot crossing`, `--source outdoor --castle` and `--source showcase --shot hall` on Linux across `Floor` and `Rich`, judging gold mosaic sheen, iron highlights, crystal facets, `Rich` local reflections and NDF stillness in flight.
- **Files touched:** `docs/plans/logs/0173.md`
- **Done when:** The owner approves the metallic and roughness values, NDF filter curve, and `Floor` vs `Rich` reflection look in the live window (or names material/roughness tweaks applied before Phase 5).

### Phase 5: Re-bless affected goldens and file NFR §2/§3 readings
- **Owner skill:** dev
- **What:** Apply any Phase 4 tuning tweaks, accept `ADR-0128`, re-bless moved `castle` and `showcase` goldens on `SVET_REQUIRE_SOFTWARE_ADAPTER=1` lavapipe, mark affected `shots.json` rows in `docs/backlog.md`, and update `docs/nfr.md` and `docs/nfr/02-frame-budget.md`.
- **Files touched:** `apps/flythrough/tests/golden/`, `crates/svet-render/tests/golden/`, `docs/adrs/0128-opaque-metallic-and-ggx-specular-shading-use-a-dedicated-light-pass-specular-target-and-rich-glossy-reflection-march.md`, `docs/adrs/README.md`, `docs/nfr.md`, `docs/nfr/02-frame-budget.md`, `docs/backlog.md`, `docs/backlog/look-and-light.md`, `docs/plans/logs/0173.md`
- **Done when:** `gpu_metallic`, `gpu_castle_golden` and `gpu_showcase_golden` pass at `0.0000 %` on lavapipe; RTX 3080 `Floor` holds `docs/nfr.md` §2 Lighting (`<= 4.0 ms`) and Post (`<= 3.0 ms`) lines and `Rich` stays within §2's `6.0 ms` rich-forms budget; frame-target VRAM delta (`+4.15 MB` Floor/Rich `540p` internal) is filed in §3; and full `gate` + `ci-cheap.mjs` (`22/22`) exit 0.

## Data shapes

```rust
// illustrative: crates/svet-world/src/material.rs & gpu_world/format.rs
pub struct Material {
    // existing fields ...
    pub roughness: f32, // 0.0..=1.0, staged in materials[id][0].w
    pub metallic: f32,  // 0.0..=1.0, staged in materials[id][2].x (+0 B row size)
}
```

## Budgets

- **`docs/nfr.md` §2 Lighting (`<= 4.0 ms` Floor), Upscale/Post (`<= 3.0 ms` Floor) & Rich forms (`<= 6.0 ms` Rich):** Measured via 2-pair interleaved ABBA on RTX 3080 Laptop (`Floor` & `Rich` 1080p across `castle`, `showcase`, `forest` and `ruins` under `ADR-0136`). Expected cost: `~0.10–0.20 ms` Floor (`0` extra rays), `~0.40–0.80 ms` Rich on metal-heavy views.
- **`docs/nfr.md` §3 Memory (`<= 1.5 GB` frame targets):** One render-res `rgba16float` (`8 B/px`) `spec` texture (`+1.84 MB` Portable `360p`, `+4.15 MB` Floor/Rich `540p`, `+16.59 MB` High `1080p`), `+0 B` material or mirror storage buffers (`SAMPLED_TEXTURES_NEEDED + 1`).

## Risks & open questions

- **Sub-pixel highlight shimmer under FSR 2 jitter:** Clamping `alpha_eff >= sqrt(roughness^4 + variance_px)` by screen-space normal variance and `voxel_output_px` widens grazing/distant highlights before they undersample; Phase 3's slow-pan reading verifies zero new fireflies.
- **Self-intersection on `Rich` glossy rays at `[2, 6]` smoothed normals:** Offset the reflection ray origin along the geometric entry face normal `shadow_normal_of(rec, ray.d)` (matching `shade.wgsl::shadow_origin`) and reject `dot(R, nf) <= 0.0` so smoothed normals never trace into their own voxel.

## What this plan does NOT do

- Does not trace multi-sample stochastic rough-cone reflections or add a temporal reflection denoiser (`ADR-0082` keeps zero screen history).
- Does not add solid refractive lenses or volumetric spotlight beams (`docs/backlog-archive.md`).
- Does not implement weather wetness maps (`Plan 0036` reuses `roughness` and `spec_out` when it runs).

## What this removes

- Eliminates the unused-on-GPU state of `Material::roughness` (`materials[id][0].w`) and matte-Lambertian fallback on `.vox` `_metal` imports.

**Knob growth:** `+0` flags, `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: `Material::metallic`, `.materials`, `.vox` `_metal` and analytic GGX skeleton | dev | done (deviations in Notes) |
| 2: Directional `bake::Store` / sky reflection and `Rich` glossy march | dev | done (deviations in Notes) |
| 3: Castle gold/iron and showcase/crystals material tuning and readings | dev | done (deviations in Notes) |
| 4: Owner window on castle mosaics, ironwork and showcase crystals | human | done (approved 2026-12-25; Rich startup pre-warm fix in Phase 5) |
| 5: Re-bless affected goldens and file NFR §2/§3 readings | dev | done (deviations in Notes) |

### Notes

- Owner interior-reflection reference (`2026-12-25`, `@FrostPunchDev` Neushade `https://x.com/FrostPunchDev/status/2136277906972172299`, archived at `~/Work/svet-live-archive/owner-stills/references/ref-neushade-frostpunchdev-2026-12-25-f2.jpg`): (1) gate Phase 2's `Rich` short glossy reflection march on effective Schlick `F_view` above threshold (`roughness <= 0.35`) so smooth non-metals (`metallic == 0.0`, e.g. polished sanctuary/nave floor stone in Phase 3) catch grazing doorway/window bounce, not only `metallic > 0.0` conductors (`ADR-0128`); and (2) include cheap column/coarse key sun/moon visibility (`liquid.wgsl::liquid_key_vis_coarse` pattern) alongside `light_store` and `sky_e` at the reflected hit `(p_r, n_r)` so sunlit floor patches reflect warm direct key irradiance rather than `E_sky`-only shadow.
- Phase 1 deviation (`dev`, `2026-12-25`, inside named crate `svet-render`): also updated `crates/svet-render/src/frame/{output_binds,upscale}.rs` to bind render-res `spec_in` on `composite` / `composite_hdr` and `crates/svet-render/tests/gpu_frame.rs` for the `+8 B/px` `spec` target inventory (`188_925_864 -> 196_298_664 B` at 1280x720).
- Phase 2 deviation (`dev`, `2026-12-25`, inside named crate `svet-render`): bound `sky_e` (`self.sky.irradiance`) at `P_LIGHT` binding 7 (`pass_specs.rs`, `encode_binds.rs`) for `sky_open_by_normal_in` on directional sky reflections and `Rich` reflected hits, and specialized `Profile::Rich` via `override GLOSSY_REFLECT: bool = false` (`P_LIGHT_RICH*` lazy variants in `pass_specs.rs` / `encode.rs` driven by `WaterReflection::FullTrace`, `+0` knobs) so non-Rich light pipelines fold out the reflection march cleanly (`frame/settings.rs` unchanged).
- Phase 3 deviation (`dev`, `2026-12-25`, inside named crates `flythrough` and `svet-assets` material-table sync): updated `apps/flythrough/assets/materials.txt`, `apps/flythrough/src/scene.rs`, and `crates/svet-assets/tests/cpu/materials.rs` (`showcase_rows()`) rather than `apps/flythrough/src/showcase/` geometry so showcase ore and crystal rows stay in sync with `the_material_file_reproduces_the_rust_tables` and `a_table_file_round_trips`.
- Phase 5 deviation (`dev`, `2026-12-25`, inside named crates `svet-render`, `svet-world`, `svet-assets`, `flythrough`): landed owner Run 4's `--profile rich` `P_LIGHT_RICH*` background startup pre-warm inside `Frame::prepare_entities` / `prepare_light_arms` + `GfxPlan` (`+0` `Frame` pub fns, `FRAME_PUB_FNS == 66`) and pre-close audit fixes (`shade.wgsl` cardinal axis snap + `face >= 6u` guard + `LOD_BIT` `shade_voxel_material` + `[0, HDR_MAX]` clamp, `common.wgsl` `f0` clamp, `material.rs` / `materials.rs` / `stage.rs` finite + `-0.0` validation, `device.rs` doc fix); `ADR-0128` acceptance left to fresh-session `architect` close ceremony.

### Close triggers

- **Public API changed:** `svet_world::Material::metallic` (`f32`, default `0.0`), `.materials` `metallic` keyword in `svet-assets` (`+0` `Frame` pub fns, `+0` knobs)
- **Budget readings:** `docs/nfr.md` §2 Lighting (`0.697–3.250 ms <= 4.0 ms` Floor), Post (`1.569–2.043 ms <= 3.0 ms` on `hall`/`nave`/`crossing`, `approach` `-0.002 ms` vs base), Rich forms (`+0.025..+1.396 ms <= 6.0 ms`) and §3 frame-target VRAM (`+4.15 MB` `540p` internal `Targets::spec`, `+0 B` material/mirror) filed on RTX 3080 Laptop
- **Tip check:** `scripts/lane.sh tip` exit 0 at `3f6077f0` (`7/7` sole gate tests + `22/22` `ci-cheap.mjs`); full workspace `gate` `2,413/2,413` pass on lavapipe after post-merge re-bless `80972c3c`
- **Outstanding `human` phases:** none (Phase 4 approved `2026-12-25`)

## Followups
