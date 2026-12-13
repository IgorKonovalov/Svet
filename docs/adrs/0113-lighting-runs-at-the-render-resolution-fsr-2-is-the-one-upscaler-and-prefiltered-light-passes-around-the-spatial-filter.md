# ADR-0113: Lighting runs at the render resolution: FSR 2 is the one upscaler, and prefiltered light passes around the spatial filter

> **Status:** accepted 2026-12-13 (Plan 0136's close), with an Outcome
> **Date:** 2026-12-09
> **Related plan(s):** [Plan 0136](../plans/done/0136-full-resolution-lighting-and-the-filter-cut.md);
> the readings are Plan 0033's (`docs/plans/logs/0033.md`, "Brief 7f", "Brief 7g re-read")

## Context

The light, gradient, temporal and a-trous passes run on a grid of half the render resolution on
each edge (`LightingResolution::Half`, the default of every profile). A lighting pixel is the
hit record of one pixel of each 2 x 2; the composite hands its light to the four render pixels
by `bilinear * (n . n')^32 * exp(-plane distance)` (`composite.wgsl` `lit_at`), and the a-trous
filter weighs its taps by `(n . n')^128 * exp(-plane)` a pass earlier (`atrous.wgsl`
`edge_weight`). FSR 2 then upscales the render resolution to the output. So the frame has two
upscalers in a row, and the first is ours: an edge-stopped bilinear with no history.

Plan 0033 spent briefs 7c to 7g on the far field's flicker and white dots. Its readings on the
RTX 3080 Laptop (High, ruins, 2000 x 1098) name the lighting grid, not the far store:

- **At rest** the changed share (near / band / far, %) reads 2.29 / 5.52 / 3.01 as built,
  1.30 / 3.61 / 1.79 with lighting at full resolution, 0.42 / 1.91 / 0.77 with the filter off
  too. Of the far's share over its held control the upsample alone carries 42 %, the filter
  6 %, both 77 %. The near and the middle band fall by the same switches: the flicker the owner
  saw at middle distance in window 0033i has the same carrier.
- **The dots** are one jittered record of a 2 x 2 landing on a lit lip, handed whole to the one
  or two pixels whose normal agrees: the edge stops, tuned where a voxel is wider than a
  pixel, are an unfiltered selector applied to a prefiltered input (ADR-0112's store).
- **In motion** full resolution and no filter each raise the plain changed share: a sharper
  picture changes more a frame.

The owner, 2026-12-09: "we have way too many problems due to running half lighting resolution".
The half tier exists for cost: it was "the only tier under the lighting line on the dev box"
when the light pass traced every term per pixel. Since ADR-0043, ADR-0046, ADR-0079 and
ADR-0112 most of a pixel's light is a stored mean read at the hit, which costs a read, not a
ray, and has no per-pixel noise for a filter to remove.

This is a decision because it reverses a standing ruling (Plan 0033 answer 11, ruling 2: half
at High, "what is better for performance is right") and spends frame time on the gate profile.

## Decision

1. **The lighting grid is the render grid, in every profile.** `LightingResolution`, the
   downsample pass, the composite's four-tap hand-off and its normal-power weights leave. The
   composite reads the lighting texel of its own pixel.
2. **A profile's render scale is its one resolution lever.** FSR 2 is the only upscaler
   (CLAUDE.md already says so; the half tier was a second one). A profile that cannot pay for
   full-resolution lighting at its scale lowers the scale, and FSR 2 reconstructs geometry and
   light together from jittered full-rate samples with its history. Floor's scale is set from
   Plan 0136 Phase 1's reading and the owner's window.
3. **Light that is read from a prefiltered store passes around the spatial filter**, as a cube
   face's baked emissive part has since ADR-0043. A far record (its key from ADR-0112's store,
   its sky term from the column store) is neither filtered nor a tap. The filter and the
   temporal means stay where a pixel's light is a per-pixel sample: the near key's shadow ray
   toward a point of the sun's disc, a sky ray where no fresh record answers, the list lights'
   and the lamp's shadow rays, a fallback hit's emissive part, an entity hit.

## Alternatives considered

- **Keep the half tier as a per-profile setting (full at High, half at Floor).** No frame cost
  at the gate. Rejected: Floor is the profile a consumer ships, so the flicker and the dots stay
  where they matter; both paths, the upsample and its weights stay in the tree and every light
  change is tested on two grids.
- **Fix the half tier's filters for prefiltered inputs** (Plan 0033 brief 7g (ii): between two
  far records weigh by position alone, the plane distance in footprints). Cheapest. Rejected by
  the owner (Plan 0033 answer 21): it treats the far pairs only, leaves the near's and the
  band's flicker, and adds a second weighting rule to both filters.
