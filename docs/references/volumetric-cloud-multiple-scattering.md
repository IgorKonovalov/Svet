# Volumetric cloud multiple scattering and inline neural shaders: external sources

An annotated reading note collected 2026-12-25 from Charles Grassi's volumetric cloud neural
shader study and Finn Fahrenkrug's (`@FinnFahrenkrug`) Bevy WGSL implementation, evaluated
against Clouds 1 ([Plan 0187](../plans/done/0187-volumetric-clouds-cirrus-and-beer-shadow-map.md),
[ADR-0030](../adrs/0030-volumetric-cloud-shell-amortised-march-and-projected-shadow-map.md))
and parked Clouds 2 ideas ([`../backlog/look-and-light.md`](../backlog/look-and-light.md)).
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
3. **Three hard rules parked for any future WGSL volumetric MLP (`Clouds 2` or subsurface media):**
   - **Keep bounce 1 analytic; train only the `>= 2`-bounce residual:** Analytic HG + Beer-Lambert
     already solves the sharp `180 deg` forward single-scatter spike exactly, whereas forcing a
     tiny MLP to fit both the spike and diffuse multi-bounce causes the `1.20x` forward overshoot.
   - **Squared ReLU (`max(x, 0)^2`), never ReLU or Leaky ReLU:** Piecewise-flat activations
     (`ReLU` and `Leaky ReLU` alike) produce visible shell-shaped Mach-band creases when a ray
     integrates across activation boundaries in a continuous 3D field; squaring makes the field
     $C^1$-smooth for one `mul` per hidden unit.
   - **Fit raw linear radiance, never `cbrt`/`log` transforms of noisy Monte Carlo targets:**
     Applying a concave transform (`cbrt`) to noisy path-traced targets biases the learned mean
     downward via Jensen's inequality (losing ~50 % of total rendered cloud brightness even after
     cubing the network output), and sample training points along **camera first-hit depths**
     rather than uniformly inside deep unseen cloud interiors (`0.34 -> 0.70` visible-region
     correlation at identical network size).
