# Volumetric cloud multiple scattering and inline neural shaders: external sources

An annotated reading note collected 2026-12-25 (updated 2026-12-28) from Charles Grassi's
volumetric cloud neural shader study, Finn Fahrenkrug's (`@FinnFahrenkrug`) Bevy WGSL
implementation, and Kyle McDonald's clean-room WebGL 2 + CUDA `neural-clouds` reconstruction,
evaluated against Clouds 1 ([Plan 0187](../plans/done/0187-volumetric-clouds-cirrus-and-beer-shadow-map.md),
[ADR-0030](../adrs/0030-volumetric-cloud-shell-amortised-march-and-projected-shadow-map.md))
and parked Clouds 2 / water-surface items ([`../backlog/look-and-light.md`](../backlog/look-and-light.md)).
Archived reference media:
`~/Work/svet-live-archive/owner-stills/references/ref-neural-clouds-finnfahrenkrug-2026-12-25{-4up.jpg,.mp4}`.
Numbers reported below are the sources' own on their hardware; `docs/nfr.md` holds ours.

## Sources

- **Grassi, C., "Neural Shaders, Explained With Clouds", blog post, 2026-08-19**
  (`https://charlesgrassi.dev/blog/neural-volumetric-clouds/`). Replaces only the per-step
  `inScatter` evaluation inside a volumetric cloud ray-marcher with a tiny scalar MLP
  (`13 -> 16 -> 16 -> 3`, **512 MACs/step**, weights uploaded as shader constants, plain unrolled
  loops with no vendor cooperative-vector or tensor extension) trained offline in Python against
  a 2,900-spp Monte Carlo path-traced reference:
  - **13 spatial-neighbourhood inputs per step:** `6` mean-density fetches centred on sample
    point `p` and `6` mean-density fetches offset toward the sun at fixed metric radii
    (`6 / 12 / 24 / 48 / 96 / 192 m`, sampled as single trilinear lookups from a pre-baked 3D
    density mip pyramid) plus `cos(view, sun)`.
  - **3 shared-trunk outputs:** `(sun_inscatter, sky_visibility, ground_bounce)` using **Squared
    ReLU** (`max(x, 0)^2`) on hidden and output layers.
  - **0..180 deg sun-azimuth sweep vs 2,900-spp path tracer:** standard 3-octave Wrenninge +
    Henyey-Greenstein multi-scattering swings **10x** across solar azimuth — dropping to
    **`0.208x`** of true brightness at `0 deg` (front-lit, sun behind camera, rendering white
    cumulus flat grey) and overshooting to **`2.173x`** at `180 deg` (looking straight into the
    sun, blowing the dark cloud body into rim glow). The 512-MAC MLP holds **`0.904–1.010x`**
    across 12 of 13 angles (`1.199x` at `180 deg`), cutting RMSE ~4x front-lit (`3.30 -> 0.88`)
    and ~2x elsewhere (`0.60 -> 0.35` at `90 deg`, `2.84 -> 1.38` at `180 deg`) for **`~1.18–1.20x`**
    scalar GPU cost (`~0.6 ms` vs `~0.5 ms` scaled to 1080p on a mobile RTX 4080).
- **Fahrenkrug, F. (`@FinnFahrenkrug`), Bevy WGSL clouds plugin A/B testbed, 2026-12-24**
  (`https://x.com/FinnFahrenkrug/status/2136085100198551807`, digested by `@BeyondTheBoxCN` on
  2026-12-25). Live runtime toggle in Rust/Bevy between texture clouds, classic volumetric
  multi-scatter and Grassi's inline neural cloud shader during an airship fly-through across a
  sunset cumulus canyon.
