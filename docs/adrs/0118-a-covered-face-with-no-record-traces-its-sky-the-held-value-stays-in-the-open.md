# ADR-0118: A covered face with no record traces its sky; the held value stays in the open

> **Status:** accepted (2026-12-18, Plan 0145 close); see Outcome
> **Date:** 2026-12-15
> **Related plan(s):** [Plan 0145](../plans/done/0145-stable-light-while-the-world-loads.md)
> (builds and measures it)
> **Supersedes in part:** [ADR-0103](0103-a-face-with-no-record-reads-its-sky-through-the-missing-light-chain-then-a-graded-column-horizon-held-and-faded.md)'s
> "held with no ray" for a face under its own column's top, once this ADR is accepted.
> ADR-0103's chain (the parents, then the graded horizon), its `COVER_CAP`, the fade at the
> landing and the held value in the open stay.

## Context

ADR-0103 gives a face with no sky record a held value and no ray: a parent's record, capped at
`COVER_CAP` (0.15) under the face's own column top, else the graded column horizon, which is
0 there. It names the cost itself: "under a crown it stays dark", because the column map is a
heightfield and reads a crown as an opaque roof.

The grown trees made that a whole trunk.
[The light-on-load spike](../reviews/2026-12-15-light-on-load-spike.md) read the giant's trunk
at (2,3,5) for 7 to 11 s while loading against (25,23,23) once its record, baked with rays
through the leaves, lands (RTX 3080 Laptop, main `adf93499`). The same pose under the existing
`seeded` arm, which casts the sky ray and seeds it from the held value, reads (12,11,12) at
0.03 s and (22,20,20) at 2.1 s: never black. In the open the held value is right: hills with no
record read 125 against 125 settled.

ADR-0103's reading puts `seeded` on the whole screen at 0.15 to 0.25 ms over `held` (RTX,
1080p, half tier). The covered pixels are a share of the screen; how large is a guess.

## Decision

**A face with no sky record whose lifted point lies under its own column's top casts the sky
ray, seeded from ADR-0103's value for it (the parents' record under `COVER_CAP`, else 0); a
face in the open keeps ADR-0103's held value and casts none.** The test is the one
`no_record_value` already makes for the cap. The landing of the record rides the same fade.
There is no setting: the `seeded` arm everywhere leaves with its flag.

## Consequences

### Positive
- A trunk under a porous crown is lit from its first frames by what the rays find between the
  leaves; a closed room still reads 0, because its rays end on the roof.
- The open ground keeps the cheaper, ray-free, stable value.
- One arm and its knob leave.

### Negative
- Rays on young pixels: a covered face's first frames are its own first samples, which
  ADR-0076 rule 6 warns against. The seed bounds the error from below, not the noise; the
  owner's window judges it.
- Light-pass time on the frames that are already loaded, up to ADR-0103's 0.15 to 0.25 ms
  where the whole screen is covered and unbaked (a forest floor at a cold start).
- Two no-record looks instead of one, split by a binary column test: a face at a crown's rim
  can change sides as it is lifted. The landing's fade covers the step to the record, not a
  step between the two.

## Alternatives considered

### Alternative A: a fixed floor, or a higher `COVER_CAP`

ADR-0103's own Alternative A, read again. A constant cannot tell a crown from a cave roof,
where 0 is right; a cap raised to the trunk's (25,23,23) lights every closed room on the
surface until its bake.

### Alternative B: keep `held` everywhere

The status quo: a black trunk for 7 to 11 s at every load. The owner refused it (window
0142b, "no waiting for light").

### Alternative C: `seeded` everywhere

It is never black, and it pays the ray on open ground where the held value already equals the
record. It gives back the time ADR-0103 saved for no change on screen.

## Outcome

**2026-12-18, Plan 0145 close.** Built and verified across Phases 2, 6 and 8:

- A covered no-record face (under its own column top) traces and accumulates sky rays under
  `light_history_far`, seeded from ADR-0103's capped value; an open no-record face stays held
  with no sky ray (`pair.wgsl` `no_record_holds`, `shade.wgsl` `sky_chained`, `store_read.wgsl`
  `store_sky_fallback`).
- Phase 2b initially held close covered faces (`far_normal_weight < 1.0`), which left unbaked
  trunks and shrubs within 20 m pitch black in Phase 7's owner window (`0145-close-trees-black.jpg`).
  Phase 8 dropped the `far_normal_weight >= 1.0` cut from `sky_ray_drawn` (`walk.wgsl`) and
  widened close covered no-record sky casting (`shade.wgsl`) and history (`temporal.wgsl`) under
  `light_history_far`, restoring full ADR-0118 coverage at every distance.
- Phase 6 removed the `seeded` arm everywhere (`NoRecordHold`, `Lighting::no_record_hold`,
  `lighting.no_record_hold`, `--no-record-hold`, `LIGHTING2_NO_RECORD_HELD`).
- **Budget refinement (owner, 2026-12-16):** the load-time sky-ray cost on a starved bake
  (RTX 3080 Laptop, High, 1080p: `gpu:light` 4.70 to 5.24 ms against 2.32 to 2.38 held,
  withdrawing ADR-0103's 0.15 to 0.25 ms guess) sits outside the 4.0 ms at-rest Lighting budget.
  At rest every near chunk is baked, touching zero pixels (`gpu:atrous` ABBA `1.053` vs
  `1.052` ms, `+0.001` ms against `0.100` ms allowance).
