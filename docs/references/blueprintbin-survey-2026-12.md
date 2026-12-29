# Blueprint Bin mechanism survey (2026-12-25)

Clean-room mechanism, derived-cost and failure-mode notes distilled on 2026-12-25 from the CC BY 4.0
engineering guides in **Blueprint Bin** (`https://github.com/portons/blueprintbin`), mapped to open
Svet plans and parked backlog items. No upstream source code was copied; where an upstream
repository carries a copyleft or unspecified licence (`GPL-3.0`, `AGPL-3.0`, `null`), only the
published mathematical and data-flow guide was read. Numbers below are the guides' own derived or
observed figures on their target scenes; `docs/nfr.md` holds Svet's budgets.

Cross-linked domain notes also added to [`voxel-optimizations.md`](voxel-optimizations.md) and
[`weather-and-storm-systems.md`](weather-and-storm-systems.md).

---

## 1. Glossy reflection denoising and lighting-change detection

Informs [Plan 0173](../plans/done/0173-opaque-metallic-and-ggx-specular-shading.md)
([ADR-0128](../adrs/0128-opaque-metallic-and-ggx-specular-shading-use-a-dedicated-light-pass-specular-target-and-rich-glossy-reflection-march.md))
and future reactive denoiser/upscaler masks ([`../backlog/look-and-light.md`](../backlog/look-and-light.md)).

### Dual surface-vs-virtual-hit reflection reprojection (`EmbarkStudios/kajiya`, `9fdec0f074f9`, Apache-2.0)

- **Mechanism:** Reflected highlights move at the virtual reflected depth, not with the receiver
  surface. Alongside direct surface motion reprojection, `temporal_filter.hlsl` builds a virtual
  hit-point proxy `p_virtual = view_origin + view_dir * min(hit_t, 1000.0)` and transforms it into
  previous clip space. Both candidates are scored on bounds validity, roughness, view-angle
  similarity and distance to local `3 x 3` colour moments (weighted by `2^(-200 * |dz / z|)`), with
  effective sample count capped at `16`.
- **Out-of-history spatial cleanup:** The spatial cleanup pass (`2..8` taps weighted by `max(0, dot(n0, n1))^3`
  and `2^(-50 * depth_err)`) writes to a separate resolve target rather than feeding back into the
  temporal history buffer, preventing compounding blur across stationary frames.
- **Derived cost & traps:** Two `RGBA16F` 1080p histories cost `~31.6 MiB` (Svet's `540p` internal
  render resolution is `1/4` of that, `~7.9 MiB` if ever needed; Plan 0173 Phase 2 keeps `Rich`'s
  single glossy ray deterministic so static cameras drift `0 px` without a reflection history).
  Main failure mode: sliding a bright reflected emitter behind a dark receiver edge leaves a ghost
  trail when only surface motion vectors are used.

### Block-mean luminance memory for lighting-change detection (`pmndrs/upscaler`, `eb9324936b0b`, licence unspecified — guide only)

- **Mechanism:** A half-resolution compute pass (`8 x 8` workgroup, one thread per `2 x 2` render
  quad) compares current `C` and jitter-compensated reprojected `P` block means over `4 x 4` and
  `8 x 8` tiles, damped by a local contrast floor `f = floor + 0.35 * cv` (`floor = 0.08` at
  `4 x 4`, `0.04` at `8 x 8`, `cv = std / mean`). To stop recurring sub-pixel jitter flicker on
  stationary high-contrast edges from masquerading as a lighting jump, each still block keeps an
  8-slot ring of recent `f16` pre-exposure-stripped block means (`4 x u32` per block): if the new
  mean lies inside the remembered `[lo, hi]` range and its step from the newest slot is `<= 1.5 * F`
  (`F` = largest adjacent step in the ring), the change response `M` is clamped down.
- **Derived cost & traps:** `32` texture loads per `2 x 2` quad thread, `1,280 B` workgroup shared
  memory, `~6.2 MiB` ping-ponged memory texture at 1080p. Common bugs: wrong jitter-delta sign
  lights up every still edge; forgetting to divide out auto-exposure gain `K` triggers false full-screen
  resets during exposure ramps.

---

## 2. Local participating media and volumetric fire plumes