- **McDonald, K., "Lighting clouds with a tiny network · Neural Clouds", 2026-12**
  (`https://kylemcdonald.github.io/neural-clouds/process/`,
  `https://github.com/kylemcdonald/neural-clouds`). Clean-room WebGL 2 + CUDA reconstruction of a
  periodic `384 x 128 x 384` (`32 m` cell, `12.288 x 4.096 x 12.288 km`, `0.072 m^-1` extinction)
  cumulus flight trained on `280,000` points x `2,048` Woodcock paths (`2,048` max bounces, `4`
  sun elevations):
  - **Compact `mat4`-packed MLP (`12 -> 8 -> 8 -> 2`, `194` floats / `176` MACs in five
    `mat4`/`mat4x2` multiplies, `+2.2%` pass cost `0.702 -> 0.717 ms` at 720p on RTX 5090;
    `2.05 ms` at 1080p when rebuilding moving-sun 3D grids):** takes `2` trilinear 3D fetches per
    occupied step instead of Grassi's `12` — `f0 = (1/(1+tau), T_blur_89m, T_blur_390m, sdf)`,
    `f1 = (rho, y/H, sqrt((1-mu)/2), sun.y)`, and lighting-invariant macro shape
    `f2 = (dot(slope, sun), dot(slope, rd), slope.y, cover)` — outputting decoupled
    `(scattered_sun, scattered_sky_and_sea)` dynamically recoloured across sunset.
  - **Controlled feature vs path-budget ablation (`16,000` holdout points):** `8x` more offline
    paths (`256 -> 2,048`) cut validation MAE by only **`-2.2%`** (`0.2534 -> 0.2477`), and a
    wider `278`-parameter first layer gave **`0%`** (`0.2014 -> 0.2017`), whereas adding the `4`
    macro-shape inputs (`slope` + `cover`) cut MAE by **`-18.7%`** (`0.2477 -> 0.2014`).
  - **Non-neural engineering details (`cloud.glsl`, `blur.glsl`, `bake.py`):** (a) 5 quadratic
    near sun intervals (`0..420 m`, antithetic `u` / `1 - u` pairing) + 1 precomputed far sun-depth
    tail tap at `p + sun * 420 m`; (b) spatial filtering of nonlinear transmittance
    `exp(-0.55 * tau)` rather than `tau` so dense cores never black out adjacent sunlit rims; (c)
    sea-level dual-mip cloud shadow map cutting across both diffuse ocean scatter and low-sun wave
    glints; (d) unified slanted scale-height aerial haze (`(1 - exp(-dz)) / dz`) across sea and
    clouds out to `30 km`; and (e) `64 m` coarse-support gating removing `85%` of isolated `1–8`
    cell Worley fragments (`2,010 -> 298` groups) at unchanged `8.2%` cloud volume.

## What we do not take for Clouds 1 (Plan 0187)

- **Inline 512-MAC MLP per primary cloud step in `cloud_march.wgsl`.** Grassi's 12 metric-radius
  density inputs cost one fetch each only because his isolated cloud is a pre-baked 3D density
  grid with a full mip chain. In [ADR-0030](../adrs/0030-volumetric-cloud-shell-amortised-march-and-projected-shadow-map.md),
  our `1.5–9.0 km` cumulus shell (`17–44 km` horizon rays) composes density procedurally on the
  fly from a `128^3` Perlin-Worley base texture, `32^3` Worley erosion and a height/weather
  remap with **zero world-space 3D density grid**. Evaluating 12 composed spatial radii per step
  without a baked world density cascade would multiply procedural evaluations, and `512` scalar
  MACs/step pushes against `Portable`'s `33.3 ms` budget on `RADV RENOIR` (`docs/nfr.md` §1–§2).
- **Weights-locked droplet optical properties and 2-band sky.** Droplet albedo and phase
  anisotropy are baked into the trained weights, and sky ambient is collapsed to two scalar
  hemispheres rather than reading Svet's dynamic Hillaire `sky_view` and `cloud_sky` LUTs.

## What we take for Svet

1. **Analytic front-lit (`0 deg`) backscatter floor alongside the `180 deg` sunset clamp
   ([Plan 0187](../plans/done/0187-volumetric-clouds-cirrus-and-beer-shadow-map.md) Phase 2):**
   Cloud droplets scatter weakly backward on bounce 1, so virtually all front-lit (`cos(view, sun)`
   near `-1`, sun behind the camera) cumulus brightness comes from high-order multiple scattering
   that 3-octave Wrenninge under-predicts by ~5x (`0.21x`). Pair `cloud_march.wgsl`'s low-angle
   forward HG/Mie clamp (`180 deg` blow-out guard) with a shallow-depth multi-scatter
   backscatter lobe/floor weighted toward front-lit azimuths (`~3` ALU ops, `0` extra texture
   taps) so sunlit cumulus towers read bright white when looking *away* from the sun, not only
   when backlit.
