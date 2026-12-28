# ADR-0131: Metric translucent optical density and baked 6-face chromatic sky tint

> **Status:** accepted
> **Date:** 2026-12-20
> **Related plan(s):** [Plan 0176](../plans/done/0176-five-centimetre-world-readiness-and-chromatic-sky-bleed.md), [Plan 0179](../plans/done/0179-notre-dame-stained-glass-bespoke-sculptures-and-tour.md)

## Context

Under [ADR-0121](0121-translucent-glass-transmits-coloured-daylight-and-reflects-sky-and-store-light.md) ([Plan 0155](../plans/done/0155-castle-daylight-glass-haze-shafts-and-interior-light.md)), direct sunlight projects full RGB transmittance `T(L) = prod glass_tint(albedo, opacity)^seg` through `MaterialFlags::TRANSLUCENT` panes onto interior floors and shadowed haze shafts, while diffuse sky rays attenuate `bake::Store`'s scalar sky visibility (`VIS_WORD`) by `luminance(T(L))`.

Two structural limitations appear as soon as a scene either halves `World::voxel_size` from `0.10 m` to `0.05 m` (`5 cm` voxels) or illuminates interior stone through sunless stained glass (such as Notre-Dame's North Rose Window or overcast clerestories):
1. **Voxel-counted optical thickness:** `translucent_march` (`hit.wgsl`) and shadow `tlookup` walks raise `glass_tint` to raw voxel path length `seg` and stop at `params.translucent_layers` voxels (`4` on `Floor`+, `2` on `Portable`). Halving `voxel_size` to `0.05 m` doubles `seg` across the same `10 cm` physical pane (squaring `T(L)` and over-darkening every channel) while halving the thickness cap from `40 cm` to `20 cm`.
2. **Achromatic diffuse sky through stained glass:** Because `VIS_WORD` (`r[7..9]` in `BRICK_WORDS = 11`) stores one scalar `u8` open-sky visibility per face, `store_read.wgsl::sky_baked_term` multiplies scalar `vis` by the open sky's neutral/blue hemisphere `sky_open_by_normal(n)`. Sunless ruby, cobalt or violet stained glass dims nearby stone reveals in grey rather than bleeding transmitted sky colour onto adjacent vaults and piers.

Meanwhile, [ADR-0122](0122-direct-sun-shadows-are-a-unified-3d-hierarchical-walk-with-sun-invariant-prefiltered-normals.md) ([Plan 0156](../plans/done/0156-unified-3d-sun-walk-and-static-normals.md)) replaced baked key-light visibilities with a stateless 3D sun walk, leaving `KEY_WORD` (`r[9..11]`, `64` bits per cell in `BRICK_WORDS = 11`) unread by the render passes except for `6` `DIG_HELD` bits on provisional dig blocks (`r[VIS_WORD + 1]` already has `12` free bits `20..31`).

## Decision

We normalize `TRANSLUCENT` optical density to physical decimetres (`World::DEFAULT_VOXEL_SIZE = 0.10 m`) and repurpose `bake::Store`'s retired `KEY_WORD` pair (`r[9..11]`) as a 6-face time-invariant chromatic sky-tint tail (`TINT_WORD`) without growing `BRICK_WORDS` (`11`):

- **Metric Beer-Lambert thickness:** `glass_tint(albedo, opacity)` defines per-decimetre (`0.10 m`) RGB transmittance. Primary, key, sky and bake `tlookup` walks scale every voxel segment exponent by `seg * (voxel_size / 0.10)` and scale the voxel march cap `translucent_layers` by `0.10 / voxel_size`. At `0.10 m` (`10 cm`), `0.10 / 0.10 == 1.0` in IEEE-754 `f32`, leaving all `10 cm` scenes bit-identical; at `0.05 m`, `10 cm` (`2` voxels) produces the exact same RGB transmittance and `40 cm` `Floor` cap.
- **Baked 6-face chromatic sky tint in `TINT_WORD` (`r[9..11]`):** Move the `6` `DIG_HELD` bits into bits `20..25` of `r[VIS_WORD + 1]` and delete the dead `ADR-0079` key-bake queue (`bake/queue/keys.rs`, `FACE_KEY_ONLY`, `KEY_BAKE_RAYS`). In `bake.wgsl`, open sky rays accumulate RGB `sky_rgb` (`(1, 1, 1)` when `!walk.saw_translucent`, else metric `T(L)`). For each face `f`, `VIS_WORD` stores `m_f = max(T_sky.r, T_sky.g, T_sky.b)` in `u8`, and when any ray of the cell crossed `TRANSLUCENT` glass, `TINT_WORD` sets `SKY_TINT_BAKED` (bit `31` of `r[10]`) and packs `6` normalized `10-bit` (`R3G4B3`) chromaticities `T_sky(f) / m_f` (`3` faces per `u32`, `30` bits used per word, zero cross-word straddling; `0` on unglazed bricks).
- **Zero-ray read and `ADR-0108` fade:** When `SKY_TINT_BAKED` is set, `store_read.wgsl::sky_baked_term` decodes `vis_f * tint_f` per face (interpolating `tint_f` across `ADR-0108` landing fades) and multiplies component-wise by `sky_open_by_normal(n)`. Unglazed records (`SKY_TINT_BAKED == 0`) branch past `TINT_WORD` and evaluate scalar `vis_f` unchanged.

## Consequences

### Positive
- Sunless and overcast stained glass (such as a north-facing rose window) tints nearby interior stone reveals, piers and vaults with time-invariant directional RGB sky bleed across the entire day/twilight cycle at `0` extra per-frame rays.
- `+0 B` `bake::Store` record or parent-table growth (`BRICK_WORDS` stays `11`), `+0 B` frame targets, `+0` settings knobs, and net code removal (`~500+` lines of dead `ADR-0079` key-bake machinery retired).
- Physical glass transmittance per centimetre matches across `10 cm` and `5 cm` worlds while leaving `10 cm` baselines bit-identical.

### Negative
- Before a covered face's first coarse `bake::Store` block lands (`< 1 s` in view), live 1-spp `pair_step` sky rays remain scalar neutral visibility and cross-fade smoothly into chromatic sky bleed via `ADR-0108` when the block lands.
- Per-face normalized sky chromaticity is quantized to `R3G4B3` (`8 x 16 x 8` ratios times `256` `VIS_WORD` amplitude steps), sufficient for smooth diffuse sky bleed though coarser than `rgb9e5`.

## Alternatives considered

### Alternative A: Widen live `vis_out` and `pair_out` to full-RGB screen-space sky history
Trace RGB `T(L)` on live per-pixel sky rays and widen `vis_out` / `pair_out` (`prev_pair_in`) to dual `rgba16float` RGB sky-visibility history buffers. Rejected because it adds `+4.1..16.6 MB` of render-resolution targets, reintroduces 1-spp chromatic fireflies inside dark interiors ([ADR-0076](0076-light-stability-rules-world-history-per-source-a-fade-per-transition-and-a-ratcheted-pop-counter.md), [ADR-0082](0082-the-light-pass-keeps-no-screen-history-by-default-and-reads-smooth-sources-to-the-mid-range.md)), and offers no baked world-space answer once `sky_baked` stops casting live sky rays.

### Alternative B: Widen `BRICK_WORDS` from `11` to `17` with six `rgb9e5` sky words
Append six `32-bit` `rgb9e5` directional sky-transmittance words to every cell record, summary and parent entry. Rejected because passive glass transmittance lies in `[0, 1]^3` (needing zero HDR exponent) and widening every record inflates `bake::Store` and parent-table memory by `+54.5 %` even on `99 %` unglazed outdoor and cave chunks.

## Outcome

**Accepted 2026-12-21 (Plan 0176 close):**

- **Metric optical density and `5 cm` parity (`93cdf43b`, `4a303427`):** `Params::voxel_size` replaces unused `_pad_face` (`+0 B`); `glass_dm_per_voxel()` and `glass_path_cap()` normalize `TRANSLUCENT` transmittance across `hit.wgsl`, `walk.wgsl`, `sky_light.wgsl`, `light.wgsl` and `bake.wgsl` (`<= 1/255` agreement between `0.05 m` and `0.10 m` worlds, `0.0000 %` pixel drift on unglazed `0.10 m` goldens).
- **Baked 6-face chromatic sky tint and coplanar RGB smoothing (`1a151bdc`, `1504ec7d`, `416fd58e`):** Retired `ADR-0079` `bake/queue/keys.rs` / `KEY_WORD` / `FACE_KEY_ONLY` / `KEY_BAKE_RAYS`, moved `DIG_HELD` to `r[VIS_WORD + 1]` bits `20..25`, and packed 6-face `R3G4B3` tints into `TINT_WORD` (`r[9..11]`, `SKY_TINT_BAKED = 1 << 31`, `BRICK_WORDS == 11` unchanged, `JOB_BYTES 48 -> 32 B`, `+0 B` frame targets, `+0` knobs). During Plan 0176 Phase 4, raw per-brick single-pane rays under multi-colored lancet mosaics showed brick-scale chromatic polka-dots and coarse dark patches; `crates/svet-render/src/bake/smooth.rs` added coplanar intensity-gated 3-channel RGB sky smoothing (`4` near / `5` coarse passes in `sqrt((r+g+b)/3)` space) scoped strictly to tinted surfaces and their continuous coplanar components while keeping unglazed exterior surfaces bit-identical (`SKY_TINT_BAKED == 0`).
- **Measured frame cost and LOC (`f4ac304d -> f2a4086d`, `c59e2b04 -> 3dcbddbc`):** On RTX 3080 Laptop (`1920 x 1080`, `--settle-far`, ABBA loaded: indicative), Floor `gpu:light` reads `1.103 ms` castle nave / `1.554 ms` forest (`<= 4.0 ms`), Denoise (`temporal + atrous`) reads `1.099` / `1.070 ms` (`<= 2.0 ms`, `temporal` `+0.018..+0.064 ms`), `gpu:bake` p50 reads `0.990–0.999 ms` (`<= 1.0 ms`), and Rich GPU sum reads `7.803` / `10.407 ms` (`<= 16.6 ms`); RADV RENOIR `Portable` 720p re-read is owed in the post-merge night batch. Workspace functional LOC moved `+223` (`179,317 -> 179,540`: `+130` Rust code, `+93` WGSL) rather than the `~500+` net removal projected above: Phase 3's KeyFar retirement cut `-135` LOC (`svet-render` Rust code `-49` net even after `bake/smooth.rs`), offset by Phase 1's cross-crate `voxel_size` scaling (`flythrough` `+113`, `svet-sim` `+58`, `svet-runtime` `+8`).