Informs [Plan 0180](../plans/done/0180-temporal-froxel-volumetrics-valley-fog-and-shafts.md) and
[Plan 0181](../plans/done/0181-volumetric-fire-plumes-and-editor-media-placement.md)
([ADR-0133](../adrs/0133-local-participating-media-use-a-temporal-world-meter-froxel-volume-with-bounded-game-writable-emitters.md)).

### Exponential froxel slice pitfalls (`Onyro/onyro-tools`, `62c0fc01f383`, MIT)

- **Mechanism:** View-aligned `160 x 90 x 64` froxel grid (`z_k = n * (f / n)^(k / Z)`, `n = 0.3 m`)
  with oriented indoor room boxes (`1 - smoothstep(h - 0.15, h, |local_coord|)` per axis so soft
  fade stays strictly inside walls) and front-to-back column integration storing `(L.rgb, 1 - T)` at
  each slice's far edge.
- **Traps to guard against in `froxel.wgsl`:**
  1. **Off-axis corner thinning:** Slice thickness along the view ray is `ds = (z_{k+1} - z_k) * |d| / (-d.z)`,
     not axial `z_{k+1} - z_k`; omitting the ray-obliqueness factor visibly thins fog toward screen
     corners on wide FOVs.
  2. **Low-extinction divisor bias:** Recovering source radiance as `L_i = scatter / max(sigma_t, 1e-5)`
     dims optically thin media when `sigma_t < 1e-5`; accumulate pre-multiplied `scatter * ds` directly
     when `sigma_t * ds` is small (`(1 - exp(-x)) / x -> 1 - 0.5 x`).
  3. **Amortised Z-slice swimming:** Updating subsets of Z-slices across frames without snapshotting
     the camera matrix for the cycle causes mist to swim during pans (Plan 0180 avoids this via
     full-grid world-meter temporal reprojection).

### Volumetric fire cost cliff vs stateless analytic port boxes (`opencodepers/openember`, `12dd07b3130d`, MIT vs `maxliebscher/FireyJS`, `663da65e58c1`, MIT)

- **Why full 3D shadow/rim sub-marches miss game budgets (`OpenEmber`):** Marching `160` primary
  steps over `128^3` density/temperature volumes with `40` short-shadow, `5` long-shadow and `10`
  rim taps costs **`57` filtered 3D reads per contributing step** (`9,120` reads/pixel worst-case),
  useful only as an offline look reference. Two cheap ideas from `OpenEmber` *do* transfer to
  Plan 0181:
  - **Thin-edge erosion weighting:** Erode primarily where density is low
    (`thin = 1 - smoothstep(0.05, 0.55, rho)`), leaving dense core tongues solid while breaking up
    outer wisps, and skip detail erosion on secondary self-extinction taps.
  - **Peak-channel highlight shoulder:** After blackbody RGB lookup (`0` at `<= 700 K`, orange-red
    `1000..1300 K`, yellow-white `2200..3000 K`), compress peaks above `1.2` via
    `r = 1.2 + (p - 1.2) / (1 + 0.25 * (p - 1.2))` (`rgb *= r / p`) before composite so hot cores
    keep hue instead of clipping flat white.
- **Stateless buoyant advection and thin reaction sheets (`FireyJS`):**
  - **Inverse kinematic travel age:** Instead of stepping a 3D fluid grid, a height `y` under
    constant upward acceleration `y = v_0 a + 0.5 g a^2` (`0.73 a + 1.25 a^2` in FireyJS) inverts in
    closed form to travel age `a(y) = 0.4 * (sqrt(0.5329 + 5 y) - 0.73)`, evaluating turbulence and
    emitter surges at birth time `t_born = t_now - a(y)`. Time seeks, rewinds and `ADR-0076` rest
    checks are deterministic with zero simulation state, and power `P` naturally shortens weak
    flames via `v = clamp(h / (0.32 + 0.68 * sqrt(P)), 0, 1.3)`.
  - **Sub-step reaction-sheet integral:** Evaluating a thin flame front `f(p) = 0` at coarse froxel
    or ray steps produces concentric beading when zero-crossings fall between samples. Integrating
    `(1 + f^2 / b^2)^(-3/2)` analytically across a linear segment `[f_0, f_1]` with half-width `b`
    via `F(f) = f / sqrt(f^2 + b^2)` and `sheet = b * |F(f_1) - F(f_0)| / max(|f_1 - f_0|, eps)`
    captures inter-sample flame sheets without raising step count.

