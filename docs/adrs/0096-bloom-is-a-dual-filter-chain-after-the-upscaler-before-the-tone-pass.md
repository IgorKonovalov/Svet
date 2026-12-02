# ADR-0096: Bloom is a dual-filter chain over the upscaled image, placed after FSR 2 and before the tone arithmetic

> **Status:** accepted (Plan 0119's close, 2026-12-02)
> **Date:** 2026-12-01
> **Related plan(s):** [Plan 0119](../plans/done/0119-bloom-from-hdr-emission-a-dual-filter-chain-after-the-upscaler-before-the-tone-pass.md)

## Context

The owner asked for bloom on 2026-11-29 after iolite's "in action" video, whose warm look
rests on the glow around the sun, lit windows and lanterns (the backlog's "Bloom from HDR
emission"). We have none: an emitter at radiance 3.0 (the castle's torch row) or the sun's disc
clips to white at its own pixels and stops at their edge.

The frame's order fixes where a bloom can sit (`crates/svet-render/src/frame/encode.rs`,
`FRAME_PASSES`): the composite writes linear radiance before exposure into an `rgba32float`
target at the internal resolution; FSR 2's passes upscale it (internal scale 1.5 on the Floor
profile, ADR-0086); then our tone pass (`shaders/fsr2/tone.wgsl`: the exposure, the tone map,
the display encoding) writes the `rgba8unorm` frame, folded into RCAS's pass when sharpening
is on; the exposure meter runs last on the composite's tiles. So there are two HDR seams: the
composite's output (internal resolution, jittered, one raw sample a pixel under the calm
defaults of ADR-0082) and the upscaler's output (output resolution, FSR 2's accumulation,
still linear and before exposure).

Three things bound the choice. The owner's first priority is a stable image (no flicker under
motion, no aliasing; ADR-0076). FSR 2 is the only upscaler (ADR-0086), and its integration
guide places post effects that are not geometry (bloom, film grain, depth of field) after the
upscale, because the accumulation reprojects by motion vectors and depth and a screen-space
glow has neither. Every look feature from Plan 0033 on ships a floor and a rich form with a
cost per profile (ADR-0090), and the Floor's "upscale, tone map, post" line of 3.0 ms
(`docs/nfr.md` section 2) already holds FSR 2 at 2.1 to 2.4 ms on the RTX 3080 Laptop and
15.7 to 16.1 ms on the RADV RENOIR at Portable.

## Decision

Bloom is one compute chain in `svet-render` over the image the tone arithmetic reads: the
upscaler's output (or, with FSR 2 bypassed, the composite's HDR colour), at output resolution,
after FSR 2's accumulate pass and before RCAS and the tone pass. A threshold pass takes each
pixel's exposed luminance (the frame's exposure, the same value the tone pass multiplies by)
through a soft knee and writes the part above it at half resolution; a downsample chain of
`L` levels (the 13-tap filter of Jimenez 2014, with a luminance-weighted average on the first
level so a lone bright pixel cannot flash) halves the resolution each level; a tent upsample
walks back up adding each level; the sum, scaled by a strength and divided by `L`, is added
into the image in place. The term is stateless: a pure function of this frame's upscaled
image, with no history of its own. The level count `L` is a `RenderSettings` field (`Live`):
0 is off and the pass is not dispatched, the floor form is 3 levels (a reach of about 32
output pixels), the rich form 5 (about 128); the threshold, knee and strength are fields too.
The exposure meter does not see the bloom, since it reads the composite's tiles.

## Consequences

### Positive
- The upscaler's accumulation stabilises the input before it is blurred, so the glow is at
  least as still as the image under it; the chain adds no history and no new flicker source.
- Nothing geometry-related (motion vectors, depth clip, the reactive mask) is asked to carry a
  glow it cannot reproject; FSR 2 sees the same input it sees today.
- A level count as the knob gives the two forms of ADR-0090 one field, and 0 removes the
  passes entirely: a profile with bloom off pays nothing.
- The chain's cost is near constant in the halo's reach: each level is a quarter of the one
  before, so five levels cost about a third more pixels than one.

### Negative
- The chain runs at output resolution, so its cost is 2.25 times what the same chain would
  cost at the internal resolution of scale 1.5; a guess of 0.2 to 0.4 ms on the RTX at 1080p
  and 0.5 to 1.0 ms on the RENOIR at 720p, read in Plan 0119 before any profile turns it on.
- A soft knee on exposed luminance makes the glow follow the auto exposure: as the eye adapts
  in a dark cave the same lamp blooms more. ADR-0076 rule 5's rate cap on the exposure bounds
  how fast; the owner's window judges whether it reads as adaptation or as a pulse.
- The threshold is global; a material cannot ask for more or less glow than its radiance
  earns. A per-material bloom weight is a later setting if the window asks for it.

## Alternatives considered

### Alternative A: bloom before the upscaler, at internal resolution

Threshold and blur the composite's output, let FSR 2 upscale the bloomed image. It costs
less than half (the internal target at scale 1.5 is 44 % of the output's pixels) and the
jitter would be averaged by the accumulation. It lost because the halo is not geometry: the
accumulation reprojects each pixel by its motion vector and rejects history by depth, so a
glow spilling over a near edge from a far lamp is reprojected with the near surface and
smeared or cut at every disocclusion, and FSR 2's guide places bloom after the upscale for
that reason. The sharpening pass (RCAS) would also sharpen the halo's edge.

### Alternative B: a single wide separable blur at output resolution

One Gaussian of the thresholded image, horizontal then vertical, at full resolution. It is
simpler (two passes, one kernel) and exact in shape. It lost on cost and reach: a halo of 128
pixels needs about 128 taps a pixel per direction at 1080p, over fifty times the chain's reads
for the same reach, and a narrower kernel gives the tight glow of Alternative A's cost class
without the wide soft fall-off the reference look shows around the sun.

### Alternative C: bloom inside the tone pass as a per-pixel term

Add the glow in the tone pass itself from a small fixed neighbourhood (a 5 x 5 or 9 x 9 read).
It lost because a fixed small neighbourhood gives a hard-edged ring of a few pixels, not a
halo; and the tone pass is shared with RCAS's variant, so every reach change would edit both.

## Outcome

Plan 0119's close, 2026-12-02 (readings in `docs/plans/logs/0119.md`). The placement, the
chain's shape and the level count as the form hold. Three details moved:

- **Not in place.** The last upsample writes a separate `rgba16float` bloomed image at the
  output size, and RCAS or the tone pass binds it in place of FSR 2's output. An in-place
  `read_write` add would feed FSR 2's history, and `read_write` on that format is not core
  WebGPU. With it and the up chain's own textures, the chain reads 27.6 MB of VRAM at 1080p
  (Plan 0119 guessed 5.5 MB).
- **The sky does not bloom** (owner, the Phase 4 window: "in reality sun doesn't glow at all").
  The threshold pass binds the frame's hit records, and a texel whose record holds no surface
  passes nothing. A surface's halo still spreads over the sky. The sun's halo this ADR's
  Context names is therefore not drawn.
- **Strength 0.08**, not Plan 0119's drafted 0.04 (the owner's window). The chain's cost read 0.63 to 1.10 ms on
  the RTX 3080 Laptop at 1080p (loaded), over the 0.2 to 0.4 ms guess, and 1.39 to 1.56 ms on
  the RENOIR at 720p, so Portable stays at 0 levels.