- **Two grids by term: stored light at the render resolution, traced light at half, upsampled.**
  The cheapest form that is sharp where it can be. Rejected for now: it keeps the upsample for
  the traced part, where the edge stops fail the same way at thin geometry, and adds a second
  set of targets and a split composite. It is the fallback if Floor cannot pay at any scale the
  owner accepts.
- **A stochastic or checkerboard lighting grid resolved by FSR 2.** Rejected: FSR 2 would see
  whole pixels change every frame, which is what the reactive masks exist to suppress.

## Consequences

- **Cost (indicative, RTX 3080 Laptop, High, ruins at rest, 2000 x 1098, Plan 0033's brief 7f
  runs, a reading rig on, loaded):** GPU frame 43.3 ms as built, 63.0 at full resolution, 51.1
  at full with the filter off entirely; light 3.0 to 9.3 ms, temporal 6.4 to 16.5, a-trous 3.8
  to 13.4. Floor is not read. High has no gate; Floor's lighting and denoise lines (4.0 and
  2.0 ms, `docs/nfr.md` section 2) are the risk, and what Floor pays is Plan 0136's first
  reading.
- **A sharper lit picture** moves more per frame in motion; the motion bars count what the
  neighbourhood does not explain, not every change (Plan 0136).
- **Every default golden moves** and is re-blessed once, on lavapipe.
- **Removed:** one settings row, one flag, one HUD toggle, one compute entry point, the
  hand-off's weights. No knob is added.
- **Refines** ADR-0018 (its half tier leaves), ADR-0043 (the pass-around covers every stored
  term) and ADR-0055 (a profile's scale is its resolution lever). ADR-0112's store and its
  read stand.

## Outcome

**2026-12-13, Plan 0136's close.** The three decisions stand and are built. Two premises of
the Context did not hold, and decision 3 is built per pixel, not near against far.

- **Decision 1, as decided.** `LightingResolution`, `--lighting`, the `downsample` entry, the
  composite's four-tap hand-off and the light grid's words in the frame uniform are gone. The
  lighting targets are the hit buffer's size and the composite reads its own texel
  (`gpu_far_field` `the_composite_takes_its_own_texels_light`).
- **Decision 2: Floor, Portable and Rich run FSR 2 at 2.** At 1.5 Floor read at its frame
  line and 3.3 times its denoise line. At 2 its GPU frame reads 0.88 to 0.95 of Floor as it
  shipped on the RTX 3080 Laptop and 1.00 on the RADV RENOIR. The owner's window
  (2026-12-12) kept full lighting at ratio 2 over half lighting at 1.5. Performance now
  differs from Floor in its output hint alone.
- **Decision 3 is a rule per pixel.** A pixel at which no ray was cast this frame passes
  around the a-trous filter whole and is no tap of it, near or far; the temporal pass marks it
  in the moments' w. The Context expected the near to stay filtered; at High in the ruins the
  near casts almost no ray, so what the filter blurred there was stored light. A traced pixel
  (the lamp's and a list light's shadow rays, a stale sky cell, a near emissive sample) is
  filtered as before. `far_rest`, the far's spatial variance at every age, left with it.
- **The dots premise was wrong.** Full resolution with no filter reads more white dots in a
  frame, not fewer (43 against 8 at the reading's pose): the selector is in the far read, and
  the half grid and the filter masked as much as they carried. The far read's footprint is
  fixed at two render pixels, the half tier's (14 a frame), and the bar "at most the count
  with no shading" moved to Plan 0137 with the far-against-near bar. In the window the owner
  saw no dots and no shimmer at High.
- **The flicker at rest fell as the Context read it:** the near's changed share 0.28 and the
  band's 0.40 of the half tier's, the far's 0.53, in the ruins at High.
- **Cost.** Floor's denoise line is missed outdoors on the RTX, 3.3 to 3.4 ms against 2.0, the
  temporal pass over 960 x 540; the lighting line is met with room (0.2 to 1.8 ms of 4.0).
  High, with no gate, reads 41 ms against 26 in the window's shape. `docs/nfr.md` section 2
  and `docs/nfr/02-frame-budget.md` have the rows.
- **Not needed:** the fallback of two grids by term.