---

## 3. Seeded organ-isolated trees, branch collars and coral crowns

Informs [Plan 0188](../plans/done/0188-whorled-conifer-grammar-and-trunk-collars.md) and
[Plan 0183](../plans/done/0183-tropical-atoll-coral-lagoon-and-open-ocean.md).

### Salted per-organ RNG isolation (`SamG-Coder/hearth-and-levy`, `4f5f70ded263`, MIT)

- **Mechanism:** Rather than drawing wood, whorls, extra buds and foliage sequentially from one
  `Rng` stream, each stage hashes a salted stateless key (`wood = seed`, `foliage = seed + 893`,
  `conifer_storeys = seed + 2639`, `bark_accents = seed + 80731`, per-fork extra shoots
  `seed + 104729 * (branch + 1) + 4441 * (fork + 1)`).
- **What we take for `svet_world::grow` (Plan 0188):** Tuning `Tips::Pads` needle density, `WoodDetail`
  scar frequency or lateral twiglet counts must **never** consume variates from the leader/whorl
  skeleton stream; test density/detail isolation explicitly by asserting `Skeleton::hash` is
  unchanged when `WoodDetail` or tip settings vary. Also note its conifer-storey rule: pulling
  branch attachment `t` only partway (`~20 %`..`80 %`) toward exact whorl planes prevents unnatural
  machine-lathed bare rings on wind-bent trunks.

### Collar exit-angle scaling and limb-steered bark ribs (`koerye/foliage-mass-prototype`, `b8f8d3c2c2e2`, licence unspecified — guide only)

- **Mechanism:** A cylindrical branch of radius `r` exiting a trunk of radius `R` at unit direction
  `d` against trunk tangent `T` (`exit_dot = |dot(d, T)|`) intersects the trunk over an elongated
  vertical footprint proportional to `r / max(0.60, sqrt(1 - exit_dot^2))`, not `r` alone, and
  skips distinct collar geometry when `r < 0.20 * R` or `exit_dot > 0.80` (near-parallel leader
  continuations). On sculpted trunks, vertical bark ribs (`theta(t)`) steer smoothly toward major
  branch sockets (`r >= 0.28 * R`) over `[t_s - 0.32, t_s + 0.16]` and split around the collar.