2. **Full `0 / 90 / 180 deg` sun-azimuth sweep in evaluation, not a single sunset angle
   ([Plan 0187](../plans/done/0187-volumetric-clouds-cirrus-and-beer-shadow-map.md) Phases 2 & 4):**
   A single hero sunset angle hides a 10x phase-curve error elsewhere. Log cumulus luminance
   across front-lit (`0 deg`), side-lit (`90 deg`) and backlit (`180 deg`) views in Phase 2's
   exploration reading table and inspect both front-lit and backlit cumulus in Phase 4's window.
3. **Post-`0187` non-neural upgrades surfaced by McDonald's shaders (`Clouds 2` & water polish,
   [`../backlog/look-and-light.md`](../backlog/look-and-light.md)):**
   - **Near (`0..~550 m`) + `cloud_bsm` far sun optical-depth tail in `cloud_march.wgsl`:**
     `cloud_bsm` already runs before `cloud_march`, yet `cloud_march` stops its 5-step sun march
     at `~1.58 km` without binding `Group::CloudsBsm`. Tightening the 5 local steps to `0..~550 m`
     and adding `-ln(cloud_bsm_transmittance(p_m + key_dir * 550.0))` gives both crisper close
     lobe cavities and `8 km` cloud-bank-on-cloud-tower sunset shadows for `1` bilinear 2D tap
     (`+0` `SAMPLED_TEXTURES_NEEDED`). Antithetic `(u, 1 - u)` pairing is available whenever a
     jittered stratified interval needs linear-gradient variance cancellation.
   - **World-space `cloud_bsm` shadows on `liquid.wgsl` body scatter and sun-glint tracks:**
     Swap `liquid`'s unused `@group(1) @binding(1)` (`cloud_frame`) to `cloud_bsm` (`+0` texture
     limit growth) so moving cloud shadows attenuate ocean/lake `kv_surf` in-scatter, deep beds,
     and specular wave-glint paths with true world-space parallax.
   - **Unified `sky_aerial` haze on distant clouds:** Drive distant cloud aerial perspective at
     reconstructed `out_depth` (`mean_t_m`) from `sky_aerial` rather than `cloud_march.wgsl`'s
     hardcoded `0.000032 m^-1` fade and downward `up_gate` (`d.z < -0.08`), keeping `4–20 km`
     valley cloud seas coupled to `Plan 0202` mountain/ocean skirts under every `sky.haze`.
   - **Coarse-mip fringe support & close-flythrough core extinction:** Reuse `cloud_density_lod`'s
     existing coarse-mip pre-check (`c_shape - shape_erode`) to damp detached Worley "confetti"
     wisps (`0` extra taps) and test `0.065–0.075 m^-1` peak core extinction (up from `0.04 m^-1`)
     when flying inside ridge-wrapping clouds.
4. **Rules parked for any future WGSL volumetric MLP or macro-cascade estimator (`Clouds 2`):**
   - **Keep bounce 1 analytic; estimate only the `>= 2`-bounce `(sun, sky)` residual:** Analytic
     HG + Beer-Lambert solves the sharp `180 deg` forward spike, while decoupling `(sun, sky)`
     outputs (with a `2x` training-loss weight on the shadow-dominant `sky` channel per McDonald)
     lets Hillaire `key_l` and `E_sky` recolour clouds dynamically across time of day.
   - **Macro `(slope, cover)` + pre-blurred *transmittance* beats 12-tap density mips:** Filter
     nonlinear transmittance `exp(-k * tau)` before spatial averaging — never raw `tau` — so dense
     cores do not black out adjacent sunlit rims, and pack any residual network as `mat4` vector
     FMAs (`12 -> 8 -> 8 -> 2`, `176` MACs, `2` macro taps) or an analytic `slope`-weighted rim
     term rather than `12` per-step density fetches.
   - **Squared ReLU (`max(x, 0)^2`) on hidden layers and linear targets:** Piecewise-flat hidden
     activations (`ReLU` in McDonald's `network.glsl`, `Leaky ReLU`) create $C^0$ Mach-band
     creases across ray integrals, while concave target transforms (`cbrt`, `sqrt`, `log`) on
     noisy Monte Carlo estimates bias predictions downward via Jensen's inequality; keep Squared
     ReLU ($C^1$ for one `mul`) on raw linear radiance sampled near camera-visible cloud boundaries.