- **What we take for voxel `WoodDetail` (Plan 0188):** Scale `WoodDetail`'s integer collar flare
  axial reach by `1 / sin(exit_angle)` (clamped) and gate collars off on tiny twiglets (`r << R`) or
  steep leader forks (`angle <= 30 deg`, matching Plan 0188 Phase 1's done-when).

### Shared analytic crown-surface coral branching (`Onyro/onyro-tools`, `a8ab47db1369`, MIT)

- **Mechanism:** Multi-leader table/brain/corymbose corals evaluate one lumpy cellular-folded upper
  crown surface `X(s, a, h)` (`s in [0, 1]` radial fraction, `a` azimuth, `h in [-1, 1]`
  underside-to-top thickness). Both the crown shell and the recursive binary branch-fan endpoints
  `dest(u, n) = X(s, a, -0.30 * sqrt(1 - s^2))` call the exact same pure function `X` with stateless
  `(seed, node_key)` hashes, so every forked carbonate branch tip lands cleanly inside the underside
  of the polyp table with **zero collision or space-colonisation search**.
- **What we take for `apps/atoll` (Plan 0183 Phase 2):** Directly applicable in fixed point for
  `apps/atoll/src/corals.rs` table corals: rasterise the undulating plate from `X` and march integer
  quadratic Bezier branch struts from the basal holdfast directly to deterministic underside `(s, a)`
  anchors on the same plate function.

---

## 4. Water caustics, zero-readback wave buoyancy, lake budgets and granular soil

Informs [Plan 0184](../plans/done/0184-water-buoyancy-hydrodynamic-drag-and-shallow-water-waves.md)
([ADR-0135](../adrs/0135-fixed-point-sub-box-buoyancy-and-toroidal-shallow-water-waves.md)),
`Water 2` ([`../backlog/look-and-light.md`](../backlog/look-and-light.md)), offline/region drainage
([`../backlog/world-and-streaming.md`](../backlog/world-and-streaming.md)) and chunk-scale cellular
dynamics ([ADR-0094](../adrs/0094-chunk-scale-dynamics-are-a-seeded-cellular-step-over-active-bricks-one-logged-op-a-tick.md)).

### Size-filtered long-wave CPU buoyancy & Jacobian caustics (`ivanfioravanti/open-water-webgpu`, `71bd9234e783`, licence unspecified — guide only)

- **Hull-filtered wave modes (`buoyancy`):** Short chop (`lambda < 3.5 m`) averages out across a
  hull and lives only on the GPU; CPU rigid bodies evaluate only the coarse wave modes weighted by
  a hull-radius low-pass `a_eff = a / (1 + (k * radius)^2)` (`k` = wavenumber, `radius` = body
  footprint), yielding exact phase lock with rendered swells at **zero GPU readback** and preserving
  cross-platform integer/fixed-point determinism when evaluated through Svet's fixed-point trig
  tables (Plan 0184).
- **Energy-conserving refracted-grid caustics (`water-surface-effects`, for `Water 2`):** Warping a
  `256^2` sunlight grid by the horizontal refraction offset `(refract(sun, n_wave) - refract(sun, n_flat)) * depth`
  from blurred wave-slope mips and additively blending the Jacobian area ratio
  `|det(d(src_px)/dx, d(src_px)/dy)|` (clamped to `7x`, `1/6`-patch guard band for seamless tiling)
  guarantees patch-mean irradiance stays `1.0` (`< 5 %` drift) while folded wave crests naturally
  sum into sharp bright caustic lines.

### Runoff-vs-evaporation closed/spilling lake rule (`dunkean/magna-urbis`, `773ea757bc6a`, AGPL-3.0 — guide only)

- **Mechanism:** After priority-flood depression routing (`O(N)` via 11-bit radix passes on bounded
  region grids), each depression compares upstream annual inflow `Q = sum(runoff * cell_area)` against
  full-sill open-water evaporation `E = sill_area * evap(z_sill)`:
  - `Q > E`: **spilling (open) lake** filled to `z_sill`, passing residual outflow fraction `1 - E / Q`
    into the downstream river channel.
  - `Q <= E`: **endorheic (closed) basin** grown cardinally upward from the pit floor only until
    surface evaporation matches `Q` (or rejected as a dry depression if shallower/smaller than minimum
    depth/area gates, passing `100 %` of `Q` downstream and re-settling in `<= 4` passes).
- **Fit for Svet:** Global priority-flood breaks streaming rule 1
  ([`procedural-terrain-and-vegetation.md`](procedural-terrain-and-vegetation.md)), so it stays out of
  unbounded `1 km` pull generation, but the `Q vs E` open-vs-closed water balance is a compact rule
  for bounded region basins (`ADR-0110`) or consumer world-map precomputation.

### Source-anchored repose and two-axis needle prevention (`tr-nc/re-flora`, `ec5e76d52d75`, GPL-3.0 — guide only)

- **Mechanism & traps for cellular granular repose (`ADR-0094`):**
  1. **Measure slope from the slide's source anchor, not hop-by-hop:** Testing height drop against
     only the immediate 8-neighbour (`dividing diagonal drops by sqrt(2)`, or integer `181 / 128`)
     quantises slopes into axis/diagonal facets and builds square or diamond pyramids; anchoring
     grade against straight-line Euclidean distance from the grain's drop/detach column produces
     round cones.
  2. **Cave-safe local air intervals:** Track `(floor_z, ceiling_z)` of the local air span containing
     the grain rather than a global column top `z`, or loose material teleports onto cave roofs.
  3. **Two-axis shoulder base predicate:** Before resting a granular voxel atop another granular
     voxel, require solid support on at least one `X` neighbour *and* at least one `Y` (horizontal)
     neighbour in the layer below; otherwise single-axis ledges grow 1-voxel-thick vertical needles.
