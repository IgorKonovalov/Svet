# NFR section 2: frame budget, the readings

> The budget and its table are in `../nfr.md` section 2; this file holds every reading
> taken against it, in the order recorded, each naming its machine, scene and commit.
> New readings go here. A reading that replaces a proposal also updates the budget line
> in `nfr.md`. A bare `§N` in this text is a section of `nfr.md`.

## Primary rays: 3.0 ms, the first reading (Plan 0001)

**Primary rays, dev reference (not the baseline):** 1.59 ms with brick occupancy masks, 1.99 to
2.01 ms without them. Timestamp queries around the march pass, median of the last 30 of 300
frames, `flythrough --seed 1 --render 1920x1080 --frames 300` from the spawn pose, three runs
each. The pass includes the headlamp's one shadow ray per lit pixel, so it covers more than the
primary-ray line. NVIDIA GeForce RTX 3080 Laptop GPU, Vulkan, driver 610.57.04 (Plan 0001
Phase 8). No baseline reading yet (§1).

## Streaming, upload, light extraction: 1.0 ms, the first readings (Plans 0001 and 0002)

**Streaming line, first observation (dev reference, Plan 0001 close, 1d61aba):** the
fly-through's `B` key (100 radius-1 m carves near the camera, then one `GpuWorld::sync`)
uploaded 1.2 to 2.0 MB in 3.9 to 12.9 ms of render-thread CPU over about 20 runs, against
the 1.0 ms line. Part of that is `sync` visiting every chunk; Plan 0002 Phase 3 adds a
dirty-chunk set and a byte budget. Same session, `F1` read the march pass at 3.8 to 8.1 ms at
2530 × 1378 away from the spawn pose: views differ by more than 2× from the spawn reading
above. RTX 3080 Laptop GPU, Ryzen 9 5900HS.

**Streaming line under motion: a recorded miss (dev reference, Plan 0002 Phase 8 at 05334d7
and the close review at ffc73e8, headless `flythrough --autopilot`, unbounded cave seed 1,
r_full 16, r_lod 24, h 1, 15 workers, 2 MiB sync budget, RTX 3080 Laptop GPU, Ryzen 9
5900HS):** render-thread `update + poll + sync` per frame over a 60 s flight at 10 m/s, four
runs: p50 6.94 to 7.13 ms, p99 51.8 to 60.7 ms, max 83.1 to 119.8 ms, against the 1.0 ms line.
The line stands (owner's ruling at the Plan 0002 close, 2026-10-16); a streaming-CPU plan is
the next work against it. Most frames spend it in `sync` narrowing and uploading
about 2 MiB; the p99 frames are the ones whose focus chunk changed (queue rebuild, residency
sweep and window shift over about 58 000 chunks). At rest after full residency a frame's CPU
reads 0.35 ms.

## Primary rays: 3.0 ms, the streamed world and the looks (Plans 0002 to 0015)

**Primary rays in the streamed world: a recorded miss (dev reference, Plan 0002 Phase 8,
05334d7, reproduced at ffc73e8):** the march pass from the unbounded cave's spawn at
1920 x 1080 reads 6.69 ms at rest after full residency (headless, timestamps, median of the
last 30 of 300 frames), against the 3.0 ms line and against 1.95 ms from the bounded level's
spawn at the same commit. The line stands (owner's ruling, 2026-10-16); a march-pass diagnosis
spike runs before M2's lighting. The autopilot's flight reading (p50 0.46 ms) is not evidence
for the line: its +x path flies through rock. Met at Plan 0015 (2026-10-19): the
traversal-hierarchy paragraph below reads the same view at 1.93 to 1.98 ms.

**Primary rays per surface-look mode (dev reference, Plan 0005 Phase 5, 37b22fa, headless
`flythrough --level --seed 1 --render 1920x1080 --frames 300 --look MODE [--detail]` from the
spawn pose, median of the last 30 of 300 frames, three runs each, NVIDIA GeForce RTX 3080
Laptop GPU; taken while the machine's 1-minute load read between 3 and 5):** face 1.876 to
1.877 ms (1.826 to 1.859 ms without `--look`, so without attribute pages), face with detail
1.976 to 1.995 ms, `Trilinear8` 2.874 to 2.907 ms (with detail 3.020 to 3.051), `Gradient27`
4.564 to 4.612 ms (with detail 4.583 to 4.675), `Contour` 1.927 to 1.944 ms (with detail
2.068 to 2.069). The march pass includes the headlamp's shadow ray. ADR-0011 chooses `Contour`
with detail; on the baseline (about two to three times slower) the level's contour reading
projects to roughly 3.9 to 5.8 ms against the 3.0 ms line, a projection, not a reading.

**Primary rays with the traversal hierarchy (dev reference, Plan 0015 Phase 6, the march of
d3d2f1c, headless, timestamp queries, median of the last 30 frames, three runs each, NVIDIA
GeForce RTX 3080 Laptop GPU, Ryzen 9 5900HS, 1-minute load 7 to 11 from the runs' own
streaming workers and other work on the box):** the streamed cave's spawn
(`flythrough --seed 1 --render 1920x1080 --frames 3000`, full residency after about 12 s)
reads 1.932 to 1.981 ms over six runs, against 6.809 to 6.852 ms for the same view at
52d6a7b before the hierarchy and the 3.0 ms line: the line is met on the dev reference. The
level's spawn (`--level --seed 1 --render 1920x1080 --frames 300`) reads 1.450 to 1.463 ms
against 1.822 ms. Both passes include the headlamp's shadow ray. The autopilot's flight
(`--autopilot --headless --render 1920x1080`, 2830 frames) reads p50 1.569 ms, p99 21.174 ms,
max 32.958 ms; its +x path flies through rock, so its p50 is not evidence for the line, and
its p99 frames are the ones whose chunks are still arriving. The steps view
(`--view steps`, no shadow ray) reads mean 10.98 steps, p99 53, block-max mean 11.67 and
25.99 storage loads per ray at the streamed spawn, against 15.55 steps and p99 84 before; at
the level's spawn 7.49 steps, p99 11, 18.79 loads, against 10.48 and 15. Per phase the
streamed spawn read 6.97 ms with the chunk and group skips alone (106998d), 2.50 ms with the
opaque masks and the plane-order exit (4cafd06), 1.86 ms with the walk's held state
(e564f44) and 1.95 ms with the translucent class (d3d2f1c); the level 1.65, 1.69, 1.34 and
1.45 ms. No baseline reading (§1).

**The default look: contour with detail (dev reference, diagnostic, Plan 0013 Phase 7, the
fly-through's default since that phase, rock detail 4, 0.1; headless, timestamps, median of the
last 30 of 300 frames, three runs each, NVIDIA GeForce RTX 3080 Laptop GPU, Ryzen 9 5900HS,
exclusive perf lock; diagnostic because the 1-minute load read 11.1 to 13.4 from other work on
the box):** the level's spawn (`flythrough --level --headless --seed 1 --render 1920x1080
--frames 300`) reads 1.705 to 1.780 ms; the streamed spawn (`flythrough --headless --seed 1
--render 1920x1080 --frames 300`) reads 3.502 to 3.970 ms, over the 3.0 ms line. Frame 300 is
mid-fill, not full residency: the mirror then holds about 1.87 GB live of the settled 2.86 GB.
`--look plain` keeps the face readings above reproducible.

**The default look at the settled streamed spawn (dev reference, diagnostic, the Plan 0013 close
review, 91a3967, same machine and lock, one run each at a 1-minute load of 12 to 19).** With
`--frames 3000`, as in Plan 0015's reading, residency settles at r_full 12 to 13. The default
reads 2.276 ms and `--look plain` reads 2.134 ms, so contour with detail costs about 0.14 ms
there and is under the 3.0 ms line. With `--frames 300` in the same session, the default reads
3.590 and 3.894 ms against plain's 2.298 ms, and the render thread's median frame CPU is
11.0 to 11.9 ms against 3.3 to 4.5 ms. So the 3.5 to 4.0 ms readings are the fill, not the
settled view.

**The default look on a quiet box (dev reference, 2796062, same machine, exclusive perf lock,
1-minute load 1.67 to 1.98 at each start, three runs each):** the level's spawn reads 1.432,
1.438 and 1.472 ms; the streamed spawn at frame 300 reads 2.864, 2.865 and 2.862 ms, still
mid-fill (1 640 292 full bricks, 1 867 584 964 B live; render-thread frame CPU 7.8 to 8.0 ms).
Both are under the 3.0 ms line; the loaded readings above overstated them by 0.3 and 0.6 to
1.1 ms.

## Upscale, tone map, post: 3.0 ms, the engine's own upscaler and FSR 2 (Plans 0030 and 0041)

**The upscaler at 1080p output (dev reference, Plan 0030 Phase 5, render code at 11a5bc9,
the release `flythrough --headless --level --render 1920x1080 --frames 300` from the spawn
pose, median of the last 30 frames, three runs each, exclusive perf lock, 1-minute load 4.7 to
10.4 from other lanes' builds: loaded, indicative):** on the NVIDIA GeForce RTX 3080 Laptop GPU (Vulkan, driver
615.78.08), scale 1.5 (1280 x 720 internal): frame 3.053 to 3.103 ms, hit 0.600 to 0.610,
light 0.878 to 0.900, temporal 0.070 to 0.074, a-trous 0.541 to 0.549, composite 0.142 to
0.145, upscale 0.729 to 0.748, sharpen 0.076 to 0.081; scale 1 (jitter on, the upscaler
accumulating at 1080p): frame 5.980 to 6.038, hit 1.375 to 1.389, light 2.049 to 2.070,
temporal 0.139 to 0.140, a-trous 1.204 to 1.218, composite 0.324 to 0.327, upscale 0.811 to
0.820, sharpen 0.078 to 0.079; scale 1 with the jitter off (no upscaler, one run): 5.210. On the
slow adapter, the AMD Radeon Graphics of the Ryzen 9 5900HS (RADV RENOIR, Mesa 26.2.5,
selected with `VK_DRIVER_FILES=/usr/share/vulkan/icd.d/radeon_icd.json
__EGL_VENDOR_LIBRARY_FILENAMES=/usr/share/glvnd/egl_vendor.d/50_mesa.json`): scale 1.5 frame
20.149 to 20.876 ms (hit 4.074 to 4.158, light 6.690 to 6.892, temporal 0.495 to 0.571,
a-trous 2.323 to 2.408, composite 1.116 to 1.265, upscale 4.786 to 4.872, sharpen 0.647 to
0.731); scale 1 frame 38.658 to 40.955 (hit 8.950 to 9.164, light 14.966 to 15.527, upscale
5.171 to 5.549, sharpen 0.640 to 0.748); scale 1 with the jitter off 32.704 (one run). The
upscale line holds on the dev box (upscale, sharpen and composite 0.95 to 0.97 ms at scale
1.5); on the iGPU the upscale pass alone reads 4.8 ms.

**The upscaler after its rework (Plan 0030 Phase 8, render code at 12c6c57: the 3 x 3
Gaussian, the Catmull-Rom history fetch, the light-change clip; same command, pose, machines
and adapter selection as Phase 5, exclusive perf lock, 1-minute load 3.9 to 4.5 on the NVIDIA
runs and 2.3 to 3.6 on the RADV runs, loaded, indicative):** NVIDIA, scale 1.5: frame 2.727 to
2.780 ms, hit 0.570 to 0.578, light 0.832 to 0.850, temporal 0.069, a-trous 0.508 to 0.521,
composite 0.136 to 0.138, upscale 0.544 to 0.556, sharpen 0.075 to 0.076; scale 1 (jitter
on): frame 5.294 to 5.546, hit 1.257 to 1.317, light 1.857 to 1.952, temporal 0.137 to 0.138,
a-trous 1.099 to 1.150, composite 0.297 to 0.309, upscale 0.573 to 0.596, sharpen 0.075 to
0.076. RADV, scale 1.5: frame 18.797 to 18.865 ms (hit 4.078 to 4.126, light 6.729 to 6.755,
temporal 0.492 to 0.503, a-trous 2.332 to 2.343, composite 1.126 to 1.134, upscale 3.216 to
3.232, sharpen 0.645 to 0.652); scale 1 frame 38.011 to 38.246 (hit 8.934 to 8.945, light
15.000 to 15.116, upscale 4.145 to 4.191, sharpen 0.646 to 0.653). Upscale, sharpen and
composite read 0.755 to 0.770 ms on the dev box at scale 1.5; on the iGPU the upscale pass
alone reads 3.2 ms.

Plan 0030's close kept Plan 0024's frame (scale 1, jitter off, no upscaler) as the default and
read the above as the opt-in performance setting. Since Plan 0041's close (2026-10-27,
ADR-0034's Outcome) the fly-through's default is our upscaler at scale 1.5, jittered, the
owner's pick after the windowed comparison with the FSR 2 port read below; the library's
`Frame` still defaults to Plan 0024's frame.

**FSR 2.2.1 ported to WGSL beside our upscaler and Plan 0024's frame (Plan 0041 Phase 6, the
release binary of 6e64744's tree plus the Phase 6 banner change, 2026-10-27; `flythrough
--level --seed 1 --headless --render 1920x1080 --frames 300 --upscaler MODE --internal-scale S
--adapter NAME` from the spawn pose, the fly-through's defaults (indirect light on, lamp on,
half-resolution lighting, contour look with detail, sharpening 0.5), median of the last 30
frames, three runs each, exclusive perf lock, memory cap; 1-minute load 2.4 to 6.5 inside the
lock at each start: loaded, indicative).** FSR's nine passes are timed one by one (input, spd,
spd tail, reconstruct, depth clip, lock, accumulate, rcas, tone) and summed here. The FP32
path, no wave operations.

| adapter, mode | frame ms | hit ms | light + temporal + a-trous ms | probes ms | composite ms | upscale + sharpen ms | FSR 2's nine passes ms |
|---|---|---|---|---|---|---|---|
| RTX 3080 Laptop, `off` 1 | 6.789 to 6.878 | 1.390 to 1.403 | 3.427 to 3.460 | 1.417 to 1.435 | 0.322 to 0.325 | | |
| RTX 3080 Laptop, `own` 1.5 | 4.389 to 4.514 | 0.618 to 0.633 | | 1.349 to 1.365 | 0.145 to 0.150 | 0.648 to 0.669 | |
| RTX 3080 Laptop, `fsr2` 1 | 10.077 to 10.167 | 1.425 to 1.444 | 3.461 to 3.510 | 1.452 to 1.486 | 0.347 to 0.348 | | 3.115 to 3.127 |
| RTX 3080 Laptop, `fsr2` 1.5 | 5.709 to 5.805 | 0.626 to 0.634 | 1.571 to 1.593 | 1.331 to 1.389 | 0.156 to 0.157 | | 1.894 to 1.913 |
| Radeon (Cezanne, RADV), `off` 1 | 43.733 to 43.938 | 9.327 to 9.387 | 22.025 to 22.208 | 7.953 to 8.027 | 2.804 to 2.866 | | |
| Radeon (Cezanne, RADV), `own` 1.5 | 28.120 to 28.780 | 4.264 to 4.317 | | 7.926 to 8.223 | 1.230 to 1.309 | 3.885 to 4.016 | |
| Radeon (Cezanne, RADV), `fsr2` 1 | 61.327 to 61.384 | 9.318 to 9.357 | 22.077 to 22.110 | 7.890 to 8.168 | 3.441 to 3.476 | | 16.393 to 16.446 |
| Radeon (Cezanne, RADV), `fsr2` 1.5 | 34.652 to 34.998 | 4.274 to 4.284 | 9.915 to 9.930 | 7.800 to 8.166 | 1.507 to 1.521 | | 10.045 to 10.085 |

At scale 1.5 on the dev box FSR 2's passes read 1.894 to 1.913 ms against the plan's 1.2 ms
bar (the 1.5 ms upscale line less the composite and the HUD): a recorded miss, judged at
Plan 0041 Phase 7, where the owner kept FSR 2 opt-in and made `own` at 1.5 the default, whose
upscale, sharpen and composite are under the line. The largest are accumulate (0.728 to 0.743 ms) and depth clip (0.600 to
0.601). With the composite, 2.05 to 2.07 ms against the 1.5 ms line; our upscaler's
upscale, sharpen and composite read 0.79 to 0.82 ms in the same session. The hit pass at 1.5
is 44.6 to 45.6 % of scale 1's, light + temporal + a-trous 45.4 to 46.5 %. The probe update
does not scale with the internal size (1.33 to 1.39 ms at 1.5 against 1.42 to 1.44 at 1). On
the iGPU FSR 2's passes at 1.5 read 10.0 to 10.1 ms (accumulate 4.24 to 4.26) against our
upscale and sharpen's 3.9 to 4.0 ms; Plan 0030 Phase 8 read that iGPU frame at 18.797 to
18.865 ms and its upscale at 3.216 to 3.232 ms before the probe volume landed (about 8 ms of
probe update and 0.6 ms of gather in every mode here). The adapter is chosen with
`--adapter` (a substring of the adapter's name): the NVIDIA GeForce RTX 3080 Laptop GPU
(Vulkan, driver 615.78.08) and the AMD Radeon Graphics (RADV RENOIR) of the Ryzen 9 5900HS.

## The hit pass and the attribute pass (Plans 0024 and 0028)

**The hit pass, split from the shading (dev reference, Plan 0024 Phase 1, same machine,
exclusive perf lock, 1-minute load 7.3 to 8.0 from other work on the box, not quiet; the
default look, `flythrough --level --headless --seed 1 --render 1920x1080 --frames 300`, three
runs of each binary alternated):** the hit pass reads 1.235 to 1.236 ms against 1.733 to 1.753
ms for the single-pass march (ae58f0c) in the same session; the shadow ray is now the light
pass's, 0.712 to 0.718 ms, and the composite reads 0.255 ms, so the frame's three passes sum to
2.202 to 2.210 ms. On the dev box's AMD iGPU (RADV, `RADV_DEBUG=shaderstats`) the hit kernel
uses 112 SGPRs and 64 VGPRs with no spills, 4 waves per SIMD; the single-pass march used 112
SGPRs (9 spilled) and 84 VGPRs, 3 waves per SIMD.

**The hit pass over size-classed slots (dev reference, Plan 0028 Phase 2, RTX 3080 Laptop GPU,
exclusive perf lock, 1-minute load 4.5 to 8.7 from the other lanes' work, not quiet; three runs
of each binary alternated against the pre-plan binary at 1d1e67c; the frame line's `hit`):** the
level's spawn (`flythrough --level --headless --seed 1 --render 1920x1080 --frames 300`) reads
1.274, 1.314 and 1.274 ms with `--look plain` against 1.273, 1.274 and 1.264 ms, and 1.404,
1.420 and 1.419 ms in the default look against 1.346, 1.404 and 1.346 ms (that phase's contour
still kept 16 attribute units per brick); the streamed spawn (`--frames 3000 --look plain`,
full residency at `r_full` 16) 1.701, 1.710 and 1.714 ms against 1.708, 1.731 and 1.705 ms. A
hit in a one-material brick reads one header word where the walk read a pool byte and a record
palette word; a plane costs one more word per plane.

**The settled streamed spawn at `r_full` 16, both adapters (Plan 0028 Phase 4, exclusive perf
lock; `flythrough --headless --seed 1 --render 1920x1080 --frames 3000 [--look plain]`, median
of the last 30 frames, three runs each; no bar).** Dev reference (RTX 3080 Laptop, load 3.27
to 7.90, not quiet): the hit pass reads 1.767, 1.764 and 1.780 ms in the default look (frame
5.705 to 5.739 ms) and 1.539, 1.571 and 1.558 ms plain (frame 5.277 to 5.381 ms). Slow adapter
(AMD Radeon Graphics, RADV RENOIR, selected with `--adapter AMD`, load 1.05 to 2.96): the
default look's hit 13.337, 13.318 and 13.354 ms (frame 44.550 to 44.706 ms, the light pass
22.344 to 22.370 ms), plain 11.961 ms in one run (frame 41.229 ms); the level's spawn
(`--level ... --frames 300 --adapter AMD`, load 2.01 to 3.62) hit 9.302, 9.296 and 9.297 ms,
frame 33.757 to 33.774 ms. These are the first slow-adapter readings.

**The attribute pass under motion (dev reference, diagnostic, Plan 0013 Phase 7, same machine
and lock, `flythrough --autopilot --headless --seed 1`, default contour, two runs at load 3.6
to 11.1):** per frame of the flight, the work list reads p50 3584 to 4446, p99 5468 to 5469,
max 7948 to 8051 bricks (1769 and 1776 of 2949 and 2688 frames with work); the pass's GPU time
over the frames with work p50 2.045 to 2.155 ms, p99 4.303 to 4.312 ms, max 4.760 to 4.815 ms,
against the plan's 1.0 ms p99 proposal; the render thread's CPU in `update_attrs` (the work
list, `attr_work`, plus recording the pass) p50 3.689 to 3.834 ms, p99 138.7 to 146.4 ms, max
233.3 to 277.5 ms, on top of the streaming line's `update + poll + sync` (p50 3.7 to 4.0 ms).
Both are over their lines; no plan owns them yet. The close review paired the default with
`--look plain` (91a3967, load 12.2 to 13.6). The default read `update_attrs` CPU p50 3.786 ms,
p99 167.477 ms and max 297.460 ms, with streaming CPU p99 43.2 ms, over 2730 frames. Plain
had no attribute pass and read streaming CPU p99 40.7 ms over 3521 frames in the same 60 s
flight. The attribute work list is a render-thread hitch of 100 ms or more on about 1 % of
the frames in motion, and the default flies about a fifth fewer frames. It is owed before the
lighting plan, beside the streaming-CPU plan.
**Quiet-box re-read (dev reference, 2796062, same machine, exclusive perf lock, each run started
at a 1-minute load of 1.7 to 1.9, the 5-minute load 2.0 to 3.5 from the previous flight; runs
alternated default, plain, default, plain):** the default flew 2211 and 2695 frames against
plain's 4123 and 4155, 35 to 47 % fewer. `update_attrs` CPU p50 4.600 and 4.700 ms, p99
179.598 and 138.104 ms, max 390.376 and 156.825 ms; the work list p50 4773 and 4462, p99 6777
and 5509, max 11 477 and 7555 bricks (1717 and 1802 frames with work); the pass's GPU p50
2.990 and 2.416 ms, p99 5.572 and 4.463 ms, max 9.074 and 5.049 ms. The hitch is not a load
artifact. The followup stays owed before the lighting plan (owner, 2026-10-20).

**The attribute pass over surface-only attributes (dev reference, Plan 0028 Phase 3, RTX 3080
Laptop GPU, exclusive perf lock, 1-minute load 9.3 to 9.8; `flythrough --autopilot --headless
--seed 1`, the default look, `r_full` 16 held by every run):** GPU p50 3.054 ms, p99 5.770 ms,
max 6.058 ms with `attr_cap` 8192 (work list p50 8192, p99 10 204; clear items p50 5482), and
p50 1.533 ms, p99 5.751 ms with 4096 (a measurement build of the cap), against Plan 0013's 1.0
ms p99 proposal: a recorded miss. The carry-over age reads p50 520 ms, p99 7625 ms at 8192 and
p50 13 360 ms, p99 27 229 ms at 4096. The pre-plan binary (1d1e67c), whose flight lowered
`r_full` to 12, read p99 4.820 ms with clear items p50 0 and age p99 69 ms. A first version of
the pass that filled its occupancy box voxel by voxel read p99 7.636 and 7.781 ms; filling it
from the 27 bricks' masks in workgroup memory took 2 ms off. The pass's cost is per brick (the
box fill, the workgroup, the clear items), not per voxel computed.

**The amended pass (dev reference, Plan 0028 Phase 3, RTX 3080 Laptop GPU, exclusive perf
lock, quiet: 1-minute load 0.93 to 1.98; the same flight):** four bricks a workgroup, no clear
items, a LOD-only neighbour read through its level-1 mip brick's masks. With `attr_cap` 8192,
GPU p99 0.711, 0.753 and 0.754 ms over three runs (p50 0.445 to 0.485 ms) and carry-over age
p99 25.1 to 25.5 ms: under the 1.0 ms proposal and the 250 ms line. With 4096 (a measurement
build, load 3.88), p99 0.563 ms and age p99 2306.4 ms. On the slow adapter (AMD Radeon
Graphics, RADV RENOIR, `--adapter AMD`, load 7.27, no bar), 8192: p50 2.010 ms, p99 2.522 ms,
age p99 5295.6 ms. The per-attempt readings are in Plan 0028's log.

## The surface looks: face, contour and the field (Plans 0039 to 0054)

**Face against contour at the level's spawn, both adapters (dev reference, Plan 0039 Phase 1,
the binary of 99e7bee, exclusive perf lock, 1-minute load 4.2 to 18.8 from the other lanes:
loaded, indicative; `flythrough --level --headless --seed 1 --render 1920x1080 --frames 300
--look face|contour --adapter NVIDIA|AMD`, median of the last 30 frames, three runs of each look
alternated; the attribute pass from the level's initial fill and two `flythrough --autopilot
--headless --seed 1 --look face|contour` flights each).** NVIDIA GeForce RTX 3080 Laptop GPU:
face hit 1.290 to 1.375 ms, light 2.074 to 2.226, composite 0.316 to 0.338; contour hit 1.391 to
1.470, light 2.147 to 2.276, composite 0.317 to 0.336; initial fill 16.4 to 16.5 ms for 383 608
bricks in both looks (one contour run 11.8); autopilot attribute pass GPU p50 0.488 and 1.510
ms, p99 0.740 and 2.483 ms (face), p50 0.482 and 0.811, p99 1.281 and 1.790 ms (contour). AMD
Radeon Graphics (RADV RENOIR, `--adapter AMD`): face hit 8.749 to 8.798 ms, light 14.993 to
15.039, composite 2.542 to 2.629; contour hit 9.307 to 9.310, light 15.585 to 15.616,
composite 2.543 to 2.561; initial fill 94.2 to 94.8 ms; autopilot p50 2.010 to 2.025 ms, p99
2.514 and 2.965 ms (face), 2.530 and 2.542 ms (contour). The NVIDIA flights' spread follows the
load (face p99 2.483 ms at load 14.8, 0.740 at 8.4).

**The contour presets at the level's spawn, both adapters (dev reference, Plan 0039 Phase 3,
the binary of 426982e, exclusive perf lock, 1-minute load 11.5 to 44.6 from the other lanes:
loaded, indicative; `flythrough --level --headless --seed 1 --render 1920x1080 --frames 300
--look contour|contour-sharp|contour-grain --adapter NVIDIA|AMD`, the median over three
alternated runs of each run's median of the last 30 frames; the attribute pass from the
level's initial fill and two `flythrough --autopilot --headless --seed 1` flights each).**
NVIDIA GeForce RTX 3080 Laptop GPU: contour hit 1.378 ms, light 2.139, composite 0.320,
initial fill 17.0 ms, autopilot p50 1.552 and 1.308, p99 2.944 and 2.756 ms; contour-sharp hit
1.408, light 2.174, composite 0.334, fill 17.8, p50 1.928 and 1.384, p99 2.756 and 2.522;
contour-grain hit 1.408, light 2.160, composite 0.383, fill 17.0, p50 1.234 and 1.730, p99 2.376
and 2.957. AMD Radeon Graphics (RADV RENOIR): contour hit 9.908, light 17.545, composite 3.424,
fill 97.1, p50 2.080 and 2.080, p99 2.709 and 2.697; contour-sharp hit 9.898, light 16.929,
composite 3.483, fill 96.3, p50 2.075 and 2.070, p99 2.645 and 2.614; contour-grain hit 9.831,
light 17.172, composite 3.600, fill 96.3, p50 2.063 and 2.062, p99 2.655 and 2.586. Mirror
157 872 640 B live, 259 203 264 B allocated in every run. The volume-matched offset alone
(not in a preset) filled in 46.6 ms on NVIDIA, 61.8 ms with the weighted fit (Plan 0039's
log).

**The default look, contour-sharp, against the pre-plan default, both adapters (dev reference,
Plan 0039's fix pass: the merged binary of 4d68e91 against main's binary of dedd83c, whose
default is `contour`, both with no `--look`, so with main's probe GI on by default; alternated
in one session; exclusive perf lock; the level runs at 1-minute loads 1.9 to 3.0 (NVIDIA) and
7.1 to 14.9 (AMD): loaded, indicative; commands as in Phase 3's line, three level runs of each
binary; the attribute pass retaken quiet: three alternated pairs of autopilot flights per
adapter, each started at a 1-minute load of 1.73 to 1.98).** NVIDIA GeForce RTX
3080 Laptop GPU: hit 1.392 ms against 1.402 (-0.7 %), light + composite 2.505 against 2.486
(+0.8 %), initial fill 17.8 against 16.4 ms; quiet autopilot attribute pass p99 0.872, 1.054
and 0.851 ms against 0.945, 0.871 and 0.737 (-7.7, +21.0 and +15.5 %; medians 0.872 against
0.871, +0.1 %; main's own three span 0.737 to 0.945). AMD Radeon Graphics (RADV RENOIR): hit
9.338 against 9.330 (+0.1 %), light + composite 18.488 against 18.454 (+0.2 %), initial fill
266.0 against 262.5 ms (loaded); quiet autopilot p99 23.952, 22.728 and 22.399 ms against
21.765, 21.126 and 20.964 (+10.0, +7.6 and +6.8 %), p50 2.07 against 2.04. Quiet, the AMD
attribute pass's p50 is Phase 3's again (about 2.05 ms; loaded it read about 20) while its p99
stays near 22 ms against Phase 3's 2.7, with the same work-list sizes; the pairing, not the
absolute value, is the reading. The tail is the machine's state, not the code: Phase 3's own binary
of 426982e, re-run at the close review (2026-10-27 14:32, load 3.41), read p50 2.093 and p99
23.314 ms.

**The crack-closing rule at the level's spawn, both adapters (dev reference, Plan 0050 Phases 3, 4
and 6; each run under the exclusive perf lock; `flythrough --level --seed 1 --headless --render
1920x1080 --frames 300 --adapter NVIDIA|AMD`, 1080p from 1280 x 720, release, the median over three
alternated rounds of each run's median of the last 30 frames).** The tree's reading (Phase 6,
2026-10-30, 45bc227's tree with snap the only rule, against the binary of 00ca974 before the plan;
1-minute load 1.48 at the start, 1.5 to 3.4 during, loaded): NVIDIA GeForce RTX 3080 Laptop GPU hit
0.616 ms against 0.608 (+1.3 %), light 0.925 against 0.923; AMD Radeon Graphics (RADV RENOIR) hit
4.298 against 4.279 (+0.4 %), light 7.175 against 7.266. While the rules stayed selectable (Phases
3 and 4, 2026-10-29, the release binary of e9cae0e, `[--closing RULE] [--shadow-push on]`, load 1.1
to 3.0): RTX hit 0.598 ms before the plan, 0.658 with snap and 0.662 with `old` (+10.0 %, +10.7 %),
light 0.904 before and 1.529 with snap; Radeon hit 4.264, 5.981 with snap and 5.978 with `old`
(+40.3 %, +40.2 %), light 7.012 before and 8.893 with snap. In that series the light pass read
1.439 (RTX) and 9.165 (Radeon) with the shadow push. The hit and light shaders held 64 and 84 VGPRs
before the plan and with the other rules deleted (a scratch build of e9cae0e's tree), 128 each in
e9cae0e, where the blend rule's code sat in every walking shader (RADV shader stats). Mirror 157
872 640 B live, 259 203 264 B allocated in every run. The attribute pass's initial fill with
ADR-0038's plane code (Plan 0050's close review, 2026-10-31, the same two binaries, 1-minute
load 1.65 to 2.91, three alternated rounds, medians; 383 608 bricks): RTX 3080 Laptop GPU 17.837
ms against 17.814 (+0.1 %), Radeon RENOIR 95.627 against 95.531 (+0.1 %), equal to its noise.

**The default surface is honest cubes, the field an opt-in look (Plan 0054's close readings,
ADR-0041; main `28948a5`'s release binary, its default the snap planes, against the release
binary of `86611cc`'s tree, whose default is `face` with no attribute pass; one quiet round
each, every run under the exclusive perf lock and the memory cap, started at a 1-minute load of
1.75 to 1.99; `flythrough --level --seed 1 --headless --frames 300 --render 1920x1080 --adapter
NVIDIA|AMD [--look field --crisp none|rock|all]`, 1080p from 1280 x 720, release, each run's
frame line; logs `renders/plan-0054-live/p4c/close/` (local)).** Hit / light / GPU frame, ms:

| run | RTX 3080 Laptop | Radeon RENOIR |
|---|---|---|
| main `28948a5`, default (snap planes) | 0.612 / 0.921 / 4.516 | 4.288 / 7.045 / 28.801 |
| `86611cc`, default (`face`) | 0.548 / 0.849 / 4.222 | 4.064 / 6.732 / 27.166 |
| `86611cc`, `--look field --crisp none` | 3.827 / 0.891 / 7.511 | 30.734 / 7.108 / 54.522 |
| `86611cc`, `--look field --crisp rock` | 0.570 / 0.855 / 4.263 | 4.308 / 6.966 / 28.015 |
| `86611cc`, `--look field --crisp all` | 0.572 / 0.865 / 4.294 | 4.302 / 6.928 / 27.973 |

The default's hit plus light reads 1.397 ms against main's 1.533 on the RTX and 10.796 against
11.333 on the Radeon. The level's initial fill: main's attribute pass 17.832 ms GPU (RTX) and
95.743 ms (Radeon); the default runs no attribute or field pass. The streamed flight
(`flythrough --autopilot --headless --seed 1 --adapter NVIDIA`, one round each, started at a
load of 1.75 to 1.90, the flight itself raising it to 5.6 to 8.5): main's default streaming CPU
p50 13.435 / p99 60.044 ms over 1366 frames, attribute pass GPU p50 1.154 / p99 1.771 ms, march
GPU p50 8.628 / p99 19.951 ms; the default at `86611cc` streaming CPU p50 0.239 / p99 64.251 ms
over 3148 frames, march GPU p50 3.031 / p99 5.767 ms, no attribute or field pass. RADV shader
stats at `86611cc` (load 3.1 to 4.1, not a timing reading): two compute shaders at 128 VGPRs
(the field look's hit pipeline and its resume dispatch), two at 84, the rest at 64 and below, no
spill; RADV prints no pipeline names, so the attribution is by elimination.

**The opt-in field look, readings of an option and not budgets the default draws on (Plan 0054,
same binaries, conditions and logs).** `--look field --crisp none` (every level material
smooth): hit plus light 4.718 ms on the RTX against the 5.00 ms figure it was built against
(Plan 0054 owner answer 3), 37.842 ms on the Radeon. Its field pass at the level's initial fill:
12.130 ms GPU (RTX) and 61.049 ms (Radeon) with no crisp row, 102.702 and 100.118 ms under
`--crisp rock`, 74.293 and 72.518 ms under `--crisp all`; over the RTX flight, p50 0.634 / p99
1.388 ms, with streaming CPU p50 66.030 / p99 206.603 ms over 494 frames and march GPU p50 8.153
/ p99 39.488 ms. The thin rig (`--thin-rig`, its wood crisp, 1080p): `face` 0.630 / 0.104 / 2.402
ms (RTX) and 4.884 / 0.945 / 16.659 (Radeon); `--look field` 4.821 / 0.126 / 6.667 ms with a
smooth share of 0.8476 (RTX) and 39.543 / 1.012 / 52.030 (Radeon); its field pass 0.064 ms (RTX)
and 0.188 ms (Radeon) for 1186 band slots. The owner's window (Plan 0054 owner answer 13, RTX
3080 Laptop, 2530 x 1378, `renders/plan-0054-live/session3-seam.log`): GPU frame 12.0 ms on the seam rig against
`face`'s 3.8, 7.8 ms on the thin rig against 3.4.

## The mirror's attribute pass and the streaming line after Plan 0023

**Mirror attribute pass (contour look), render-thread CPU: p99 under 4 ms on the dev reference,
deferred work visible as face-mode normals for at most 250 ms** (budget, Plan 0023, ADR-0017;
dev reference only). **Reading: a recorded miss (Plan 0023 Phase 6 quiet re-read, the Phase 6
binary at a4889e4's code, RTX 3080 Laptop GPU, Ryzen 9 5900HS, exclusive perf lock, start loads
1.56 to 1.83 with nothing above 5 % CPU, `flythrough --autopilot --headless --seed 1`
alternated with `--look plain`):** `update_attrs` p99 5.528 and 6.024 ms, max 14.596 and
13.727 ms (138 to 180 ms before); carry-over age max 0 ms, since no flight's work list (max
7381 and 7606 bricks) reached the 8192 cap. The default flew 9775 and 9563 frames against
plain's 4111 and 4159 (before: 35 to 47 % fewer), with `r_full` lowered to 12 under mirror
pressure. The pass's GPU time is not this line: p50 1.25 to 1.28 ms, p99 2.82 to 3.14 ms, max
3.20 to 3.46 ms, still over Plan 0013's 1.0 ms p99 proposal, unowned. In the owner's windowed
flight (2026-10-21) the hitch was "mostly gone" and new rock showed no face-mode lag.

**Streaming line after Plan 0023 (same runs): still a recorded miss.** `update + poll + sync`
p50 4.896 and 5.020 ms in plain (0.006 ms in the default runs, which mirror about 40 000 chunks
at `r_full` 12 against plain's 73 000), p99 12.3 to 24.3 ms, max 22.2 to 60.3 ms against the
1.0 ms line (before: p50 4.5 to 5.0, p99 33 to 65, max 41 to 108 ms). The incremental queue
cut `update`'s max from 37.8 to under 3.2 ms. What remains is `sync`, led by
`Queue::write_buffer` (41.8 % of its samples) ahead of narrowing (about 38 %); ADR-0017's
Outcome names the next step.

## Lighting: 4.0 ms, the shadow walk, the sampler and the probes (Plans 0024 and 0029)

**The light pass by shadow walk (dev reference, Plan 0024 Phase 4, RTX 3080 Laptop GPU,
exclusive perf lock, 1-minute load 6.3 to 8.1, not quiet; the default look with the ore
emissive and the lamp on, one run each, median of the last 30 frames):** the level's spawn
(`--level --frames 300`) reads 6.640 ms with the full walk and 5.329 ms with the coarse walk;
the streamed spawn (`--frames 3000`) 12.200 and 9.168 ms, against the 6.0 ms lighting line.
The time is the emissive shadow ray's: candidates drawn uniformly from the whole buffer (the
level's 417 388 samples) keep far emitters, so the ray is long. The steps view's lamp shadow
ray (`--view steps --frames 300`, every hit's ray toward the lamp, lit or not) reads at the
level 7.34 steps, 16.18 loads (p99 27) and 0.05 pool reads per ray in either walk; at the
streamed spawn 11.19 steps, 24.02 loads (p99 127), 0.16 pool reads full, and 10.64 steps,
23.02 loads (p99 93), 0.09 pool reads coarse. A lamp shadow ray is short (the lamp sits
beside the eye), so its loads barely move.

**Light candidates from the near-emitter table and bounded extraction (dev reference,
indicative, Plan 0024 Phase 7, RTX 3080 Laptop GPU, exclusive perf lock, NOT quiet: 1-minute
load 2.9 to 8.7; light radius 4, the ore emissive, the lamp on, 8 candidates; one run each;
the quiet-box readings at the defaults are in "Quiet-box readings at the lighting defaults"
below):** the light pass reads at the level's spawn 9.420 ms (full
walk) and 8.293 ms (coarse) with the table in a 16 KiB uniform, and 7.448 ms (full) with the
table moved into the light-sample buffer; the streamed spawn (`--frames 3000`) 13.249 ms (full)
and 11.311 ms (coarse) with the uniform table. With one candidate the level reads 4.644 ms
(4.178 ms with the lamp off), so the emissive shadow ray is about 3.5 ms and each further
candidate about 0.4 ms. Over the autopilot's flight (`--autopilot --headless --seed 1`) the
light-sample peak is 18 522 (15 915 at the end), with 0 ranges evicted, 0 refused and 0 ms of
wait inside the radius; extraction in `sync` reads p50 0.160 ms, p99 2.422 ms, max 6.408 ms
(load 3.5) and p50 0.142, p99 3.628, max 9.992 ms (load 4.6), against 13.3 and 48.9 ms at
Phase 2.

**The light pass by sampler (dev reference, indicative, Plan 0024 Phase 8, RTX 3080 Laptop
GPU, exclusive perf lock, 1-minute load 1.3 to 3.2 but the owner using the machine, so not
quiet; ore emissive, lamp on, 8 candidates, full shadow walk, one run each):** at the
streamed spawn (`--frames 3000`) the flat list reads 11.618 ms and reservoir reuse 14.183 ms;
at the level's spawn (`--level --frames 300`) 8.330 and 10.905 ms. Reuse adds about 2.6 ms:
its six re-targeted reservoirs each look their emitter's material up through the walk.

**The gradient pass (dev reference, indicative, Plan 0024 Phase 9, RTX 3080 Laptop GPU,
exclusive perf lock, 1-minute load 2.1 to 2.3 with the owner using the machine, so not
quiet; `--history gradient`, the default look, ore emissive, lamp on, one run each):** the
gradient pass (one re-shaded pixel, two shadow rays, per 3 x 3 stratum) reads 0.755 ms at the
level's spawn and 1.277 ms at the streamed spawn at 1080p; the a-trous pass reads 5.795 and
5.566 ms in that mode, its ages kept shorter.

**The temporal pass with two histories (dev reference, indicative, Plan 0024 Phase 13, RTX
3080 Laptop GPU, exclusive perf lock, 1-minute load 4.0 to 6.8, not quiet; the default look,
ore emissive, lamp on, one run each):** the temporal pass (the emissive part on a 32-frame
history, the lamp's on 0.2) reads 0.508 and 0.505 ms at full resolution and 0.137 and
0.135 ms at half (level, streamed spawn) at 1080p, against Phase 13's 1.0 and 0.3 ms bars; the
quiet readings are in "Quiet-box readings at the lighting defaults" above. `Frame::frame_bytes`
is unchanged at 308 736 000 B.

**Quiet-box readings at the lighting defaults (dev reference, Plan 0024 Phase 14, the release
binary of e9a8e6a's tree, RTX 3080 Laptop GPU, Ryzen 9 5900HS, 2026-10-22, exclusive perf
lock, each run started at a 1-minute load of 0.83 to 1.98 with no other process above 8 % CPU;
1920 x 1080, the default look, the ore emissive, the lamp on, full shadow walk, reservoir
reuse, edit-box history, a 32-frame emissive history, the filter on; median of the last 30
frames, three runs; `--level --frames 300` and the streamed spawn `--frames 3000`):**

| pass (ms) | level, half (default) | streamed, half (default) | level, full | streamed, full |
|---|---|---|---|---|
| light | 2.335, 2.441, 2.430 | 3.315, 3.355, 3.340 | 10.528, 10.915, 11.028 | 14.413, 14.526, 14.436 |
| temporal | 0.135, 0.137, 0.136 | 0.134, 0.134, 0.145 | 0.557, 0.559, 0.558 | 0.553, 0.553, 0.554 |
| light + temporal | 2.470, 2.578, 2.566 | 3.449, 3.489, 3.485 | 11.085, 11.474, 11.586 | 14.966, 15.079, 14.990 |
| a-trous (variance + 4) | 1.141, 1.197, 1.192 | 1.102, 1.119, 1.114 | 4.983, 5.147, 5.269 | 4.960, 4.960, 4.960 |
| hit | 1.343, 1.402, 1.390 | 1.906, 1.928, 1.916 | 1.377, 1.438, 1.457 | 2.034, 1.993, 2.015 |
| composite | 0.316, 0.329, 0.326 | 0.304, 0.308, 0.312 | 0.278, 0.282, 0.279 | 0.256, 0.278, 0.278 |

At the default (half) tier the light pass is under its 4.0 ms bar, light plus temporal under the
6.0 ms lighting line and the a-trous under the 3.0 ms denoise line at both spawns; the temporal
pass is under 0.3 ms at half and 1.0 ms at full. Full resolution misses the light bar and both
lines. The loads at the streamed full runs' starts: 1.31, 0.83, 1.48 (two earlier runs started
at 2.30 and 2.36 were re-read). These replace the flat-list readings of d367d8f (light at half
1.845 to 1.873 level, 2.897 to 2.915 ms streamed; reuse adds about 0.5 ms at half).

Light extraction over the autopilot's flight at the defaults (`--autopilot --headless --seed
1`, 1280 x 720, 6868 frames, load 0.90 at the start): p50 0.150, p99 2.210, max 6.123 ms,
against Phase 7's p99 1.0 and max 3.0 ms (missed, as d367d8f's p99 2.255 and max 6.693 ms);
longest wait inside the radius 0 ms; peak 18 522 samples, 0 evicted, 0 refused.
`Frame::frame_bytes` at 1080p is unchanged: 195 379 200 B at half, 308 736 000 B at full.

**The coarse shadow walk as the default (dev reference, Plan 0024 after Phase 15, the release
binary of the plan's closing tree, RTX 3080 Laptop GPU, 2026-10-22, exclusive perf lock, each
run started at a 1-minute load of 1.77 to 1.98 with other sessions' background load; 1080p,
the defaults: half lighting, coarse shadow walk, reservoir reuse, edit-box history; median of
the last 30 frames, three runs):**

| pass (ms) | level | streamed |
|---|---|---|
| light | 1.972, 1.996, 1.994 | 2.810, 2.650, 2.686 |
| temporal | 0.135, 0.136, 0.135 | 0.135, 0.134, 0.135 |
| light + temporal | 2.107, 2.132, 2.129 | 2.945, 2.784, 2.821 |
| a-trous (variance + 4) | 1.140, 1.150, 1.154 | 1.147, 1.093, 1.103 |

Under the 4.0 ms light bar, the 6.0 ms lighting line and the 3.0 ms denoise line at both
spawns; the coarse walk takes 0.4 to 0.6 ms off the full walk's light pass at half.

**Both lighting tiers at 1080p output (dev reference, indicative, Plan 0024 Phase 10, RTX
3080 Laptop GPU, exclusive perf lock, 1-minute load 2.2 to 6.1 with the owner using the
machine, so not quiet; defaults otherwise: full shadow walk, the flat list, edit-box
history, the filter on, the ore emissive, the lamp on; one run each, median of the last 30
frames):**

| pass (ms) | level, full | level, half | streamed, full | streamed, half |
|---|---|---|---|---|
| hit | 1.263 | 1.332 | 1.833 | 1.861 |
| light | 7.519 | 1.876 | 11.535 | 2.878 |
| temporal | 0.509 | 0.137 | 0.551 | 0.135 |
| a-trous (variance + 4) | 4.726 | 1.168 | 4.538 | 1.106 |
| composite | 0.255 | 0.310 | 0.277 | 0.295 |
| frame | 14.261 | 4.818 | 18.745 | 6.280 |

Against the lines: lighting (light + temporal) 2.0 and 3.0 ms at half resolution under 6.0,
8.0 and 12.1 ms at full over it; denoise (a-trous) 1.1 to 1.2 ms at half under 3.0, 4.5 to
4.7 ms at full over it. The quiet-box readings are in "Quiet-box readings at the lighting
defaults" above.

**The probe volume's two passes (dev reference, Plan 0029 Phase 4, the release binary of
83ae737's tree, 2026-10-22, exclusive perf lock; 1920 x 1080, the defaults with indirect light
on (16-voxel spacing, 4096 probes x 64 rays a frame), lamp on, ore emissive; median of the last
30 frames, three runs; the streamed spawn `--frames 3000`, the level `--level --frames 300`;
1-minute load at each run's start in brackets). The slow adapter is selected with
`VK_DRIVER_FILES=/usr/share/vulkan/icd.d/radeon_icd.json`, which leaves the Vulkan loader only
RADV:**

| adapter, spawn, lighting | probes (update) ms | gather ms | probes + gather ms | light + temporal + probes + gather ms |
|---|---|---|---|---|
| RTX 3080 Laptop, streamed, half [6.2, 4.2, 2.8] | 1.356, 1.390, 1.392 | 0.269, 0.271, 0.271 | 1.625, 1.661, 1.663 | 4.417, 4.454, 4.483 |
| RTX 3080 Laptop, streamed, full [2.3, 1.7, 2.1] | 1.607, 1.589, 1.568 | 1.154, 1.141, 1.129 | 2.761, 2.730, 2.697 | 15.064, 14.952, 14.891 |
| RTX 3080 Laptop, level, half [1.1, 2.4, 2.3] | 1.350, 1.339, 1.351 | 0.239, 0.234, 0.237 | 1.589, 1.573, 1.588 | 3.711, 3.661, 3.698 |
| RTX 3080 Laptop, level, full [2.1, 2.0, 1.8] | 1.599, 1.592, 1.606 | 1.052, 1.053, 1.066 | 2.651, 2.645, 2.672 | 12.104, 12.095, 12.211 |
| Radeon (Cezanne, RADV), streamed, half [1.6, 0.3, 0.7] | 7.832, 7.764, 7.760 | 1.546, 1.546, 1.546 | 9.378, 9.310, 9.306 | 31.188, 31.126, 31.109 |
| Radeon (Cezanne, RADV), level, half [0.3, 0.4, 0.4] | 7.081, 7.080, 7.088 | 1.341, 1.341, 1.342 | 8.422, 8.421, 8.430 | 24.393, 24.398, 24.413 |
| Radeon (Cezanne, RADV), streamed, full [0.4, 0.1, 0.1] | 7.746, 7.781, 7.747 | 6.015, 6.016, 6.015 | 13.761, 13.797, 13.762 | 99.649, 99.749, 99.613 |

Bars (the owner, 2026-10-22, at these readings): the two passes at most 1.7 ms on the dev box
at the streamed spawn, read 1.63 to 1.66 ms; the lighting line (light, temporal and the two
passes) is read at the default half tier, at most 6.0 ms, read 4.4 to 4.5 ms streamed. The
full tier is a quality mode with no bar: 14.9 to 15.1 ms streamed, of which light plus
temporal is 12.2 to 12.3. The slow adapter carries no bar.

**The slow adapter at the probe settings (the release binary of db7b057's tree, 2026-10-22,
exclusive perf lock, AMD Radeon Cezanne on RADV selected as above, 1920 x 1080, half lighting,
the streamed spawn `--frames 3000`, median of the last 30 frames, three runs; 1-minute load
7.94 at the start of the 32-ray runs, so they are loaded (indicative), and 0.86 at the start
of the one-in-16 runs):** `Lighting::probe_rays`
and `Lighting::probe_slices` (flags `--probe-rays N`, `--probe-slices N`; defaults 64 rays and
one probe in 8 a frame) trade the update pass's cost.

| setting | probes (update) ms | gather ms |
|---|---|---|
| `--probe-rays 32`, one in 8 | 6.249, 6.222, 6.202 | 1.546 to 1.547 |
| 64 rays, `--probe-slices 16` | 4.162, 4.234, 4.167 | 1.546 to 1.547 |
| 64 rays, one in 8 (the table above, 68b3bdb) | 7.832, 7.764, 7.760 | 1.546 |

**The light-change window (Plan 0029 Phase 8, the release binary of the tree at b51538a plus
Phase 8's code, 2026-10-22, exclusive perf lock, 1920 x 1080, half lighting, indirect on at 64
rays and one in 8, the streamed spawn `--frames 3000`, one run each; 1-minute load at each
run's start in brackets).** A light change opens a window of 16 frames that refresh one probe
in 4 at hysteresis 0. `--lamp-toggle 64` switches the lamp every 64 frames and gives the median
of the last 30 frames outside and inside the windows; "plain" is the run with no toggle,
median of the last 30 frames. The bars are the dev box's: outside a window at most 1.7 ms,
inside at most 3.2 ms. The slow adapter carries no bar.

| adapter | plain probes + gather ms | toggled, outside a window ms | toggled, inside a window ms |
|---|---|---|---|
| RTX 3080 Laptop [1.26, 1.76] | 1.465 (1.226 + 0.239) | 1.515 | 2.403 |
| Radeon (Cezanne, RADV) [1.40, 1.18] | 9.479 (7.933 + 1.546) | 9.298 | 16.476 |

The retake after the merge of Plans 0028 and 0030 (Plan 0029 Phase 10, the release binary of
the tree at a8b20c2 plus Phase 10's code, 2026-10-22, exclusive perf lock, the same flags,
`--lamp-toggle 64`, one run each, the adapter chosen with `--adapter`): RTX 3080 Laptop at a
1-minute load of 1.88 (quiet), outside a window 1.567 ms, inside 2.701 ms; Radeon (Cezanne,
RADV) at 2.62 (loaded), outside 10.177 ms, inside 18.037 ms.

Readings taken during tuning on the same box, 1000 frames,
1-minute load 8 to 14: the update pass read 1.525 ms before the blend skipped inside probes'
texels and the visibility rays under 0.83 in cosine (1.274 after); without the probe rays'
emissive sample it read 0.989 ms and with the blend alone 0.367 ms, so the emissive sample
and its shadow ray are about a third of the pass. Over the autopilot's flight (`--autopilot
--headless --seed 1 --render 1920x1080`, 4429 frames, load 1.57): update p50 1.104, p99
1.370 ms; gather p50 0.107, p99 0.294 ms.

## Denoise: 2.0 ms (Plan 0024)

**Denoise: the temporal pass and four a-trous iterations (dev reference, Plan 0024 Phase 6,
RTX 3080 Laptop GPU, exclusive perf lock, 1-minute load 4.2 to 4.6; the default look with the
ore emissive, median of the last 30 frames, 1920 x 1080 full-resolution lighting):** the
a-trous pass (the variance estimate and four 5 x 5 iterations) reads 4.662, 4.712 and 4.726 ms
at the level's spawn (`--level --frames 300`, three runs) and 4.558 ms at the streamed spawn
(`--frames 3000`), over the 3.0 ms denoise line; the temporal pass reads 0.506 to 0.548 ms.
The plan's projection was 1.2 to 2.0 ms for the iterations. Replacing the normal weight's
`pow(x, 128)` by seven squarings moved the reading by less than run-to-run spread (4.673 ms),
so the passes are bound by their texture loads (24 bytes of hit record per tap).

## Streaming, upload, light extraction: 1.0 ms, the belt and the slots (Plans 0024 to 0028)

**Light extraction inside `sync` (dev reference, Plan 0024 Phase 2, RTX 3080 Laptop GPU,
Ryzen 9 5900HS, exclusive perf lock, 1-minute load 8.3 to 9.0 from other work, not quiet; the
ore emissive, `SyncStats::light_us`, the render thread's time scanning written `Full` bricks
for exposed emissive voxels and rewriting the chunks' sample ranges):** the streamed spawn's
first sync (`flythrough --headless --seed 1`) extracted 4545 samples from 3527 bricks in 0.718
and 3.253 ms (two runs). Over the autopilot's flight (`flythrough --autopilot --headless --seed
1`, 1885 frames) it read p50 0.602 ms, p99 13.327 ms, max 48.906 ms per frame, on top of the
streaming line's `update + poll + sync` (p50 8.534 ms, p99 94.288 ms in the same run); the
mirror then held 997 740 samples of the 1 048 576 reserved. The level's one upload of 383 608
bricks extracted 417 388 samples in 25.901 ms (0.175 ms with `--emissive-ore off`). The
plan's projection was under 0.1 ms per sync; the readings are over it.

**Streaming line after Plan 0027 (the staging belt, ADR-0022): still a recorded miss of the
1.0 ms line; the plan's own p50 bars are met.** Dev reference, RTX 3080 Laptop GPU, Ryzen 9
5900HS, exclusive perf lock, quiet box (each run started at a 1-minute load under 2 with no
other process above 7 % CPU), `flythrough --autopilot --headless --seed 1 [--look plain]`, the
pre-plan binary (ae58f0c) alternated with the belt binary (843c5a3), three runs each. Plain:
`sync` p50 1.397 to 1.662 ms (pre-plan 3.278 to 3.687 ms; bar 3.0 ms), `update + poll + sync`
p50 1.715 to 1.994 ms (pre-plan 3.325 to 3.783 ms; bar 3.2 ms), `sync` p99 5.9 to 6.3 ms and
max 8.8 to 9.6 ms (pre-plan 8.7 to 12.4 and 15.1 to 35.6 ms); residency p95 258 to 262 ms.
Default: `update_attrs` p99 3.61 to 3.73 ms, carry-over age max 0 ms, residency p95 129 to
131 ms, and the return hash matches in every run. The belt holds 1 to 2 chunks of 4 MiB
(4 to 8 MiB of mapped RAM, §3). A frame-pointer profile of one quiet plain flight puts
`Queue::write_buffer` at no samples and splits `sync` into narrowing (`upload_record`) 43.2 %,
the belt 25.4 %, palette scans 9.9 %, flushes 6.4 %, the fit check 4.8 %, the rest under 4 %
each. **The belt's share is a recorded miss against Plan 0027's under-5 % bar (owner,
2026-10-21):** 20.5 % of `sync` lands at the first locked instruction after the copy into the
mapped chunk and 2.3 % in recording the copies, so it is the cost of writing the bytes into
mapped memory, not of allocating it. Followup, for Plan 0028 or after it: stage the narrowed
voxels straight into the belt slice, or look into the memory type of the belt's chunks.
The first windowed reading of the `frames:` summary (owner, b4b524d, default look,
2560x1440, the overlay shown for 4326 of 5245 frames, so the march timer's readback
serialized CPU and GPU, the mirror at its 3 GiB budget): frame CPU p50 10.223 ms, p99
53.354 ms; `update + poll + sync` p50 4.432 ms, p99 36.548 ms; march GPU p50 6.571 ms; about
30 fps. It is the baseline Plan 0028's windowed flight compares with.

**Streaming after size-classed slots (dev reference, Plan 0028 Phase 4, RTX 3080 Laptop GPU,
exclusive perf lock, 1-minute load 5.90 to 9.53, not quiet; `flythrough --autopilot --headless
--seed 1 --look plain`, two runs alternated with 1d1e67c):** `sync` p50 0.168 and 0.171 ms
against 4.931 and 4.977 ms, `update + poll + sync` p50 0.172 and 0.175 ms against 5.471 and
5.493 ms, under the 1.0 ms line; `sync` p99 29.474 and 29.598 ms against 13.353 and 14.403 ms.
The default look's flight (load 1.49) reads `sync` p50 3.086 ms, p99 29.199 ms, the chunk-local
surface masks computed in it; 1d1e67c's default flight settled at `r_full` 13 (p50 0.186 ms).
On the slow adapter (`--adapter AMD`, load 0.69) the default flight reads `sync` p50 16.001 ms
over 1275 frames.

## The overlay, the cutaway, the showcase, exposure and the emissive history (Plans 0010 to 0047)

**Stats HUD (dev reference, Plan 0010, f91726f, headless `flythrough [--level] --seed 1
--render 1920x1080 --frames 300 [--hud]`, three runs each, NVIDIA GeForce RTX 3080 Laptop GPU,
Ryzen 9 5900HS):** a tool, not a frame stage, so it has no line in the table. The HUD pass
reads 0.038 ms at 1080p and scale 2 (median of the last 30 frames), against the plan's 0.1 ms
proposal. With the HUD shown on `--level`, the march reads +0.06 % (1.723 vs 1.722 ms) and the
frame mean +4.0 % (2.34 vs 2.25 ms), which includes the per-frame timer readback. `World::stats`
reads 14.85 ms on the streamed cave at full residency, so the fly-through samples it once per
240 frames while the HUD is shown. The streamed world's readings are logged in the plan, not
gated.

**The cutaway view from outside the level (dev reference, diagnostic, Plan 0025 Phase 2, the
ignored test `cutaway_steps_from_outside_the_level_at_1080p`, `--level --seed 1`, camera 40 m
outside the -x face at the centre looking +x, face normals, 1920x1080, NVIDIA GeForce RTX 3080
Laptop GPU, exclusive perf lock, 1-minute load 8.7, not quiet):** a debug view, off whenever
the camera is in air, so it has no line in the table. The steps view reads a mean of 49.53
steps per ray, p99 170, with 2434 of 2 073 600 rays at the view's 255 clamp; with the cutaway
off the same camera reads a mean of 0.91, p99 1. From 20 m out the cutaway read a mean of 58.74,
p99 201 (load 21.3). A ray through the hull steps uniform bricks eight voxels at a time and the
voxels of full bricks one at a time.

**The showcase cavern at its shots (Plan 0038 close, 2026-10-28, b9f4b08, `flythrough --source
showcase --shot NAME --headless --render 1920x1080 --frames 300 --adapter NVIDIA|AMD`, median
of 30 frames, three runs each, the shipped defaults: lamp off, indirect on at probes 16, our
upscaler at scale 1.5 (1280x720 internal), the contour-sharp look, manual exposure 1.5;
29 806 light samples; exclusive perf lock, 1-minute load 2.2 to 5.9, so loaded and
indicative):** readings, no line. RTX 3080 Laptop GPU: `hall` 5.848 to 5.906 ms (hit 1.96 to
1.97, light 1.29 to 1.30, atrous 0.48, probes 1.15 to 1.16, upscale 0.54), `chasm` 5.627 to
5.645 ms (hit 1.38 to 1.39, light 1.39 to 1.40, probes 1.35 to 1.36), `crystals` 6.549 to
6.613 ms (hit 2.51 to 2.53, light 1.39 to 1.40, probes 1.17 to 1.18). The Radeon iGPU on RADV
(`AMD Radeon Graphics (RADV RENOIR)`): `hall` 44.144 to 44.184 ms (hit 15.8, light 11.6,
probes 8.0, upscale 3.2), `chasm` 42.675 to 42.843 ms (hit 11.0, light 12.3, probes 10.5 to
10.6), `crystals` 49.436 to 49.456 ms (hit 20.4, light 12.5, probes 7.9 to 8.0). Phase 5's
readings at 654d3c6 (no upscaler, 99 326 samples before Phase 6a thinned the ore) read 10.7
to 13.5 ms and 75.7 to 100.3 ms; most of the fall is the 1.5 internal scale, which the merged
default brought. The long rays across the hall keep the hit pass the largest at `crystals`.

**Eye adaptation (Plan 0040 close, 2026-10-28; ADR-0033): the meter in the composite and the
exposure pass, under "Upscale, tone map, post".** `flythrough --level --headless --seed 1
--render 1920x1080 --frames 3000 --upscaler off --adapter NVIDIA|AMD` (1080p internal), the
spawn pose, the default look (`contour-sharp`), per-pass timestamps, median of the last 30 of
3000 frames, release; main 05a3a28 (no meter) against the plan's tip 8a3fff3, exclusive perf
lock, **quiet** (1-minute load 1.71, 1.45, 1.27 and 0.18 at the four runs; a repeat on NVIDIA,
tip then base, at 0.41 and 0.43). NVIDIA GeForce RTX 3080 Laptop GPU (dev reference): composite
0.359 to 0.429 ms (+0.070; repeat 0.360 to 0.413, +0.053), the exposure pass 0.075 ms (0.073);
light 2.078 to 2.134, temporal 0.134 to 0.136, a-trous 1.132 to 1.165 ms (repeat 2.092 to 2.075,
0.135 to 0.135, 1.094 to 1.081: within the spread, as hit's 1.363 to 1.395, which the plan does
not touch). AMD Radeon Graphics (RADV RENOIR, the slow adapter, by `--adapter AMD`): composite
2.869 to 2.975 ms (+0.106 ms), the exposure pass 0.060 ms; light 15.435 to 15.478, temporal
1.133 to 1.136, a-trous 5.196 to 5.212 ms. Meter plus pass: about 0.13 to 0.15 ms on the dev
box and 0.17 ms on the iGPU, above the plan's guesses (0.03 to 0.08 ms) and inside the 1.5 ms
line. Phase 4's loaded readings (dedd83c against e9879cc) are superseded.

**Static emissive light on a long guarded history and probe slices spread by a hash (Plan 0047
Phase 6, 2026-10-28, the close's readings at v0.36.0; ADR-0036, ADR-0023).** `flythrough --level --headless --render 1920x1080
--frames 300 --adapter NVIDIA|AMD --lamp on|off`, the spawn pose, the defaults (`own` 1.5, half
lighting, 64 rays one in 8, emissive history 256, guard on, reuse cap 20), per-pass timestamps,
median of the last 30 frames, release, exclusive perf lock, memory cap, on AC (power "Not
charging" at every run's start and end). The base is the release binary of 93a2c72's tree
(slices by `slot mod slices`, emissive history 32, the guard in); the tip is 67872f8's tree plus
the `--reuse-m-cap` flag. Base and tip runs interleaved, three each. No `VEIN_POSE` run: the
fly-through has no pose flag. Probe update ms per run, base then tip:

| adapter, lamp, load at the runs' starts | probes (update) base | probes (update) tip | median, tip against base | gather |
|---|---|---|---|---|
| Radeon (Cezanne, RADV), off, **quiet** (0.79 to 0.99) | 7.277, 7.334, 7.303 | 7.606, 7.635, 7.610 | 7.610 against 7.303, +4.20 % | 0.574 to 0.575 / 0.572 to 0.573 |
| RTX 3080 Laptop, on (0.96 to 2.17) | 1.171, 1.175, 1.201 | 1.207, 1.189, 1.206 | 1.206 against 1.175, +2.6 % | 0.098 to 0.099 / 0.097 to 0.098 |
| RTX 3080 Laptop, off (1.54 to 1.79) | 1.111, 1.102, 1.105 | 1.120, 1.109, 1.115 | 1.115 against 1.105, +0.9 % | 0.098 to 0.099 / 0.098 |
| Radeon (Cezanne, RADV), on (0.92 to 1.54) | 7.871, 7.969, 7.854 | 8.155, 8.146, 8.140 | 8.146 against 7.871, +3.5 % | 0.599 to 0.600 / 0.600 |
| Radeon (Cezanne, RADV), off (1.06 to 2.32) | 7.635, 7.396, 7.340 | 7.711, 7.652, 7.655 | 7.655 against 7.396, +3.5 % | 0.574 to 0.575 / 0.572 to 0.573 |

The bar (Plan 0047 Phase 4 done-when 6): the update at most 5 % over its base on each adapter,
the Radeon's lamp-off figure read quiet; read +4.20 %. The tip's lighting passes, RTX 3080 Laptop
lamp on: gradient 0.083 to 0.084 ms (bar 0.15), light 0.816 to 0.826, temporal 0.080 to 0.081
(light + gradient + temporal 0.98 to 0.99 ms, bar 6.0), a-trous 0.483 to 0.488 ms (bar 3.0);
lamp off: 0.084 to 0.085, 0.758 to 0.759, 0.080 to 0.081, a-trous 0.486 to 0.488. Radeon, lamp
on: gradient 0.454 to 0.460, light 7.004 to 7.132, temporal 0.618 to 0.626, a-trous 2.371 to
2.398; lamp off (quiet): 0.461 to 0.462, 6.511 to 6.531, 0.612 to 0.622, 2.371 to 2.377
(readings, no bar). The frame's CPU time (the hashed slices' update list is filtered over all
32 768 slots on the CPU each frame), RTX: base 0.439 to 0.461 ms, tip 0.523 to 0.592 ms.
`Frame::frame_bytes` reads 184 956 992 B on both: the slice hash adds 0 B.

## The lab modes removed (Plan 0052)

**The lab modes removed (Plan 0052 Phase 9, the close's reading at v0.37.0).** The upscaler's
losing reconstructions, fetches, blends and still clips, their `UpTuning` selectors, and the
uniform candidate draw are gone. `flythrough --level --headless --render 1920x1080 --frames 300
--adapter NVIDIA|AMD` at the defaults (`own` 1.5, 1280 x 720 internal, half lighting, the
level's lamp on), per-pass timestamps, median of 30 frames, release, exclusive perf lock, base
`c7ed5a5` (before the phase) and tip `891655a` interleaved, three runs each, 1-minute load 1.28
to 2.45 at the runs' starts. Milliseconds, base runs / tip runs:

| adapter | hit | light | upscale |
|---|---|---|---|
| RTX 3080 Laptop | 0.586, 0.602, 0.594 / 0.592, 0.589, 0.587 | 0.884, 0.913, 0.897 / 0.888, 0.883, 0.881 | 0.540, 0.555, 0.549 / 0.496, 0.494, 0.491 |
| Radeon (Cezanne, RADV) | 4.277, 4.262, 4.339 / 4.265, 4.300, 4.286 | 7.150, 7.024, 7.046 / 7.019, 7.039, 7.029 | 3.273, 3.239, 3.282 / 2.995, 3.009, 3.015 |

Hit and light inside the base's spread on both adapters; the upscale pass about 10 % lower on
the RTX and 8 % lower on the Radeon. **Drift, not this plan's:** on this command line the RTX
light pass has read 0.88 to 0.91 ms since before Plan 0052 (the `c7ed5a5` base), 7 to 8 % above
Plan 0047 Phase 6's lamp-on 0.816 to 0.826 ms above; the Radeon reads inside 0047's spread. The
bisect between 0047's close and `c7ed5a5` is owed (Plan 0052's Followups). No hit-pass figure
for this command line existed before this reading.

No frame may stall on paging: work attributable to streaming on the render thread is capped at
the streaming line above; the rest runs on background threads.

## The frame ledger of 2026-10-31 (retired)

The ledger Plan 0054's field surface was judged against (three surface scenarios, the slices
reserved for the systems not yet in the frame, read under the engine's own upscaler) is
retired: Plan 0054 closed on honest cubes, Plan 0102 removed that upscaler (ADR-0086), and
nothing cites its figures. It is read at commit `9a1613b8`, this file's lines 732 to 898. Two
readings from its notes stand on their own. At Plan 0065's close (`03b00ab`) the default frame
(FSR 2 at 1.5 to 2530 x 1378, half lighting tier, the baked store, lamp on, at rest) read
4.097 ms GPU at the vein and 8.569 ms at the hall on the RTX 3080 Laptop, 30.450 and 72.922 ms
on the RADV RENOIR, FSR 2's passes 2.144 to 2.170 and 15.715 to 15.720 ms of it ([Plan 0065's
readings log](../plans/done/logs/0065.md), Phase 7). At Plan 0102's base (`be97152a`, Portable's
853 x 480 to 1280 x 720, loaded) `own`'s upscale and sharpen passes read 0.380 ms on the RTX
and 1.790 ms on the RENOIR against FSR 2's 0.640 and 4.077 ms ([Plan 0102's readings
log](../plans/done/logs/0102.md), Phase 1).

## The defaults since Plan 0055: no detail, FSR 2 at 1.5 and the far normal (Plans 0055 and 0056)

**Procedural detail removed (Plan 0055 Phase 1, RTX 3080 Laptop GPU, showcase start, headless,
2530 x 1378 from 1687 x 919, `--upscaler fsr2`, median of 30 of 300 frames, perf lock, 1-minute
load 5.3 to 6.9, three runs alternated with the c09aa5b binary at `--rock-detail 4,0`):** hit
2.793, 2.815 and 2.846 ms against 2.800, 2.828 and 2.826; GPU frame 10.388, 10.439 and 10.530 ms
against 10.436, 10.531 and 10.525; composite 0.259 to 0.260 ms against 0.273.

**FSR 2 at 1.5 the fly-through's default (Plan 0055 Phase 2, tree on 4ec2b34, `flythrough
--headless --frames 300`, GPU frame median of the last 30, perf lock, 1-minute load 0.59 to
1.43).** Frame in ms, FSR 2 against ours. RTX 3080 Laptop GPU at 2530 x 1378 from 1687 x 919:
showcase start 10.348 and 10.399 against 8.632 and 8.652, `--level --pose vein` 7.400 and 7.520
against 5.426 and 5.449; FSR 2's passes read 2.932 to 2.958 ms, over §2's 1.5 ms upscale line,
ours 0.928 to 1.301 ms (upscale plus sharpen). RADV RENOIR at 1920 x 1080 from 1280 x 720:
showcase start 48.360 against 41.677, vein 32.865 against 26.124; FSR 2's passes 9.967 to 9.983
ms, ours 3.655 to 3.864 ms.

**The fly-through's defaults with the far normal at `[2, 6]` (Plan 0055 Phase 5, tree on e9f0d55,
`--headless --frames 300`, median of the last 30, perf lock, 1-minute load 1.16 to 1.49).** RTX 3080
Laptop GPU at 2530 x 1378 from 1687 x 919: showcase start frame 11.799 and 11.936 ms (hit 4.264,
4.306), `--level --pose vein` 7.482 and 7.519 ms (hit 0.632, 0.637). RADV RENOIR at 1920 x 1080 from
1280 x 720, FSR 2: showcase start 55.063 and 54.998 ms (hit 21.078) against 48.468 and 48.725 (hit
14.47) with `--look face` and 51.023 and 51.034 (hit 17.007) at `[1, 2]`; vein 33.107 and 33.206 ms
(hit 3.05 to 3.08) against 33.131 and 34.344 (hit 3.04 to 3.26). The hall shot's crops and the other
settings are in `docs/plans/logs/0055.md`.

**The aliasing spike's arms and candidates (Plan 0056 Phase 3, tree on 879c452 plus the phase,
`flythrough --headless --frames 300`, GPU frame median of the last 30, exclusive perf lock, three
alternated rounds; 1-minute load 1.8 to 2.8 in round 2 but for the RADV vein's `own`, native,
scale-1 and cap runs (3.7 to 11.3), up to 26 in rounds 1 and 3. Most round-2 runs and every
run of rounds 1 and 3 read over 2, so every figure here is loaded (indicative)).** Frame in ms, round 2, showcase start then `--level --pose vein`. RTX 3080
Laptop GPU at 2530 x 1378 from 1687 x 919: main's 38cd29a binary 14.996 and 8.125; the default
(FSR 2 at 1.5, far normal `[2, 6]`) 12.340 and 8.013; `[1, 2]` 11.260 and 7.938 (hit 3.369
against 4.397); `--look face` 10.828 and 7.803 (hit 2.932); `--sharpen 0` 12.255 and 7.755; `own`
10.329 and 5.827 (upscale plus sharpen 1.025, 0.984); native 19.662 and 9.204 (hit 10.233);
FSR 2 at scale 1 with `[3, 9]` 25.662 and 15.126 (FSR 2's passes 5.063, 5.344); `--emitter-cap 1
--dither on` 12.896 and 8.003 (FSR 2's passes 3.024 against 3.125). RADV RENOIR at 1920 x 1080
from 1280 x 720: main 54.949 and 33.060; default 54.954 and 32.842; `[1, 2]` 50.795 and 32.888;
`face` 48.394 and 33.273; `--sharpen 0` 54.057 and 32.780; `own` 48.101 and 30.154; native
88.231 and 49.668; FSR 2 at 1 with `[3, 9]` 105.626 and 73.771 (FSR 2's passes 16.130 at the
start); cap and dither 54.961 and 43.231 (the vein's round 2 at load 11.3; rounds 1 and 3 33.071,
33.084). `frame_bytes` with every knob off equals main's: 483 147 556 B at 2530 x 1378 and
309 377 468 B at 1080p; FSR 2 at 1 reads 808 972 340 and 503 318 268 B. All three rounds and the
per-pass lines are in `docs/plans/logs/0056.md`.

## The baked light store and the live queue (Plans 0057 to 0067)

**The table's fix pass (Plan 0057 Phase 7, 2de29c6, `preload_level_readings`, 1687 x 919, half-resolution lighting, cost only, exclusive perf lock, load 1.5 to 8.5, loaded in the base's runs; base 4cc0fa1's renderer).** Medians in ms, patch then vein. RTX 3080 Laptop GPU, walking: light 0.7265, 1.1694 (base 0.7447, 1.1320), preload 0.0558, 0.0510, temporal 0.1056, 0.1083, gradient 0.1238, 0.1507, blend 0.1345, 0.1926. At rest, every face in view capped: light 0.0518, 0.0501, temporal 0.1067, 0.1049, gradient 0.0089, 0.0092, blend 0.0076, 0.0081. Radeon (RADV RENOIR), walking: light 5.9693, 9.8796 (base 5.9214, 9.6856), preload 0.0872, 0.0683, temporal 0.8684, 0.9105, gradient 0.6146, 0.8524, blend 0.6398, 1.3835; at rest light 0.3273, 0.3216, temporal 0.8687, 0.8608, blend 0.0041, 0.0041. **Radeon lighting walking is over the 6.0 ms line at the vein, in the base and on the tip.** The walk's slice frames were not read on their own. Against the plan's bar of at most 0.25 ms added on the RTX: the blend's 0.13 and 0.19 ms walking and 0.008 ms at rest are under it, read beside loaded base rows. Per-pass rows are in `docs/plans/logs/0057.md`, Phase 7.

**The loaded light's brick store against the table (Plan 0059 Phase 12, 393aa68 plus the pre-roll's tick fix, release, exclusive perf lock).** The lighting line here is gradient, preload, light, fill, blend, temporal, probes and gather (the amendment of 2026-11-09 adds the temporal pass). At rest (`rest_readings`, 120 timed frames after 1024 still frames, lamp off, far normal 1..2, load about 1): RTX 3080 Laptop GPU at 2530 x 1378, baked against table, native: vein 3.86 against 1.36 ms (temporal 3.52 against 0.92), hall 3.80 against 6.06 (temporal 3.41 against 1.12); FSR 2 at 1.5: vein 1.69 against 0.64 (temporal 1.54 against 0.39), hall 1.72 against 4.60 (temporal 1.55 against 0.48). RADV RENOIR at 1280 x 720, native: vein 3.22 against 3.04, hall 3.10 against 34.00 (light 20.26, blend 10.55 on the table); FSR 2 at 1.5: vein 1.37 against 1.35, hall 1.42 against 25.48. Walking (the autopilot of section 5's protocol, `--seed 1`, p50 per pass over the flight, loaded by the flight's own workers to 8 to 15): RTX at 2530 x 1378, FSR 2 at 1.5, queue against table: light 0.321 against 0.534, temporal 0.092 against 0.076, probes 0.191 against 0.165, gather 0.172 against 0.135, preload 0.000 against 0.061; native: light 0.771 against 0.863, temporal 0.267 against 0.155; march GPU p50 5.496 against 4.855 ms (FSR 2) and 7.219 against 5.019 (native). RADV RENOIR at 1280 x 720, FSR 2 at 1.5: light 0.697 against 2.603, temporal 0.145 against 0.145; march p50 8.536 against 11.004 ms. The queue's slice walking on the RTX: p50 weighted by submits 1.50 ms in both flights, max 10.82 (FSR 2) and 6.29 ms (native). At the hall with an empty queue: 0 bake submits a second. **The à-trous pass alone reads 2.96 to 6.95 ms on the RTX and 4.26 to 10.85 on the RENOIR in either light, over the 3.0 ms denoise line.** Rows in `docs/plans/logs/0059.md`, Phase 12.

**The loaded light's streaming CPU re-read quiet (Plan 0059's fix pass, a4fbbd8 and 4b2de1e, release, exclusive perf lock, 2026-11-09).** The autopilot of section 5's protocol, `--seed 1`, RTX 3080 Laptop GPU at 2530 x 1378, FSR 2 at 1.5, the table (4b2de1e) and the live queue (4b2de1e, a4fbbd8's parent and a4fbbd8) alternated over two rounds, each run started at a 1-minute load of 1.41 to 1.49 (the flight's workers raise it to 6 to 9). Streaming CPU per frame p50: table 3.551 and 4.160 ms, queue 3.420 to 4.036 ms; p99 45.9 to 83.6 ms in both lights; the sync stage is most of it in every arm (3.19 to 3.90 ms p50). Phase 12's 10.0 and 19.8 ms were runs started at load 5.2 and 12.0. The queue's own step, outside that figure, reads 1.118 and 1.259 ms p50 before Plan 0059's fix pass and 1.029 and 1.019 after (p99 17 to 19 ms). The workers' face masks: mean 177.8 us a chunk, max 5.7 ms over 90 702 chunks. Residency p95 314 to 354 ms in both lights. The vein piece's brick records on the RTX against RADV RENOIR: equal words 0.9998, |levels| p99 0.000, max 0.204. Rows in `docs/plans/logs/0059.md`, Fix pass.

**The window's pacing, the frame's waits and the streaming CPU (Plan 0064 close, a9298c6, release, exclusive perf lock, 2026-11-11).** Windowed (Phase 1, 24 runs, RTX 3080 Laptop GPU rendering, AMD iGPU compositing under Hyprland, panel 2560 x 1440 at 165 Hz, `Immediate` granted for `AutoNoVsync`, load 0.9 to 3.6): wall p50 with a frame callback before each present (`--pace compositor`, the pacing before the plan) 13.0 to 17.2 ms, without one (`--pace free`, the default since) 10.6 to 13.5 ms; compositor wall p99 18.2 to 19.3 ms (three refreshes) in every cell. Windowed at the tip (2552989, the code of a9298c6; the owner's session, 8 runs, HUD shown, two rounds, load 1.2 to 1.8, same machine and present mode), against Phase 1's HUD-shown cells: `free` wall p50 level 11.24 to 11.27 against 11.68 to 11.78 ms, showcase 12.19 to 12.27 against 13.36 to 13.48; `compositor` level 14.93 to 15.01 against 13.75 to 14.14, showcase 18.02 to 18.18 against 16.77 to 17.23; frame CPU p50 3.8 to 4.5 ms in every run against 1.5 to 2.4; no blocking GPU read in any run. The RADV RENOIR's window is unread. Headless, the autopilot of section 5's protocol, `--seed 1`, 1280 x 720, Phase 1's start 37f6845 against the tip, three alternated rounds, loaded by the flights' own workers to 5 to 13: RTX frame CPU p50 8.7 to 9.8 against 8.8 to 9.9 ms, p99 71 to 105 against 69 to 105; streaming CPU p50 0.2 to 3.0 against 0.2 to 3.4 ms (two states), p99 50 to 84 against 45 to 81; residency p95 302 to 341 against 301 to 338 ms. RADV RENOIR frame CPU p50 6.86 to 7.02 against 6.70 to 6.85 ms, p99 57 to 61 against 58 to 59; streaming p50 2.66 to 2.71 against 2.61 to 2.62, p99 43.3 to 44.2 against 43.3 to 43.8; residency p95 304 to 310 against 302 to 304 ms. The frame path's blocking GPU reads: 608 over 300 lavapipe frames before, 0 after. A sync time budget of 2, 4 or 8 ms (`--sync-ms`, off by default) put residency p95 at 3.0 to 13.7 s on the RTX against 0.26 to 0.30 s without one; bounding selection too and keeping deferred chunks' sizes (Phase 4b, 00731f9, three rounds, loaded 7.6 to 11.6) read 6.6 to 6.9 s at 2 ms, 3.8 to 4.1 s at 4 and 2.7 to 2.8 s at 8 against 0.30 s at none, streaming p99 31.5 to 31.6, 38.9 to 41.9 and 92.4 to 125.4 ms against 44.5 to 48.6, so the default stays none. The window's frame CPU rise (1.5 to 2.4 ms p50 before, 3.8 to 4.5 at the tip) is the live queue's step at rest, Plan 0060's (close review): at the tip the queue empties within 5 to 10 s and its step reads 2.84 to 3.56 ms p50 on every per-second line after that, against 0.43 to 1.21 ms in Phase 1's runs, where the queue kept baking; Plan 0067 owns it. Rows in `docs/plans/logs/0064.md`, Phases 1, 4, 4b and 5.

**The baked light's wasted work removed (Plan 0065 close, base 486a53e against the tip 03b00ab, `reading::pass_readings`, release, exclusive perf lock, 2026-11-11).** 1687 x 919 to 2530 x 1378, FSR 2 at 1.5, far normal `[2, 6]`, the brick store baked first, mean of 120 timed frames after 128 still ones; vein and hall, half and full lighting tier, lamp off and on, at rest and walking. RTX 3080 Laptop GPU (load 0.95 / 0.49 base, 0.96 / 0.76 tip): temporal 0.319 to 0.563 against 0.069 to 0.121 ms at the half tier and 1.270 to 2.509 against 0.248 to 0.436 at the full; a-trous with the lamp off 0.759 to 0.790 against 0.260 to 0.299 (half) and 2.991 to 3.236 against 0.986 to 1.011 (full), with the lamp on unchanged at the half tier (0.757 to 0.796 against 0.783 to 0.812) and 3.134 to 7.953 against 3.088 to 3.321 at the full; FSR 2's passes 2.855 to 4.725 against 2.103 to 2.424 (fsr2 depth clip 0.669 to 1.148 against 0.306 to 0.435, the tone pass not dispatched with sharpening on), **still over the 1.5 ms upscale line**; hit at the hall 4.129 to 4.323 against 4.127 to 4.955 at `[2, 6]`, and at `[1, 2]` 2.981 to 3.577 against 2.945 to 3.167 (476fa67, the tip's hit pass); frame total 4.960 to 21.394 against 3.414 to 12.650. RADV RENOIR (load 0.13 to 1.28 base, 0.76 / 1.92 tip): temporal 0.936 to 1.015 against 0.550 to 0.944 (half), 3.943 to 4.278 against 2.221 to 4.099 (full); a-trous lamp off 4.020 to 4.092 against 2.087 to 2.113 (half) and 19.089 to 19.335 against 8.552 to 8.642 (full), lamp on unchanged (19.047 to 19.348 against 19.126 to 19.389 at the full tier, **over the 3.0 ms denoise line**); FSR 2's passes 17.147 to 17.495 against 15.691 to 16.058; hit at the hall 44.021 to 46.424 against 43.190 to 45.657. `frame_bytes` unchanged. The queue's step moved to Plan 0067. Rows in `docs/plans/logs/0065.md`, Phases 1 to 5 and 7.

**The store read by the far normal and the filters weighed by face (Plan 0061 Phases 2 and 5, the release binary of c327f6a's code, `flythrough --headless --hud --frames 300`, three alternated rounds, exclusive perf lock, 2026-11-11; 1-minute load at the lock 0.64 to 9.32, 80 of 96 runs at 2 or above, so loaded (indicative)).** FSR 2 at 1.5, half light, medians of the rounds' last-30 medians. RTX 3080 Laptop GPU at 2530 x 1378: the hall at far normal `[2, 6]`, GPU frame 7.241 ms with the store read by face and `rec.n` weights (the library's defaults), 7.379 at the fly-through's defaults since Plan 0061 (store read `normal`, weights `face`), temporal 0.077 against 0.163 ms; the vein 4.663 against 4.795, a-trous 0.833 against 0.903. RADV RENOIR at 1920 x 1080: the hall 40.948 against 41.159 ms, temporal 0.367 against 0.578; the vein 19.766 against 20.214, **a-trous 2.701 against 3.187, over the 3.0 ms denoise line with the face weights**. At `[1, 2]` the read adds 0.01 ms (RTX) and 0.06 ms (RADV) to the hall's temporal pass. Every arm and pass is in `docs/plans/logs/0061.md`, Phase 2, done-when 6.

**The live queue's step, the bake budget and the missing light (Plan 0067 Phase 7, the tip 98c10a0's code with main merged against Phase 1's binary 87bf0d2 = the start commit 4bc8100 plus timers, release, headless, exclusive perf lock, quiet starts at a 1-minute load of at most 2, 2026-11-12).** RTX 3080 Laptop GPU at 2530 x 1378 (FSR 2 at 1.5), RADV RENOIR at 1280 x 720. The patch at rest (`--level --pose patch`): the start commit's queue opens and withdraws the same job every step (step p50 3.262 ms RTX, 3.794 RENOIR; frame CPU p50 4.426 and 4.622); the tip drains in 155.9 s on the RTX with 0 withdrawn, drained step p50 0.075 ms, frame CPU p50 1.680, p99 4.916; the RENOIR is still refining at 200 s (step p50 0.283, frame CPU 1.118). The cave glide at 150: RTX regime B, step p50 14.716 before and 12.980 after, p99 29.468 and 28.767; RENOIR regime A, 0.447 and 0.541. The autopilot of section 5's protocol (`--seed 1`): regime A after 2 to 3 B lines on both binaries; A's step p50 0.93 to 1.29 ms before (3 runs) and 1.23 to 1.54 after (4 runs); step p99 18.5 to 23.2 and 16.5 to 21.4; frame CPU p50 10.6 to 36.8 ms on both binaries, swinging with `update + poll + sync` (p50 3.5 to 24.9), so no frame-CPU difference is read; residency p95 316 to 366 and 318 to 379 ms. Pinned: `--coarse 0` (A) non-opening p50 0.966 and 1.060 ms, opening 6.655 and 3.487, p99 13.718 and 10.319; `--near 0` (B) opening p50 10.706, then 7.982 under `black` and 9.180 to 9.404 under the default `chain`, whose first-block fallback fades (`fades` 1.05 to 1.10 ms p50) and their summaries (0.61 to 0.63) the B step pays. The temporal pass under `chain`: 0.126 ms (rest) and 0.182 (glide) on the RTX, 0.265 and 0.322 on the RENOIR. The store at the level: 15.5 MB, summaries 88 704 B, parent table 19 964 B; in the glide 10.2 MB, 54 600 B and 627 956 B. The owner's window (2f3450f, windowed, HUD, free pacing): the patch at rest wall p50 10.041 ms, p99 14.357, frame CPU 2.555, march 4.555; the streamed cave wall p99 51.6 to 78.4 ms with the sync's p99 36.8 to 48.3; the RENOIR at the window's size wall p50 46.9 to 51.0 ms, GPU-bound. Rows in `docs/plans/logs/0067.md`, Phases 6 and 7.

## The sync's stages on the render thread (Plans 0070 and 0074)

**The sync's stages cut on the render thread (Plan 0070 Phase 5, ef0b55c against bdca60a, release, exclusive perf lock, 2026-11-13, clocksource `hpet`).** The RTX 3080 Laptop host's kernel had marked the TSC unstable (`hpet`, about 1.7 us a clock read); figures on another clocksource are not compared with these. The tester's cave and castle benches headless (RTX 3080 Laptop GPU at 2530 x 1378, RADV RENOIR at 1280 x 720), three rounds alternated, each run started at a 1-minute load of 2 or less: `update + poll + sync` p99 cave 22.8 to 24.6 ms against 42.7 to 45.4 at the base, castle 24.4 to 28.2 against 44.6 to 47.2, over Plan 0067's 16.6 ms in both; sync p50 15 to 19 us against 180 to 184; the cave sync's `alloc` p99 6.9 to 7.4 ms against 26.0 to 27.2 (the emitter rescan set as dense bits) and `light_place` p50 2 to 3 us against 165 to 167 (the light walks on change); the tip's largest p99 stage is `light_note` (8.2 to 8.4 ms, `exposed_emitters`). The autopilot of section 5's protocol (`--seed 1`, 1280 x 720, RTX, three rounds, loaded by the flights' workers to 6.8 to 8.9): streaming CPU per frame p50 0.038 to 0.039 ms against 0.826 to 6.964, p99 26.4 to 27.9 against 47.6 to 74.1; residency p95 212 to 213 ms against 311 to 333. The fly-through `B` line's sync 2.05 to 2.06 ms against 2.59 to 2.62. The owner's window (Phase 6, windowed, HUD on, both adapters, runs started at loads of 0.1 to 7.7): "overall TIP is slightly better for fps, picture is same"; `update + poll + sync` p99 by hand 21.1 to 28.6 ms at the tip against 41.1 to 161.0 at the base; in the RTX's `--glide 300` cave flight the per-second `light place` p99 read over 20 ms in 19 of the tip's 30 lines (max 846 ms) and 12 of the base's 73 (max 330 ms), never seen headless. Rows in `docs/plans/logs/0070.md`, Phases 2 to 6.

**The sync's light stages (Plan 0074 Phase 4, d20bf31 against its Phase 1 binary, release, exclusive perf lock, 2026-11-14, clocksource `hpet`, lamp off).** The tester's cave and castle benches headless (RTX 3080 Laptop GPU at 2530 x 1378, RADV RENOIR at 1280 x 720), three rounds alternated, each run started at a 1-minute load of 2 or less: `update + poll + sync` p99 cave 18.3 to 23.7 ms (RTX) and 18.0 to 18.7 (Radeon) against 23.5 to 26.2 at the base, castle 20.4 to 22.7 against 24.5 to 25.8, over Plan 0067's 16.6 ms in both; `light_note` p99 2.5 to 2.6 ms against 8.3 to 8.5 (exposed emitters by masks, the chunk's lists looked up per record; 68.0 to 70.5 % under), with one Radeon castle round at 4.2 ms; the tip's largest p99 stage is `alloc` (7.3 to 8.8 ms). The windowed `light place` spikes were not reproduced headless: glide 1000 at the headless step reads no line over 20 ms at the tip or the base (max 19.4 and 17.1 ms), no eviction in any run, and in Phase 1's thread-CPU reading build the place stage's CPU time stays about 3 ms while its wall above that is off-CPU. The glide's `update + poll + sync` p99 54.5 to 55.2 ms against 62.4 to 64.6. The autopilot of section 5's protocol (`--seed 1`, 1280 x 720, RTX, loaded by the flights' workers to 6.9 to 8.6): streaming CPU per frame p50 0.038 to 0.039 ms at both; residency p95 188 to 212 ms against 210 to 211. The fly-through `B` line's sync 1.89 to 1.92 ms against 2.02 to 2.11. The owner's window (Phase 5, windowed, RTX, HUD on, runs started at loads of 1.1 to 7.9): "no difference" in the picture, the hitches "mostly same"; by hand, in the castle and on the tester's cave path no line's `light place` over 20 ms and no eviction; in the `--glide 300` cave flight the light buffer fills and from about 4 s in every second's slowest sync is `light place` (up to 1186 ms at the tip and 1050 ms at the base, over up to 3697 evictions and 99.9 M scan steps, r 0.997 to 0.9996 against the scan steps), the owner's "staggers at 30 to 40 s, fps drops to 15", while `alloc` stays at 5.2 to 7.6 ms. Rows in `docs/plans/logs/0074.md`, Phases 1, 3, 4 and 5.

## The list of lights and the frame's bind groups (Plans 0058 and 0044)

**The list of analytic lights (Plan 0058, the Phase 3 cost table at a616204 and Phase 5g at 71b4478, release, headless, `--level --seed 1`, 1920 x 1080, FSR 2 at 1.5, the frame line's median of 30 timed frames after 900, exclusive perf lock, each run started at a 1-minute load of 2 or less except one 8-light arm at 9.4 that was rerun at 15.3, one round each against the plan's three).** RTX 3080 Laptop GPU, lamp off, at the spawn: the light pass reads 0.031 ms with no light, then 0.142, 0.328, 0.730, 1.430 and 2.699 ms at 1, 2, 4, 8 and 16 list lights. That is 0.167 to 0.175 ms per light in reach, against the plan's projection of 0.08 to 0.12. At the vein it reads 0.031 ms with none, 0.556 at 8 and 1.050 at 16. The GPU frame is 2.181 ms with none and 5.314 ms with sixteen (5.406 with the lamp and fifteen). RADV RENOIR at the spawn: the light pass reads 0.221 ms with none and 24.790 ms at sixteen, 1.54 ms per light, and the GPU frame 17.072 against 43.882 ms. At the vein it reads 8.974 ms at sixteen and the frame 26.900. **The RENOIR's light pass at sixteen is over section 2's 6.0 ms lighting line**. The plan claims no line, and Plan 0069's Portable profile caps the count (4, a guess). Denoise: any shaded light switches off Plan 0065's lamp-off skips, so with one light or more the a-trous at 4 iterations reads 0.537 to 0.562 ms (0.164 with none) on the RTX, 0.296 to 0.310 at 2 and 0.176 to 0.186 at 1. The RENOIR reads 3.220 to 3.243 ms at 4 with any light or the lamp, over the 3.0 ms denoise line. Temporal: 0.088 to 0.096 ms on the RTX against 0.055. Probes and gather with the lamp's bounce on: 0.006 and 0.126 to 0.161 ms with 0, 1 or 4 flagged lights at 900 frames, which is the frozen channel (0.138 ms probes at 300 frames). The steps view counts exactly one shadow ray per light in reach per casting pixel. The sync's stages are unmoved: the list never reaches the mirror. Rows in `docs/plans/logs/0058.md`, Phase 3 and Phase 5g.

**The frame's bind groups kept and the march's discarded reads removed (Plan 0044 Phases 3 and 5, base 371fa7a, Phase 3 2056310, tip 777abc0, release, headless, `flythrough --autopilot --headless --seed 1`, the defaults: 1280 x 720 output, FSR 2 from 853 x 480, half lighting, streamed level; the three binaries alternated over two rounds, exclusive perf lock, each run started at a 1-minute load of 2.00 or less, 1.63 to 2.36 at the lock, 2026-11-15/16).** p50 in ms, base then tip, per round. RTX 3080 Laptop GPU: march GPU 1.574, 2.397 against 1.478, 1.436 (the base's rounds swing with the flight's frame count, 3434 and 2457 frames; the tip's read 4082 and 3969); hit pass 0.084, 0.127 against 0.081, 0.084; light pass 0.109, 0.191 against 0.089, 0.090. RADV RENOIR: march GPU 9.047, 8.799 against 8.941, 8.972; hit pass 0.906, 0.946 against 0.925, 0.852; light pass 0.644, 0.639 against 0.640, 0.641; the Phase 3 binary alone read 9.427 and 9.195 there, inside the flight-to-flight swing. Encode CPU (`gpu_frame.rs` `reading::encode_cpu_time_at_the_default_sizes`, 853 x 480 to 1280 x 720 under FSR 2, 300 encodes, loaded 3.7 to 9.5): p50 0.20 to 0.03 ms on the RTX and 0.22 to 0.06 ms on the RENOIR. The hit and light passes are far under the 3.0 and 6.0 ms lines here; the upscale line stays over under FSR 2 (above). Rows in `docs/plans/logs/0044.md`, Phase 3 and Close.

## The outdoor frame: the sun, the sky and the tester's bench (Plans 0032 and 0088)

**The sun and the sky on the outdoor hills (Plan 0032 Phase 7, a68f2659 plus Phase 7's tree, release, headless, `flythrough --source outdoor --headless --seed 1 --render 1920x1080 --frames 300` at main's defaults: FSR 2 at 1.5, the far normal 2..6, the coarse shadow walk, half lighting, one sky ray; median of the last 30 frames, three runs each, the median of the three; exclusive perf lock).** NVIDIA GeForce RTX 3080 Laptop GPU (driver 615.78.08, the default adapter, dev reference) and AMD Radeon Graphics, RADV RENOIR (Mesa 26.2.5, `--adapter AMD`, the slow adapter). The base rows are the level's and the cave's spawns with no sky at 356b32a1 (Plan 0069's tip, this branch's base). Every run's 1-minute load was 3.2 to 36.6 (the flights' own workers), so each reading is loaded (indicative). Every streamed run but one AMD noon and one AMD noon sky-off run reached full residency after its frame 270 (the ready time plus 270 median frames), so those are unsettled; the level is not streamed. Times in ms; "sky" sums the three sky passes.

| adapter | run | GPU frame | sky | light | temporal | atrous | composite | exposure |
|---|---|---|---|---|---|---|---|---|
| RTX 3080 Laptop | outside, 12:00 | 5.593 | 0.079 | 1.040 | 0.086 | 0.415 | 0.145 | 0.032 |
| RTX 3080 Laptop | outside, 12:00, `--sky off` | 4.851 | 0 | 0.203 | 0.088 | 0.431 | 0.142 | 0.033 |
| RTX 3080 Laptop | outside, 00:00 | 5.463 | 0.077 | 1.010 | 0.085 | 0.407 | 0.145 | 0.032 |
| RTX 3080 Laptop | outside, 00:00, `--sky off` | 5.030 | 0 | 0.211 | 0.091 | 0.446 | 0.144 | 0.034 |
| RTX 3080 Laptop | inside, 12:00 | 5.053 | 0.084 | 0.893 | 0.084 | 0.470 | 0.147 | 0.034 |
| RTX 3080 Laptop | inside, 12:00, `--sky off` | 4.217 | 0 | 0.111 | 0.083 | 0.478 | 0.145 | 0.034 |
| RTX 3080 Laptop | base, level | 3.310 | 0 | 0.099 | 0.098 | 0.623 | 0.164 | 0.036 |
| RTX 3080 Laptop | base, cave | 5.940 | 0 | 0.261 | 0.153 | 1.041 | 0.231 | 0.053 |
| RADV RENOIR | outside, 12:00 | 45.810 | 0.316 | 10.515 | 0.640 | 2.542 | 1.320 | 0.029 |
| RADV RENOIR | outside, 12:00, `--sky off` | 37.292 | 0 | 1.223 | 0.685 | 2.692 | 1.453 | 0.029 |
| RADV RENOIR | outside, 00:00 | 45.716 | 0.315 | 10.512 | 0.626 | 2.539 | 1.313 | 0.029 |
| RADV RENOIR | outside, 00:00, `--sky off` | 36.032 | 0 | 1.206 | 0.631 | 2.538 | 1.305 | 0.029 |
| RADV RENOIR | inside, 12:00 | 37.519 | 0.315 | 8.224 | 0.641 | 2.630 | 1.398 | 0.029 |
| RADV RENOIR | inside, 12:00, `--sky off` | 29.423 | 0 | 0.768 | 0.627 | 2.604 | 1.331 | 0.029 |
| RADV RENOIR | base, level | 20.802 | 0 | 0.621 | 0.718 | 3.298 | 1.433 | 0.029 |
| RADV RENOIR | base, cave | 22.927 | 0 | 0.860 | 0.712 | 3.306 | 1.437 | 0.029 |

The default look is `face`, so the noon run is also the `--look face` reading. The runs and the
per-run figures are in `docs/plans/logs/0032.md`, Phase 7.

**The forest at a low sun (Plan 0032 Phase 8, a66a9463 plus Phase 8's tree, release, headless, `flythrough --source outdoor --headless --seed 1 --render 1920x1080 --frames 300 --spawn forest --sun 10,180 --trees T` at main's defaults, median of the last 30 frames, three runs each and their median; exclusive perf lock; every run loaded by its own workers (start load 3.6 to 15.8) and unsettled at its frame 270).** NVIDIA GeForce RTX 3080 Laptop GPU (driver 615.78.08, dev reference) and AMD Radeon Graphics, RADV RENOIR (Mesa 26.2.5, `--adapter AMD`, the slow adapter). Times in ms; against §2's lighting line (6.0 ms in the HUD) and 16.6 ms a frame.

| adapter | trees | light | GPU frame | light vs 6.0 | frame vs 16.6 | key ray steps mean / p99 (`--view steps`) |
|---|---|---|---|---|---|---|
| RTX 3080 Laptop | none | 1.334 | 5.640 | under | under | 22.72 / 57 |
| RTX 3080 Laptop | forest, fill 128 | 1.392 | 5.425 | under | under | 19.21 / 79 |
| RTX 3080 Laptop | forest, fill 64 | 1.318 | 5.201 | under | under | 19.28 / 89 |
| RTX 3080 Laptop | forest, fill 128, `--shadow-walk full` | 1.667 | 5.649 | under | under | 24.12 / 92 |
| RADV RENOIR | none | 10.641 | 38.096 | over | over | 23.23 / 61 |
| RADV RENOIR | forest, fill 128 | 12.481 | 39.307 | over | over | 19.24 / 80 |
| RADV RENOIR | forest, fill 64 | 12.521 | 39.624 | over | over | 19.31 / 92 |
| RADV RENOIR | forest, fill 128, `--shadow-walk full` | 15.135 | 41.984 | over | over | 24.17 / 95 |

Ratios of the light pass: forest/open at fill 128 1.04 (RTX) and 1.17 (RADV), at fill 64 0.99 and 1.18; fill 64/128 0.95 and 1.00; full/coarse at fill 128 1.20 and 1.21. The `--look face` configuration is the default look. Per-run figures in `docs/plans/logs/0032.md`, Phase 8.

**The outdoor tester benchmark (Plan 0088 Phase 2, 2026-11-17, release `flythrough` at fa8394ea, before Plan 0086's outdoor light; the tester's exact outdoor bench flags `--source outdoor --spawn outside --trees sparse --sun 10,180 --lamp off --tester --path outdoor --path-mode bench --render 1280x720 --profile floor` plus `--headless --adapter NVIDIA|RENOIR --report DIR`; one run per adapter, exclusive perf lock; started at a 1-minute load of 19.5 and 25.6 with two other lanes building, so both are loaded (indicative)).** The 73.4 s path at the headless clock's 1/60 s, 4283 measured frames after the 2 s warm-up; `run.json`'s percentiles in ms. Every figure: [Plan 0088's readings log](../plans/done/logs/0088.md), Phase 2.

| adapter | wall p50 / p95 / p99 | CPU p50 / p95 / p99 | GPU p50 / p95 / p99 | over 33 ms | load |
|---|---|---|---|---|---|
| RTX 3080 Laptop (driver 615.78.08) | 20.4 / 57.0 / 114.0 | 14.2 / 48.6 / 102.3 | 4.61 / 10.90 / 13.00 | 837 | 40.1 s |
| RADV RENOIR (Mesa 26.2.5) | 29.5 / 54.7 / 77.5 | 6.3 / 31.2 / 54.8 | 22.34 / 25.14 / 26.33 | 1331 | 20.1 s |

At 1280 x 720 in the Floor profile (853 x 480 internal, FSR 2) the RTX's GPU frame p50 sits under Plan 0032's 1080p readings above (5.1 to 5.6 ms) and RADV's under its 37.5 to 45.8; the wall and CPU tails on the RTX are the loaded CPU's (the bake queue's step and the sync, section 5).

**The castle's tester benches (Plan 0120's close review, 2026-12-09, release `flythrough` of
the lane's tip `e505bc01`; the tester's exact flags plus `--seed 1 --headless --adapter
rtx|renoir --report DIR`, `castle-sun` being `--source outdoor --castle --time 12:00 --lamp
off --tester --path castle-sun --path-mode bench --render 1920x1080`, `castle` the cave's
`--castle --tester --path castle --path-mode bench --render 1920x1080`; one run each, one
exclusive perf lock hold, 1-minute load 25.6 to 47.4 with four other lanes, so loaded
(indicative)).** `run.json`'s percentiles in ms; the mirror's live bytes at full residency.

| adapter | scene, profile | wall p50 / p95 / p99 | CPU p50 / p95 / p99 | GPU p50 / p95 / p99 | over 33 / 100 ms | mirror live | first frame after |
|---|---|---|---|---|---|---|---|
| RTX 3080 Laptop | `castle-sun`, Floor | 21.0 / 59.3 / 106.7 | 12.3 / 47.8 / 96.3 | 7.03 / 12.68 / 22.61 | 789 / 34 of 2640 | 336 382 060 B | 29.8 s |
| RTX 3080 Laptop | `castle-sun`, Rich | 19.1 / 55.2 / 89.0 | 9.2 / 44.2 / 80.9 | 7.12 / 11.86 / 13.12 | 803 / 20 of 2640 | 336 382 060 B | 41.6 s |
| RTX 3080 Laptop | `castle` (the cave), Floor | 17.3 / 34.9 / 55.1 | 11.8 / 29.4 / 50.1 | 4.66 / 6.09 / 7.12 | 101 / 9 of 1770 | 491 137 836 B | 12.7 s |
| RADV RENOIR | `castle-sun`, Portable | 57.1 / 84.1 / 107.2 | 8.0 / 24.0 / 36.0 | 43.50 / 57.42 / 65.98 | 2640 / 49 of 2640 | 151 413 468 B | 17.8 s |

The cave's castle GPU p50 holds its class against `nfr.md` section 2's Floor reading at the
castle (`march GPU` p50 4.6 to 6.6 ms); the hills' castle reads with the hills, where that
line is missed. The castle's build at
start-up in these runs: generated in 1500 ms and mapped in 1327 ms on the hills (139 prefabs,
146 082 780 B).

## The render profiles (Plan 0069)

**The render profiles (Plan 0069 Phase 7, 2026-11-17, release `flythrough` at the code of
9390b033, `--headless --hud --frames 600 --adapter NVIDIA|Radeon --profile P`, the vein
`--level --seed 1 --pose vein`, the hall `--source showcase --shot hall`, the castle `--castle
--castle-shot gate --seed 1`, the frame line's `march GPU p50` (FSR 2's passes included, the
bake slice not), the median of three alternated rounds, one exclusive perf lock per run; most
rounds read a 1-minute load over 2, so every figure is loaded (indicative)).** Every pass and
round: [Plan 0069's readings log](../plans/done/logs/0069.md), Phase 7. Frame GPU in ms, vein /
hall / castle; the line each profile is held to is the owner's pick at Plan 0069's window.

- *Floor, RTX 3080 Laptop* (1920 x 1080 from 1280 x 720, FSR 2): 2.92 / 4.25 / 4.19; FSR 2
  1.32 to 1.34; hit 0.37 / 2.44 / 1.49. Inside the 16.6 ms line.
- *Floor, RADV RENOIR*: 19.81 / 34.82 / 30.71; FSR 2 9.38 to 9.52; hit 3.20 / 21.62 / 13.51.
  Over the 16.6 ms line, as expected below the floor's class.
- *Portable, RTX 3080 Laptop* (1280 x 720 from 853 x 480, FSR 2, 2 translucent layers, light
  cap 4, no lamp bounce, residency 12, 18, 1): 1.21 / 1.99 / 1.84; FSR 2 0.60 to 0.61.
  The `own` arm: 1.10 / 1.63 / 1.48.
- *Portable, RADV RENOIR*: 8.14 / 16.30 / 13.88; FSR 2 4.06 to 4.08; hit 1.44 / 10.52 / 6.74.
  Inside the 33.3 ms column. The `own` arm: 5.77 / 13.80 / 11.68.
- *Performance, RTX 3080 Laptop* (2530 x 1378 from 1265 x 689, FSR 2): 3.39 / 4.72 / 4.63;
  FSR 2 1.80 to 1.84. No gate.
- *Performance, RADV RENOIR*: 22.59 / 36.80 / 34.18; FSR 2 12.43 to 12.59. No gate.
- *High, RTX 3080 Laptop* (1920 x 1080 at internal scale 1, FSR 2): 5.31 / 8.25 / 7.77; FSR 2
  2.01 to 2.04; hit 0.82 / 5.25 / 3.27. No gate.
- *High, RADV RENOIR*: 38.64 / 68.46 / 60.07; FSR 2 15.34 to 15.82. Not a profile for this
  adapter (owner, Plan 0069's window: "no"). No gate.

## Lighting: 4.0 ms outdoors, the sky visibility, the transitions and the key light (Plans 0086 to 0095)

**Still outdoor light (Plan 0086, ADR-0070; the close review's readings of 2026-11-19, the plan's tip f8cbcb2d, release `flythrough --headless --frames 1500 --render 1920x1080 --bake-budget frame:40` at the defaults (FSR 2 at 1.5, half lighting, `leaf shadow voxel`, `penumbra disc`, `sky normal smoothed`, `sky anchor 4`, `key history 256`), the live queue drained (0 jobs, coarse 0 at the end), the frame line's median of the last 30 frames, exclusive perf lock; another lane's tests ran beside the runs, so the 1-minute loads at the starts read 3.2 to 13.4: loaded, indicative).** Times in ms. RTX 3080 Laptop (`--adapter NVIDIA`): the hills at noon GPU frame 6.665, hit 2.328, light 1.570, sky irradiance 0.039, temporal 0.477, a-trous 0.552; the forest at 15:00 (`--spawn forest --trees forest`) 6.795, hit 1.209, light 2.529, temporal 0.551, a-trous 0.679. RADV RENOIR (`--adapter AMD`): the hills 53.276, hit 21.868, **light 8.025**, temporal 3.461, a-trous 3.552; the forest 43.719, hit 10.733, **light 12.034**, temporal 3.742, a-trous 3.827. Against Plan 0032 Phase 7's hills at noon with the ray on everywhere (RENOIR light 10.5, RTX 0.9 to 1.4, loaded, not drained): the RENOIR's outdoor light pass at rest is still over the 4.0 ms lighting line, by 2 x on the hills and 3 x in the forest, and its denoise (7.0 to 7.6) over the 2.0 ms line; the RTX is within every Floor line. The plan's own readings along the way (`docs/plans/logs/0086.md`): the tunnel's stairs at rest (Phase 24c, `74f64334`, RTX) light 0.724 at 1080p and 1.13 at 1440p, temporal 0.37 / 0.60, a-trous 0.49 / 0.82, GPU frame 4.53 / 7.55 against a wall of 13.4 / 16.6 ms whose CPU half is the queue's step on the main thread (6.3 ms p50 against the 1.0 ms streaming line; 13.5 at the plan's base), the RENOIR there light 3.88 + sky 0.34, hit 13.99, frame 34.5; the hills and the forest at 1440p drained (the cost table of 2026-11-19, RTX) light 2.80 to 2.94 at noon, 4.06 to 4.16 at 17:00, 4.51 to 4.74 in the forest at 15:00, the temporal pass +0.11 to +0.24 from the fix of the dig's view-wide flash (`00805204`); the a-trous tap across the cast flag +0.008 RTX, +0.214 RENOIR (Phase 21 call 4); the ring's sky rays on a dig's frame +0.6 RTX, +1.28 RENOIR (Phase 24a). The bake under a sky lengthens the pre-roll on the RTX's hills from 7.3 s (Phase 4, 447 steps) to 14.4 s (Phase 9, the column wait off; 21.2 s with it on), and the queue's step with the channel reads 5.7 to 7.6 ms p50 while baking (Phase 5). `--leaf-shadow absorb` reads 17.4 to 18.1 ms of light pass on the RTX in the forest and 87.7 to 88.3 on the RENOIR (Phase 14; a setting, off). The frame targets at 1080p read 536 150 828 B on both adapters (the pair and the samples target +20 B a lighting pixel; `frame_bytes_hold_the_visibility_pair`).

**The light's transitions (Plan 0094, ADR-0076 rules 3 and 5; the readings log
`docs/plans/logs/0094.md`, Phase 5 bar 5, loaded, indicative):** the no-record prior's arm A
(the default: a face with no record casts the sky ray seeded from the column) during a stamped
castle's bake, the light pass every frame over the drain at the rig's 320 x 180 lighting grid:
RTX 3080 Laptop 0.276 ms mean (p95 0.389), RADV RENOIR 1.169 ms mean (p95 1.625; 1.622 over the
first 100 frames), against arm B's 0.261 and 0.574; A falls to B once the store holds every
face (about frame 2200); 0 rays at rest on the hills. **1080p's half tier is not read**: a
linear scale of the RENOIR's 1.62 ms gives about 14.6 ms for the bake's length (a guess, over
the 4.0 ms lighting line), owed to Plan 0096, which reads the RENOIR's outdoor light pass. The exposure's rate cap and the
ceiling's step are one clamp each in the exposure pass (0 ms by construction, not read); the
no-ray fade's temporal and composite cost is not read separately. The exposure's meter tile
grows 8 to 16 B and its uniform 96 to 112 B: +115 216 B at 1280 x 720 internal. **The
exposure's floor walk (Plan 0097, ADR-0081):** the render thread's CPU reads the record under
the eye once a frame (`sky_over_floor`); over the canopy walk between window W2's two poses
(1130 frames at 15 voxels a second, the store baked along it) it reads 0.226 us mean and
0.501 us max a frame, the RTX 3080 Laptop's host, release, `80cd7134`, exclusive perf lock,
1-minute load 10.2 (loaded, indicative; `docs/plans/logs/0097.md`, Phase 4). Plan 0097 Phase
1's 600 eyes on the shade pose's store read 1.694 us mean, 10.477 us max (`ea15d52f`, loaded).
The GPU side is one `select`, one `max` and one `mix` in the exposure pass (not timed). Highlight
protection (Plan 0097 Phase 3a) bins the tiles' maxima into a 128-bin workgroup histogram in
the same pass (not timed), grows the uniform 112 to 128 B and adds a 16 B state: +32 B, so the
exposure's growth since Plan 0094 is +115 248 B at 1280 x 720 internal (the frame inventories,
lavapipe).

**The key light with no screen history (Plan 0095, ADR-0079; 2026-11-20, release `flythrough`
at `b46cb3eb`'s render code, `--headless --source outdoor --frames 1500 --render 1920x1080`,
the forest `--spawn forest --trees forest --time 15:00` and the hills `--time 12:00`, undrained
(the queue at the default budget) and drained (`--bake-budget frame:40`, 0 jobs at the end),
the HUD's last light row, exclusive perf lock; the RTX runs started at a 1-minute load of 3.7
to 7.1 (loaded, indicative), the RENOIR's at 0.5 to 4.2; every row in
`docs/plans/logs/0095.md`, Phase 10).** The fly-through's defaults since the plan (the far reads
the baked record, else the column map's horizon toward the sun; the approach penumbra near, on
every adapter and profile, the owner's pick of 2026-11-20) against the before (`--key-far ray
--penumbra disc`), light pass in ms, undrained / drained:

| scene | RTX 3080 Laptop, picks | RTX, before | RADV RENOIR, picks | RENOIR, before |
|---|---|---|---|---|
| forest 15:00 | 3.04 / 3.43 | 1.19 / 1.35 | **34.16 / 33.95** | 12.04 / 12.03 |
| hills 12:00 | 1.11 / 1.28 | 0.84 / 0.94 | **11.18 / 11.18** | 8.01 / 8.01 |

**The RENOIR's light pass is over the 4.0 ms lighting line, named: the approach penumbra's
cost** (+22.1 ms in the forest, +3.2 on the hills); Plan 0096 Phase 6 (the slow adapter's light
pass, lever by lever) takes it as a named lever. The RTX is inside the line. The pre-roll is a
check, not a claim: the coarse pass ends at 7.4 to 7.6 s (picks) against 7.2 to 7.4 (before) in
the RTX's forest and at 6.0 s in both arms on its hills, at 10.2 to 11.6 against 10.3 to 10.5 s
in the RENOIR's forest and 7.2 to 7.4 s on its hills; the first frame follows 0.9 to 1.5 s
later. The key re-bake under the day cycle (Phase 8's readings at `a92aca70`, `--day-cycle`,
1200 s day, a key step every 10 s, no drain, 3600 frames): the RTX re-keys every marked block
2.3 to 5.7 s after a step (forest 48.9, hills 99.5 key jobs a second), the RENOIR in 9.1 to
49.5 s in the forest and 7.1 to 14.6 s on the hills (3.0 and 4.7 a second).
The dig's frame (Plan 0086 Phase 24a's rig `flicker::reading::flicker_dig_split` at 17:00,
release, the tip's render code at `85fb3de7` against main `e6582b9e`, exclusive perf lock; RTX
3080 Laptop at a 1-minute load of 3.9 / 2.5, RADV RENOIR at 2.2 / 0.6): the light pass rises at
the dig's frame by +0.16 ms on the RTX (main +0.18) and +1.31 ms on the RENOIR (main +1.12), to
0.40 and 3.31 ms; the queue's step at the dig's frame 17.5 against 16.4 ms (RTX) and 2.80
against 2.84 ms (RENOIR); the ring's samples a step on the RENOIR 424 442 against 514 367 (main),
the same 1 971 264 on the RTX, each ring brick direction drawing `KEY_BAKE_RAYS` (64) key rays
more (Plan 0095's readings log, Phase 10).

## The live bake's slice: the queue's drain and step, the owner's windows and the calm light (Plans 0096 and 0098)

**The bake queue's drain, step and the slow adapter's light pass (Plan 0096 Phase 9,
2026-11-22/23, release `flythrough` at `91003891`'s tree, headless, `--source outdoor`, the
forest `--spawn forest --trees forest --time 15:00` and the hills `--time 12:00` from the spawn;
RTX 3080 Laptop at `--profile floor --render 1920x1080`, RADV RENOIR at `--profile portable
--render 1280x720` (internal 853 x 480); exclusive perf lock per run, the 1-minute load at the
lock under 2 (quiet) unless said; every row in `docs/plans/logs/0096.md`, Phase 9).** The drain
sweep from the first world frame, quiet rows (in view landed / residency empty / wall p50 while
in view waits / step B p50, p99): RTX forest at drain 1.5, 4.0, 8.0 ms: 36.5 / 49.1 s / 26 ms /
15.5, 27.9; 29.5 / 42.6 / 39 / 14.8, 44.7; 25.1 / 41.4 / 37 / 14.1, 50.6. RTX hills: 12.2 /
37.1 / 30 / 12.9, 25.9; 9.1 / 36.7 / 38 / 12.6, 39.6; 8.3 / 37.6 / 37 / 12.9, 29.6. RENOIR
forest at 3.0, 6.0, 12.0: 50.4 / not empty at 220 s / 40 / 1.65, 8.13; 27.1 (37.6 on one of four
runs) / not empty / 46 / 1.04, 9.55; 18.3 / not empty / 56 / 0.98, 14.67. RENOIR hills: 28.0 /
167.7 / 31 / 1.60, 7.59; 16.7 / 152.5 / 37 / 1.22, 8.51; 10.1 / 146.2 / 48 / 0.92, 13.32. With
no drain value (the budget alone) the RENOIR lands its view in 184.2 s (forest) and 95.7 s
(hills). Picked by the owner's rule: Floor 1.5, Portable 6.0. The tester cave bench (RTX 1080p):
`update + poll + sync` p99 14.82 ms, `alloc` p99 6.42; the 1/16 light-buffer glide (loaded,
2.33): `light place` p50 / p99 6.84 / 8.84 ms. The light pass at rest (`PassTimer`, 900
frames; light / frame ms), RENOIR at 720p: forest approach 17.38 / 32.70, disc 5.13 / 20.20,
disc with the key cap and 2 a-trous 5.04 / 19.36; hills approach 4.81 / 24.20, disc 2.42 /
21.86, both levers 2.34 / 21.20; drained within 0.15 ms of undrained. RTX at 1080p: forest
approach 2.98 / 7.31, disc 1.09 / 5.36, both 0.98 / 4.98; hills 1.08 / 6.06, 0.66 / 5.98, 0.54
/ 5.70. Against the lines: section 2's table "The bake queue's drain and step".

**The owner's window at 2530 x 1378 (Plan 0096 Phase 8, 2026-11-22, release `1844a99b`,
windowed, internal 1687 x 919 at FSR 2's 1.5, 3.79 times the Portable profile's pixels; not
against the Portable line, which is defined at 720p).** RTX Floor, forest: frame CPU p50 28.0
ms against a march GPU of 11.6, wall p50 / p99 28.3 / 59.1, the step in regime B 28.0 / 51.1,
about 30 fps, in view not landed in 17.9 s; RTX hills at 17:00: in view landed 16.1 s after
the first world frame, the residency empty at 27.5 s, wall p50 13.3 ms, 68 to 77 fps from 44 s;
RTX forest at the profile's tiers: in view landed 22.3 s after the first world frame. RENOIR
Portable (before Phase 9's 720p in a window): forest wall p50 106.8 ms, GPU 85.5 (hit 25.51,
light 22.47, FSR 2 16.37, temporal 12.00, a-trous 6.18); hills at 17:00 97.5 ms, GPU 84.65,
in view landed 35.2 s after the first world frame; the submits drew 8.8 to 9.7 ms of a granted
6.0. The RTX cave glide: `light place` p50 / p99 2.16 / 6.19 ms, slowest sync 21.0 ms, the
owner's "no stagger". Every run in `docs/plans/logs/0096.md`, Phase 8.

**The owner's window W2 (2026-11-23, Plan 0098's session 98b, runs 6, 7 and 7b on Plan 0096's
release at its Phase 9, windowed at 2530 x 1378; single HUD readings from the owner's stills,
not medians, so indicative).** RENOIR, Portable, forest at 15:00, the profile at its hint in a
window (**the march and the light pass at 853 x 480, FSR 2 to 1280 x 720, that stretched to
the window**): 23.7 fps, frame 42 ms, GPU 33 ms (hit 8.30, light 13.54, temporal 3.99, FSR 2
4.49), 244 chunks in view waiting, the drain projected at 9.8 s; a later still of the same run
at rest reads 25.2 fps, wall p50 39.2 ms, GPU 34.7 (light 19.35). Against W96's 8 to 9 fps at
the window's own size, and against the Portable line of 33.3 ms: over it, outdoors, by the
light pass and the hit. The owner: "frames around 25, softer acceptable". RTX, Floor, forest,
a fresh start at `--bake-tiers 4096,4096,4096`: 49.6 fps with the bake step at 11.78 ms, 3 099
waiting, the drain projected at 233.8 s (the cost of 4 096 in every band; the owner on the
profile's tiers against it: "shadows are fine").

**The calm light by default (Plan 0098 Phase 4, 2026-11-23, ADR-0082: no light history, key far
column stepped at the band's half, far normal 4..8, the disc penumbra; release `flythrough`,
headless, `--source outdoor --render 1920x1080 --frames 1500`, the Floor profile (FSR 2 at 1.5)
on both adapters, the frame line's median of 30; the forest `--spawn forest --trees forest
--time 15:00`, the low sun `--spawn forest --trees forest --sun 10,180`, the hills `--time
12:00`; exclusive perf lock per run, nice 19, the 1-minute load at the lock 0.9 to 3.5; every row
in `docs/plans/logs/0098.md`, Phase 4).** Light / temporal / a-trous / GPU frame in ms; before
is the branch with Plan 0096 merged (`311c5e6a`) at its old defaults (light history on, key far
baked blended, far normal 2..6, the approach penumbra) and with `--calm` (the five picks), after
is the new defaults with no flag:

| scene | RTX before | RTX before `--calm` | RTX after | RENOIR before | RENOIR before `--calm` | RENOIR after |
|---|---|---|---|---|---|---|
| forest 15:00 | 3.16 / 0.93 / 0.65 / 7.66 | 1.08 / 0.74 / 0.75 / 5.43 | 2.16 / 1.57 / 1.51 / 10.39 | **33.93** / 6.73 / 3.69 / 67.44 | **11.30** / 6.18 / 4.58 / 45.19 | **11.36** / 6.26 / 5.28 / 51.67 |
| forest `--sun 10,180` | 2.37 / 0.89 / 0.62 / 6.74 | 0.58 / 0.78 / 0.78 / 5.00 | 1.27 / 1.71 / 1.57 / 10.20 | **27.69** / 6.71 / 3.69 / 61.12 | **6.17** / 6.15 / 4.58 / 40.04 | **6.21** / 6.23 / 5.28 / 43.85 |
| hills 12:00 | 1.14 / 0.76 / 0.53 / 6.31 | 0.66 / 0.85 / 0.65 / 6.35 | 1.07 / 1.38 / 1.03 / 10.02 | **11.17** / 5.95 / 2.93 / 53.31 | **6.02** / 6.27 / 3.53 / 49.98 | **6.13** / 6.44 / 4.41 / 60.67 |

The RTX's after column ran in a slower clock state than its before columns: read back to back
at 15:48 (load 2.7), the forest under the old binary's `--calm` reads 2.45 / 1.78 / 1.64 / 11.70
and the new defaults 2.32 / 1.69 / 1.61 / 11.10, so on the RTX the defaults cost what `--calm`
did, and the before columns are the faster state's. On the RADV RENOIR (no such swing) the new
defaults' light pass reads as `--calm`'s, 11.4, 6.2 and 6.1 ms against the old defaults' 33.9,
27.7 and 11.2: the approach penumbra's cost is gone from the default (Plan 0095's table above),
and the RENOIR at 1080p is still over the 4.0 ms lighting line by 1.5 to 2.8 times. The temporal
pass holds (5.9 to 6.4 ms RENOIR) and the a-trous rises with no history (3.7 to 5.3 ms RENOIR).

**The unshown key ray not cast (Plan 0098 Phase 13, 2026-11-23, ADR-0082): this row replaces the
after columns above as the defaults' figures.** Under the defaults the light pass casts no key ray
at a cube face wherever the light history's setting is off, the penumbra is not approach and the
sky did not jump (the cast sample was shown nowhere). The same protocol as above, on the RTX
3080 Laptop and the RADV RENOIR (`--adapter`), exclusive perf lock per run, nice 19, the 1-minute
load at the lock 0.9 to 6.6; before is `4c61a3e8` (the Phase 4 defaults), after is the same tree
with the skip (Plan 0098 Phase 13's commit); each read twice, interleaved (before, after, before,
after, 19:42 to 20:09). Light / temporal / a-trous / GPU frame in ms, the first run, and the
second run's light in brackets:

| scene | RTX before | RTX after | RENOIR before | RENOIR after |
|---|---|---|---|---|
| forest 15:00 | 1.07 (1.64) / 0.78 / 0.78 / 5.50 | **0.22 (0.27)** / 1.04 / 0.96 / 5.77 | 11.30 (11.31) / 6.18 / 4.58 / 45.13 | **1.61 (1.61)** / 6.18 / 4.58 / 35.43 |
| forest `--sun 10,180` | 0.89 (0.96) / 1.20 / 1.15 / 7.27 | **0.26 (0.27)** / 1.14 / 1.20 / 6.71 | 6.17 (6.22) / 6.15 / 4.58 / 39.93 | **1.61 (1.61)** / 6.15 / 4.57 / 35.36 |
| hills 12:00 | 0.73 (0.68) / 0.93 / 0.72 / 6.95 | **0.40 (0.42)** / 0.85 / 0.69 / 6.23 | 6.02 (6.13) / 6.27 / 3.53 / 49.93 | **2.07 (2.07)** / 6.28 / 3.53 / 46.00 |

On the RADV RENOIR the light pass falls 7.0, 3.8 and 2.9 times and is under the 4.0 ms lighting
line in all three scenes; the RTX's GPU frame swings by its clock state run to run (5.5 to 8.0 ms
before), so its frame column is not a gain.

**The dig hold's cost (Plan 0098 Phase 17, 2026-11-24, ADR-0082's Outcome; `--dig-hold on`, the
held record in the store).** The dig rig's timers (`dig_line::reading::dig_timeline`, a release
`gpu_outdoor` test binary at `39354892`, exclusive perf lock, each run started at a 1-minute load
under 2.1, mains power; sequences A, three digs down one ray, and B, six digs eight frames
apart): the RTX 3080 Laptop at the owner's pose of window 98d (the forest at `--sun 10,180`,
960 x 540 from 640 x 360) and the RADV RENOIR at Portable (the forest at 15:00, 1280 x 720 from
853 x 480). The largest value over each dig's frame and the three after, against the frames
before the first dig; temporal pass / GPU frame in ms:

| adapter, sequence | rest | `on` | `off` |
|---|---|---|---|
| RTX, A | 0.26 / 1.26 | 0.27 / 2.8 | 0.26 / 2.0 |
| RTX, B | 0.27 / 1.30 | 0.27 / 1.6 | 0.26 / 1.5 |
| RENOIR Portable, A | 2.89 / 14.20 | 2.53 / 17.5 | 1.77 / 16.8 |
| RENOIR Portable, B | 2.89 / 13.98 | 2.69 / 17.8 | 2.08 / 17.2 |

Met: the temporal pass while a dig is held is at most its rest value plus 0.1 ms on the RTX and
plus 0.7 ms on the RENOIR, and the RENOIR's GPU frame at most `off`'s plus 1.0 ms (the bars of
Plan 0098's "Amendment at window 98d"). The arm it replaced (12 near rays a pixel while a dig is
held, removed at `d6c58a04`) read 4.45 to 9.71 ms of temporal pass on the RENOIR and put its
Portable frame over the 33.3 ms line at window 98d (temporal 19.63 ms, GPU 36.5 ms). The bake
step's main-thread time on a dig's frame is in `04-edits.md` ("An edit's light").

## The bake step off the render thread (Plan 0099)

**The bake step off the render thread (Plan 0099 Phases 4d and 6b, 2026-11-26, release
`flythrough` at `cde2e966` (frozen as `live/bin/p4d`), headless, `--source outdoor`, the forest
`--spawn forest --trees forest --time 15:00` and the hills `--time 17:00` from the spawn; RTX
3080 Laptop at `--adapter RTX --profile floor --render 1920x1080 --frames 7200`, RADV RENOIR at
`--adapter RENOIR --profile portable --render 1280x720 --frames 6000`; `--bake-thread on
--bake-depth 3 --bake-slots 16`; exclusive perf lock per run, each run waiting in it for a
1-minute load under 1.5; every row in `docs/plans/logs/0099.md`, Phases 4d and 6b).** Section
2's table "The bake step off the render thread" pins them. Per run, over the frames while in
view waits (fed / submits a frame / drawn a submit; the bake step and the pick-up-to-pick-up
cycle p50 against the frame's wall p50; in view landed / in view with no block landed / the
residency empty, seconds after the first world frame; the render thread's share p50 / p99; the
wall p50): RTX forest 0.611 / 0.714 / 0.856, 8.99 and 10.45 against 8.27 ms, 17.9 / 7.5 / 26.2
s, 0.784 / 1.247, 8.28 ms; again 0.599 / 0.686 / 0.874, 9.58 and 11.06 against 8.34, 19.0 /
8.1 / 29.1, 0.758 / 1.215, 8.35; RTX hills 0.589 / 0.842 / 0.700, 9.04 and 10.47 against 9.94,
6.5 / 5.9 / 23.2, 0.797 / 1.287, 9.94; again 0.582 / 0.879 / 0.662, 8.76 and 10.33 against
9.93, 6.6 / 6.0 / 23.5, 0.791 / 1.290, 9.92; RENOIR forest 1.000 / 1.000 / 1.000, 6.09 and
24.09 against 24.22 (the thread waits 17.7 ms a cycle for a message), 12.7 / 12.7 / not empty
in the run's 6 000 frames, 0.303 / 0.587, 24.15; the same at 10 000 frames 0.999, 12.7 / 12.7 /
124.9, 0.322 / 0.527, 23.94; RENOIR hills 0.996 / 1.000 / 0.996, 3.70 and 28.33 against 28.40,
11.5 / 11.5 / 92.6, 0.312 / 0.537, 28.40. The RTX forest's 31 coarse blocks in view waited from
the in-view-with-no-block landing to the in-view landing (10.4 and 10.9 s).

Beside them, one run each (Phase 6b, quiet):
- **The per-second budget** (`--bake-budget second:150,0.25 --bake-drain off`, Plan 0096's F2
  rig, on the RTX forest with the thread on; load 0.17 at the lock): the slice the budget
  grants a frame reads p50 1.18 ms (0.99 to 1.67) at a wall p50 of 7.30 ms; the submits' drawn
  p50 over the granted slice, per `bake queue slice:` line while the queue held work, p50
  **1.03** (0.65 to 1.29, 55 lines, 37 of them while in view waits). In view landed at 18.8 s,
  the residency empty at 26.4 s; plans stopped at the cap 2 099 times and out of rounds 713
  (696 with every row held). Plan 0096's F2 reading, 0.60 to 0.69, was lockstep at 40 to 60 ms
  frames, a slice of 6.3 to 8.9 ms a frame, loaded; at the thread's frame rate the per-second
  slice is about 1.2 ms a frame and is drawn whole. The `queue fed:` line reads no frame here:
  with the drain off no step's stats read `draining`.
- **The `taskset` arm** (`taskset -c 0-7`: cores 0 to 3 with their siblings, 4 cores and 8
  logical CPUs, **the dev box's stand-in for the floor's CPU, not the floor**; load 1.44 at
  the lock), against an unpinned companion run (load 1.49) taken beside it: fed 0.523 against
  0.616 (submits a frame 0.615 against 0.708, drawn a submit 0.850 against 0.870); the bake step
  p50 11.99 against 9.17 ms, the cycle 13.31 against 10.68, the frame's wall 8.63 against 8.31;
  the render thread's share p50 / p99 0.750 / 1.713 against 0.775 / 1.220; the wall p50 while
  in view waits 8.64 against 8.31 ms. Not like for like in its drain: on 4 cores the pre-roll's
  5 s coarse box ended with 4 328 chunks resident against 17 077, so the pinned queue baked
  9 612 chunks against 13 312, and its in view landed at 9.0 s (18.1 unpinned) and its
  residency emptied at 23.2 s (26.8). The process's threads, sampled from `/proc` every 0.1 s
  (16 pinned, 24 unpinned): runnable p50 / p90 / max while in view waits 6 / 8 / 10 of 8 logical
  CPUs pinned (over 8 in 4 % of the samples) and 2 / 10 / 14 of 16 unpinned (over 8 in 28 %);
  the bake thread busy 0.98 of a core pinned and 0.96 unpinned while in view waits, 0.75 and
  0.21 once the queue is empty.
- **The RENOIR's drained B dig, lockstep** (`gpu_outdoor`'s `dig_line::reading::dig_timeline`
  from the test archive of `cde2e966`, `SVET_LINE=portable/drained/B/default/30000/wait/1.5/lock`,
  six digs eight frames apart, the ring-1 stretch 1.5; load 1.43 at the lock): ring 1 at D+1 in
  six of six digs. The samples read into nothing (a read-back's drawn samples less those kept,
  from the rows; the `dig_withdrawn_samples` counter is not printed by the rig): 960 948 of
  12 268 104 drawn from the first dig to the run's end (**0.078**); over each dig's D+0 to D+7,
  0 for dig 1 and 0.119 to 0.127 for digs 2 to 6, each one whole read-back of 0 at D+0 (the
  submit in flight when the dig withdrew its jobs, 182 000 to 203 000 samples). Under a half,
  so the ruling's candidate (a ring-2 job waiting some frames after the last box) is not
  called for. The GPU ms of D+1 to D+7: the read-backs 2.86 to 4.82 ms against the dig's 4.0
  ms grant, but dig 1's D+1 to D+3 at 6.05, 7.23 and 6.06 (a session's first dig has no dig
  read-back to price its cap by, a named limit); the frame's GPU 16.9 to 18.9 ms
  against 15.23 before the first dig.
- **Not read: the ten steps after the view drains** (each submit's GPU ms against the line, both
  adapters, the first drain and one after a move). Nothing at `cde2e966` prints a submit's GPU
  ms a step in the fly-through: the `bake queue:` line's `slice p50 / max` is over the 40 to 60
  submits since the last line, and the line that spans the drain's end mixes drain and line
  submits (RTX forest p50 1.45, max 3.87 ms, then 1.03 and 3.34 on the first line wholly after
  it; the steady line's own lines read max 2.2 to 2.8 ms, so the max does not isolate the
  edge). The dig rig records from 240 settling frames after its drain, so its two rows before
  the first dig are not the first steps after it, and no headless rig at `cde2e966` moves the
  camera to refill the view. Reading it needs a line or a rig changed and a rebuild.

## The record by rule at every opening (Plan 0101)

**The record by rule at every opening (Plan 0101 Phase 3, 2026-11-26, ADR-0085; release
`flythrough` at `85bf694d`, headless, lockstep (the bake thread off), `--source outdoor` from the
first world frame, the forest at 15:00 and the hills at noon; RTX 3080 Laptop at Floor 1920 x
1080 (drain 1.5 ms), RADV RENOIR at Portable 1280 x 720 (6.0 ms); exclusive perf lock per run,
quiet at the start (load1 0.94 to 1.47; the RTX forest 2.07 at its end); one run a scene, the
RENOIR forest twice (the first with a cold pipeline build); every row and the base's in
[`docs/plans/logs/0101.md`](../plans/done/logs/0101.md), Phase 3).** The base is the same tree
without the rule at every opening (Phase 1, `67062697`, `--queue-rule-reading`, the same
flags). A difference inside the spread of the same behaviour run two or three times (the audit
runs: RTX forest in view 12.0 to 33.0 s, residency 27.6 to 41.5; RTX hills 11.8 to 25.0, 34.7
to 47.4; RENOIR forest 17.2 to 17.5; RENOIR hills 13.8 to 13.9, 110.0 to 137.1) is "not
separable".

| reading | RTX forest | RTX hills | RENOIR forest | RENOIR hills |
|---|---|---|---|---|
| In view landed (base) | 13.5 s (35.6): not separable | 11.0 s (20.2): not separable | 14.1 s (17.3): -3.2 s | 10.2 s (13.7): -3.5 s |
| The whole residency empty (base) | 39.5 s (49.4): not separable | 29.1 s (45.3): not separable | not empty by frame 5 940 (not empty) | 111.4 s (136.7): not separable |
| Zero records by the rule (base) | 3 589 (261) | 3 702 (320) | 1 019 (14) | 1 066 (6) |
| Jobs opened, whole run (base) | 7 989 (12 183) | 8 425 (11 351) | 3 736 (4 451) | 4 129 (5 218) |
| The queue's step, regime B, p50 / p99 (base) | 13.008 / 33.734 ms (14.347 / 28.525) | 13.255 / 42.003 ms | 1.145 / 11.063 ms | 1.144 / 12.178 ms |

The re-list's lap (`touched`, RTX forest, regime B) p50 / p99 0.000 / 1.092 ms against 0.001 /
1.429 at the base; no index by column was built. The audit (`--queue-rule-audit`) at the same
tip compared 4 203 and 4 753 blocks a run on the RTX and 1 022 and 1 124 on the RENOIR, by case
(full, provisional, partial, class 1), and 0 differ in every case on all four runs. The store's
bytes across two RTX forest runs were not read: no fly-through flag writes or hashes the store
at this tip (`--bake-file` is refused since Plan 0059).

**The rule at every opening, the bytes and the bake thread (Plan 0101 Phase 4 (c), 2026-11-26;
release `flythrough` at `2c1b860f`, two runs at `fca23ca9` (one more counter on the line);
headless, the RTX forest as above (RTX 3080 Laptop, Floor, 1920 x 1080, drain 1.5 ms), from the
first world frame at a still camera; exclusive perf lock per run, quiet at the start (load1 1.30
to 1.43) but one bake thread run loaded (2.24); every row in
[`docs/plans/logs/0101.md`](../plans/done/logs/0101.md), Phase 4 (c)).** `--queue-rule-reading` hashes
the zeroed chunks' blocks (FNV-1a 64, every word but the landing word, which left the block's head at Plan 0131's close; the hash now leaves out the head's 14 fade words) and the whole store's.
Three lockstep runs and three with `--bake-thread on` read the same 3 589 zeroed chunks, every
block hash equal chunk by chunk within each mode and across them, and the same whole-store hash
over 9 494 blocks (a reading, no bar). One `--queue-rule-audit --bake-thread on` run differs on
0 blocks in every case (compared full 210, provisional 1 116, partial 2 967, class 1 401).

| reading (RTX forest) | lockstep, three runs | bake thread on, three runs |
|---|---|---|
| In view landed | 37.9, 32.0, 30.0 s | 14.7 (loaded), 15.2, 6.2 s |
| The whole residency empty | 46.0, 39.8, 38.2 s | 22.9 (loaded), 24.7, 22.7 s |
| Zero records by the rule (re-listed, across a border) | 3 589 (0, 0) each | 3 589 (0, 0) each |
| Jobs opened | 8 014, 8 032, 7 989 | 9 104, 9 060, 8 486 |
| The queue's step, regime B, p50 / p99 | 15.148 / 40.431, 13.356 / 38.983, 14.218 / 35.877 ms | the render thread's call 0.751 / 1.617, 0.802 / 1.546, 0.767 / 1.410 ms; the step on the bake thread 10.102 / 24.607, 11.319 / 24.055, 9.344 / 27.214 ms |
| The re-list's lap (`touched`) p50 / p99 | 0.001 / 1.409, 0.000 / 1.425, 0.001 / 1.225 ms | 0.000 / 2.538, 0.001 / 1.499, 0.000 / 2.021 ms |

The lockstep step's p50 lies -6.9 to +5.6 % of Phase 1's base (14.347 ms). The lockstep in-view
and residency readings beside Phase 3's one run (13.5 and 39.5 s) are not separable (the same
behaviour read 12.0 to 33.0 s and 27.6 to 41.5 there). The lines of section 2 do not move.

## The mirror's slot image (Plan 0107)

**The mirror's slot image, `inline` against `workers` (Plan 0107 Phase 5, ADR-0056, 2026-11-27,
release `flythrough` at `103e6715`, headless, the bake thread on, exclusive perf lock, quiet
at ask and hold, arms alternated; RTX 3080 Laptop, Ryzen 9 5900HS; the rows are in
[the plan's readings log](../plans/done/logs/0107.md)).** Sync p99, `inline` / `workers`: the
tester's cave bench at 1080p Floor 14.13 and 14.86 / 12.27 and 12.53 ms (-14.4 % by the means);
the forest glide 11.92 and 12.16 / 10.33 and 10.11 (-15.1 %); the forest at leaf fill 128
11.33 / 9.18 (-19.0 %, one run an arm, against the 6 ms line: missed in both); the RENOIR's
cave at 720p Portable 14.39 / 12.48 (-13.3 %); the eight-CPU stand-in (`taskset -c 0-7`) cave
13.94 / 12.51 (-10.3 %) and a fresh forest start 4.92 / 5.31 (+8.0 %, one run an arm). The
stages at p99 on the RTX cave: `size` 2.23 to 2.35 / 0.96 to 1.01, `note` 1.87 to 1.99 / 0.12,
`alloc` 7.34 to 7.72 / 7.01 to 7.14, `copy` 3.44 to 3.51 / 3.30 to 3.48, `select` 1.88 to 1.96
in both, `light place` 1.11 to 1.19 in both; `poll` 3.6 to 3.7 and `lock` at most 0.05 in
every run. `update + poll + sync` p99 15.91 and 16.32 / 13.90 and 14.30. Bricks packed on the
render thread at p99: 13 316 / 10 082 in the cave, 8 853 / 4 359 in the forest: a quarter to a
half of the tail's packed bricks belong to records an image stands for (new full records of
never-edited chunks); the rest, by inference from the code and not counted by a row, are LOD
records. The workers pay 6 to 18 us a chunk for an image beside 50 to 116 us for the masks.
The stand-in's fresh forest read worse frames under `workers` (wall p50 22.3 against 15.5 ms,
p99 36.4 against 31.6, `march GPU` p50 15.1 against 10.1 with frame CPU p50 equal), one run an
arm, not attributed and not re-read. Against the plan's bar (a 20 % cut of the sync's p99 on
both RTX scenes) the gain is short, so the default stays `inline`; section 2's lines for
`alloc` and `update + poll + sync` carry both arms' figures.

## The Rich profile and the voxels' colour per profile (Plan 0112)

**The Rich profile with no rich form (Plan 0112 Phase 1, d6307cf0; 2026-12-01, release
`flythrough`, RTX 3080 Laptop, `--headless --hud --frames 600 --render 1920x1080`, three rounds,
one exclusive perf lock per run, AC power on every run; the 1-minute load 15.96 to 37.29, so
every figure is loaded (indicative)).** The `frames:` line's `march GPU` p50: the hills Rich
10.371 to 11.070 ms against Floor 10.896 to 12.438; the forest (`--trees forest`, 15:00) Rich
9.538 to 10.476 against 9.978 to 10.422; the castle gate Rich 5.441 to 6.932 against 4.637 to
6.612. Rich equalled Floor in every setting then, so the spread is the load's. The hills and the
forest read over the Rich table's 8.0 ms Floor-work line on this card as read. A quiet re-read
is owed (the plan's readings log, Phase 6, "Owed"). The rows are in
[the plan's readings log](../plans/done/logs/0112.md), Phase 1.

**The voxels' colour per profile (Plan 0112 Phase 6, ADR-0090; 2026-12-01, d16f4dc1, release
`flythrough` built from Phase 6 Step 2's tree on 7b13f212, headless, `--hud --frames 300`, each
profile's defaults against the same profile with `--color-speckle off --color-drift off
--color-ramp off --color-grain off`; hills `--source outdoor --time 12:00`, the showcase hall
`--source showcase --shot hall`; two rounds; one exclusive perf lock per run, AC power on all 24;
the 1-minute load at the lock 1.83 to 28.83, so every figure is loaded (indicative)).** The
`composite` pass and the GPU frame, median of 30 timed frames, in ms, round 1 / round 2. RTX
3080 Laptop (`--adapter NVIDIA`, driver 615.78.08) at 1920 x 1080; RADV RENOIR (`--adapter
Radeon`, "AMD Radeon Graphics (RADV RENOIR)", Mesa 26.2.5) at 1280 x 720. The forms: layer 1
(the speckle) and layer 2 (the drift over 48 m cells) are the floor form, drawn in every
profile; layer 2's arm, the AO ramp, is the rich form, drawn at Rich only; layer 3 (the grain)
is off in every profile (the owner, Step 1b). The colour draws only on materials given a row:
here the fly-through's presets.

| profile, adapter, scene | forms drawn | composite off | composite on | GPU frame off | GPU frame on |
|---|---|---|---|---|---|
| Portable, RENOIR, hills | speckle, drift | 0.717 / 0.800 | 0.814 / 0.875 | 21.202 / 22.192 | 21.382 / 21.947 |
| Portable, RENOIR, hall | speckle, drift | 0.735 / 0.742 | 0.930 / 0.908 | 16.807 / 16.910 | 17.207 / 17.081 |
| Floor, RTX, hills | speckle, drift | 0.249 / 0.204 | 0.250 / 0.251 | 10.234 / 8.387 | 8.485 / 8.474 |
| Floor, RTX, hall | speckle, drift | 0.183 / 0.196 | 0.271 / 0.229 | 4.313 / 4.708 | 5.088 / 4.336 |
| Rich, RTX, hills | speckle, drift, AO ramp | 0.220 / 0.240 | 0.486 / 0.604 | 9.185 / 9.958 | 8.554 / 10.406 |
| Rich, RTX, hall | speckle, drift, AO ramp | 0.192 / 0.195 | 0.567 / 0.617 | 4.615 / 4.674 | 4.758 / 5.135 |

The composite's delta, on against off: Portable on the RENOIR +0.075 to +0.195 ms (the plan's
guess for layer 1 alone: under 0.05); Floor on the RTX +0.001 to +0.088 (the guess: 0.05 to 0.3);
Rich on the RTX +0.266 to +0.422, of which the ramp over Floor's on figures is +0.236 to +0.353
on the hills and +0.296 to +0.388 in the hall (the guess for the grain it replaced: 0.1 to 0.4).
The GPU frames swing with the load by more than these deltas. Plan 0112's earlier per-layer
readings (Phases 2 to 4, both adapters, loaded) and the rows are in
[the plan's readings log](../plans/done/logs/0112.md), Phase 6.

## The bloom per profile (Plan 0119)

**The bloom chain's passes (Plan 0119 Phase 3, ADR-0096; 2026-12-02, release `flythrough` of
the Phase 2 tree b3ac4cba, `--headless --hud --frames 600 --profile P --bloom off|3|5`, the
defaults' threshold 1, knee 0.5, strength 0.04; hills `--source outdoor --time 12:00`, cave
`--source cave`, castle `--castle --castle-shot gate --seed 1`; three rounds; one exclusive
perf lock per run, AC power on all 81; the 1-minute load at the lock 3.80 to 42.81, so every
figure is loaded (indicative)).** `bloom threshold + bloom down + bloom up`, median of the last
30 timed frames, in ms, the range over three scenes and three rounds:

| profile, adapter, output | 3 levels | 5 levels | FSR 2 and the bloom's passes, off / 3 / 5 |
|---|---|---|---|
| Floor, RTX 3080 Laptop, 1920 x 1080 | 0.653 to 0.976 | 0.640 to 1.096 | 1.273 to 1.724 / 1.956 to 2.696 / 1.979 to 3.059 |
| Rich, RTX 3080 Laptop, 1920 x 1080 | 0.627 to 0.797 | 0.641 to 1.075 | |
| Portable, RADV RENOIR, 1280 x 720 | 1.385 to 1.559 | 1.409 to 1.534 | |

Against the Floor's "upscale, tone map, post" 3.0 ms line, FSR 2 and the bloom read 1.956 to
3.059 ms on the RTX (one hills run at 5 levels over it). The RENOIR reads the chain over the
plan's 1.0 ms bar for Portable, whose row stays 0 levels. The chain's textures are 27 622 080 B
at 1920 x 1080 and 12 276 160 B at 1280 x 720 (`Frame::frame_bytes`, made for 5 levels at any
count), against section 3's 1.5 GB "everything else". The frame's p50 and p99 per arm and the
stillness readings are in [the plan's readings log](../plans/done/logs/0119.md), Phase 3.

**The cost per profile (Plan 0119 Phase 5; the owner's picks at the Phase 4 window, 2026-12-02:
the drafted defaults, threshold 1, knee 0.5, strength 0.04).** The form is the profile row's
`bloom_levels` (`RenderSettings::profile`); the figures are the Phase 3 readings above, loaded
(indicative):

| profile | form | RTX 3080 Laptop, 1920 x 1080 | RADV RENOIR, 1280 x 720 |
|---|---|---|---|
| Floor | the floor form, 3 levels | 0.653 to 0.976 ms; FSR 2 and the bloom 1.956 to 2.696 ms against the 3.0 ms line | not read at Floor |
| Performance | the floor form, 3 levels | not read; the same passes as Floor at the same output | not read |
| High | the floor form, 3 levels | not read; the same passes as Floor at the same output | not read |
| Rich | the rich form, 5 levels | 0.641 to 1.075 ms, inside the Rich table's 6.0 ms "Rich forms" line | not read |
| Portable | off, 0 levels | 0 | 0; the chain read 1.385 to 1.559 ms at 3 levels, over the plan's 1.0 ms bar |

## The vegetation's floor form per profile (Plan 0115)

**The cost per profile (Plan 0115 Phase 5, ADR-0090; 2026-12-08, release `flythrough --features
profiler` at `d460f960` (the owner's Phase 4 picks: vines drift 2, clump roughness 0),
`--headless --hud --frames 300 --source outdoor --spawn inside --time 15:00 --lamp off
--settled-start --profiler-dump`; arms bare `--trees none --vines off`, vines `--trees none
--vines on`, woods `--trees forest --tree-form grown --vines off` (the grown trees with their
blob crowns and the scatter's clumps), woods and vines the same `--vines on`; one exclusive perf
lock per batch; the 1-minute load 7 to 40, so every figure is loaded (indicative)).** The
clumps, vines and crowns are world voxels: every profile draws the same voxels, through the same
march, and the rich form (`Leaf` and `Hang` on their faces) is Plan 0081's successor's (Plan
0127). The `gpu:hit` scope's self p50 from the dump, then the `frames:` line's `march GPU` p50,
in ms, one row per round. RTX 3080 Laptop (`--adapter NVIDIA`, driver 615.78.08) at 1920 x 1080;
RADV RENOIR (`--adapter Radeon`, "AMD Radeon Graphics (RADV RENOIR)", Mesa 26.2.5) at 1280 x 720:

| profile, adapter, round | bare | vines | woods | woods and vines |
|---|---|---|---|---|
| Floor, RTX, 1 | 1.992 (7.328) | 2.429 (8.630) | 1.985 (7.097) | 1.890 (6.786) |
| Floor, RTX, 2 | 1.966 (7.253) | 1.849 (7.382) | 1.909 (6.954) | 1.909 (6.863) |
| Rich, RTX, 1 | 1.968 (7.596) | not read | not read | 1.849 (6.853) |
| Rich, RTX, 2 | 1.836 (7.927) | not read | not read | 2.018 (7.744) |
| Portable, RENOIR, 1 | 6.213 (17.232) | 6.318 (17.367) | 6.519 (17.540) | 6.623 (17.654) |
| Portable, RENOIR, 2 | 6.194 (17.081) | 6.300 (17.131) | 6.515 (17.540) | 6.646 (17.813) |

| profile | form | RTX 3080 Laptop, `gpu:hit` delta against bare | RADV RENOIR, `gpu:hit` delta against bare |
|---|---|---|---|
| Portable | the floor form: world voxels only | not read at Portable | vines +0.105 / +0.106; woods +0.306 / +0.321; both +0.410 / +0.452 (the march +0.422 / +0.732) |
| Floor | the floor form: world voxels only | vines +0.437 / -0.117; woods -0.007 / -0.057; both -0.102 / -0.057 | not read at Floor |
| Rich | the floor form, until Plan 0081's successor adds the rich form | both -0.119 / +0.182 | not read at Rich |

On the RTX the deltas lie inside the bare arm's own run-to-run spread and the load's swing, so
the plan's projection (under 0.3 ms) is neither shown met nor missed by a loaded pair; the one
+0.437 (vines, round 1) did not repeat. On the RENOIR both rounds agree to 0.05 ms: the vines
add about 0.1 ms and the woods about 0.3 ms to the hit pass at Portable. The runs, their quiet
stamps and the dumps are in [the plan's readings log](../plans/done/logs/0115.md), Phase 5.

## The frame profiler's overhead (Plan 0091)

**Plan 0091 Phase 13, 2026-12-01, ea5b2fb8 (the overhead binaries; the dump runs' binary is
ea5b2fb8 plus the dump line's timing, committed with these readings), release, headless, RTX 3080 Laptop GPU (`--adapter RTX`), 600 frames,
clocksource `tsc`, exclusive perf lock, loaded (1-minute load 6.8 to 31.4; indicative).** Three
builds, three rounds alternated, each round base, off, `profiler` on the level (`--level`) and
the cave glide (`--source cave --glide 300`); frame CPU p50 / p99 in ms from the exit `frames:`
line:

| Build | Level | Cave glide |
|---|---|---|
| (i) the plan's base 41581d21 | 6.048 / 11.556, 0.668 / 10.968, 1.008 / 10.236 | 19.453 / 169.735, 16.342 / 34.253, 15.337 / 32.422 |
| (ii) the tip, no feature | 0.580 / 6.548, 0.713 / 6.413, 0.507 / 6.080 | 15.881 / 33.753, 15.536 / 32.649, 16.796 / 37.742 |
| (iii) the tip, `profiler` (puffin collecting; no server since Phase 13) | 0.667 / 7.738, 1.095 / 10.446, 0.661 / 6.342 | 16.402 / 32.864, 15.618 / 36.712, 16.537 / 31.352 |

- The tip carries main's merges since the base (Plan 0033's clip residency among them), so (i)
  against (ii) is not the profiler alone. (ii) lies inside (i)'s spread on both scenes. A first
  base level run before the rounds read 0.567 / 9.702.
- (iii) against (ii), median against median: level +0.087 ms p50, cave +0.521 ms; the cave's
  difference is inside (ii)'s own spread (1.26 ms).
- The work, from `--profiler-dump` runs of build (iii) (the dump line gained `the dump written in
  X ms; scopes a frame`): the level 227 scopes a frame p50 (max 532), the 240-frame dump written
  in 7.5 ms, `trace.json` 1.6 MB; the cave 4522 scopes a frame p50 (max 6674; wgpu's and the
  staging belt's writes among them), written in 7548.5 ms (load 10.7, a quick tier running
  beside it). The proposal's "about 300 scopes" holds on the level, not in the cave.
- The queue step, inclusive per call from the same dumps' `trace.json`: the level p50 0.117 ms,
  p99 0.344, max 2.435; the cave p50 4.837, p99 23.454, max 115.510 (the headless cave steps
  the queue lockstep on the main thread). The 1.0 ms line stays provisional: the two scenes
  differ forty-fold, and Plan 0117 owns the step's cost.
- The feature-off crate list (`cargo tree -p flythrough -e normal`) is the base's, 135 crates,
  identical; neither the off nor the `profiler` tree holds `puffin_http`.
- Rows in `docs/plans/logs/0091.md`, Phase 13.

## The streamed cave's main thread (Plan 0117)

**Plan 0117, 2026-12-01 to 2026-12-02, release `flythrough --features profiler`, headless,
`--adapter RTX --render 1920x1080 --profiler-dump`, RTX 3080 Laptop host (Ryzen 9 5900HS),
exclusive perf lock; the cave is `--source cave --glide 300 --bake-thread on --frames 600`, the
outdoor `--source outdoor --bake-thread on --frames 600`. Every keep-or-revert read three
alternated pairs at a 1-minute load under 2.0; the rows, the binaries and their commits are in
[the plan's readings log](../plans/done/logs/0117.md).** The readings fall in two regimes. The boot
before 2026-12-02 07:31 (Phases 1 to 7): a pre-roll of about 12 s of steps, about 93 chunks a
sync. Every run after that reboot, the same binaries included: a pre-roll of about 50 s, the
workers' image cap full, about 3 chunks a sync packed on the main thread, `march GPU` p50 30 to
40 % higher (the backlog's "A long pre-roll fills the workers' image cap"; not the GPU's Dynamic
Boost daemon, which the thermal-gated re-read had on).

- **The frame line, the boot before:** the cave's main-thread frame mean 17.42 to 17.68 ms at
  Phase 1 (quiet), 16.14 to 16.67 after Phase 3 (a094dfa2): a miss against 16.6, held by
  `mirror sync` (8.68 to 8.86 ms p50: ADR-0089's 6 ms budget, which binds while chunks are
  pending, plus the stages after it). Cuts inside the budget buy chunks a sync, not frame time.
- **The frame line, after the reboot (the thermal-gated re-read of Phase 8b, every run started at
  load under 2 and Tctl under 70 C):** Phase 1's binary 24.67 / 25.06 / 25.03 ms, the tip
  (ed3097f6) 24.67 / 24.28 / 26.70; `full residency after` 79.0 to 79.9 s for both. The main
  thread's `frame` self p50 1.73 against 1.76 ms: the frame is set by the GPU in this regime.
  No regression.
- **`alloc` p99 against 3.0:** 5.37 ms (Phase 1, quiet) with the budget binding; the in-budget
  cost a chunk 55 to 56 us at Phase 1, 41.7 to 42.7 after Phase 3's `note columns` cut (the
  column sheet from the slot image, 1.61 to 0.25 ms a frame). After the reboot 7.21 to 7.58 ms,
  2 032 to 2 083 us a chunk (the main-thread packing). The line reads a chunk's cost only where
  the budget does not bind (`docs/nfr.md` section 2's row, the close's ruling).
- **`light place`:** p50 / p99 2.79 / 6.34 ms at Phase 1 (quiet, evicting: 309 chunks written a
  sync, 64 to 68 % of them re-placements, every refusal with about 8 000 free samples in about
  1 000 holes); 0.54 to 0.92 / 3.56 to 4.35 at the tip after the reboot, where nothing evicts.
  Phase 4b's victim rule (43e0c34f) is unread.
- **`update` (`stream: request chunks`):** max 9.48 to 10.20 ms at Phase 1 (quiet); Phase 5b's
  pairs (one boot) 6.06 to 7.42 to 2.34 to 2.42 ms, its slope over the chunks evaluated 0.43 to
  0.57 to about 0 us a chunk; 2.00 to 3.39 at the tip.
- **The render thread's `light queue: step`:** 2.84 to 2.90 ms a frame at Phase 1, 2.03 to 2.13
  after Phase 6b (e0a514ac; `setup` p50 1.09 to 0.39 ms), 0.76 to 1.01 at the tip after the reboot.
- **The bake thread:** `forget unheld` max 51.5 ms in Phase 1's quiet stutter run (the render
  thread never waited); the sliced prune's largest walk 6.99 ms against 78.7 (0fb3c5b8). `census`
  max 21.19 and 21.25 ms in the quiet stutter runs against Plan 0117's 5 ms bar, accepted as the
  owner's fallback since the render thread's `wait` read 0 in every run; Phase 6c (16dfcfd4) cut
  `view census` max by 63 to 77 % with the same counts. After the reboot the census never spikes.
- **The outdoor's `books`:** 1.34 to 1.40 ms a call to 0.48 to 0.49 (Phase 7a, ed3097f6; three
  pairs in one boot), the bake step 0.83 to 1.18 ms a frame lower, the in-view landing within
  1.4 %. The outdoor's main-thread frame read 2.16 to 2.30 ms before the reboot and 5.52 to 5.70
  after it, Phase 1's binary alike.
- **`--sync-ms 5` against 6** (a reading only, after the reboot): `sync` p50 0.42 to 0.90 ms lower,
  3 chunks a sync at either; unreadable for the residency trade, so 6 ms stays (the owner).

## The close summaries that stood in `nfr.md` section 2 until 2026-12-01

Section 2 held, under its table, one paragraph or table per close from Plan 0069's to Plan
0101's, in the order they happened. They are kept here as written (the standings they state are
the standings of their day; `nfr.md`'s table holds the current ones). The full readings each
summarises are the paragraphs above that name the same plan.

The profiles at Plan 0069's tip (9390b033's code, loaded, indicative; the full rows are in
[`docs/nfr/02-frame-budget.md`](02-frame-budget.md), "The render profiles"): the RTX 3080
Laptop's frame GPU reads 2.9 to 4.3 ms at Floor in the vein, the hall and the castle, inside
16.6; the RADV RENOIR's reads 19.8 to 34.8 ms at Floor, over 16.6 as expected below the floor's
class, and 8.1 to 16.3 ms at Portable, inside 33.3. The Floor profile's bake budget is
`frame:1.5` (below), over the 1.0 ms bake line; the owner took the lines as proposed, so the
line and the budget differ until a plan moves one of them.

The upscale line is over under the fly-through's FSR 2 default since Plan 0055: 2.932 to 2.958 ms on
the RTX 3080 Laptop, 9.967 to 9.983 ms on the RADV RENOIR. The close keeps the line and records the
reading; the default stands on the owner's eye. At Plan 0065's close (03b00ab, 2530 x 1378 output)
FSR 2's passes read 2.103 to 2.424 ms on the RTX and 15.691 to 16.058 ms on the RADV RENOIR, still
over; the lamp-on a-trous at the full lighting tier (3.088 to 3.321 ms RTX) is over the denoise line.
Plan 0058's list of lights (2026-11-15, 71b4478, headless, 1920 x 1080, FSR 2 at 1.5) reads 0.167 to
0.175 ms of light pass per light in reach on the RTX 3080 Laptop and 1.54 ms on the RADV RENOIR. At
sixteen lights the RENOIR's light pass reads 24.8 ms, over the 6.0 ms lighting line. The cap per
profile is Plan 0069's.
Plan 0062's entities (c872cb1, the same conditions, quiet) draw on the headroom line: 16 walkers
with their eye lights add 1.8 to 2.2 ms to the RTX 3080 Laptop's frame and 15 to 23 ms to the
RADV RENOIR's, mostly light pass; with no part drawn the frame is within noise of its base. The
owner accepted the costs as measured (2026-11-16); the outdoor plans' claim on the same line is
the render-profile plan's to arbitrate. Readings in
[`docs/nfr/02-frame-budget.md`](02-frame-budget.md), table 2. Plan 0079's movers (2026-11-18,
e1894054, loaded) draw on the same line from the CPU side: 64 wandering walkers add 0.40 to
0.42 ms of frame CPU p50 on the RTX 3080 Laptop host, 64 spiders +3.07 ms (36 drawn; the plan's
guess was +1.5 ms), the readings and the profile owed in section 8 and `docs/backlog.md`.
Plan 0063's clips cost the CPU, not the GPU: for 64 sixteen-part entities, `sample` twice reads
0.14 ms and `DisplayPose::between` (two one-pass compositions and the `f32` blend) 0.50 ms on
the RTX 3080 Laptop dev box's CPU (c5c655ad, release, perf lock, load about 9, so indicative),
against a guess of 0.05 ms for both; the per-part recomposition it replaced read 15.1 ms.
Readings in `docs/plans/logs/0063.md`.

Two lines inside the streaming line (Plan 0067, 2026-11-12; RTX 3080 Laptop and RADV RENOIR,
headless, quiet, against the start commit 4bc8100):

- **The live bake queue's step** (render thread, every frame). At rest it drains and costs
  0.075 ms p50 on the RTX (0.283 on the RENOIR while still refining) against 3.26 and 3.79 ms
  of the start commit's opening loop; the frame CPU at rest reads 1.68 and 1.12 ms p50. In a
  flight it depends on the regime: about 1.0 to 1.5 ms p50 when it is starved (A), 9 to 13 ms
  when it keeps up (B, nearly every step opening), with p99 16.5 to 21.4 ms on the RTX against
  a proposed 16.6. Under the default missing light (`chain`) a B step pays about 1.7 ms of
  first-block fallback fades and summaries.
- **The bake budget** is `frame:1.5`, a 1.5 ms slice a frame (ADR-0052's unit stays available
  as `second:MS,CAP`): about 40 ms of bake a wall second on the RTX and 30 on the RENOIR in the
  streamed glide.

The mirror's sync, the third part of the streaming line (Plan 0074, 2026-11-14, `d20bf31`
against its Phase 1 binary; RTX 3080 Laptop host on the `hpet` clocksource, the TSC marked
unstable, so these figures are not compared with readings on another clocksource; release,
exclusive perf lock, quiet starts, the tester's lamp off, so not compared with Plan 0070's
lamp-on figures): in the tester's cave and castle benches (RTX GPU at 2530 x 1378, RADV RENOIR
at 1280 x 720) `update + poll + sync` p99 reads 18.0 to 23.7 ms in the cave and 20.4 to 22.7 in
the castle against 23.5 to 26.2 and 24.5 to 25.8 at the base, still over Plan 0067's 16.6 ms;
`light_note` p99 2.5 to 2.6 ms against 8.3 to 8.5; the largest p99 stage left is `alloc` (7.3
to 8.8 ms in the cave); `pack + size` is 17 to 18 % of the cave sync p99. In section 5's
autopilot (RTX, 1280 x 720) the streaming CPU per frame reads p50 0.038 to 0.039 ms, under the
1.0 ms line, and p99 22.5 to 32.9 ms, over it. In a windowed `--glide 300` cave flight the light
buffer fills and the light placement's eviction scan reads up to 1.2 s a sync (not seen
headless); the backlog carries it.

**The outdoor light pass on the slow adapter is over the lighting line, at rest too** (Plan
0086's close, 2026-11-19, f8cbcb2d's release fly-through, headless 1920 x 1080 at the defaults:
FSR 2 at 1.5, half lighting, the sky visibility baked and the sky ray cast only where stale
(ADR-0070), the live queue drained (`--bake-budget frame:40`, 1500 frames, 0 jobs); loaded
runs, indicative): the RADV RENOIR's light pass reads 8.0 ms on the hills at noon (10.5 before
ADR-0070, Plan 0032 Phase 7, the ray on everywhere) and 12.0 in the forest at 15:00 (12.5 at
a 10-degree sun before), against the 4.0 ms line, inside a 53 and 44 ms frame whose largest
pass is the hit (21.9 and 10.7 ms, the perf plan's); at the tunnel's stairs at rest it reads
3.88 + 0.34 ms (Plan 0086 Phase 24c). The RTX 3080 Laptop reads 1.57 ms on the hills and 2.53
in the forest (0.72 at the tunnel), the sky passes 0.04 more, and a 6.7 to 6.8 ms frame, within
every Floor line. Plan 0032 Phase 6's table read the sky ray itself at about 4.8 ms a ray on
the RENOIR and 0.25 on the RTX; what the RENOIR pays at rest now is the key light's disc ray
and the baked read. Tables in [`docs/nfr/02-frame-budget.md`](02-frame-budget.md).

**The approach penumbra puts the slow adapter's outdoor light pass further over the lighting
line** (Plan 0095, ADR-0079, 2026-11-20, release at `b46cb3eb`'s render code, headless 1920 x
1080, undrained and drained alike; RTX runs loaded): the fly-through's default on every adapter
and profile (the owner's pick over keeping the disc on the slow adapter) reads 34.0 to 34.2 ms
on the RADV RENOIR in the forest at 15:00 and 11.2 on the hills at noon, against 12.0 and 8.0
under `key far ray` with `penumbra disc`. **Over the 4.0 ms line, named: approach's cost**;
Plan 0096 Phase 6 takes it as a lever. The RTX 3080 Laptop reads 3.0 to 3.4 and 1.1 to 1.3 ms,
inside it. The pre-roll is unchanged within 0.2 s (RTX) and 1.3 s (RENOIR); the key re-bake
under the day cycle re-keys every marked block 2.3 to 5.7 s after a step on the RTX and 7.1 to
49.5 s on the RENOIR.

**The bake queue's drain and step** (Plan 0096, ADR-0080; pinned at its Phase 9, 2026-11-23,
release at `91003891`'s tree, headless, `--source outdoor` from the first world frame, the
forest at 15:00 and the hills at noon; RTX 3080 Laptop at Floor 1920 x 1080 with the drain
slice 1.5 ms, RADV RENOIR at Portable 1280 x 720 with 6.0; exclusive perf lock, quiet unless
said; "720p" and "1280 x 720" here are the output FSR 2 makes at 1.5 from a march and light pass
at 853 x 480). The lines are the plan's, unmoved; a miss is disclosed with its cause and the plan that
takes it.

| line | RTX 3080 Laptop, Floor | RADV RENOIR, Portable | standing |
|---|---|---|---|
| In view landed after the first world frame: RTX at most 10 s, RENOIR at most 30 s | forest 36.5 s, hills 12.2 s | forest 27.1 s, hills 16.7 s | **RTX missed**: the queue's per-job cost on the render thread holds the step at 13 to 15 ms a frame; Plan 0099 (the bake step off the main thread) takes the line. RENOIR met on 2 of 3 quiet forest runs (37.6, 27.1 and 27.0 s; median 27.1) |
| The whole residency empty: RTX at most 60 s, RENOIR at most 180 s | forest 49.1 s, hills 37.1 s | hills 152.5 s; forest not empty 220 s after the first world frame | **RENOIR forest missed**: once in view lands the slice is the 1.0 ms line, about 18 chunks a second there; Plan 0099 carries and re-reads the line |
| The queue's step, regime B: p50 at most 1.0 ms, p99 at most 4.0 | forest 15.48 / 27.89, hills 12.86 / 25.85 | forest 1.04 / 9.55, hills 1.22 / 8.51 | **missed on both**: no longer the queue's depth (drained p50 0.076 ms on the RTX) but per job opened (`list`, `collect`, `submit`, `fades`, `summaries`) on the render thread; Plan 0099 |
| The live bake's slice: the drain value while in view waits, 1.0 ms after; the Floor frame within 16.6 ms while draining | wall p50 26 ms (forest) and 30 (hills) while draining, 9 and 8 after | 46 and 37 while draining, 36 and 27 after | **the RTX's frame missed while draining**, CPU-bound by the step (above); Plan 0099. The submits draw 0.98 to 1.01 of the drain slice on both |
| `update + poll + sync` p99 at most 16.6 ms (tester cave bench, RTX host) | 14.82 ms; Plan 0107 (2026-11-27, the bake thread on, quiet): 15.91 / 16.32 under `inline`, 13.90 / 14.30 under `--mirror-pack workers`. **Plan 0111 (2026-11-28, the defaults `--sync-ms 6` and `--mirror-pack workers`, ADR-0089; quiet, headless, 2560 x 1440):** 13.20 / 11.88 ms at 6d (`fa3fe4a8`) against 18.35 / 18.42 at its base, 12.01 at the tip (`0ba10948`) | not read against the line (cave at 720p Portable, Plan 0107: 16.08 inline, 13.86 workers) | met; 4.6 ms of room at Plan 0111's tip under the defaults |
| Frames over 33.3 ms a minute of the tester's benchmark path, quiet, the RTX host's window: at most 5 on each streamed path, none over 100 ms outside a focus jump (Plan 0111, proposed 2026-11-27 from Phase 4's 25, 16 and 14 a minute) | Plan 0111 Phase 7 (2026-11-28, the owner's window, release of `1829ac16`, 1280 x 720, Floor, load1 0.05 at the start): cave 0 in 71.0 s, castle 2 in 31.5 s (3.8 a minute; both at a focus jump's 256 evictions, 40 ms), outdoor 0 in 73.4 s; none over 100 ms; the showcase 0 | not read | **met** on the RTX at 720p; not read at 1440p in the window or on the RENOIR |
| `alloc` p99 at most 3.0 ms (the same bench) | 6.42 ms | not read | **missed**: the per-brick path as a whole (Plan 0096 Phase 7's profile). **Plan 0107 (2026-11-27):** 7.34 / 7.72 ms `inline`, 7.01 / 7.14 under `--mirror-pack workers` (RENOIR 7.46 / 7.06): the slot image moved `size` and `note`, not `alloc`, and stays a setting, off (ADR-0056's Outcome); **Plan 0111 (2026-11-28, quiet cave at 2560 x 1440, 6d `fa3fe4a8`):** 4.88 / 4.90 ms under the defaults `--sync-ms 6` and `workers`, against 8.56 / 8.54 at its base: the budget cuts the sync's slab, not the per-brick cost; still missed (the backlog's "Plan 0111's leftovers") |
| `light place` p99 under 2 ms in a glide that evicts | met where nothing evicts: the cave bench 1.03 ms (p99, quiet, 2026-11-23); missed in an evicting glide: the window's 2.16 / 6.19 ms p50 / p99 at the default buffer, 6.84 / 8.84 on the 1/16 stress rig (loaded, indicative) | not read | **missed** in an evicting glide: the eviction scan's retries are gone (Phase 7b); the rest is the wanted set's collection and sort; taken by the backlog's "Plan 0096's leftovers" (the slot words on the workers plan) |
| Lighting 4.0 ms: the Portable light pass on the hills at noon (RENOIR) | - | disc 2.42 ms; under the default approach penumbra 4.81 | **met on the disc base**; under approach (a setting since Plan 0098; the default on every profile is the disc setting, ADR-0082's Outcome), missed. **Plan 0098 (2026-11-23):** under the calm defaults the unshown key ray is not cast, and the RENOIR's light pass at Floor 1080p reads 1.61 to 2.07 ms (`docs/nfr/02-frame-budget.md`) |
| The same in the forest at 15:00 (a reading held against the line) | approach 2.98 ms, disc 1.09 | approach 17.38 ms, disc 5.13 | **RENOIR missed** under either penumbra; no lever Plan 0096 holds reaches it (its "What this plan does NOT do") |

The drain values come from the owner's rule over a sweep (frame rate first; an arm whose in-view
drain is over twice the shortest is out; Plan 0096's readings log, Phase 9): the RTX took 1.5 ms
(wall p50 26 ms while draining against 39 and 37 at 4.0 and 8.0, landing in 36.5 s against 29.5
and 25.1), the RENOIR kept 6.0. The window's readings (the owner's Plan 0096 Phase 8 at 2530 x
1378, not against these lines) are in [`docs/nfr/02-frame-budget.md`](02-frame-budget.md).

**The bake step off the render thread** (Plan 0099, ADR-0083; pinned at its Phase 6b,
2026-11-26, release `flythrough` at `cde2e966`, headless, `--source outdoor` from the first world
frame, the forest at 15:00 and the hills at 17:00; the bake thread on (`--bake-thread on`), 16
table rows, depth 3, the default order; RTX 3080 Laptop at Floor 1920 x 1080 (drain slice 1.5
ms), RADV RENOIR at Portable 1280 x 720 (6.0 ms); exclusive perf lock per run, quiet (the
1-minute load at the lock 0.6 to 1.5); two runs a scene on the RTX, one on the RENOIR (its
forest twice: the second, of 10 000 frames, read the residency to its end); every row
in `docs/plans/logs/0099.md`, Phases 4d and 6b). These rows supersede the table above's RTX
standing for the in-view landing, the step and the frame while draining. The lines are the
plan's, unmoved; a miss is disclosed with what holds it.

| line | RTX 3080 Laptop, Floor | RADV RENOIR, Portable | standing |
|---|---|---|---|
| The render thread's bake share while in view waits (regime B): p50 at most 1.0 ms, p99 at most 4.0 | forest 0.784 / 1.247 and 0.758 / 1.215, hills 0.797 / 1.287 and 0.791 / 1.290 | forest 0.303 / 0.587 and 0.322 / 0.527, hills 0.312 / 0.537 | met on both |
| The frame's wall p50 while in view waits: Floor at most 16.6 ms; Portable not over the step-on-the-render-thread base (Phase 1: 33.68 ms forest) by more than 2 % | forest 8.28 and 8.35 ms, hills 9.94 and 9.92 | forest 24.15 and 23.94 ms, hills 28.40 | met on both |
| The submits fed at least 0.85 of the granted drain slice while in view waits | forest **0.611 and 0.599**: submits a frame 0.714 and 0.686 (a bake step takes 10.45 and 11.06 ms p50 from one pick-up to the next against a frame of 8.27 and 8.34), drawn a submit 0.856 and 0.874; hills **0.589 and 0.582**: submits a frame 0.842 and 0.879, drawn a submit 0.700 and 0.662 | forest 1.000 and 0.999, hills 0.996 | **RTX missed**, by both factors at once: the bake step is longer than the frame (no wait in it: 0 ms p50), and with every one of the 16 rows held a submit carries what sixteen jobs' live faces give in one pass (a hills chunk's fewer faces fill less of it). No single lever reaches 0.85; the backlog's entry on the feed names the one cheap change, unbuilt |
| In view landed after the first world frame: RTX at most 10 s, RENOIR at most 30 s | forest **17.9 and 19.0 s**, hills 6.5 and 6.6 | forest 12.7 and 12.7 s, hills 11.5 | **RTX forest missed**, held by the order: the in-view chunks with no block land at 7.5 and 8.1 s, then 31 coarse blocks in view wait 10.4 and 10.9 s more behind the chunks with none (ADR-0048's tiered order, kept by Plan 0099's ruling after Phase 4d). RTX hills and the RENOIR met |
| The whole residency empty after the first world frame: RTX at most 60 s, RENOIR at most 180 s | forest 26.2 and 29.1 s, hills 23.2 and 23.5 | forest 124.9 s, hills 92.6 | met on both |
| The bake thread's outbox (at most 8 MiB) and its shadow of the books (a guess of 0.5 MB) at their peak | not read | not read | **not read**: no line at `cde2e966` prints either. The outbox is bounded by construction (the bake thread waits once it holds 8 MiB); the books' snapshot's bytes are counted (`Books::bytes`) but not printed |

The figures beside these lines (the per-second budget, the `taskset` arm, the RENOIR dig's
withdrawn samples, and the readings not taken) are in
[`docs/nfr/02-frame-budget.md`](02-frame-budget.md). The dig's frame, an edit's wait and
ring 1 on the bake thread are section 4's ("An edit's light"), pinned at Plan 0099's Phase 6d.

**Disclosed at the close review (2026-11-23):** the record by rule (ADR-0080 rule 1)
answered 236 of the 3 540 buried chunks of the RTX's forest (233 to 241 of 3 526 on the hills)
and 1 to 12 of 1 019 on the RENOIR (6 of 1 066), because the opening applies it only to a
first bake with a full reach under final columns; the others take GPU jobs, some twice (a
provisional bake and its catch-up). Read at Plan 0096 Phase 10a (`f0b55422`, quiet): of the
jobs opened before the in-view landing the rule would have answered 11.4 % in the RTX's forest
(20.0 % on the hills) and 12.0 % in the RENOIR's (10.1 %), and 5.1 (8.9) and 5.1 (6.5) % of
the samples, so the causes in the standing column are the larger part and this is the rest.
Applying the rule there is the backlog's "The record by rule at every opening".

**The rule at every opening** (Plan 0101 Phase 3, ADR-0085; 2026-11-26, release at `85bf694d`,
headless, lockstep, the forest and the hills as above, one run a scene, quiet at the start;
beside the same tree without it, Phase 1 at `67062697`). The zero records by the rule: RTX
forest 3 589 (261 before), hills 3 702 (320); RENOIR forest 1 019 (14), hills 1 066 (6); the jobs
opened 7 989 (12 183), 8 425 (11 351), 3 736 (4 451), 4 129 (5 218). The audit at the tip
(`--queue-rule-audit`) differs on 0 blocks in every case on all four runs. In view landed: the
RENOIR forest 14.1 s (17.3), hills 10.2 (13.7); the RTX's 13.5 (35.6) and 11.0 (20.2), and every
residency, are inside the run-to-run spread of the same behaviour (not separable). The queue's
step, regime B, RTX forest p50 / p99 13.008 / 33.734 ms (14.347 / 28.525). The lines above keep
their standing. Every row: [`docs/nfr/02-frame-budget.md`](02-frame-budget.md).
**Read again at the plan's fix pass and close** (release `2c1b860f` and `fca23ca9`, RTX forest,
still camera, three runs a mode, quiet at the start but one): lockstep in view 37.9, 32.0 and
30.0 s, residency 46.0, 39.8 and 38.2 s, step p50 13.356 to 15.148 ms and p99 35.877 to 40.431;
with the bake thread on in view 14.7, 15.2 and 6.2 s, residency 22.9, 24.7 and 22.7 s. **The
RTX's 13.5 s above is not a gain of the rule:** every run whose pre-roll ran 378 steps or more
landed its view in 12.0 to 13.5 s (6.2 with the thread) and every run of 285 to 315 steps in 30.0
to 37.9 s (14.7 to 19.7), on the base and at the tip alike; like against like the rule is not
separable in lockstep and reads about 4.5 s sooner with the thread on, two runs a side
(indicative). The zeroed chunks' blocks are equal chunk by chunk across the six runs (3 589
chunks). The RENOIR and the hills were not read again.

## The change feed's pull (Plan 0132)

`mirror sync: pull` (the mirror's pulls through its cursor and their entries), p99 per frame
over a `--profiler-dump`'s last 240 frames, `--source outdoor --lamp off --exit-after 300
--flight-trace`, headless, every run loaded (indicative): RTX 3080 Laptop (default profile,
1280x720) 0.26 ms at `--glide 300` and 0.25 ms at `--glide 120`; RADV RENOIR (Portable) 0.29
and 0.26 ms (`ace4c15a` plus the trace's columns, Plan 0132 Phase 7). ADR-0106's claim, under
0.5 ms: **met**. The moved passes, `select chunks` self plus `pull changes` total, read 0.19 to
0.50 of the base's `select chunks` p99 on the glides. `unread` 0 after every pull and `scans`
flat on every run; in the owner's window at about 30 m/s `pending` at most 450 and the largest
pull 618 of 2 048 (`8f9524e1`, RTX, `--profile high`).

## The streaming scopes across the move into `svet-runtime` (Plan 0129)

The default streamed cave, `flythrough --headless --frames 600 --profiler-dump DIR`, release with
`--features profiler`, RTX 3080 Laptop (`--adapter nvidia`), exclusive perf lock, arms
alternating before (main `0af9760e`, whose binary equals the base `d2fae043`), after
(`fbb33f12`), before, after. **Loaded, indicative:** three lanes ran, `quiet_wait` ran out its
120 s each time, 1-minute load 4.7 to 28.5, Tctl 76 to 95 C. The stream scopes (`stream:
request chunks`, `stream: take arrivals`, `mirror sync`) a frame, mean over the dump's 240
frames: still 0.03 and 0.03 ms before, 0.04 and 0.03 after (nothing streams once resident);
`--glide 100` 5.26 and 5.62 ms before, 5.36 and 5.77 after. After reads +0.10 and +0.15 ms
against a before-to-before spread of 0.36 ms: within the spread, so section 2's streaming line
does not move with the plan. `profile-top.mjs --against` moves no stream or sync scope by more
than 0.05 ms at the p50. The start-up line (section 7) is unread: the first frame spread 7.3 to
26.8 s within one binary; the quiet pair is owed (`docs/backlog.md`, Plan 0129's leftovers).
The readings are in `docs/plans/logs/0129.md`, Phase 5.

## The frame per profile with the far field (Plan 0033)

Plan 0033 brief 8 (`e32d9012`). The outdoor horizon view (`--eye -300,0,549,180,0 --sun 45,270`),
far field on with `--settle-far`, 300 frames. The GPU frame is the sum of the passes, the median
of the last 29 timed frames; the wall frame is the main thread's `frame` scope over the dump's
240. Headless, the wall frame includes the live queue's lockstep step, which a window runs on
the bake thread. Each run's 1-minute load is given; above 2 the run is loaded (indicative).

| adapter | profile, output from internal | GPU frame ms | hit pass ms | wall p50 / p99 ms | load |
|---|---|---|---|---|---|
| RTX 3080 Laptop | Portable, 1280x720 from 853x480, two levels | 6.908 | 3.532 | 17.30 / 94.92 | 9.47 |
| RTX 3080 Laptop | Floor, 1920x1080 from 1280x720 | 7.649 | 3.344 | 17.90 / 27.81 | 3.73 |
| RTX 3080 Laptop | High, 1920x1080 from 1920x1080 | 11.643 | 5.155 | 19.19 / 35.73 | 14.01 |
| RTX 3080 Laptop | Rich, 1920x1080 from 1280x720 | 7.428 | 3.165 | 18.94 / 30.69 | 36.49 |
| RADV RENOIR | Portable, 1280x720 from 853x480, two levels | 28.143 | 16.204 | 6.54 / 11.26 | 26.08 |
| RADV RENOIR | Floor, 1920x1080 from 1280x720 | 59.724 | 29.928 | 3.48 / 11.35 | 2.62 |
| RADV RENOIR | High, 1920x1080 from 1920x1080 | 105.313 | 51.291 | 3.33 / 10.11 | 1.78 |
| RADV RENOIR | Rich, 1920x1080 from 1280x720 | 61.605 | 29.922 | 3.59 / 9.33 | 1.10 |

Against §2: Portable's 33.3 ms on the RENOIR is met at rest (28.1 ms GPU), and Rich's 16.6 ms on
the RTX is met at rest (7.4 ms GPU). In flight the frame is the CPU's. At 10 m/s the autopilot's
wall p50 is 29.3 ms (RTX Floor) and 27.8 ms (RENOIR Portable), against 16.7 and 15.8 off;
`sync` p50 is 14.7 to 15.8 ms of it. The owner accepted about 28 ms p50 in flight (Plan 0033
Phase 9). At the close (`91ac0ba9` code, RTX Floor, loads 36 to 58) the flight's wall p50 read
49.5 to 58.8 ms on against 30.8 to 36.0 off, 1.4 to 1.7 times. While the far field fills after
the first frame, the RTX's wall p50 is 34.0 ms, against 17.5 ms once it is filled (`a59ee59c`
code, loaded).

The hit pass at 45 and 10 degrees, on against its control with no far field: RTX 1.373 and
1.160 (3.344 and 3.222 ms against 2.436 and 2.777), RENOIR 1.313 and 1.315 (16.20 and 16.22 ms).
The far raster is 1.2 ms of it on the RTX and 6.1 ms on the RENOIR, whatever the sun.

## The light pass and the landing after the removals (Plan 0133)

Plan 0133 Phase 8, readings, not a budget line. The tip (`801b6b05` code) against the code of
the tag `archive/light-history` (`af3795f6`), alternated in one batch, base first in each
pair, two pairs a scene. ROG Zephyrus G15 GA503QS: Ryzen 9 5900HS, RTX 3080 Laptop by
`--adapter rtx`, headless 1920x1080, Floor, 3000 frames, one exclusive perf lock hold a run,
2026-12-13. The CPU was capped at 3.30 GHz for the whole batch (`scaling_max_freq` 3301000 of
4683471 on all 16 cores at every run's start and end), so the pairs hold as ratios and no
figure here is an absolute for section 2. The 1-minute load at the runs' starts was 2.5 to
12.8: loaded (indicative). Forest: `--source outdoor --spawn forest --trees forest --time
15:00 --day-cycle`; hills: `--source outdoor --time 12:00`. The GPU figure is the `gpu:light`
scope's sum over the timed frames of the dump's last 240; "lands" is the count of frames
while a chunk in view waits for its tier.

| scene, pair | `gpu:light` base, tip | ratio | lands at frame: base, tip | ratio | load base, tip |
|---|---|---|---|---|---|
| forest a | 1.398, 1.325 | 0.948 | not in 3000, 1558 | 0.519 or less | 3.04, 5.63 |
| forest b | 1.335, 1.332 | 0.998 | not in 3000, 1680 | 0.560 or less | 12.84, 5.75 |
| forest, the control (base b / base a) | | 0.955 | | 1.000 | |
| hills a | 6.669, 6.411 | 0.961 | 353, 950 | 2.691 | 3.04, 2.52 |
| hills b | 6.399, 6.368 | 0.995 | 1381, 1013 | 0.734 | 9.69, 9.03 |
| hills, the control (base b / base a) | | 0.960 | | 3.912 | |

The hills' landing frame is two-valued on both binaries: in five of six hills runs a rest of
26 to 48 chunks in view waits until the queue is near empty, and in `base hills a` it does
not. The queue's depth reads 0 by frame 1380 and 1500 on the base and by 1080 and 1140 at the
tip (0.783 and 0.760; the control's own 1.087). The runs' rows, stamps and the profiler diff
are in `docs/plans/logs/0133.md`, Phase 8.

## The lighting at the render resolution (Plan 0136)

Plan 0136 Phase 5, the tip's batch on `67ed9da6` (the render code of the plan's tip; the
commits after it change one test value and comments). ROG Zephyrus G15 GA503QS, release
`flythrough` with `far-read,profiler`, headless, `--settled-start`, at rest, 1920 x 1080 output,
150 frames, `--profiler-dump`, one exclusive perf lock hold a run, one run a cell, 2026-12-13.
Floor renders 960 x 540 (FSR 2 at 2), High 1920 x 1080; the lighting passes run at that size
(ADR-0113). The figures are the run's `frame (...)` line, the median of 30 timed frames; FSR 2
sums its scopes. The cap column is `scaling_max_freq` at the run's start and end: 13 of the 16
cells read under the stale 3.30 GHz CPU cap. Close ruling (taken on the recommendation,
orchestrator, 2026-12-13, under the owner's rule of that day that a capped CPU never blocks
work): a capped cell is labelled and stands; the GPU scopes are the timers' own and are what
the lines below are read against, and every CPU-side figure (the wall) is indicative. Loads
over 2 are loaded (indicative).

| scene | profile | adapter | CPU cap | load before / after | GPU frame ms | light | temporal | a-trous | FSR 2 | hit | far raster | wall ms | frame targets MB |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| forest | Floor | RTX 3080 Laptop | none | 8.09 / 4.66 | 11.834 | 0.179 | 3.131 | 0.277 | 1.505 | 2.089 | 2.858 | 39.27 | 533.9 |
| hills | Floor | RTX 3080 Laptop | none | 4.66 / 5.90 | 11.770 | 0.407 | 3.031 | 0.281 | 1.684 | 2.290 | 2.198 | 40.41 | 533.9 |
| ruins | Floor | RTX 3080 Laptop | none | 22.10 / 23.09 | 13.889 | 1.789 | 3.152 | 0.276 | 1.404 | 2.341 | 3.335 | 33.59 | 533.9 |
| cave, lamp on | Floor | RTX 3080 Laptop | free / 3.3 | 2.98 / 2.48 | 6.061 | 0.510 | 0.219 | 1.802 | 1.116 | 0.537 | 0.000 | 18.63 | 532.0 |
| forest | High | RTX 3080 Laptop | 3.3 | 2.48 / 16.44 | 23.686 | 0.363 | 8.979 | 1.046 | 2.354 | 5.373 | 2.892 | 69.84 | 921.4 |
| hills | High | RTX 3080 Laptop | 3.3 | 16.44 / 15.03 | 23.196 | 0.556 | 8.725 | 1.052 | 2.592 | 6.003 | 1.559 | 66.60 | 921.4 |
| ruins | High | RTX 3080 Laptop | 3.3 | 15.03 / 12.09 | 25.014 | 4.216 | 7.144 | 1.134 | 2.052 | 5.742 | 2.876 | 45.26 | 921.4 |
| cave, lamp on | High | RTX 3080 Laptop | 3.3 | 12.09 / 9.22 | 12.795 | 1.660 | 0.660 | 4.497 | 2.074 | 1.347 | 0.000 | 27.44 | 900.8 |
| forest | Floor | RADV RENOIR | 3.3 | 9.22 / 8.84 | 74.517 | 0.728 | 26.562 | 3.344 | 7.901 | 14.821 | 13.832 | 82.17 | 533.9 |
| hills | Floor | RADV RENOIR | 3.3 | 8.84 / 5.64 | 62.005 | 0.777 | 21.762 | 3.007 | 7.334 | 13.893 | 9.221 | 80.68 | 533.9 |
| ruins | Floor | RADV RENOIR | 3.3 | 5.64 / 5.25 | 85.934 | 6.660 | 27.944 | 3.068 | 7.442 | 16.262 | 17.668 | 91.37 | 533.9 |
| cave, lamp on | Floor | RADV RENOIR | 3.3 | 5.25 / 1.36 | 32.680 | 2.596 | 2.435 | 7.020 | 7.366 | 5.476 | 0.000 | 38.31 | 532.0 |
| forest | High | RADV RENOIR | 3.3 | 1.36 / 1.36 | 190.293 | 2.612 | 86.954 | 12.287 | 15.799 | 44.101 | 13.985 | 196.96 | 921.4 |
| hills | High | RADV RENOIR | 3.3 | 1.36 / 1.72 | 163.555 | 2.960 | 70.690 | 12.165 | 15.616 | 42.004 | 9.276 | 183.42 | 921.4 |
| ruins | High | RADV RENOIR | 3.3 | 1.72 / 3.27 | 238.573 | 26.019 | 95.106 | 12.364 | 15.859 | 56.669 | 18.536 | 244.55 | 921.4 |
| cave, lamp on | High | RADV RENOIR | 3.3 | 3.27 / 0.90 | 96.763 | 9.372 | 7.763 | 31.507 | 15.685 | 14.508 | 0.000 | 102.20 | 900.8 |

Against section 2's Floor lines on the RTX: lighting 0.18 to 1.79 ms under 4.0; denoise
(temporal plus a-trous) **3.41, 3.31 and 3.43 ms outdoors, over 2.0**, 3.0 to 3.2 ms of it the
temporal pass over 960 x 540, and 2.02 ms in the cave under the lamp, where the lamp's pixels
are traced and the a-trous pass takes 1.80; FSR 2 1.12 to 1.68 ms of the 3.0 it shares with the
bloom and the tone map. Outdoors nearly every pixel's light is stored and passes around the
a-trous filter, which reads 0.28 ms there. The wall figure is a free-paced headless run's and
is not the frame line's "wall p50 while in view waits". The plan disclosed the denoise miss and
did not tune it.

Floor at ratio 2 against Floor as it shipped (half-resolution lighting at ratio 1.5), GPU
frame, two interleaved pairs in the ruins at rest (Plan 0136 Phase 3, the plan's Phase 2
binary against the same tree with main's render code, both arms under the CPU cap): 0.88 and
0.95 on the RTX at 1920 x 1080 (9.88 and 9.82 ms against 11.24 and 10.38), 1.00 and 1.00 on
the RENOIR at 1280 x 720 (50.0 ms). In the window's shape (2555 x 1403, the HUD on) High reads
41.2 ms against 26.5 with the half tier, the temporal and light passes at four times the
lighting pixels; High has no gate. The a-trous scope with stored light passed around it reads
0.15 of the pass over every pixel (1.20 ms against 8.0 to 8.3, High at 2000 x 1098, RTX,
loaded). Every row, stamp and dump path is in `docs/plans/logs/0136.md`, Phases 2, 3 and 5.

## The entities' sun shadow in the light pass (Plan 0140)

Plan 0140 Phase 4, the tip's budget batch against the 4.0 ms lighting line, at the half lighting
tier (before Plan 0136 merged). One release binary (`c965f299`'s code, `--features profiler`),
`lighting.entity_sun_shadow` `off` and `hard` (the default) alternated, `off` first, three rounds in one exclusive perf lock hold an adapter,
2026-12-13. ROG Zephyrus G15 GA503QS, Ryzen 9 5900HS; headless 1920x1080, 240 frames from a
settled start: `--source outdoor --time 15:00 --entities 64 --eye -299.5,0.5,669.5,90,-89
--settled-start`. Every run drew 36 spiders, the frame's part cap (`entities 36/64 parts
504/512`). The figure is the light pass's GPU p50 in ms. The CPU was capped at 3.30 GHz at
every stamp (`scaling_max_freq` 3301 of 4683 MHz) and other lanes were building: the 1-minute
load at the runs' starts is beside each figure. Loaded and capped, so the milliseconds are
indicative and the ratios are the reading.

| adapter, profile | round | `off` (load) | `hard` (load) | `hard` / `off` |
|---|---|---|---|---|
| NVIDIA RTX 3080 Laptop (`--adapter rtx`), Floor | 1 | 3.186 (9.8) | 3.527 (15.8) | 1.107 |
| | 2 | 2.694 (14.5) | 3.042 (17.4) | 1.129 |
| | 3 | 2.978 (11.1) | 3.260 (7.6) | 1.095 |
| AMD Radeon Graphics, RADV RENOIR (`--adapter renoir`), Portable | 1 | 8.282 (7.0) | 9.940 (6.2) | 1.200 |
| | 2 | 7.995 (4.5) | 9.973 (3.4) | 1.247 |
| | 3 | 8.059 (2.8) | 9.910 (2.8) | 1.230 |

On the RTX at Floor the light pass with the shadow is under the 4.0 ms line on every round,
0.28 to 0.35 ms over `off`; `off` itself is 2.69 to 3.19 ms at this pose with 36 spiders
drawn. The RENOIR's figures are read as a ratio only: Portable's light pass at this pose is
over the line with the row `off`. The runs' stamps and profiler dumps are named in
`docs/plans/logs/0140.md`, Phase 4.

## Porous far copies and the removals (Plan 0142)

Plan 0142 Phase 5, the tip's batch: the trees' far copies porous at every level, the surface
cells and FSR 2's light mask gone, 8 jitter phases at every scale. Base main `f575bdfc`, tip
`5216b71c` (the commits after it change tests and documents only). ROG Zephyrus G15 GA503QS:
RTX 3080 Laptop, and RADV RENOIR by `--adapter RADV`; exclusive perf lock a run; loads at the
starts 0.1 to 11.6, so loaded and indicative; none CAPPED. Cells, parsers and stamps:
`docs/plans/logs/0142.md`, Phase 5.

**The frame by scene** (1920 x 1080, `--frames 3300`, census at frame 3000 past the far fill
except the cave; the GPU thread's self p50 over the dump's last 240 frames, ms; FSR 2 the sum of
its passes; the far pool live / top / capacity in millions of quads):

| adapter, profile, scene | GPU sum | hit | light | temporal | far raster | FSR 2 | far pool | wall p50 |
|---|---|---|---|---|---|---|---|---|
| RTX Floor forest | 9.46 | 0.85 | 0.10 | 2.07 | 3.59 | 1.17 | 41.40 / 45.39 / 57.0 | 12.35 |
| RTX Floor hills | 8.02 | 1.44 | 0.29 | 1.93 | 1.79 | 1.16 | 15.00 / 16.50 / 57.0 | 10.88 |
| RTX Floor ruins | 9.11 | 1.73 | 0.47 | 2.69 | 1.91 | 1.08 | 18.69 / 20.44 / 57.0 | 18.50 |
| RTX Floor cave | 3.18 | 0.67 | 0.09 | 0.21 | - | 1.16 | - | 13.44 |
| RTX High forest | 21.79 | 2.95 | 0.35 | 8.06 | 4.54 | 2.17 | 41.40 / 45.39 / 57.0 | 25.15 |
| RTX High hills | 19.10 | 4.63 | 0.51 | 6.64 | 2.20 | 2.21 | 15.00 / 16.50 / 57.0 | 22.05 |
| RTX High ruins | 27.06 | 6.90 | 1.44 | 10.58 | 2.67 | 2.25 | 25.90 / 28.33 / 57.0 | 36.58 |
| RTX High cave | 6.51 | 1.50 | 0.30 | 0.53 | - | 1.99 | - | 17.21 |
| RADV Floor forest | 73.57 | 8.46 | 0.67 | 23.61 | 22.95 | 7.22 | 41.40 / 45.39 / 57.0 | 79.47 |
| RADV Floor hills | 64.58 | 13.88 | 0.78 | 21.82 | 11.82 | 7.28 | 15.00 / 16.50 / 57.0 | 70.39 |
| RADV Floor ruins | 83.51 | 17.89 | 1.92 | 32.36 | 14.63 | 7.28 | 25.90 / 28.33 / 57.0 | 89.43 |
| RADV Floor cave | 23.79 | 5.50 | 0.66 | 2.06 | - | 7.19 | - | 27.66 |
| RADV High forest | 180.06 | 26.77 | 2.62 | 83.02 | 23.29 | 15.16 | 41.40 / 45.39 / 57.0 | 186.32 |
| RADV High hills | 165.76 | 42.03 | 2.95 | 70.76 | 12.11 | 15.13 | 15.00 / 16.50 / 57.0 | 172.00 |
| RADV High ruins | 229.96 | 59.69 | 7.15 | 108.21 | 15.43 | 15.16 | 25.90 / 28.33 / 57.0 | 236.67 |
| RADV High cave | 60.03 | 14.60 | 2.57 | 6.17 | - | 15.11 | - | 64.16 |

The RTX Floor ruins cell censused at another stream state than the other three ruins cells.

**Tip over main** (Floor, 1920 x 1080, interleaved twice; bar 1 plus the base runs' spread):
the vista RTX `hit` 1.027 (bar 1.017), `temporal` 1.032 (1.017), GPU frame 1.277 (1.037),
`far raster` 2.232; RADV `hit` 0.999, `temporal` 1.075 (1.025), GPU frame 1.136 (1.124),
`far raster` 2.131; run1 in the ruins (no porous far copies) 1.00 to 1.05 on both. `far raster`
in the owner's window shape (2530 x 1378, `--hud`, the forest's vista, RTX): High 5.519 and
5.427 ms against 2.384 and 2.410, **2.28**; Floor 4.525 and 4.481 against 1.977 and 1.976,
**2.28**. The owner's bar (answer 4): 2.27 and 2.28.

**The error against the 64-frame reference** (RTX, High, `--far-read reference,30`, tip over
main's mean of three; Plan 0142's answer 2 accepts the vista and the slope's far on the owner's
eye): vista near 2-8 px 1.063, near under 2 px 1.151, band 2.321, far 1.238; slope far 1.038,
its other classes 1.00; canopy, R1 and run1 1.00 on every class. Far dots at R1's pose 0.95 of
the reference image's own count (bar 1.25).

## The landing fade in the light pass (Plan 0131)

Main `51dc2fff` (the CPU fade) against the plan's tip, release with `--features profiler`, RTX
3080 Laptop by `--adapter RTX`, Floor, `--bake-thread on`, interleaved base, tip, tip, base,
each run its own exclusive hold, the dump the last 240 frames. **Every figure is of a loaded
machine** (other lanes built through both batches: 1-minute load 2.9 to 9.6, CPU 84 to 97 C),
so the milliseconds are read as differences inside a batch; the counts hold at any load. The
rows, stamps and `profile-top.mjs` diffs are in
[`docs/plans/logs/0131.md`](../plans/done/logs/0131.md), "The close" and "The close review's fix
pass".

The counts and the CPU, the quiet outdoor at 2560 x 1440 (`--path outdoor --path-mode bench`;
tip `beeec1dc`, before the fix pass, which changes one table word a fade):

| figure | main | tip |
|---|---|---|
| bytes applied over the run | 3.17 and 3.18 GB | 0.256 and 0.255 GB |
| most bytes waiting after an apply | 46.1 and 56.9 MB | 0 |
| the step's closing stage on the bake thread, total over the dump | 485 and 495 ms (`light queue: fades`) | 14.5 and 12.6 ms (`light queue: close`) |
| `light queue: apply lists` p99, render thread | 1.68 and 1.97 ms | 0.77 and 0.71 ms |
| frames over 33.3 ms of 4 283 | 307 and 307 | 310 and 318 |
| the pool's high-water mark, `pool_full` | not printed | 79.0 and 79.2 MB, 0 |

`gpu:light` + `gpu:temporal` p50, ms (tip `6790bed1`, the table word's `TABLE_FADING`):

| line | main | tip | tip - main | of it `temporal` |
|---|---|---|---|---|
| a still camera after settle (`--settled-start --frames 600`) | 1.977 and 2.070 | 2.142 and 2.205 | +0.150 | +0.147 |
| the outdoor run's end | 2.013 and 2.134 | 2.318 and 2.279 | +0.225 | +0.221 |

Before the flag (tip `beeec1dc`) the same lines read +0.231 and +0.476; the outdoor's first
30 s read -0.008 on the means (pairs +0.141 and -0.157) and the cave glide +0.03. The owner
accepted the +0.15 ms (2026-12-15); the backlog's "The landing fade's code in the tap costs
`gpu:temporal` 0.15 ms at rest" names the way back. Not read: RADV RENOIR (a night cell after
the merge).

## Facing far-raster draws and stable load light on RENOIR (Plans 0144 and 0145)

Post-merge RADV RENOIR night batch (`live/0144-p3/` at `c0d67757`, and `live/0145-p6-nfr/` at Plan
0145 Phase 6 tip on `fe64538d`), release with `--features profiler`, ROG Zephyrus G15 GA503QS
(Ryzen 9 5900HS uncapped, AMD Radeon Graphics `RADV RENOIR` Mesa `26.2.5-arch1.1`, 30-frame
warmup), `--settle-far --frames 600 --sync-ms 0`, exclusive perf lock, 1-minute load 1.77 to 3.35
(loaded: indicative). Portable renders `640 x 360` internal to `1280 x 720` (2 far clip levels,
bloom off); Floor renders `960 x 540` internal to `1920 x 1080` (3 far clip levels, bloom on).
Per-pass figures are `thread gpu` `self_p50` ms over the dump's last 240 frames:

| batch, profile, scene | load (1m) | `far raster` (ms) | `hit` (ms) | `light` (ms) | `temporal` (ms) | `atrous` (ms) | `composite` (ms) | `bloom` (ms) | `fsr2` (ms) | `[gpu]` sum (ms) | wall p50 wait / after (ms) |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 0144 Portable forest | 3.27->2.41 | 11.091 | 4.619 | 0.297 | 7.302 | 1.334 | 1.299 | 0.000 | 3.126 | 29.475 | 43.88 / 33.52 |
| 0144 Portable ruins | 2.29->3.35 | 5.129 | 6.957 | 1.766 | 9.529 | 1.331 | 0.790 | 0.000 | 3.139 | 29.048 | 41.22 / 32.35 |
| 0144 Floor forest | 3.16->1.77 | 11.643 | 8.453 | 0.665 | 14.818 | 3.042 | 2.924 | 4.202 | 7.202 | 53.374 | 58.76 / - |
| 0144 Floor ruins | 1.77->3.12 | 7.426 | 17.714 | 1.911 | 21.498 | 3.087 | 1.709 | 4.190 | 7.258 | 65.218 | 70.37 / - |
| 0145 Portable forest (`sizes` vista) | 2.87->2.14 | 6.703 | 5.593 | 2.253 | 4.856 | 1.282 | 0.834 | 0.000 | 3.129 | 25.058 | 36.57 / 28.12 |
| 0145 Portable ruins | 2.14->3.15 | 5.137 | 6.961 | 1.733 | 9.685 | 1.328 | 0.798 | 0.000 | 3.141 | 29.190 | 41.51 / 32.53 |

Against Plan 0142's RADV Floor figures (`5216b71c`), Plan 0144 halves `gpu:far raster` on RENOIR
from `22.95` to `11.643 ms` in forest (`-49.3%`) and from `14.63` to `7.426 ms` in ruins (`-49.2%`),
while Portable 720p ruins `far raster` drops from Plan 0139's `14.11 ms` (`6a9242bf`, 853 x 480) to
`5.129 ms`.

## The smoothed sky normal, computed once (Plan 0143)

Merged tip `e20cd213` (lazy `window_term_normal`, 6x `countOneBits` + C2 cross-brick border
mask `gradient27_normal` in `mirror.wgsl`, `WALK_WGSL` and `ENTITY_WGSL` dropped from
`temporal`), release with `--features profiler`, ROG Zephyrus G15 GA503QS (Ryzen 9 5900HS
CAPPED 3301/4683 MHz, RTX 3080 Laptop 8 GB at P0 1575-1755 MHz), 1920 x 1080, `--settle-far
--frames 600 --sync-ms 0` (outdoors) / `--frames 600` (cave), exclusive perf lock, 1-minute
load 2.53 to 8.29 (loaded: indicative). Phase 1 and Phase 3 ABBA pairs live in
[`docs/plans/logs/0143.md`](../plans/done/logs/0143.md).

| scene | `gpu:temporal` (ms) | `gpu:atrous` (ms) | Denoise sum (ms) | `gpu:hit` (ms) | `gpu:far raster` (ms) | `[gpu]` sum (ms) |
|---|---|---|---|---|---|---|
| Floor forest | 0.962 | 0.275 | 1.237 | 0.833 | 2.472 | 7.116 |
| Floor hills | 1.027 | 0.277 | 1.304 | 1.449 | 1.521 | 7.285 |
| Floor ruins | 1.078 | 0.271 | 1.349 | 1.211 | 1.039 | 6.226 |
| Floor cave | 0.209 | 0.273 | 0.482 | 0.492 | - | 3.093 |
| High forest | 2.566 | 1.040 | 3.606 | 2.035 | 1.982 | 11.434 |

RADV RENOIR night batch (`live/0143-p5/`, `e20cd213`, ROG Zephyrus G15 GA503QS, Ryzen 9 5900HS
uncapped, `RADV RENOIR` Mesa `26.2.5-arch1.1`, `--settle-far --frames 600 --sync-ms 0 --still-at
599`, exclusive perf lock, 1-minute load 1.28 to 4.17, loaded: indicative), comparing default
`SkyNormal::Smoothed` (`tip`) against `--sky-normal face` (`face`):

| profile, scene, arm | load (1m) | `gpu:temporal` (ms) | `gpu:atrous` (ms) | Denoise sum (ms) | `gpu:hit` (ms) | `gpu:far raster` (ms) | `[gpu]` sum (ms) | wall p50 wait / after (ms) |
|---|---|---|---|---|---|---|---|---|
| Portable forest `tip` (`smoothed`) | 2.90->2.75 | 4.392 | 1.331 | 5.723 | 3.609 | 11.095 | 25.542 | 40.17 / 29.02 |
| Portable forest `face` | 2.75->2.45 | 2.313 (-2.079) | 1.331 | 3.644 | 3.617 | 11.089 | 23.474 (-2.068) | 37.93 / 26.84 |
| Portable ruins `tip` (`smoothed`) | 2.25->3.62 | 5.977 | 1.328 | 7.305 | 5.136 | 5.132 | 23.673 | 36.14 / 27.02 |
| Portable ruins `face` | 3.33->4.17 | 3.507 (-2.470) | 1.328 | 4.835 | 5.146 | 5.133 | 21.221 (-2.452) | 33.32 / 24.57 |
| Floor forest `tip` (`smoothed`) | 3.83->1.95 | 8.807 | 3.056 | 11.863 | 7.162 | 11.642 | 46.087 | 51.74 / - |
| Floor forest `face` | 1.95->1.39 | 4.465 (-4.342) | 3.042 | 7.507 | 7.161 | 11.642 | 41.718 (-4.369) | 47.25 / - |
| Floor ruins `tip` (`smoothed`) | 1.28->3.28 | 13.450 | 3.046 | 16.496 | 13.233 | 7.429 | 52.654 | 58.33 / - |
| Floor ruins `face` | 3.02->3.71 | 8.117 (-5.333) | 3.042 | 11.159 | 13.236 | 7.432 | 47.301 (-5.353) | 53.07 / - |

Against Plan 0144 (`c0d67757`), Plan 0143 cuts RENOIR `gpu:temporal + gpu:hit` with `Smoothed` on
by `-3.920 ms` (Portable forest), `-5.373 ms` (Portable ruins), `-7.302 ms` (Floor forest) and
`-12.529 ms` (Floor ruins). Portable keeps `SkyNormal::Smoothed` as its default: Plan 0149 below
halves Portable's remaining `Smoothed` `gpu:temporal` again to `2.279 ms` forest and `3.269 ms`
ruins (settled wall p50 `25.17` and `22.79 ms`, under `33.3 ms`), whereas `--sky-normal face`
shifts `60.0%` of Portable forest pixels by `> 4/255` (`13.0% > 16/255`, `MAD = 5.31/255`,
`max = 100/255`) with stair-stepped slope and canopy shading.

## Lossless shader, post and far-raster cuts (Plan 0149)

Interleaved ABBA (`1887e55e` vs merged tip `6ad8000c`, 20 cells, 0 failed/void), release with
`--features profiler`, ROG Zephyrus G15 GA503QS (Ryzen 9 5900HS CAPPED 3301/4683 MHz, RTX 3080
Laptop 8 GB driver `615.78.08` at P0 1515-1755 MHz, 30-frame warmup), 1920 x 1080, `--frames 600
--sync-ms 0` (`--settle-far` outdoors), exclusive perf lock, 1-minute load 2.17 to 7.52 (loaded:
indicative). Full pass-by-pass deltas and failed `atrous.wgsl` 12 KiB tiling attempt live in
[`docs/plans/logs/0149.md`](../plans/done/logs/0149.md).

| scene | `far raster` (ms) | `hit` (ms) | `light` (ms) | `temporal` (ms) | `atrous` (ms) | `composite` (ms) | `bloom` (ms) | `fsr2` (ms) | `[gpu]` sum (ms) | delta vs `1887e55e` |
|---|---|---|---|---|---|---|---|---|---|---|
| Floor forest | 2.526 | 0.880 | 0.115 | 0.946 | 0.279 | 0.204 | 0.538 | 1.340 | 7.124 | -0.505 (-6.6%) |
| Floor ruins | 0.970 | 1.216 | 0.259 | 0.933 | 0.296 | 0.141 | 0.425 | 0.990 | 5.430 | -0.789 (-12.7%) |
| Floor hills | 1.564 | 1.554 | 0.221 | 0.959 | 0.279 | 0.203 | 0.574 | 1.433 | 7.101 | -0.380 (-5.1%) |
| High forest | 1.731 | 1.968 | 0.292 | 2.327 | 1.044 | 0.533 | 0.420 | 1.790 | 10.349 | -1.502 (-12.7%) |
| Floor cave | - | 0.517 | 0.117 | 0.231 | 0.277 | 0.110 | 0.464 | 1.143 | 2.882 | -0.305 (-9.6%) |

Frame-target VRAM (`frame bytes`): Portable (640 x 360 internal -> 1280 x 720) 379.27 -> 377.43 MB
(-1.84 MB); Floor (960 x 540 internal -> 1920 x 1080) 506.32 -> 502.17 MB (-4.15 MB); High
(1920 x 1080 internal) 893.79 -> 877.20 MB (-16.59 MB) from narrowing `r.color` to `Rgba16Float`
and removing FSR 2's unused `luma_mip5` and `auto_exposure` textures.

RADV RENOIR night batch (`live/0149-p5/`, base `1887e55e` vs merged tip `f42e3c63`, 8 cells, ROG
Zephyrus G15 GA503QS, Ryzen 9 5900HS uncapped, `RADV RENOIR` Mesa `26.2.5-arch1.1`, `--settle-far
--frames 600 --sync-ms 0`, exclusive perf lock, 1-minute load 1.65 to 5.47, loaded: indicative):

| profile, scene (`base -> p5`) | `far raster` (ms) | `hit` (ms) | `light` (ms) | `temporal` (ms) | `atrous` (ms) | `composite` (ms) | `bloom` (ms) | `fsr2` (ms) | `[gpu]` sum (ms) | wall p50 wait / after (ms) |
|---|---|---|---|---|---|---|---|---|---|---|
| Portable forest | 11.095 -> 11.093 | 3.618 -> 3.295 (-0.323) | 0.297 -> 0.298 | 4.391 -> 2.279 (-2.112) | 1.332 -> 0.840 (-0.492) | 1.297 -> 0.513 (-0.784) | - | 3.114 -> 2.955 (-0.159) | 25.551 -> 21.680 (**-3.871, -15.2%**) | 39.99/29.03 -> 36.65/25.17 |
| Portable ruins | 5.134 -> 5.089 (-0.045) | 5.147 -> 4.779 (-0.368) | 1.741 -> 1.656 (-0.085) | 5.976 -> 3.269 (-2.707) | 1.330 -> 0.844 (-0.486) | 0.798 -> 0.410 (-0.388) | - | 3.143 -> 2.959 (-0.184) | 23.676 -> 19.412 (**-4.264, -18.0%**) | 35.89/27.04 -> 31.57/22.79 |
| Floor forest | 11.640 -> 11.624 | 7.161 -> 6.549 (-0.612) | 0.658 -> 0.664 | 8.801 -> 4.486 (-4.315) | 3.045 -> 1.927 (-1.118) | 2.925 -> 1.141 (-1.784) | 4.195 -> 3.362 (-0.833) | 7.197 -> 6.810 (-0.387) | 46.039 -> 36.979 (**-9.060, -19.7%**) | 51.60 -> 42.56 |
| Floor ruins | 7.428 -> 7.372 (-0.056) | 13.237 -> 12.379 (-0.858) | 1.897 -> 1.832 (-0.065) | 13.444 -> 7.300 (-6.144) | 3.037 -> 1.924 (-1.113) | 1.714 -> 0.917 (-0.797) | 4.207 -> 3.363 (-0.844) | 7.244 -> 6.805 (-0.439) | 52.625 -> 42.307 (**-10.318, -19.6%**) | 58.32 -> 47.78 |

## Mirror sync, light ranges and frame CPU (Plan 0151)

Interleaved ABBA (`a8109e53` vs merged tip `e04bee86`, 12 cells, 0 failed/void), release with
`--features profiler`, ROG Zephyrus G15 GA503QS (Ryzen 9 5900HS, RTX 3080 Laptop 8 GB at P0
1740-1755 MHz, 30-frame warmup), 1920 x 1080 `Profile::Floor`, `--path <scene> --path-mode bench
--frames 1800 --report --profiler-dump` (`--settle-far` on `outdoor` and `ruins`), exclusive perf
lock (`live/p5-abba/`). `outdoor` ran uncapped (1-min load 2.66-3.10); `ruins` (load 6.30-7.93)
and `cave` (load 3.19-5.45) ran under the workstation CPU cap `3301/4683 MHz` (loaded: indicative;
quiet uncapped re-read owed). Note `--path` runs with `PassTimer` enabled (timed empty-pass skips
+ single `device.poll`); untimed `1-2` `ComputePass` coalescing is verified by `gpu_frame`. Full
readings live in [`docs/plans/logs/0151.md`](../plans/done/logs/0151.md).

| scene (2-pair ABBA means) | `cpu_ms` p50 / p99 (ms) | `wall_ms` p50 / p99 (ms) | `update + poll + sync` p99 / max (ms) | `sync_us` p99 (us) | `alloc_us` / `far_us` p99 (us) | `light_place_us` p99 (us) | `frame` self 240f (ms; p50) |
|---|---|---|---|---|---|---|---|
| Floor `outdoor` | `12.17/42.67 -> 11.81/41.23` | `19.35/53.87 -> 18.84/51.48` | `21.19/45.31 -> 19.84/31.82` | `17,751 -> 17,145` | `11,138/n/a -> 4,492/6,668` | `27 -> 27` | `61.22 -> 56.51` (`0.088 -> 0.084`) |
| Floor `ruins` (capped) | `9.44/54.44 -> 9.16/48.29` | `17.77/67.01 -> 17.63/58.92` | `32.47/59.22 -> 25.54/42.41` | `25,376 -> 22,134` | `18,784/n/a -> 4,659/8,620` | `47 -> 50` | `96.01 -> 99.02` (`0.111 -> 0.101`) |
| Floor `cave` (capped) | `9.68/37.91 -> 9.60/37.19` | `14.05/43.39 -> 13.86/42.39` | `19.94/29.15 -> 19.09/29.20` | `16,175 -> 15,167` | `4,912/n/a -> 4,900/1` | `1,431 -> 1,415` | `74.82 -> 66.83` (`0.110 -> 0.097`) |

In `--path cave` (non-evicting), `light_fit_steps` p99 dropped from `2,019` to `134` (`-93.4%`),
`light_free_ranges` p50/p99 from `2,089/2,503` to `565/710` (`-73.0%/-71.6%`), and `belt_copies`
p99 dropped `-11.9%` (`outdoor`), `-18.0%` (`ruins`) and `-9.2%` (`cave`).

## The editor's frame against the bare fly-through (Plan 0138)

Moved from `docs/nfr.md` section 2 (Plan 0168). `svet-editor` (ADR-0115) vs the bare fly-through
with the view maximised, same source, path, profile and render size (guess of `+0.3` to `1.0 ms`
CPU, under `+0.3 ms` GPU), as main-thread and GPU frame p50 ratios.

- Two interleaved pairs, ruins path first 2000 frames at 1920 x 1080, Floor, exclusive perf lock,
  load 15-27, CPU 79-95 C (`9e9a4d23`, loaded): CPU `1.14` and `1.00`, GPU `1.15` and `1.15`; the
  bare runs alone read `28.5` and `17.3 ms` CPU, so the pairs sit inside the control's spread.
  With panels shown at 1920 x 1080: CPU `1.18` and `0.87`, GPU `1.18` and `1.18`.
- Third pair, read whole after the close (load 5-8, CPU 72-90 C, CPU under the stale 3.30 GHz
  cap): CPU `0.94`, GPU `1.00`; panels CPU `0.96`, GPU `1.02`. egui's own CPU scopes read
  `+0.45 ms` (`pass`) and `+0.13 ms` (`tessellate`) p50 with the panels. The GPU p50 sums the
  run's own pass timers; egui's pass has no timer, so its GPU cost is unattributed.
- Close ruling (Plan 0138, 2026-12-12): no miss, since a third control run can only widen the
  spread; a quiet, uncapped re-read with a timer on egui's pass is owed (`docs/backlog.md`).
- Plan 0164 Phase 1 (`4d8a57fd`, `egui-wgpu` `PassTimer` enabled, 2-pair interleaved ABBA `fly-1`/`ed-1`/`ed-2`/`fly-2`
  at 1920 x 1080 `Profile::Floor`, `--source ruins --path ruins --path-mode bench --settle-far
  --frames 600 --report --profiler-dump`, 30-frame P0 warmup, exclusive perf lock, ROG Zephyrus
  G15 GA503QS, Ryzen 9 5900HS CPU-capped `3301/4683 MHz`, RTX 3080 Laptop 8 GB driver `615.78.08`
  P0 `1545-1755 MHz`, 1-minute load `7.21-8.99`, loaded/capped: indicative, 2026-12-20;
  [`docs/plans/logs/0164.md`](../plans/done/logs/0164.md)):
  - `flythrough` (`run.json` 479 flight frames): wall p50 `22.279` / `22.305` ms (mean `22.292`),
    CPU p50 `13.260` / `13.241` ms (mean `13.251`), march GPU p50 `5.530` / `5.541` ms (mean `5.536`).
  - `svet-editor` (panels shown): wall p50 `22.851` / `22.845` ms (mean `22.848`, **`+0.556 ms`**),
    CPU p50 `13.329` / `12.832` ms (mean `13.081`; `profile-top` egui CPU scopes `0.416` ms `pass`
    + `0.156` ms `tessellate` = **`+0.57 ms`** p50), march GPU p50 `5.543` / `5.544` ms (mean `5.544`),
    **`egui` GPU pass `PassTimer` p50 `0.039` / `0.039` ms (p99 `0.070` / `0.062` ms over 599 samples)**,
    total GPU delta `+0.047 ms` (well under `< +0.3 ms`). Quiet uncapped re-read still owed when
    the box is quiet.

## Canyon shadows, far sky and profile parity (Plan 0153)

Interleaved ABBA (`3544bd38` vs merged tip `a55c9d9b`, 16 cells, 0 failed/void), release with
`--features profiler`, ROG Zephyrus G15 GA503QS (Ryzen 9 5900HS uncapped, RTX 3080 Laptop 8 GB
driver `615.78.08` at P0 1545-1755 MHz, 30-frame warmup), 1920 x 1080, `--settle-far --frames
600 --sync-ms 0 --profiler-dump`, exclusive perf lock, 1-minute load 1.85 to 7.04 (loaded:
indicative). Full Phase 1/3 attribution tables and Phase 4b verification live in
[`docs/plans/logs/0153.md`](../plans/done/logs/0153.md).

| scene | `far raster` (ms) | `hit` (ms) | `light` (ms) | `temporal` (ms) | `atrous` (ms) | `light+temp` delta | Denoise (`temp+atrous`) | `[gpu]` sum (ms) | delta vs `3544bd38` |
|---|---|---|---|---|---|---|---|---|---|
| Floor forest | 2.152 | 0.767 | 0.102 (+0.004) | 0.877 (+0.086) | 0.276 (-0.001) | +0.090 | 1.153 | 6.252 | +0.225 |
| Floor hills | 1.153 | 1.266 | 0.099 (-0.089) | 0.755 (+0.061) | 0.277 (-0.001) | -0.028 | 1.032 | 5.865 | +0.166 |
| Floor ruins | 1.026 | 1.285 | 0.085 (-0.178) | 1.123 (+0.169) | 0.273 (-0.024) | -0.009 | 1.397 | 5.538 | -0.013 |
| High forest | 1.548 | 1.945 | 0.290 (+0.000) | 2.592 (+0.286) | 1.044 (+0.000) | +0.286 | 3.636 | 10.433 | +0.294 |

Every Floor scene stays within `+0.15 ms` for `gpu:light + gpu:temporal` (`-0.028` to `+0.090 ms`)
and well below `2.0 ms` for Denoise (`1.032` to `1.397 ms`). The 8-cell RADV RENOIR night batch
(`radv-{portable,floor}-{forest,ruins}-{base,p5}`, `3544bd38` vs `a55c9d9b`) is queued in
`.git/svet-night-queue` for overnight drain.

## Grand Canyon strata and `HAZE_PEAK = 50` ruins frame readings (Plan 0154)

Release with `--features profiler`, ROG Zephyrus G15 GA503QS (Ryzen 9 5900HS CPU-capped
`3301/4683 MHz`, RTX 3080 Laptop 8 GB driver `615.78.08` at P0 `1680-1755 MHz`, 30-frame warmup),
1920 x 1080 `Floor`, `--settle-far --lamp off --source ruins --seed 1 --time 10:00 --frames 300
--sync-ms 0 --profiler-dump`, exclusive perf lock, 1-minute load `8.03-8.40` (loaded: indicative;
2026-12-20). Full breakdown in [`docs/plans/logs/0154.md`](../plans/done/logs/0154.md).

| shot | `hit` (ms) | `far raster` (ms) | `temporal` (ms) | `fsr2 accum` (ms) | `atrous` (ms) | `march GPU` p50 / p99 (ms) | wall p50 / p99 (ms) | far live quads |
|---|---|---|---|---|---|---|---|---|
| `canyon` | 1.215 | 1.060 | 0.972 | 0.582 | 0.272 | 5.331 / 5.782 | 14.982 / 26.058 | 21.28M |
| `overlook` | 1.034 | 1.350 | 0.677 | 0.592 | 0.273 | 5.117 / 5.284 | 7.954 / 22.367 | 20.26M |

## Per-part entity AABB skip and 32-part rigs (Plan 0163)

Interleaved ABBA (`e8aa033c` vs Plan 0163 Phase 2), release with `--features profiler`, ROG
Zephyrus G15 GA503QS (Ryzen 9 5900HS CPU-capped `3301/4683 MHz`, RTX 3080 Laptop 8 GB driver
`615.78.08` P0 `1500-1755 MHz` and RADV RENOIR Mesa `26.2.5`, 30-frame warmup), exclusive perf
lock, 1-minute load `2.44-7.64` (loaded, CPU-capped: indicative; 2026-12-20). `outdoor` cells
used Plan 0140's pose (`--time 15:00 --eye -299.5,0.5,669.5,90,-89 --far-field off
--settled-start`) with `EntitySunShadow::Hard`. Full log:
[`docs/plans/logs/0163.md`](../plans/done/logs/0163.md).

| scene, adapter, profile | base `gpu:hit` p50 (ms) | new `gpu:hit` p50 (ms) | delta `hit` | base `gpu:light` p50 (ms) | new `gpu:light` p50 (ms) | delta `light` |
|---|---|---|---|---|---|---|
| RTX `Floor` 1080p `showcase --entities 36` (`504/512` parts) | 1.1045 | 1.1040 | -0.0005 | 0.1200 | 0.1205 | +0.0005 |
| RTX `Floor` 1080p `outdoor --entities 16` (`224/512` parts, sun shadows) | 1.458 | 1.459 | +0.001 | 3.134 | 3.104 | -0.030 |
| RTX `Floor` 1080p `outdoor --entities 36` (`504/512` parts, sun shadows) | 1.5675 | 1.5500 | -0.0175 | 3.6225 | 3.6125 | -0.010 |
| RADV `Portable` 720p `showcase --entities 36` (`504/512` parts) | 5.995 | 5.947 | -0.048 | 0.420 | 0.417 | -0.003 |

`EntityMirror` buffer size stays `8,458,240 B` (`+0 B`, `INSTANCE_WORDS = 32`); per-part quantized
world AABBs keep `gpu:hit` and `gpu:light` at or below base on 16-36 spiders across both adapters.

## Unified 3D sun walk and static prefiltered far normals (Plan 0156)

Interleaved 2-pair ABBA (`main` `05ff1594` vs Phase 5 tip `696a9ef8`, 16 cells, 0 failed/void,
`live/p5-rtx-abba/`), release with `--features profiler`, ROG Zephyrus G15 GA503QS (Ryzen 9 5900HS,
RTX 3080 Laptop 8 GB driver `615.78.08` P0 `1530-1755 MHz`, 30-frame warmup), 1920 x 1080,
`--settle-far --frames 600 --sync-ms 0 --lamp off --profiler-dump`, exclusive perf lock, 1-minute
load `2.69-16.52` (`floor-forest` and `floor-hills` uncapped, `floor-ruins` and `high-forest`
CPU-capped `3301/4683 MHz`: loaded, indicative; 2026-12-20). Note `floor-hills` `base` cells ran at
higher initial load (`9.4-16.5`, CPU `90-96 C`) than `p5` (`4.4-9.4`), lowering all passes on `p5`
including `fsr2` (`1.261 -> 1.003 ms`); `floor-forest`, `floor-ruins` and `high-forest` ran with
matched `atrous` and `fsr2` clocks. Full log: [`docs/plans/logs/0156.md`](../plans/done/logs/0156.md).

| scene (`05ff1594 -> 696a9ef8`) | `far raster` (ms) | `hit` (ms) | `light` (ms) | `temporal` (ms) | `atrous` (ms) | Denoise (`temp+atrous`) | `[gpu]` sum (ms) | delta `[gpu]` |
|---|---|---|---|---|---|---|---|---|
| Floor forest | 2.038 -> 2.099 | 0.726 -> 0.716 (-0.010) | 0.097 -> **0.843** | 0.835 -> 0.794 (-0.040) | 0.276 -> 0.276 | **1.070** (`<= 2.0`) | 5.977 -> 6.777 | +0.800 |
| Floor hills | 1.394 -> 1.056 | 1.382 -> 0.958 (-0.425) | 0.097 -> **1.766** | 0.909 -> 0.639 (-0.270) | 0.276 -> 0.273 | **0.913** (`<= 2.0`) | 6.314 -> 6.485 | +0.171 |
| Floor ruins | 0.937 -> 0.948 | 1.178 -> 0.976 (-0.202) | 0.082 -> **2.208** | 1.031 -> 0.897 (-0.134) | 0.273 -> 0.274 | **1.171** (`<= 2.0`) | 5.214 -> 7.017 | +1.803 |
| High forest | 1.546 -> 1.628 | 1.944 -> 1.902 (-0.042) | 0.291 -> 2.196 | 2.578 -> 2.357 (-0.220) | 1.045 -> 1.044 | 3.401 | 10.409 -> 12.137 | +1.727 |

Every RTX 3080 `Floor` scene meets §2 Lighting (`<= 4.0 ms`: `0.843-2.208 ms`) and §2 Denoise
(`<= 2.0 ms`: `0.913-1.171 ms`), while deleting `Marcher`'s `FAR_WALK` arm and `SunTerms` reads
cuts `gpu:hit` (`-0.202 ms` on ruins) and `gpu:temporal` (`-0.040` to `-0.220 ms`).

RADV RENOIR paired batch (`live/p5-radv/`, `05ff1594` vs `696a9ef8`, 8 cells, 0 failed/void, ROG
Zephyrus G15 GA503QS, Ryzen 9 5900HS CPU-capped `3301/4683 MHz`, `RADV RENOIR` Mesa `26.2.5`,
`--settle-far --frames 600 --sync-ms 0 --lamp off --profiler-dump`, exclusive perf lock, 1-minute
load `1.57-17.73`, loaded: indicative; 2026-12-20). `Portable` activates ADR-0122's half-res
depth/normal bilateral sun visibility (`sun_half.wgsl`); `Floor` runs full-res 3D sun walk:

| profile, scene (`base -> p5`) | `far raster` (ms) | `hit` (ms) | `light` (ms) | `temporal` (ms) | `atrous` (ms) | `[gpu]` sum (ms) | wall p50 wait / after (ms) |
|---|---|---|---|---|---|---|---|
| Portable forest (`1280x720`) | 11.126 -> 11.128 | 3.301 -> 3.220 (-0.081) | 0.305 -> 1.503 | 2.313 -> 2.097 (-0.216) | 0.844 -> 0.841 | 21.776 -> 22.680 (+0.904) | 38.12/25.35 -> 38.97/**26.32** |
| Portable ruins (`1280x720`) | 4.805 -> 4.823 | 4.703 -> 4.607 (-0.096) | 0.315 -> 3.239 | 3.240 -> 2.894 (-0.346) | 0.855 -> 0.850 | 17.717 -> 20.203 (+2.486) | 30.81/21.63 -> **33.01**/**23.61** |
| Floor forest (`1920x1080`) | 11.646 -> 11.626 | 6.561 -> 6.466 (-0.095) | 0.681 -> 6.660 | 4.551 -> 4.095 (-0.456) | 1.929 -> 1.926 | 37.137 -> 42.498 (+5.361) | 43.27/- -> 48.44/- |
| Floor ruins (`1920x1080`) | 7.083 -> 7.086 | 11.880 -> 11.047 (-0.833) | 0.699 -> 23.446 | 7.246 -> 6.511 (-0.735) | 1.943 -> 1.947 | 40.348 -> 61.538 (+21.190) | 46.34/44.54 -> 67.43/65.89 |

Both RADV RENOIR `Portable` scenes clear `<= 33.3 ms` settled wall p50 by `7.0-9.7 ms` (`26.32 ms`
forest, `23.61 ms` ruins; `ruins` clears `<= 33.3 ms` even while tier-2 waits at `33.01 ms`).

## Castle daylight glass, shadowed aerial shafts and interior light (Plan 0155)

Interleaved 2-pair ABBA (`main` `8c358dc1` vs Phase 6 tip `d5c13391`, 24 cells, 0 failed/void,
`live/p6-rtx-abba/`), release with `--features profiler`, ROG Zephyrus G15 GA503QS (Ryzen 9 5900HS
uncapped, RTX 3080 Laptop 8 GB driver `615.78.08` P0 `1035-1755 MHz`, 30-frame warmup),
`1920 x 1080`, `--settle-far --frames 600 --sync-ms 0 --lamp off --profiler-dump`, exclusive perf
lock, 1-minute load `2.72-10.05` (loaded: indicative; 2026-12-20). Full log:
[`docs/plans/logs/0155.md`](../plans/done/logs/0155.md).

| scene (`8c358dc1 -> d5c13391`) | `far raster` (ms) | `hit` (ms) | `sky aerial` (ms) | `light` (ms) | Denoise (`temp+atrous`) | Post (`comp+bloom+fsr2`) | `[gpu]` sum (ms) | delta `[gpu]` |
|---|---|---|---|---|---|---|---|---|
| Floor forest (`08:00`) | 2.730 -> 2.690 | 0.902 -> 0.923 | 0.074 -> 1.417 (+1.343) | 1.277 -> **1.368** | **0.990** (`-0.009`) | **1.857** (`+0.316`) | 8.653 -> 10.347 | +1.694 |
| Floor ruins (`lake 09:00`) | 0.968 -> 0.945 | 0.994 -> 1.028 | 0.074 -> 1.926 (+1.852) | 2.543 -> **2.833** | **1.183** (`-0.004`) | **1.710** (`+0.176`) | 7.434 -> 9.757 | +2.323 |
| Floor castle `approach` (`12:00`) | - | 1.429 -> 1.393 | 0.096 -> 1.795 (+1.700) | 1.085 -> **1.137** | **1.100** (`-0.053`) | **2.255** (`+0.377`) | 6.816 -> 8.834 | +2.019 |
| Floor castle `nave` (`12:00`) | - | 0.883 -> 0.887 | 0.105 -> 1.875 (+1.770) | 0.424 -> **1.025** | **0.988** (`-0.125`) | **1.867** (`-0.135`) | 5.697 -> 7.799 | +2.102 |
| Rich castle `nave` (`12:00`) | - | 0.839 -> 0.853 | 0.101 -> **2.754** (+2.653) | 0.405 -> 0.968 | 0.961 (`-0.115`) | 1.823 (`-0.137`) | 5.550 -> **8.495** | +2.945 |
| Rich forest (`08:00`) | 2.671 -> 2.670 | 0.882 -> 0.925 | 0.073 -> **2.452** (+2.379) | 1.246 -> 1.375 | 0.994 (`+0.003`) | 1.988 (`+0.323`) | 8.650 -> **11.529** | +2.879 |

Every RTX 3080 `Floor` scene meets §2 Lighting (`<= 4.0 ms`: `1.025-2.833 ms`), Denoise (`<= 2.0 ms`:
`0.988-1.183 ms`), and Post (`<= 3.0 ms`: `1.710-2.255 ms`); both `Rich` scenes clear Rich forms
(`<= 6.0 ms`: `2.452-2.754 ms` `sky aerial`) and Rich frame GPU (`<= 16.6 ms`: `8.495-11.529 ms`).
Note `sky aerial` (`1.417-1.926 ms` Floor) sits over Plan 0155's initial `<= 0.15 ms` estimate
because `sky_shaft` marches 10 3D-shadowed steps over the full near mirror window (`BIG`) for
sunset curtain-wall occlusion, and `composite`'s 8-tap outdoor-air fraction adds `+0.13-0.52 ms`
(`hit_open < 1 || cam_w < 1`); both are filed as follow-ups (daytime walk cap + `<= 0.0` guard).

RADV RENOIR paired batch (`live/p6-radv/`, `8c358dc1` vs `d5c13391`, 12 cells, 0 failed/void, ROG
Zephyrus G15 GA503QS, Ryzen 9 5900HS uncapped, `RADV RENOIR` Mesa `26.2.5-arch1.1`, `--settle-far
--frames 600 --sync-ms 0 --lamp off --profiler-dump`, exclusive perf lock, 1-minute load `1.07-16.13`,
loaded: indicative; 2026-12-20):

| profile, scene (`base -> p6`) | `far raster` (ms) | `hit` (ms) | `sky aerial` (ms) | `light` (ms) | Denoise (ms) | Post (ms) | `[gpu]` sum (ms) | wall p50 wait / after (ms) |
|---|---|---|---|---|---|---|---|---|
| Portable forest `08:00` (`1280x720`) | 16.944 -> 16.942 | 4.932 -> 4.928 | 0.059 -> 2.284 | 2.443 -> 2.510 | 3.479 | 3.445 -> 5.071 | 32.511 -> 36.532 (+4.021) | 46.41/35.15 -> 50.71/39.05 |
| Portable ruins `lake 09:00` (`1280x720`) | 4.779 -> 4.794 | 4.607 -> 4.618 | 0.058 -> 2.598 | 3.537 -> 3.718 | 3.729 | 3.370 -> 4.227 | 21.316 -> 24.942 (+3.626) | 32.53/23.60 -> 35.97/**27.01** |
| Portable castle `nave 12:00` (`1280x720`) | - | 2.852 -> 3.213 | 0.059 -> 1.860 | 0.750 -> 1.543 | 2.925 | 3.345 -> 3.761 | 11.190 -> 14.611 (+3.421) | 21.40/12.63 -> 24.93/**16.26** |
| Floor forest `08:00` (`1920x1080`) | 17.685 -> 17.705 | 10.314 -> 10.302 | 0.059 -> 7.494 | 12.969 -> 13.177 | 7.071 | 11.241 -> 14.823 | 61.097 -> 72.379 (+11.282) | 65.13/- -> 76.42/- |
| Floor ruins `lake 09:00` (`1920x1080`) | 7.112 -> 7.070 | 11.045 -> 11.062 | 0.058 -> 10.505 | 27.318 -> 27.684 | 8.440 | 11.060 -> 12.821 | 66.583 -> 79.235 (+12.652) | 70.67/69.23 -> 83.44/82.17 |
| Floor castle `nave 12:00` (`1920x1080`) | - | 5.902 -> 6.863 | 0.059 -> 6.837 | 2.208 -> 3.764 | 5.862 | 11.012 -> 11.946 | 26.775 -> 37.017 (+10.242) | 29.07/- -> 39.77/- |

`frame bytes` (`SkyLuts::shaft` quarter-res `Rgba16Float`, `+0 B` world/mirror): Portable
`377.66 -> 377.77 MB` (`+115,200 B` / `+0.12 MB`), Floor `502.69 -> 502.95 MB` (`+259,200 B` /
`+0.26 MB`), High cap `<= +1.04 MB` (`480x270`), within Plan 0155's `<= 4 MB` budget.

## Five-centimetre world readiness and chromatic sky bleed (Plan 0176)

Interleaved 2-pair ABBA (`main` `f4ac304d` vs merged tip `f2a4086d`, 16 cells across 4 sections, 0
failed/void, `live/p5-rtx-abba/`), release with `--features profiler`, ROG Zephyrus G15 GA503QS
(Ryzen 9 5900HS uncapped, RTX 3080 Laptop 8 GB driver `615.78.08` P0 `1005-1755 MHz`, 30-frame
warmup), `1920 x 1080`, `--settle-far --frames 600 --sync-ms 0 --lamp off --profiler-dump`,
exclusive perf lock, 1-minute load `4.97-9.51` (loaded: indicative; 2026-12-21). Full log:
[`docs/plans/logs/0176.md`](../plans/done/logs/0176.md).

| scene (`f4ac304d -> f2a4086d`) | `far raster` (ms) | `hit` (ms) | `sky aerial` (ms) | `light` (ms) | Denoise (`temp+atrous`) | Post (`comp+bloom+fsr2`) | `[gpu]` sum (ms) | `gpu:bake` p50 (ms) |
|---|---|---|---|---|---|---|---|---|
| Floor castle `nave` (`12:00`) | - | 1.006 -> 0.975 | 1.759 -> 2.003 | 1.135 -> **1.103** (`-0.032`) | 1.082 -> **1.099** (`+0.018`) | 2.120 -> 2.024 | 7.284 -> 7.381 (`+0.097`) | 0.999 -> **0.999** |
| Rich castle `nave` (`12:00`) | - | 0.913 -> 0.939 | 2.465 -> 2.541 | 1.046 -> **1.077** (`+0.031`) | 1.008 -> **1.072** (`+0.064`) | 1.962 -> 2.006 | 7.560 -> **7.803** (`+0.243`) | 0.998 -> **0.990** |
| Floor forest (`08:00`) | 2.825 -> 2.781 | 1.416 -> 1.398 | 0.922 -> 0.917 | 1.583 -> **1.554** (`-0.028`) | 1.021 -> **1.070** (`+0.049`) | 1.828 -> 1.825 | 9.726 -> 9.676 (`-0.050`) | 0.994 -> **0.999** |
| Rich forest (`08:00`) | 2.758 -> 2.767 | 1.383 -> 1.393 | 1.575 -> 1.592 | 1.546 -> **1.548** (`+0.002`) | 1.007 -> **1.067** (`+0.059`) | 1.911 -> 1.913 | 10.309 -> **10.407** (`+0.098`) | 1.000 -> **0.996** |

Every RTX 3080 `Floor` scene meets §2 Lighting (`<= 4.0 ms`: `1.103-1.554 ms`), Denoise (`<= 2.0 ms`:
`1.070-1.099 ms`; `temporal` adds `+0.020..+0.064 ms` from `vec3` `sky_baked_term` + `SKY_TINT_BAKED`
bit-test), and settled live bake (`<= 1.0 ms`: `0.990-0.999 ms`); both `Rich` scenes hold well under
`16.6 ms` (`7.803-10.407 ms`). Memory: `+0 B` `frame bytes` (`502,951,940 -> 502,951,940 B` Floor
1080p), `+0 B` `bake::Store` record/pool (`BRICK_WORDS == 11`), `JOB_BYTES` `48 -> 32 B`. RADV
RENOIR `Portable` 720p re-read is owed in the post-merge RENOIR night batch.

## Water 1: liquid surfaces, waves, reflections and underwater Snell/TIR (Plan 0034)

Interleaved 2-pair ABBA (`Floor Sky` vs `Floor CoarseTrace`, plus `Rich FullTrace`, submerged
looking up `45 deg` and far-field `overlook`; `live/p5-timing/`, 15 RTX cells done, 0 failed/void,
1 RADV cell queued), release with `--features profiler` (`c168c63d` + Phase 5 submerged reactive
polish), ROG Zephyrus G15 GA503QS (Ryzen 9 5900HS, RTX 3080 Laptop 8 GB P0/P5 `1740 MHz`, 30-frame
warmup), `1920 x 1080`, `--source ruins --time 12:00 --settled-start --frames 120 --profiler-dump`,
exclusive perf lock, 1-minute load `8.64-10.98` (loaded: indicative; 2026-12-21). Full log:
[`docs/plans/logs/0034.md`](../plans/done/logs/0034.md).

| scene / profile | `far raster` (ms) | `hit` (ms) | `liquid` (ms) | `light` (ms) | Denoise (`temp+atrous`) | `composite` (ms) | `march GPU` p50 (ms) | `march GPU` p99 (ms) |
|---|---|---|---|---|---|---|---|---|
| Floor `lake` `Sky` (`a1/a2` mean) | 0.976 | 1.301 | **0.051** | 2.430 | 1.295 | 0.344 | **9.548** (`9.380/9.715`) | 17.057-41.872 |
| Floor `lake` `CoarseTrace` (`b1/b2` mean) | 0.954 | 1.267 | **0.239** (`+0.188`) | 2.285 | 1.287 | 0.338 | **9.456** (`9.690/9.221`) | 9.535-10.708 |
| Rich `lake` `FullTrace` (`1/2` mean) | 0.955 | 1.270 | **0.343** | 2.310 | 1.266 | 0.334 | **10.733** (`10.847/10.619`) | 23.474-38.201 |
| Floor submerged up `45 deg` (`1/2` mean) | 0.732 | 1.954 | **0.838** | 0.700 | 0.759 | 0.201 | **8.475** (`8.310/8.639`) | 9.209-9.659 |
| Rich submerged up `45 deg` | 0.723 | 1.905 | **3.599** | 0.672 | 0.741 | 0.194 | **12.200** | 13.935 |
| Floor `overlook` (far lake) | 1.385 | 1.224 | **0.175** | 1.545 | 0.930 | 0.576 | **9.008** | 33.307 |

Every RTX 3080 `Floor` and `Rich` view holds well under `16.6 ms`: `Floor` `CoarseTrace` adds
`+0.188 ms` over `Sky` (`0.239 ms` vs `0.051 ms`, 4.2x under the `1.0 ms` Floor decision cap),
`hit + far raster` stays `2.221 ms` on `lake` and `2.609 ms` on `overlook` (`<= 3.0 ms`), and
submerged looking up `45 deg` (Snell's window + TIR split screen) holds `8.475 ms` Floor /
`12.200 ms` Rich (`max 9.664 / 14.390 ms <= 16.6 ms`). RADV RENOIR `Portable` 720p
(`--source ruins --shot lake --time 12:00`, `Sky` reflection) is queued in `.git/svet-night-queue`
for the post-merge night batch.

## Sparse `EntityMirror` (`512` bodies / `2048` parts, Plan 0172)

Interleaved 2-pair ABBA (`0`, `36`, `256` entities; `live/p4-entities-abba/`, 6 RTX cells done,
0 failed/void, 3 RADV cells queued), release with `--features profiler` (Plan 0172 Phase 4 over
`87611731`), ROG Zephyrus G15 GA503QS (Ryzen 9 5900HS, RTX 3080 Laptop 8 GB, 30-frame warmup),
`1920 x 1080`, `--profile floor --frames 180 --entities N --profiler-dump` (streamed cave),
exclusive perf lock, 1-minute load `5.04-8.75` (loaded: indicative; 2026-12-21). Full log:
[`docs/plans/logs/0172.md`](../plans/done/logs/0172.md).

| `--entities N` (a / b) | drawn entities / parts | `gpu:hit` (ms) | `gpu:light` (ms) | `gpu frame` median 30 (ms) | `march GPU` p50 (ms) | `frame CPU` p50 (ms) |
|---|---|---|---|---|---|---|
| `0` (`a / b`) | `0/512`, `0/2048` | `0.496 / 0.545` (mean **0.521**) | `0.117 / 0.126` | `2.576 / 2.677` (**2.627**) | `2.576 / 2.771` (**2.674**) | `7.807 / 6.519` |
| `36` (`a / b`) | `37/512`, `505/2048` (`over 0`) | `4.427 / 4.429` (mean **4.428**) | `0.086 / 0.087` | `6.668 / 6.718` (**6.693**) | `6.684 / 7.159` (**6.922**) | `13.642 / 12.281` |
| `256` (`a / b`) | `147/512`, `2045/2048` (`over 110`) | `18.029 / 14.856` (mean **16.443**) | `0.114 / 0.097` | `20.790 / 17.338` (**19.064**) | `22.902 / 18.610` (**20.756**) | `41.134 / 36.334` |

`--entities N` spawns `spider` (14 parts, `101 KiB` sparse pool) on a 3 m ring: `36` spiders now
fit with `0` overflow (`505/2048` parts vs old `512` cap) and hold `march GPU` p50 `6.922 ms`
(`<= 16.6 ms`); `256` spiders saturate `2045/2048` overlapping parts on the 3 m ring, and
`profile-top.mjs` shows `walkers: move` CPU (`+30.133 ms`), `gpu:hit` (`+19.328 ms`) and
`entities: feed` (`+2.502 ms`) dominate. RADV RENOIR `Portable` 720p (`0`, `36`, `256`) is queued
in `.git/svet-night-queue` for the post-merge night batch.

## Night sky 1: stars, Milky Way, moon phases and tint (Plan 0037)

Interleaved 2-pair ABBA (`main` `c83e1c38` vs `plan-0037` Phase 5 tip, 16 RTX cells across 4
sections, 0 failed/void, 2 RADV cells queued, `live/p5-timing/`), release with
`--features profiler`, ROG Zephyrus G15 GA503QS (Ryzen 9 5900HS, RTX 3080 Laptop 8 GB driver
`615.78.08`, P0/P5 `1740-1755 MHz` with one P8 downclock on `floor-12-b1`), `1920 x 1080`,
`--settled-start --frames 120 --lamp off --profiler-dump`, exclusive perf lock, 1-minute load
`2.88-7.27` (loaded: indicative; 2026-12-21). Full log: [`docs/plans/logs/0037.md`](../plans/done/logs/0037.md).

| scene (`c83e1c38 -> plan-0037`) | `sky view` (ms) | `liquid` (ms) | `light` (ms) | `composite` (ms) | Post (`comp+bloom+fsr2`) | `march GPU` sum (ms) |
|---|---|---|---|---|---|---|
| Floor `outdoor 12:00` (daylight) | 0.074 -> 0.080 (`+0.005`) | 0.000 | 1.974 -> 2.091 | 0.317 -> **0.343** (`+0.007` matched P5) | 1.721 -> 1.764 (`+0.003` matched) | 8.324 -> **8.296** matched (`8.716` raw) |
| Floor `outdoor 00:00` (night) | 0.077 -> 0.080 (`+0.003`) | 0.000 | 2.058 -> 2.091 (`+0.034`) | 0.329 -> **0.462** (**`+0.133`**) | 1.745 -> **1.888** (`+0.143`) | 8.596 -> **8.843** (`+0.247`) |
| Rich `outdoor 00:00` (night) | 0.074 -> 0.075 (`+0.002`) | 0.000 | 1.974 -> 1.966 (`-0.008`) | 0.444 -> **0.575** (**`+0.131`**) | 1.867 -> **2.002** (`+0.135`) | 9.471 -> **9.581** (`+0.109`) |
| Floor `ruins lake 00:00` (night) | 0.077 -> 0.081 (`+0.003`) | 0.237 -> **0.348** (`+0.111`) | 2.321 -> 2.495 | 0.339 -> **0.379** (`+0.040`) | 1.761 -> **1.843** (`+0.082`) | 9.524 -> **10.056** (`+0.532`) |

Every RTX 3080 bar is met: `12:00` daylight skips stars and Milky Way (`+0.007 ms <= 0.02 ms` at
matched `1755 MHz`), `00:00` night adds **`+0.133 ms`** Floor / **`+0.131 ms`** Rich in
`composite` (`<= 0.25 ms`, holding `Post` at `1.888–2.002 ms <= 3.0 ms` and `march GPU` at
`8.843–10.056 ms <= 16.6 ms`), `sky view` adds `+0.002–0.003 ms`, `light` reuses `ADR-0122` with
`0` extra shadow passes, and night water reflections add `+0.111 ms` to `liquid` on `ruins lake`.
RADV RENOIR `Portable` 720p (`outdoor` and `ruins lake` at `00:00`) is queued in
`.git/svet-night-queue` per lane rule 8 for the post-merge night batch.

## Canyon pinyon pines, junipers, reeds and scrub (`--source ruins`, Plan 0185)

Settled `Floor` `1920 x 1080` batch (`live/p4-nfr/`, 3 RTX cells done, 0 failed/void, 30-frame
warmup), release with `--features profiler` (`980dc187` / `ac6e5b23`), ROG Zephyrus G15 GA503QS
(Ryzen 9 5900HS, RTX 3080 Laptop 8 GB, P0/P3 `1740-1755 MHz`), `--profile floor --render
1920x1080 --source ruins --shot lake|canyon|overlook --settle-far --frames 120 --profiler-dump`,
exclusive perf lock, 1-minute load `4.43-8.59` (loaded: indicative; 2026-12-22). Full log:
[`docs/plans/logs/0185.md`](../plans/done/logs/0185.md).

| shot (`Floor` 1080p) | `far raster` (ms) | `hit` (ms) | `sky aerial` (ms) | `light` (ms) | `liquid` (ms) | `march GPU` p50 (ms) | `march GPU` p99 (ms) | `far levels` live | mirror live |
|---|---|---|---|---|---|---|---|---|---|
| `lake` | 0.944 | 1.325 | 1.532 | 2.425 | 0.238 | **9.666** | 10.240 | **258 MiB** (`21.68M` quads) | 267.17 MB |
| `canyon` | 1.082 | 1.228 | 1.277 | 1.733 | 0.159 | **8.609** | 8.963 | **260 MiB** (`21.92M` quads) | 268.59 MB |
| `overlook` | 1.384 | 1.024 | 1.677 | 1.962 | 0.200 | **9.336** | 12.470 | **252 MiB** (`20.88M` quads) | 188.10 MB |

All three shots hold `march GPU` p50 `8.609–9.666 ms` (`<= 16.6 ms`, `hit + far raster`
`2.269–2.408 ms <= 3.0 ms`), `far levels` live `252–260 MiB` (`<= 0.72 GB` far budget, `44473`
of `44473` chunks mirrored across all three levels), and `frame targets` `572.57 MB`.

## One forest: grown `sizes` default and `SMOOTH_NORMAL` (Plan 0159)

Moved from `docs/nfr.md` section 2 (2026-12-25). Settled `1920 x 1080` readings (`d5c6971b`, ROG
Zephyrus G15 GA503QS, Ryzen 9 5900HS, RTX 3080 Laptop 8 GB at P0 `1740-1755 MHz`, `--source outdoor
--time 08:00 --settle-far`, exclusive perf lock, 1-minute load `4.68-5.19`, loaded: indicative;
2026-12-21; full log in [`docs/plans/logs/0159.md`](../plans/done/logs/0159.md)):

- **`Profile::Floor` (`Woods::Sizes` default):** `hit` `0.595 ms` + `far raster` `1.587 ms` =
  **`2.182 ms`** (**met** `<= 3.0 ms`, replacing classic-tree `3.406 ms` miss), `gpu:light`
  `0.596 ms`, Denoise `0.985 ms`, Post+FSR 2 `1.978 ms`, `sky aerial` `0.443 ms`, `march GPU` p50
  **`6.352 ms`** (`<= 16.6 ms`).
- **`Profile::Rich` (`SMOOTH_NORMAL` on `ALL_LEAF_ROWS`):** `hit` `0.621 ms` + `far raster`
  `1.587 ms` = **`2.208 ms`**, `sky aerial` `0.726 ms`, `march GPU` p50 **`6.778 ms`** (`<= 16.6 ms`).

## Standing `BatchPool` for bake face listing (Plan 0168)

Moved from `docs/nfr.md` section 2 (2026-12-25). Paired RTX 3080 Laptop cave `240`-frame run
(`31146136`, ROG Zephyrus G15 GA503QS, Ryzen 9 5900HS, exclusive perf lock, 2026-12-19;
[`docs/plans/logs/0168.md`](../plans/done/logs/0168.md)): replacing per-batch `bake list <n>` OS thread
spawns with standing `svet-bake-list-<n>` `BatchPool` workers cut `list faces` total `-20.4 %`
(`833 -> 663 ms`, p99 `-40.6 %`) and `queue step B` p50 `7.242 -> 5.898 ms`, p99
`14.463 -> 8.181 ms`.

## Editor smoothness, RMB focus and in-editor `Profiler` tab (Plans 0169 & 0171)

Moved from `docs/nfr.md` section 2 (2026-12-25). Two 2-pair interleaved ABBA checks on ROG Zephyrus
G15 GA503QS (Ryzen 9 5900HS uncapped `4683 MHz`, RTX 3080 Laptop 8 GB P0 `1740-1755 MHz`,
`1920 x 1080` `Profile::Floor`, `--source ruins --path ruins --settle-far`, exclusive perf lock,
loaded: indicative):

- **Plan 0169 (`e3f559e1`, load `11.3-15.6`, 2026-12-20; [`docs/plans/logs/0169.md`](../plans/done/logs/0169.md)):**
  egui CPU scopes **`+0.50 ms`** (`run_dyn` + `tessellate`; total CPU p50 `13.10 -> 15.03 ms`, wall
  `22.47 -> 24.72 ms`), `egui` GPU `PassTimer` **`0.042 ms` p50** (p99 `0.052-0.242 ms`), march GPU
  `5.98 -> 5.89 ms` (total GPU `-0.05 ms`, `< +0.3 ms` met), `allocs/frame` p50 `9,050 -> 11,327`
  (`+2,277` active, `0` clean `Model::refresh` queries).
- **Plan 0171 (`74595597`, load `7.2-10.1`, 2026-12-21; [`docs/plans/logs/0171.md`](../plans/done/logs/0171.md)):**
  in-editor `Profiler` tab closed & disarmed adds `0` poll/UI calls (`+0.0 ms`, `+0 allocs/frame`);
  tab open & live adds **`+0.291 ms`** mean CPU p50 (`editor: profiler ui` `0.268 ms`,
  `editor: profiler poll` `0.000 ms` p50 at `15 Hz`, `tessellate` `+0.051 ms`, `run_dyn/pass`
  `-0.038 ms`; `< +0.3 ms` met), GPU `-0.068 ms`, `allocs/frame` p50 `14,654 -> 14,022`.

## Discrete GPU frame-time gate (ADR-0136) and post-`v0.100.0` settled RTX 3080 baseline (`fdafa4f8`, 2026-12-25)

On 2026-12-25, [ADR-0136](../adrs/0136-discrete-gpu-frame-budget-without-an-igpu-gate-and-portable-as-a-data-preset.md)
retired the `33.3 ms` integrated-GPU (`RADV RENOIR`) frame-time gate, all queued RENOIR night-batch
readings (`Plans 0153, 0159, 0161, 0176, 0034, 0172, 0037`), and `Portable`-only shader branches
(`sun_half.wgsl`). Historical RADV RENOIR measurements above stay preserved in this file as an
archive; `Profile::Portable` remains a `1.26 GiB` / `1280x720` low-VRAM data preset, while frame
budgets apply exclusively to discrete baseline GPUs (`Floor <= 16.6 ms` at 1080p; `Rich <= 16.6 ms`
on RTX 3080 Laptop).

Settled 8-cell batch on `main` @ `fdafa4f8` (2026-12-25, release with `--features profiler`, ROG
Zephyrus G15 GA503QS, AMD Ryzen 9 5900HS **uncapped**, NVIDIA RTX 3080 Laptop 8 GB P0/P3
`1740-1755 MHz`, 30-frame P0 warmup, `--render 1920x1080 --adapter NVIDIA --headless --settle-far
--frames 120 --lamp off --profiler-dump`, `44,473/44,473` far chunks settled, exclusive perf lock,
1-minute load `2.31-8.40`, uncapped, loaded: indicative):

| Profile & scene | `far raster` (ms) | `hit` (ms) | `far+hit` (ms) | `sky aerial` (ms) | `light` (ms) | `liquid` (ms) | Denoise `temp+atrous` (ms) | `composite` (ms) | `bloom` (ms) | `fsr2` (ms) | Post `comp+bloom+fsr2` (ms) | `march GPU` p50 / p99 (ms) | `frame CPU` p50 (ms) | `wall` p50 (ms) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `Floor` `outdoor 08:00` | 1.038 | 1.094 | **2.132** (met) | 1.695 | **1.752** (met) | 0.000 | **0.907** (`0.635+0.272`, met) | 0.978 | 0.425 | 0.960 | **2.363** (met) | **8.987** / 10.508 | 2.376 | 12.284 |
| `Floor` `ruins --shot lake 12:00` | 0.954 | 1.348 | **2.302** (met) | 1.569 | **2.451** (met) | 0.242 | **1.214** (`0.940+0.274`, met) | **1.749** | 0.400 | 0.992 | **3.141** (**MISS**) | **11.072** / 14.831 | 2.216 | 14.061 |
| `Floor` `ruins --shot lake 00:00` | 0.959 | 1.352 | **2.311** (met) | 1.577 | **2.458** (met) | 0.321 | **1.216** (`0.942+0.274`, met) | **1.766** | 0.419 | 0.985 | **3.170** (**MISS**) | **11.238** / 11.792 | 2.270 | 14.357 |
| `Floor` `castle --castle-shot nave 12:00` | 0.966 | 0.801 | **1.767** (met) | 1.458 | **1.247** (met) | 0.000 | **0.869** (`0.596+0.273`, met) | 0.376 | 0.396 | 0.956 | **1.728** (met) | **7.250** / 7.408 | 2.065 | 9.871 |
| `Rich` `outdoor 08:00` | 1.028 | 1.085 | 2.113 | 2.959 | 1.740 | 0.000 | 0.904 (`0.632+0.272`) | 1.032 | 0.445 | 0.963 | 2.440 | **10.402** / 16.602 (met) | 2.534 | 13.638 |
| `Rich` `ruins --shot lake 12:00` | 0.966 | 1.368 | 2.334 | 2.808 | 2.470 | 0.359 | 1.220 (`0.946+0.274`) | 1.770 | 0.416 | 0.997 | 3.183 | **12.633** / 13.033 (met) | 3.203 | 16.537 |
| `Rich` `ruins --shot lake 00:00` | 0.972 | 1.374 | 2.346 | 2.819 | 2.482 | 0.450 | 1.222 (`0.949+0.273`) | 1.785 | 0.413 | 0.998 | 3.196 | **12.646** / 13.007 (met) | 2.769 | 16.131 |
| `Rich` `castle --castle-shot nave 12:00` | 0.969 | 0.804 | 1.773 | 2.231 | 1.250 | 0.000 | 0.874 (`0.601+0.273`) | 0.378 | 0.449 | 0.964 | 1.791 | **8.071** / 8.337 (met) | 2.252 | 10.973 |

VRAM in the batch (`targets` / `mirror` / `far live`): `outdoor 08:00` `555.5 MB` / `354.8 MB` /
`223 MiB`; `ruins lake` `572.1-572.3 MB` / `267.2 MB` / `258 MiB`; `castle nave` `555.5 MB` /
`351.6 MB` / `215 MiB`. Commit `c7cee029` (`composite.wgsl::wide_open_span`, up to 32 fixed near
steps + 8 far steps + 4 bisections per cardinal arm) raised `composite` on `ruins --shot lake` from
`0.338-0.379 ms` (`Plans 0034/0037`) to `1.749-1.766 ms` (`+1.41 ms`), pushing `Floor` `Post` to
`3.141-3.170 ms` over §2's `3.0 ms` line (taken by [Plan 0190](../plans/done/0190-lossless-render-and-wgsl-speed-and-safety.md)).

## Lossless render, WGSL speed and streaming/bake CPU cuts ([Plan 0190](../plans/done/0190-lossless-render-and-wgsl-speed-and-safety.md), 2026-12-25)

Readings on ROG Zephyrus G15 GA503QS (Ryzen 9 5900HS uncapped `4683 MHz`, RTX 3080 Laptop 8 GB,
`1920x1080` `Profile::Floor` FSR 2 `scale=2`, exclusive perf lock; [`docs/plans/logs/0190.md`](../plans/done/logs/0190.md)):

- **`ruins --shot lake --settle-far` (`4751e6f4`, load `30.8->16.2`):** mip-5 `footprint_all_above_mip5`,
  CPU `open_cam_for`, dry-view `liquid` skip and `wrap_rel` cut `composite` from `1.749–1.766 ms`
  (`fdafa4f8`) to **`0.779 ms`** (`-0.97..-1.05 ms`), bringing `Post` (`comp 0.779 + bloom 0.398 +
  fsr2 1.016`) to **`2.193 ms <= 3.0 ms` (met)** and `march GPU` p50 from `11.072 ms` to **`9.642 ms`**
  (`-1.43 ms`).
- **Cooperative `8x8` tile-frustum entity culler (`92e8aff0` / `3b7505b9`, streamed cave `--frames 90`,
  load `8.0–12.8`):** `--entities 36` (`505/2048` parts) `gpu:hit` **`4.431 -> 3.169 ms`**
  (`-1.262 ms`, `-32.3%` of entity cost over `0.521 ms` base; `march GPU` p50 `6.658 -> 5.572 ms`);
  `--entities 256` (`2045/2048` parts) `gpu:hit` `16.759 -> 15.939 ms` (`-0.820 ms`).
- **Flight streaming & `BakeQueue` (`a50497fc`, `--path outdoor` & `--path ruins --settle-far`,
  `600` frames, load `5.0–7.1`):** `copy_us` p50 `16 -> 4 µs` (`-75%`); `far_us` p99 `15.24 -> 9.44 ms`
  (`-38.1%`); `far scroll` `-68.6%` outdoor / `-77.4%` ruins; `far upload` `-35.3%` / `-34.7%`;
  `note columns` `-26.1%` / `-38.7%`; `BakeQueue` step p50 `3.537 -> 2.870 ms` (`-18.9%`).

## Non-uniform per-axis entity part scale and 64-slime reading ([Plan 0082](../plans/done/0082-squash-and-stretch-a-scale-per-part-in-the-pose-and-the-clips.md), 2026-12-25)

Readings on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS, NVIDIA RTX 3080 Laptop 8 GB at P0 `1740 MHz`,
commit `ef90746a`, release with `--features profiler`, `--render 1920x1080 --source showcase --shot hall
--model apps/flythrough/assets/entities/slime/slime.rig --clip bounce --entities 64 --frames 240
--profiler-dump`, `64/512` entities, `192/2048` parts, `5/32768 KB` pool, `EntityMirror::bytes() =
33,849,344 B` `+0 B`, `INSTANCE_WORDS = 32`, exclusive perf lock, 1-minute load `25.56 -> 48.34`, loaded:
indicative; [`docs/plans/logs/0082.md`](../plans/done/logs/0082.md)):

| Profile (`1920x1080`, FSR 2 `scale=2`) | `gpu:hit` p50 / p99 (ms) | `gpu:light` p50 / p99 (ms) | `march GPU` p50 / p99 (ms) | `entities: feed` p50 (ms) | `walkers: move` p50 (ms) |
|---|---:|---:|---:|---:|---:|
| `Floor` (`960x540 -> 1080p`) | **1.176** / 1.289 | **0.075** / 0.077 | **3.406** / 3.646 (met) | 0.399 | 0.246 |
| `Rich` (`960x540 -> 1080p`) | **1.249** / 1.322 | **0.082** / 0.084 | **3.725** / 3.897 (met) | 0.252 | 0.151 |

## Entity variants (`ADR-0068`) and 64-spider `base` vs `damaged` ABBA reading ([Plan 0085](../plans/done/0085-entity-variants-holding-clips-and-an-entity-stamped-into-the-world.md), 2026-12-25)

Readings on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS, NVIDIA RTX 3080 Laptop 8 GB locked at P0 `1740–1755 MHz`, commit `8bb51df5` / `ec88822b`, release with `--features profiler`, `--headless --adapter RTX --profile floor --source showcase --render 1920x1080 --frames 600 --entities 64 --entities-walk on --model spider.rig --profiler-dump`, 30-frame warmup, 2-pair interleaved ABBA `base-1` / `damaged-1` / `damaged-2` / `base-2`, `EntityMirror::bytes() = 33,849,344 B` `+0 B`, `INSTANCE_WORDS = 32`, exclusive perf lock, 1-minute load `3.80–4.72`, loaded: indicative; [`docs/plans/logs/0085.md`](../plans/done/logs/0085.md)):

| ABBA mean (`64/64` walking spiders) | `gpu:hit` p50 / p99 (ms) | `gpu:light` p50 (ms) | `march GPU` p50 (ms) | `wall` p50 (ms) |
|---|---:|---:|---:|---:|
| `base` (`variant 0`) | **1.574** / 1.952 | **0.075** | **4.303** (met) | 7.250 |
| `damaged` (`variant 1`: hidden `leg_l2`, `leg_broken` stump, charred remaps) | **1.533** / 1.891 (`-0.041 ms`, `-2.6%`) | **0.075** | **4.254** (`-1.1%`, met) | 7.089 |

## Floating GPU and CPU Timing HUD ([Plan 0186](../plans/done/0186-floating-gpu-and-cpu-timing-hud-with-sparklines.md), 2026-12-25)

2-pair interleaved RTX 3080 Laptop ABBA (`off-a1`, `on-b1`, `on-b2`, `off-a2`; ROG Zephyrus G15
GA503QS, AMD Ryzen 9 5900HS uncapped `2800-3911 MHz` thermal, NVIDIA RTX 3080 Laptop 8 GB P0
`1740-1755 MHz`, commit `220b082e`, `1920x1080` `Profile::Floor`, `--source ruins --shot lake --frames 300`,
exclusive perf lock, 1-min load `5.91-10.57`, loaded: indicative; [`docs/plans/logs/0186.md`](../plans/done/logs/0186.md)):

- **Hidden (`off-a1` / `off-a2`, default):** `0` `editor: timing hud poll` calls, `0` `editor:
  timing hud ui` calls (`+0.000 ms`), `egui GPU pass` p50 `0.045` / `0.047 ms` (mean `0.046 ms`),
  `Context::tessellate` `0.151` / `0.160 ms` mean.
- **Visible & both cards fully expanded (`on-b1` / `on-b2`, batched per-card `Mesh` + cached label
  `Galley`s, `0` extra `Tessellator::tessellate_path` calls vs unbatched `12,000` calls / `+0.286
  ms`):**
  - `editor: timing hud poll`: **`0.005` / `0.005 ms`** p50.
  - `editor: timing hud ui`: **`0.140` / `0.131 ms`** self p50 (mean `0.136 ms`; inclusive `0.268
    ms` mean under load `8.35-10.57` at `3.0-3.3 GHz`, scaling to `~0.175 ms` at `4.6 GHz`;
    `text_layout::layout` `0.079` / `0.084 ms` p50).
  - `Context::tessellate` delta: **`+0.085 ms`** mean (`+0.020 ms` `tessellate` self + `+0.039 ms`
    `mesh`, `Tessellator::tessellate_path` `0.000 ms`).
  - `egui GPU pass` (`gpu:egui` `PassTimer`): `0.050` / `0.054 ms` p50 (mean `0.052 ms`, delta
    **`+0.006 ms`**, well under `< +0.10 ms` budget).
  - Frame CPU p50: `21.220` / `22.984 ms` off vs `14.338` / `19.098 ms` on (within streaming noise).

## Profiler timeline viewport replay tap ([Plan 0193](../plans/done/0193-profiler-timeline-viewport-replay-and-log-retention.md), 2026-12-25)

2-pair interleaved RTX 3080 Laptop ABBA (`idle-a1`, `rec-b1`, `rec-b2`, `idle-a2`; ROG Zephyrus
G15 GA503QS, AMD Ryzen 9 5900HS, NVIDIA RTX 3080 Laptop 8 GB `1410-1740 MHz`, commit `9aa3b4e7`,
`--source ruins --shot lake --frames 180`, exclusive perf lock, 1-min load `10.9-11.6`, loaded:
indicative; [`docs/plans/logs/0193.md`](../plans/done/logs/0193.md)):

- **Idle (`idle-a1` / `idle-a2`):** `0` thumbnail blits (`thumb_tap: None`), `0` `thumb encode` /
  `thumb drain` / `editor: profiler poll` / `editor: profiler ui` calls, `egui GPU pass` p50
  `0.048` / `0.068 ms`.
- **Recording (`rec-b1` / `rec-b2`, `SVET_EDITOR_PROFILER=1`):** `blits 180, mapped 179, dropped 0,
  blocking 0`, `gpu:thumb` **`0.0061` / `0.0041 ms`** (`< 0.06 ms` met), `thumb encode` p50
  `0.006` / `0.006 ms`, `thumb drain` p50 `0.028` / `0.025 ms` (combined **`0.031-0.034 ms`**
  `< 0.10 ms` met), `egui GPU pass` p50 `0.091` / `0.057 ms` (`+0.016 ms` mean vs idle, `+0.021 ms`
  incl. `gpu:thumb` `< +0.3 ms` met). Post-window upgrade (`c2e4c7ea`) shrank the GPU staging tap
  from `320x180` (`230.4 KiB`/frame) to `256x144` (`147.5 KiB`/frame, `-36%` staging bandwidth).

## Opaque metallic and GGX specular shading ([Plan 0173](../plans/done/0173-opaque-metallic-and-ggx-specular-shading.md), [ADR-0128](../adrs/0128-opaque-metallic-and-ggx-specular-shading-use-a-dedicated-light-pass-specular-target-and-rich-glossy-reflection-march.md), 2026-12-25)

2-pair interleaved ABBA on ROG Zephyrus G15 GA503QS (Ryzen 9 5900HS **uncapped**, NVIDIA GeForce
RTX 3080 Laptop GPU 8 GB, driver `615.78.08`, `1920x1080` output / `960x540` internal, 120 frames +
30-frame P0 warmup, exclusive perf lock, 1-minute load `2.12–77.87` loaded: indicative, base
`abacd067` vs Phase 3 tip `497c8bc6`; [`docs/plans/logs/0173.md`](../plans/done/logs/0173.md)):

| scene | profile | base GPU (ms) | tip GPU (ms) | dGPU (ms) | dLight (ms) | dComp (ms) | tip Lighting (ms) | tip Post (ms) |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| `castle crossing` | Floor | 7.053 | 6.428 | -0.625 | -0.119 | -0.069 | **2.367** (met) | **2.043** (met) |
| `castle crossing` | Rich | 7.213 | 7.824 | +0.611 | +0.339 | +0.033 | 2.764 | 2.205 |
| `castle nave` | Floor | 7.204 | 6.847 | -0.357 | -0.032 | -0.029 | **2.030** (met) | **1.893** (met) |
| `castle nave` | Rich | 7.758 | 7.777 | +0.019 | +0.027 | +0.007 | 2.101 | 1.958 |
| `castle approach` | Floor | 9.491 | 9.520 | +0.030 | +0.047 | -0.002 | **3.250** (met) | 3.180 (`-0.002` vs base) |
| `castle approach` | Rich | 10.033 | 10.110 | +0.077 | +0.070 | +0.009 | 3.233 | 3.180 |
| `showcase hall` | Floor | 3.227 | 3.350 | +0.123 | +0.012 | +0.009 | **0.697** (met) | **1.569** (met) |
| `showcase hall` | Rich | 3.321 | 3.375 | +0.053 | +0.066 | +0.002 | 0.736 | 1.649 |

`Floor` `Lighting` holds `<= 4.0 ms` across every scene (`0.697–3.250 ms`), `Floor` `Post` delta
from `spec_in` + key GGX is `-0.069..+0.009 ms` (met on `crossing` `2.043 ms`, `nave` `1.893 ms`,
`hall` `1.569 ms`; `approach` `3.180 ms` is `-0.002 ms` vs pre-plan `abacd067`), and `Rich` glossy
reflection march adds `+0.019..+0.611 ms` GPU (`+0.027..+0.339 ms` light pass on metal/floor-heavy
`crossing`), keeping Rich forms (`Rich - Floor = +0.025..+1.396 ms`) well inside §2's `6.0 ms`
budget and total Rich GPU `3.375–10.110 ms <= 16.6 ms`.

## `5 cm` Notre-Dame site and Gothic masonry at `r_full = 32` ([Plan 0177](../plans/done/0177-notre-dame-5-cm-site-and-gothic-masonry.md), [ADR-0132](../adrs/0132-pull-evaluated-5-cm-hybrid-cathedral-source-and-shared-prefabs.md), 2026-12-26)

Readings on ROG Zephyrus G15 GA503QS (Ryzen 9 5900HS **uncapped**, NVIDIA GeForce RTX 3080 Laptop GPU
8 GB at P0 `1755 MHz`, Vulkan `615.78.08`, `1920x1080` FSR 2 `scale=2` from `960x540`, `World::with_voxel_size(0.05)`,
`r_full = 32` = `102.4 m` across `137,065` full chunks + `3 x 44,473` clip chunks out to `512 m` / `1.024 km`,
commit `f8e04275`, exclusive perf lock; [`docs/plans/logs/0177.md`](../plans/done/logs/0177.md)):

| shot, profile | `march GPU` p50 (ms) | profiler `gpu frame` (ms) | `wall` p50 (ms) | `frame CPU` p50 (ms) | pass breakdown (ms) | load |
|---|---:|---:|---:|---:|---|---|
| `parvis`, `Floor` (warm streaming, 120 frames) | **5.498** (met) | **10.133** (met) | — | — | streaming fill active | 4.89 -> 4.96 |
| `parvis`, `Rich` (settled) | **6.105** (met) | **6.103** (met) | 8.727 | 1.790 | `hit 1.103 + far 0.180 + sky aerial 1.225 + light 0.735 + denoise 0.665 + comp/bloom/fsr2 1.980` | 4.96 -> 3.65 |
| `nave`, `Rich` (settled) | **6.604** (met) | **6.552** (met) | 9.022 | 1.790 | `hit 1.149 + far 0.155 + sky aerial 1.236 + light 0.522 + denoise 1.064 + comp/bloom/fsr2 2.273` | 3.65 -> 2.73 |

Both `Floor` and `Rich` hold well below §2's `16.6 ms` discrete gate (`hit + far = 1.283–1.304 ms <= 3.0 ms`,
`light = 0.522–0.735 ms <= 4.0 ms`, `denoise = 0.665–1.064 ms <= 2.0 ms`, `comp/bloom/fsr2 = 1.980–2.273 ms <= 3.0 ms`).

## Whorled conifers, crooked pine scaffolds and trunk collars ([Plan 0188](../plans/done/0188-whorled-conifer-grammar-and-trunk-collars.md), 2026-12-26)

Settled `1920 x 1080` readings on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS uncapped, NVIDIA
RTX 3080 Laptop 8 GB at P0 `1740–1755 MHz`, 30-frame warmup, commit `145ce1bf`, release with `--features profiler`,
`--headless --adapter NVIDIA --render 1920x1080 --source outdoor --time 08:00 --settle-far
--frames 120 --lamp off --profiler-dump`, `44,473/44,473` far chunks settled, exclusive perf
lock, 1-minute load `4.31 -> 4.96`, loaded: indicative; [`docs/plans/logs/0188.md`](../plans/done/logs/0188.md)):

| Profile (`1920x1080`, FSR 2 `scale=2`) | `far raster` (ms) | `hit` (ms) | `far+hit` (ms) | `sky aerial` (ms) | `light` (ms) | Denoise `temp+atrous` (ms) | `composite` (ms) | `march GPU` p50 / p99 (ms) | `far levels` live | `mirror` live |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `Floor` `outdoor 08:00` | 1.195 | 1.007 | **2.202** (met `<= 3.0`) | 1.353 | **1.029** (met) | **0.974** (`0.706+0.268`, met) | 0.986 | **8.111** / 10.680 (met) | **241 MiB** | 364.33 MB |
| `Rich` `outdoor 08:00` | 1.189 | 0.996 | **2.185** | 2.325 | 1.101 | 0.966 (`0.698+0.268`) | 1.022 | **9.151** / 12.229 (met) | **241 MiB** | 364.33 MB |

`Floor` `far raster + hit` holds **`2.202 ms <= 3.0 ms`** (`+0.070 ms` vs `fdafa4f8` `2.132 ms`
and `+0.020 ms` vs Plan 0159 `2.182 ms`), while `march GPU` p50 holds **`8.111 ms`** Floor /
**`9.151 ms`** Rich (both well under `16.6 ms`).

## Kilometre-relief alpine mountains ([Plan 0166](../plans/done/0166-mountains-with-kilometre-relief.md), 2026-12-25)

Readings on ROG Zephyrus G15 GA503QS (Ryzen 9 5900HS, RTX 3080 Laptop 8 GB, driver `615.78.08`,
`1920x1080` `--source mountains --shot lake --time 12:00 --settle-far --frames 180 --profiler-dump`,
exclusive perf lock, GPU `1755 MHz P0`, load `5.00–7.05` loaded / indicative, `c8d2fc89`;
[`docs/plans/logs/0166.md`](../plans/done/logs/0166.md)):

| Profile | `far raster` | `hit` | `sky aerial` | `liquid` | `light` | `temporal+atrous` | `composite` | `march GPU` p50 / p99 | Frame CPU p50 | Wall p50 / p99 |
|---|---|---|---|---|---|---|---|---|---|---|
| `Floor` 1080p | 1.179 | 2.829 | 1.888 | 1.844 | 1.673 | 0.816 (`0.525+0.291`) | 0.909 | **12.710** / 19.211 ms | 2.126 ms | **15.740** / 23.347 ms |
| `Rich` 1080p | 1.180 | 2.831 | 3.071 | 2.858 | 1.671 | 0.786 (`0.518+0.268`) | 0.921 | **14.907** / 19.505 ms | 2.119 ms | **17.790** / 23.224 ms |

Both `Floor` (`12.710 ms` GPU / `15.740 ms` wall p50) and `Rich` (`14.907 ms` GPU p50) meet the
`16.6 ms` GPU budget on the full `1.5 km`-relief alpine valley with optical glacial lake water,
long-range mountain reflection shadows (`liquid_key_vis_coarse`), valley aerial shadowing
(`far_sun_vis_column`), and continuous Level 1<->2 clip-ring transitions.

## Temporal froxel volumetrics, valley fog and shafts ([Plan 0180](../plans/done/0180-temporal-froxel-volumetrics-valley-fog-and-shafts.md), [ADR-0133](../adrs/0133-local-participating-media-use-a-temporal-world-meter-froxel-volume-with-bounded-game-writable-emitters.md), 2026-12-26)

2-pair interleaved ABBA (`A = --volumetrics off`, `B = profile default`: `Floor = Medium 128x72x64`,
`Rich = High 192x108x64`) on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS uncapped, NVIDIA GeForce
RTX 3080 Laptop GPU 8 GB, driver `615.78.08`, commit `c2b49862`, `1920x1080` output from `960x540`
internal FSR 2 scale 2, `--pre-roll near --frames 60` + 30-frame P0 warmup, exclusive perf lock,
1-min load `3.47–12.55` loaded: indicative; [`docs/plans/logs/0180.md`](../plans/done/logs/0180.md)):

| scene | profile | A off GPU (ms) | B on GPU (ms) | dGPU (ms) | `froxel depth` | `froxel scatter` | `froxel integ` | froxel sum (ms) | `sky aerial` | `composite` |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `castle nave` (`15:45`) | Floor | 6.538 | 7.322 | +0.784 | 0.183 | 0.508 | 0.043 | **0.734** (met `<= 0.85`) | 1.628 | 0.151 |
| `castle nave` (`15:45`) | Rich | 6.679 | 7.954 | +1.275 | 0.184 | 0.999 | 0.068 | **1.251** (met `<= 1.65`) | 1.639 | 0.155 |
| `cave` (`--mist dawn`) | Floor | 4.196 | 4.597 | +0.401 | 0.183 | 0.149 | 0.044 | **0.376** (met `<= 0.85`) | 0.000 | 0.154 |
| `cave` (`--mist dawn`) | Rich | 4.319 | 4.859 | +0.540 | 0.186 | 0.265 | 0.066 | **0.517** (met `<= 1.65`) | 0.000 | 0.233 |
| `ruins lake` (`07:30`) | Floor | 11.627 | 12.959 | +1.332 | 0.202 | 1.194 | 0.052 | **1.448** (met `<= 1.50`) | 2.482 | 0.242 |
| `ruins lake` (`07:30`) | Rich | 11.170 | 12.508 | +1.338 | 0.179 | 2.088 | 0.066 | **2.332** (met `<= 2.60`) | 2.131 | 0.208 |
| `forest` (`08:00`) | Floor | 9.322 | 9.816 | +0.494 | 0.173 | 1.188 | 0.045 | **1.407** (met `<= 1.50`) | 1.923 | 0.203 |
| `forest` (`08:00`) | Rich | 8.066 | 10.550 | +2.485 | 0.178 | 2.268 | 0.065 | **2.511** (met `<= 2.60`) | 1.788 | 0.258 |

All 8 cells meet the `16.6 ms` total GPU frame budget (`4.597–12.959 ms` Floor, `4.859–12.508 ms`
Rich), retiring `Plan 0155`'s `SkyLuts::shaft`, `far_mist_sun_gate` and `wide_open_air` while
keeping `castle` (`0.734 / 1.251 ms`) and `cave` (`0.376 / 0.517 ms`) under `0.85 / 1.65 ms`.
Open-air low-sun `ruins` and `forest` trace full `[0.5 m, 96 m]` sun shadow walks through canyon
ridges and multi-layer canopy (`1.407–1.448 ms` Floor / `2.332–2.511 ms` Rich; far-slice shadow
amortization parked in [`docs/backlog/performance-and-frame.md`](../backlog/performance-and-frame.md)).

## Tropical atoll, coral lagoon and open ocean ([Plan 0183](../plans/done/0183-tropical-atoll-coral-lagoon-and-open-ocean.md), 2026-12-26)

2-pair interleaved ABBA (`shore-floor-1`, `shore-rich-1`, `shore-rich-2`, `shore-floor-2`) plus
`overlook` (`Floor`, `Rich`) on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS uncapped `88–96 C`,
NVIDIA GeForce RTX 3080 Laptop GPU 8 GB, driver `615.78.08`, P0 `1740–1755 MHz` with `975–1020 MHz`
transient during 27 s cold shader compile on `shore-rich-1`, commit `2a3e1a02` + Mode-4 dead-walk
cleanup, release with `--features profiler`, `1920x1080` output from `960x540` FSR 2 scale 2,
`--source beach --time 12:00 --settle-far --frames 120 --profiler-dump` + 30-frame P0 warmup,
unbroken `exclusive` perf lock via `batch-lib.sh`, 1-min load `6.23–13.38` loaded: indicative;
[`docs/plans/logs/0183.md`](../plans/done/logs/0183.md)):

| Cell (`1920x1080`, `12:00`) | `far raster` (ms) | `hit` (ms) | `sky aerial` (ms) | `froxel` sum (ms) | `light` (ms) | `temp+atrous` (ms) | `liquid` (ms) | `comp+fsr2+bloom+exp` (ms) | Pass-median sum (ms) | `gpu frame` / `march GPU` p50 (ms) | Frame CPU / Wall p50 (ms) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `shore` `Floor` pair 1 | 0.573 | 2.444 | 2.651 | 1.086 | 1.169 | 0.875 | **2.068** | 1.653 | **12.617** | **12.689** / **12.703** (met) | 1.937 / 15.470 |
| `shore` `Floor` pair 2 | 0.580 | 2.771 | 2.706 | 1.098 | 1.183 | 0.876 | **2.084** | 1.654 | **13.052** | **13.197** / **14.633** (met) | 2.197 / 17.512 |
| `shore` `Rich` pair 1 | 0.573 | 2.733 | 2.676 | 2.002 | 2.289 | 0.873 | **2.345** | 1.657 | **15.258** | 17.114 / 17.144 (`min 15.099`)* | 2.190 / 21.443 |
| `shore` `Rich` pair 2 | 0.580 | 2.457 | 2.759 | 2.008 | 2.291 | 0.876 | **2.357** | 1.655 | **15.093** | 17.077 / 17.199 (`min 15.273`)* | 2.061 / 21.398 |
| `overlook` `Floor` | 0.605 | 1.921 | 4.126* | 1.189 | 1.445 | 0.977 | **1.207** | 1.655 | **13.220** | **13.261** / **13.281** (met) | 1.996 / 16.808 |
| `overlook` `Rich` | 0.608 | 1.976 | 2.270 | 2.264 | 2.449 | 0.982 | **1.342** | 1.662 | **13.660** | **15.849** / **15.858** (met) | 2.316 / 19.887 |

\* Per-frame `PassTimer` inspection in `live/p5-nfr/shore-rich-2/trace.json` confirms a periodic
`60 Hz` (`16.67 ms`) `+1.95 ms` external desktop GPU preemption rotating across passes (`light` ->
`sky aerial` -> `hit` -> `fsr2 depth clip`; also phase-locked onto `overlook-floor` `sky aerial`
at `4.126` vs `2.270 ms` and `overlook-rich` `+2.19 ms` over its `13.660 ms` pass-median sum).
Without that external preemption, every cell meets `<= 16.6 ms`: `shore Floor` **`12.62–13.05 ms`**
(`march GPU` p50 `12.70–14.63 ms`), `shore Rich` **`15.09–15.26 ms`** (`min 15.10–15.27 ms`),
`overlook Floor` **`13.22 ms`** (`min 11.28 ms`), and `overlook Rich` **`13.66 ms`** (`march GPU`
p50 **`15.86 ms <= 16.6 ms`** even with preemption). `gpu:liquid` holds **`2.07–2.08 ms`** Floor
`CoarseTrace` / **`2.35–2.36 ms`** Rich `FullTrace` on `~70 %` ocean-covered `shore` (`+0.28 ms`
`FullTrace` delta) and **`1.21 / 1.34 ms`** on `overlook`.

## Unified creative belt, asset palette and chrome ([Plan 0198](../plans/done/0198-unified-creative-belt-asset-palette-and-chrome.md), [ADR-0140](../adrs/0140-unified-creative-belt-pointer-asset-palette-and-free-fly-chrome.md), 2026-12-26)

2-pair interleaved RTX 3080 Laptop ABBA (`fly-a1`, `ed-b1`, `ed-b2`, `fly-a2`; ROG Zephyrus G15
GA503QS, AMD Ryzen 9 5900HS **uncapped** `3546–4002 MHz`, NVIDIA GeForce RTX 3080 Laptop GPU 8 GB
at P0 `1740–1755 MHz`, Vulkan, commit `0c6a9385`, release `--features profiler`, `--headless --adapter NVIDIA
--profile floor --source ruins --shot lake --render 1920x1080 --frames 180 --profiler-dump` +
30-frame P0 warmup, exclusive perf lock, 1-min load `14.47–17.36`, loaded: indicative;
[`docs/plans/logs/0198.md`](../plans/done/logs/0198.md)):

| cell | binary | `gpu:hud` / `egui GPU` p50 (ms) | `egui` p99 (ms) | `march GPU` p50 (ms) | `frame CPU` p50 (ms) | `wall` p50 (ms) | `egui` CPU (`run_dyn`+`tessellate`) |
|---|---|---:|---:|---:|---:|---:|---:|
| `fly-a1` | `flythrough --hud` | **0.0512** (met `< 0.10`) | — | 9.767 | 4.457 | 15.502 | — |
| `ed-b1` | `svet-editor` | **0.042** (met `< 0.30`) | 0.052 | 9.274 | 4.696 (`+0.239`) | 15.834 | 0.781 ms |
| `ed-b2` | `svet-editor` | **0.042** (met `< 0.30`) | 0.053 | 9.222 | 4.607 (`+0.061`) | 15.626 | 0.748 ms |
| `fly-a2` | `flythrough --hud` | **0.0512** (met `< 0.10`) | — | 9.872 | 4.546 | 15.509 | — |

`flythrough`'s `HudOverlay` (`64`-tile `1 MiB` atlas, 4-bit pixel card borders, semantic fills,
floating `DragSprite`) holds **`0.0512 ms`** GPU p50 (`< 0.10 ms` met, `0` steady-frame heap
allocations after frame 1 and `0` `queue.write_buffer` writes on unchanged frames); `svet-editor`'s
persistent 9-slot thumbnail belt holds **`0.042 ms`** `egui` GPU p50 (`< +0.3 ms` met),
`+0.061..+0.239 ms` `frame CPU` delta (`0.748–0.781 ms` egui CPU scopes, within `+0.3–1.0 ms`),
and `0` duplicate steady-frame icon uploads.

## Water buoyancy and toroidal shallow-water waves ([Plan 0184](../plans/done/0184-water-buoyancy-hydrodynamic-drag-and-shallow-water-waves.md), [ADR-0135](../adrs/0135-fixed-point-sub-box-buoyancy-and-toroidal-shallow-water-waves.md), 2026-12-26)

2-pair interleaved ABBA (`A = main 5ab3932a`, `B = plan-0184 13880005`) on ROG Zephyrus G15
GA503QS (AMD Ryzen 9 5900HS uncapped, NVIDIA GeForce RTX 3080 Laptop GPU 8 GB, driver `615.78.08`,
`1740–1755 MHz P0`, `1920x1080` output from `960x540` internal FSR 2 scale 2, `--source ruins
--shot lake --pre-roll near --frames 120` + 30-frame P0 warmup via `batch-lib.sh`, exclusive perf
lock, 1-min load `8.35–11.34` loaded: indicative; [`docs/plans/logs/0184.md`](../plans/done/logs/0184.md)):

| cell | profile | `gpu:water wave` p50 (ms) | `gpu:hit` p50 (ms) | `gpu:liquid` p50 (ms) | `gpu:light` p50 (ms) | `march GPU` p50 (ms) | `wall` p50 (ms) | `frame targets` (B) |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| `floor-a1` (`main`) | Floor | 0.000 | 1.168 | 0.209 | 1.105 | 9.663 | 13.892 | 589,707,668 |
| `floor-b1` (`0184`) | Floor | **0.034** | 1.196 | 0.210 | 1.109 | **9.741** | 14.503 | 595,999,124 |
| `floor-b2` (`0184`) | Floor | **0.033** | 1.202 | 0.212 | 1.114 | **9.799** | 14.095 | 595,999,124 |
| `floor-a2` (`main`) | Floor | 0.000 | 1.187 | 0.210 | 1.119 | 9.768 | 13.921 | 589,707,668 |
| `rich-a1` (`main`) | Rich | 0.000 | 1.176 | 0.264 | 2.454 | 11.656 | 16.145 | 607,494,548 |
| `rich-b1` (`0184`) | Rich | **0.034** | 1.202 | 0.268 | 2.469 | **11.759** | 16.328 | 613,786,004 |
| `rich-b2` (`0184`) | Rich | **0.033** | 1.220 | 0.267 | 2.483 | **11.828** | 16.346 | 613,786,004 |
| `rich-a2` (`main`) | Rich | 0.000 | 1.210 | 0.268 | 2.493 | 11.796 | 16.116 | 607,494,548 |

With incremental chunk-column bathymetry culling (`GpuWorld::chunk_xy_uploads_since` skipping far
streaming uploads outside the `76.8 m` wave ring), `gpu:water wave` holds **`0.033–0.034 ms`** p50
(`<= 0.15 ms` bar, 4.5x headroom) on both `Floor` and `Rich`, `gpu:hit` adds `+0.018–0.022 ms` for
the 4-tap `grad(eta)` lookup on liquid hits, and total `march GPU` holds **`9.741–9.799 ms`** Floor
(`+0.055 ms` pair mean) and **`11.759–11.828 ms`** Rich (`+0.068 ms` pair mean), both well under
the `16.6 ms` frame budget. On dry `cave --profile floor` (`1920x1080`), `gpu:water wave` runs `0`
dispatches (`0.000 ms`).

## `5 cm` Notre-Dame *La Forêt*, metallic lead roof and `96 m` *flèche* ([Plan 0178](../plans/done/0178-notre-dame-la-foret-trusses-roof-and-fleche.md), [ADR-0132](../adrs/0132-pull-evaluated-5-cm-hybrid-cathedral-source-and-shared-prefabs.md), 2026-12-27)

Settled `1920x1080` FSR 2 `scale=2` (from `960x540`) readings on ROG Zephyrus G15 GA503QS
(AMD Ryzen 9 5900HS uncapped `75–83 C`, NVIDIA GeForce RTX 3080 Laptop GPU 8 GB at P0 `1755 MHz`,
driver `615.78.08`, `--source notre-dame --time 15:00 --settle-far --census --frames 60 --profiler-dump`,
`r_full = 32` across `137,065` full chunks + `3 x 44,473` clip chunks, commit `983fc6af` / tip
`5f159730e`, exclusive perf lock, 1-min load `3.90 -> 1.49`; [`docs/plans/logs/0178.md`](../plans/done/logs/0178.md)):

| cell | GPU p50 (`<=16.6`) | wall p50 | CPU p50 | `hit` | `far` | `sky` | `light+spec` | `denoise` | `comp` | `fsr2` | chunk prep | mirror live |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `floor-forest` | **7.233 ms** (met) | 10.08 ms | 2.01 ms | 1.137 | 0.172 | 1.503 | 0.611 | 1.078 | 0.176 | 0.980 | 21.8 us | 435.0 MB |
| `floor-fleche` | **8.164 ms** (met) | 10.90 ms | 1.81 ms | 1.066 | 0.115 | 1.866 | 0.821 | 0.696 | 0.156 | 0.988 | 22.1 us | 429.5 MB |
| `floor-skyline` | **8.277 ms** (met) | 11.34 ms | 1.92 ms | 1.074 | 0.158 | 1.752 | 0.954 | 0.762 | 0.175 | 1.005 | 18.8 us | 391.3 MB |
| `rich-forest` | **8.569 ms** (met) | 11.66 ms | 2.05 ms | 1.135 | 0.166 | 1.502 | 1.130 | 1.078 | 0.178 | 0.979 | 21.8 us | 435.0 MB |
| `rich-fleche` | **10.164 ms** (met) | 13.01 ms | 1.84 ms | 1.068 | 0.115 | 1.866 | 1.031 | 0.700 | 0.157 | 0.991 | 22.1 us | 429.8 MB |
| `rich-skyline` | **10.123 ms** (met) | 13.27 ms | 1.88 ms | 1.074 | 0.160 | 1.754 | 1.050 | 0.762 | 0.177 | 1.009 | 18.8 us | 391.2 MB |

All 6 `r_full = 32` cells stay well under §2's `16.6 ms` discrete gate (`7.233–8.277 ms` `Floor`,
`8.569–10.164 ms` `Rich`; `light+spec` `0.611–1.130 ms` on metallic lead roof tables and `96 m`
*flèche*). Diagnostic Phase 6 `r_full = 18, r_lod = 24` readings (`forest`, `fleche`, `skyline`,
`parvis`) also held `7.454–7.837 ms` `Floor` and `9.116–9.586 ms` `Rich` (`<= 16.6 ms`) before
default `RESIDENCY_FULL` was restored to `(32, 34)` (`RESIDENCY_PORTABLE = (16, 24)`).

## Volumetric clouds, cirrus and `512^2` Beer Shadow Map (Plan 0187, ADR-0030, 2026-12-27)

2-pair interleaved ABBA (`A = --clouds off`, `B = --clouds medium` Floor / `--clouds high` Rich,
`49ae2a1d8`, Plan 0187 Phase 5) on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS uncapped, NVIDIA GeForce
RTX 3080 Laptop GPU 8 GB, driver `615.78.08`, `1755 MHz P0`, `1920x1080` output from `960x540`
internal FSR 2 scale 2, `--source ruins --shot lake --time 09:30 --frames 180` + 30-frame P0
warmup via `batch-lib.sh`, exclusive perf lock, 1-min load `7.92–9.67` loaded: indicative;
[`docs/plans/logs/0187.md`](../plans/done/logs/0187.md)):

| cell | profile | `cloud sky` (ms) | `cloud bsm` (ms) | `cloud march` (ms) | `cloud recon` (ms) | clouds sum (ms) | `gpu frame` med30 (ms) | `frame targets` (B) |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| `floor-off-1` | Floor (`Off`) | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 9.769 | 595,999,124 |
| `floor-on-1` | Floor (`Medium`) | 0.049 | 0.094 | 0.125 | 0.071 | **0.339** | **10.157** | 614,694,108 |
| `floor-on-2` | Floor (`Medium`) | 0.049 | 0.094 | 0.125 | 0.071 | **0.339** | **10.234** | 614,694,108 |
| `floor-off-2` | Floor (`Off`) | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 9.740 | 595,999,124 |
| `rich-off-1` | Rich (`Off`) | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 11.974 | 613,786,004 |
| `rich-on-1` | Rich (`High`) | 0.049 | 0.094 | 0.158 | 0.071 | **0.372** | **12.397** | 632,480,988 |
| `rich-on-2` | Rich (`High`) | 0.049 | 0.093 | 0.158 | 0.071 | **0.371** | **12.393** | 632,480,988 |
| `rich-off-2` | Rich (`Off`) | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 11.976 | 613,786,004 |

All four cloud compute passes (`cloud_sky + cloud_bsm + cloud_march + cloud_reconstruct`) total
**`0.339 ms`** on `Floor` (`<= 1.10 ms` bar **met**, 3.2x headroom) and **`0.371–0.372 ms`** on
`Rich` (`<= 1.6 ms` estimate **met**), adding `+0.39–0.49 ms` total `gpu frame` on `Floor`
(`10.157–10.234 ms <= 16.6 ms`) and `+0.420 ms` on `Rich` (`12.393–12.397 ms <= 16.6 ms`).

## Tree habits, broadleaf scaffolds, analytical far palms and `Tab::Specimens` ([Plan 0199](../plans/done/0199-tree-habits-broadleaf-scaffolds-and-specimens-inspector.md), [ADR-0141](../adrs/0141-shared-flora-recipe-crate-habit-transforms-and-protocol-driven-specimens-inspector.md), 2026-12-27)

Settled RTX 3080 Laptop `Floor` `1920x1080` (`960x540` internal FSR 2 scale 2, commit `bc7c5a8d3`,
`--settle-far --frames 120 --profiler-dump` + 30-frame P0 warmup via `batch-lib.sh`, unbroken
`exclusive` perf lock, ROG Zephyrus G15 GA503QS, AMD Ryzen 9 5900HS uncapped `83–96 C`, NVIDIA
GeForce RTX 3080 Laptop GPU 8 GB, driver `615.78.08`, 1-min load `6.88–11.66`, loaded: indicative;
[`docs/plans/logs/0199.md`](../plans/done/logs/0199.md)):

| cell (`Floor` `1920x1080`) | binary | `far raster` (ms) | `hit` (ms) | `far + hit` (ms) | `light` (ms) | `egui` GPU p50 / p99 (ms) | `gpu frame` / `march GPU` p50 (ms) | `frame CPU` p50 (ms) | `far levels` live (MiB) |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `outdoor 08:00` | `flythrough` | 1.207 | 1.069 | **2.276** (met `<= 3.0`) | 1.018 | — | **10.840** / **10.857** (met) | 2.693 | 232 |
| `beach shore 12:00` | `flythrough` | 0.635 | 2.706 | 3.341 (`-0.010` vs 0183) | 1.223 | — | **13.705** / **13.787** (met) | 3.426 | 160 |
| `outdoor 08:00` (`Tab::Specimens` closed) | `svet-editor` | 1.137 | 1.002 | **2.139** (met `<= 3.0`) | 0.943 | **0.040** / 0.053 (met `< +0.3`) | **10.170** / **10.175** (met) | 2.113 | 232 |
| `specimens` (isolated stage) | `flythrough` | 0.096 | 0.798 | **0.894** (met `<= 3.0`) | 0.966 | — | **6.749** / **6.750** (met) | 1.392 | 93 |
| `specimens` (`Tab::Specimens` open) | `svet-editor` | 0.095 | 0.754 | **0.849** (met `<= 3.0`) | 0.914 | **0.040** / 0.041 (met `< +0.3`) | **6.459** / **6.467** (met) | 1.314 | 93 |

Multi-leader broadleaf scaffolds, horizontal foliage plates and seven ecological `Habit`s keep
`outdoor 08:00` `far raster + hit` at **`2.276 ms`** (`<= 3.0 ms` met, `+0.074 ms` vs Plan 0188's
`2.202 ms`) and `far levels` live at **`232 MiB`** (down from Plan 0188's `241 MiB`); analytical
`L1..L3` coconut-palm `FarCopy` prefabs keep `beach shore` `far levels` live at **`160 MiB`** (down
from Plan 0183's `166 MiB`) and `far + hit` at **`3.341 ms`** (`-0.010 ms` vs Plan 0183); and
`svet-editor` holds **`0.040 ms`** `egui` GPU p50 both with `Tab::Specimens` closed and open
(`+0.000 ms` open-tab GPU overhead, `< +0.3 ms` met).

## Cosmetic weather: `FallMap`, rain, snow, splashes and haze (Plan 0036, ADR-0031, 2026-12-27)

2-pair interleaved ABBA (`A = --weather clear`, `B = --weather medium --weather storm` Floor /
`--weather high --weather storm` Rich, plus `--weather snow` for the `27`-count slope gradient and
`--weather off` identity, `fd8dbfd65`, Plan 0036 Phase 5) on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS
uncapped, NVIDIA GeForce RTX 3080 Laptop GPU 8 GB, driver `615.78.08`, `1740 MHz P0`, `1920x1080`
output from `960x540` internal FSR 2 scale 2, `--source ruins --shot lake --time 09:30 --frames
180` + 30-frame P0 warmup via `batch-lib.sh`, exclusive perf lock, 1-min load `13.13–23.72` Floor /
`6.56–10.79` Rich loaded: indicative; [`docs/plans/logs/0036.md`](../plans/done/logs/0036.md)):

| cell | profile | `fall map` med30 / p50 (ms) | `composite` (ms) | `precip` (ms) | weather delta (ms) | `gpu frame` med30 (ms) | `frame targets` (B) |
|---|---|---:|---:|---:|---:|---:|---:|
| `floor-clear-1` | Floor (`Clear`) | 0.000 / 0.000 | 0.332 | 0.000 | 0.000 | 12.005 | 614,694,108 |
| `floor-storm-1` | Floor (`Medium`, storm) | 0.000 / 0.320 | 0.435 | 0.016 | **+0.119** (settled) | **12.125** | 631,995,612 |
| `floor-storm-2` | Floor (`Medium`, storm) | 0.286 / 0.342 | 0.360 | 0.015 | **+0.378** (streaming) | **10.704** | 631,995,612 |
| `floor-clear-2` | Floor (`Clear`) | 0.000 / 0.000 | 0.283 | 0.000 | 0.000 | 10.312 | 614,694,108 |
| `floor-snow` | Floor (`Medium`, snow) | 0.000 / 0.286 | 0.410 | 0.007 | **+0.134** (`27`-grad) | **10.546** | 631,995,612 |
| `floor-off` | Floor (`Off`) | 0.000 / 0.000 | 0.282 | 0.000 | 0.000 | 10.353 | 614,694,108 |
| `rich-clear-1` | Rich (`Clear`) | 0.000 / 0.000 | 0.285 | 0.000 | 0.000 | 12.551 | 632,480,988 |
| `rich-storm-1` | Rich (`High`, storm) | 0.000 / 0.000 | 0.372 | 0.018 | **+0.105** (settled) | **12.715** | 649,782,492 |
| `rich-storm-2` | Rich (`High`, storm) | 0.000 / 0.000 | 0.373 | 0.018 | **+0.106** (settled) | **12.723** | 649,782,492 |
| `rich-clear-2` | Rich (`Clear`) | 0.000 / 0.000 | 0.285 | 0.000 | 0.000 | 12.544 | 632,480,988 |
| `rich-snow` | Rich (`High`, snow) | 0.000 / 0.000 | 0.412 | 0.008 | **+0.135** (`27`-grad) | **12.705** | 649,782,492 |

On `Floor` 1080p storm, `fall_map` runs `0.000 ms` once settled (`0.286–0.342 ms` during active
dirty-tile streaming), `precip` runs `0.015–0.016 ms` (`0.018 ms` `Rich`, `0.007–0.008 ms` snow),
and `composite` weather terms add `+0.077..+0.103 ms` (`+0.087–0.088 ms` `Rich`; `+0.127 ms` snow
`27`-count slope gradient): total `Floor` storm delta holds **`0.093–0.119 ms`** settled
(**`0.378 ms`** while streaming dirty tiles, `<= 0.80 ms` bar **met**, 2.1–6.7x headroom), and total
`gpu frame` holds **`10.704–12.125 ms`** `Floor` / **`12.715–12.723 ms`** `Rich` (`<= 16.6 ms`
**met**).

## Undergrowth, boulders, driftwood and Vvardenfell `FungalGrove` ([Plan 0200](../plans/done/0200-undergrowth-boulders-driftwood-and-fungal-biomes.md), [ADR-0141](../adrs/0141-shared-flora-recipe-crate-habit-transforms-and-protocol-driven-specimens-inspector.md), 2026-12-27)

Settled RTX 3080 Laptop `Floor` and `Rich` `1920x1080` (`960x540` internal FSR 2 scale 2,
`--settle-far --frames 120 --profiler-dump` + 30-frame P0 warmup via `batch-lib.sh`, commit
`43e718cdb`, unbroken `exclusive` perf lock, ROG Zephyrus G15 GA503QS, AMD Ryzen 9 5900HS uncapped
`84–90 C`, NVIDIA GeForce RTX 3080 Laptop GPU 8 GB, driver `615.78.08`, 1-min load `3.91–8.31`,
loaded: indicative; `live/p5-rtx/` & `live/p5-rtx-sizes/`, [`docs/plans/logs/0200.md`](../plans/done/logs/0200.md)):

| cell (`1920x1080`) | profile | `far raster` (ms) | `hit` (ms) | `far + hit` (ms) | `light` (ms) | `march GPU` p50 (ms) | `wall` p50 (ms) | `frame CPU` p50 (ms) | `mirror` / `far` live |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `outdoor 08:00` (`sizes`) | Floor | 1.128 | 1.005 | **2.133** (met `<= 3.0`) | 0.920 | **10.153** (met) | 13.953 | 2.949 | 349.4 MB / 230 MiB |
| `outdoor 08:00` (`sizes`) | Rich | 1.136 | 1.015 | 2.151 | 1.395 | **12.054** (met) | 15.626 | 2.832 | 349.4 MB / 230 MiB |
| `outdoor 08:00` (`biomes`) | Floor | 3.172 | 1.054 | 4.226 | 0.780 | **12.068** (met) | 15.465 | 2.700 | 375.4 MB / 573 MiB |
| `outdoor 08:00` (`biomes`) | Rich | 3.172 | 1.054 | 4.226 | 1.318 | **13.721** (met) | 17.242 | 2.709 | 375.4 MB / 573 MiB |
| `FungalGrove 00:00` (`biomes`) | Floor | 2.889 | 0.908 | 3.797 | 0.966 | **10.200** (met) | 13.577 | 2.588 | 388.9 MB / 573 MiB |
| `FungalGrove 00:00` (`biomes`) | Rich | 2.892 | 0.912 | 3.804 | 1.372 | **11.683** (met) | 15.007 | 2.622 | 388.9 MB / 573 MiB |
| `mountains lake 12:00` | Floor | 1.672 | 2.902 | 4.574 | 2.056 | **14.413** (met) | 17.388 | 2.116 | 225.8 MB / 494 MiB |
| `mountains lake 12:00` | Rich | 1.684 | 2.934 | 4.618 | 3.171 | 17.916 (a) | 20.948 | 2.203 | 225.8 MB / 494 MiB |
| `ruins lake 12:00` | Floor | 0.972 | 1.111 | **2.083** (met `<= 3.0`) | 1.363 | **9.741** (met) | 12.560 | 2.095 | 254.9 MB / 258 MiB |
| `ruins lake 12:00` | Rich | 0.986 | 1.127 | 2.113 | 1.980 | **11.425** (met) | 14.349 | 2.299 | 254.9 MB / 258 MiB |
| `beach shore 12:00` | Floor | 0.580 | 2.451 | 3.031 (`-0.310` vs 0199) | 1.116 | **12.756** (met) | 15.344 | 1.862 | 185.6 MB / 160 MiB |
| `beach shore 12:00` | Rich | 0.582 | 2.461 | 3.043 | 2.134 | **14.983** (met) | 17.621 | 1.903 | 185.6 MB / 160 MiB |

(a) `mountains lake` `Rich` (`17.916 ms`) sits `1.32 ms` above `16.6 ms` due to post-Plan-0166
temporal 3D froxels (`gpu:froxel scatter + depth + integrate = 2.736 ms`, Plan 0180) plus `Rich`
`FullTrace` glacial-lake water (`gpu:liquid = 3.012 ms`, Plans 0034/0184), not Plan 0200's
cushions/scree/driftwood (`gpu:far raster = 1.684 ms`, flat against Plan 0166). All `Floor`
scenes and all other `Rich` scenes (`outdoor`, `FungalGrove 00:00`, `ruins`, `beach`) meet
`<= 16.6 ms` with zero shader changes (`+0.00 ms`).

## Bounded streaming sync, 32-shard `ImagePool` and `64`-slot preemptible `JobLoop` ([Plan 0204](../plans/done/0204-bounded-streaming-sync-eviction-and-bake-slots.md), [ADR-0143](../adrs/0143-bounded-streaming-sync-evicting-image-pool-and-active-ring-bake-store.md), 2026-12-27)

Measured on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS, NVIDIA GeForce RTX 3080 Laptop GPU 8 GB,
Vulkan driver `615.78.08`, `--release --features profiler`, `1920x1080`, `perf-lock.sh exclusive`,
1-min load `2.21–11.23`, loaded: indicative; tip `51d7f471a` vs `main` base `5c7ca68ef`;
`live/p4-rtx/`, [`docs/plans/logs/0204.md`](../plans/done/logs/0204.md)):

- **Settled 1080p `Floor` / `Rich` GPU p50 (`--settled-start --frames 30`, tip `51d7f471a`):**
  - `notre-dame` (`5 cm`, `r_full = 32`): Floor **`9.48–11.20 ms`** (vs base `9.16–11.92 ms`), Rich **`11.36 ms`** (**met** `<= 16.6 ms`); `slotless_stops` **`264–268 -> 0`**; `far` p99 **`10.83–11.16 -> 6.21–6.35 ms`**.
  - `ruins`: Floor **`10.65 ms`**, Rich **`12.20 ms`** (**met** `<= 16.6 ms`); `slotless_stops = 0`.
  - `beach`: Floor **`14.35 ms`** (**met** `<= 16.6 ms`), Rich **`16.80 ms`** (`+0.20 ms` over 16.6 ms post-Wave-2 clouds/weather/flora).
  - `mountains`: Floor **`15.44 ms`** (**met** `<= 16.6 ms`), Rich **`19.10 ms`** (known post-Plan-0180/0187/0200 Rich froxels + clouds + liquid).
- **2-pair ABBA `96 m/s` turbo-flight + moving-sun (`--day-cycle --day-length 24`, Floor ABBA base `5c7ca68ef` vs tip `51d7f471a`, plus Rich tip):**
  - `notre-dame` (`5 cm`, base `--glide 1000` 300f vs tip `--glide 1920` 1800f): `alloc` p50 **`2.49–2.92 -> 0.02 ms`** (`146x`, p99 `3.23–3.72 ms`), `far` p99 **`18.25–47.50 -> 12.62–14.56 ms`** (`-59%`), `stream: request chunks` p50 `35.25 -> 3.04 ms`, `mirror sync: take image` p50 `6.60 -> 0.000 ms`, `slotless_stops = 0`; `ups` p50/p99 `43.2–44.2 / 79.9–88.6 ms` (base half-speed p99 `88.0–162.5 ms`, max `281.8 ms`; remaining `stream: take arrivals` `15.70 ms` + `mirror sync: pull` `12.09 ms` at `~1,600` arrivals/frame).
  - `mountains` (`--glide 960` 600f): `far` p99 **`26.95–39.08 -> 12.64–12.80 ms`** (`-61%`), `slotless_stops` **`52 -> 1–4`** (`-94%`), `ups` p50/p99 Floor `14.85–14.94 / 55.40–56.15 ms` (base `13.69–15.25 / 55.78–60.30 ms`), Rich `14.46–14.96 / 49.78–56.95 ms`.
  - `beach` (`--glide 960` 600f): `far` p99 **`20.41–22.57 -> 11.09–13.96 ms`** (`-42%`), `slotless_stops` **`55–56 -> 2–3`** (`-95%`), `ups` p50/p99 Floor `15.73–15.88 / 49.29–49.94 ms` (base `16.45–16.64 / 54.01–58.12 ms`), max `60.0–63.1 ms` (`0` frames `> 100 ms`).
  - `ruins` (`--glide 960` 600f): `far` p99 **`21.78–64.72 -> 14.02–15.12 ms`** (`-66%`), `slotless_stops` **`27 -> 0`**, `ups` p50/p99 Floor `20.53–20.69 / 64.80–66.77 ms` (base `21.40–22.69 / 57.91–67.93 ms`, max `158.42 ms`).
- **Tester `--path` Floor 1080p (`run.json`, base `5c7ca68ef` vs tip `51d7f471a`):**
  - `outdoor`: `GPU p50` **`10.68 ms`** (base `10.89`), `slotless_stops` **`92 -> 0`**, `ups` p50/p99 `0.02 / 18.69 ms` (`max 52.76 ms < 100 ms`, base `20.13`), `run.json` `sync_us` p99 **`14.68 ms`** (base `16.23`), `alloc_us` p99 `4.62 ms` (base `4.53`, bounded by `sync_budget_time = 6 ms`), `far_us` p99 **`6.12 ms`** (base `6.63`, max `10.19` vs `13.30`).
  - `ruins`: `GPU p50` **`11.10 ms`** (base `11.16`), `slotless_stops = 0`, `ups` p50/p99 `1.24 / 27.04 ms` (`max 72.12 ms < 100 ms`), `run.json` `sync_us` p99 **`17.87 ms`** (base `18.85`), `alloc_us` p99 `4.71 ms` (base `4.72`), `far_us` p99 **`6.31 ms`** (base `7.56`, p95 `3.82` vs `6.06` `-37%`, max `12.64` vs `21.42`).
- **Interactive owner window (`live/session1.log`, `51d7f471a`, `beach` `Rich` `18,186` frames):** `frame CPU` p50 **`2.259 ms`**, `update + poll + sync` p50 **`0.018 ms`**, `p99 27.349 ms`, `max 98.677 ms` (`0` frames `> 100 ms`).

## Tier 3 GPU micro-rubble (`"rubble step"` + `"rubble draw"`, [Plan 0196](../plans/done/0196-gpu-micro-rubble-litter-and-contact-events.md), [ADR-0138](../adrs/0138-post-upscale-instanced-wgsl-micro-rubble-over-a-sleeping-lru-ring-and-mirror-bitmasks.md), 2026-12-28)

Measured on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS, NVIDIA GeForce RTX 3080 Laptop GPU 8 GB,
Vulkan driver `615.78.08`, `--release`, `1920x1080` FSR 2 scale 2 `castle` `CastleShot::Gate`
courtyard, `perf-lock.sh exclusive`, quiet: 1-min load `3.06 -> 3.18`, GPU `1755 MHz P0`;
`cargo nextest run --release --no-capture -p flythrough --test gpu_rubble_scene --run-ignored only -E 'test(=reading::rtx_1080p_castle_abba_budget)'`;
[`docs/plans/logs/0196.md`](../plans/done/logs/0196.md)):

| profile (`1080p castle`) | state | `"rubble step"` (ms) | `"rubble draw"` (ms) | sum (ms) | total `march GPU` (ms) |
|---|---|---:|---:|---:|---:|
| `Floor` (2-pair ABBA) | Idle (`0` chips) | 0.0000 | 0.0000 | **0.0000** | 6.862–7.058 |
| `Floor` (baked `4.8x4.8 m` pile) | `65,536` sleeping | 0.0195–0.0196 | 0.4147 | **0.4342–0.4343** | 7.624–7.785 |
| `Floor` (2-pair ABBA `24x24 m` scatter) | `65,536` sleeping | 0.0689–0.0732 | 0.5622–0.5683 | **0.6311–0.6415** | **7.499–7.555** (met `<= 16.6`) |
| `Floor` (2-pair ABBA) | `4,096` burst + `61,440` sleeping | 0.0589–0.0708 | 0.5847–0.5929 | **0.6518–0.6555** | **7.423–7.638** (met `<= 16.6`) |
| `Rich` (2-pair ABBA) | Idle (`0` chips) | 0.0000 | 0.0000 | **0.0000** | 7.828–7.945 |
| `Rich` (2-pair ABBA `24x24 m` scatter) | `65,536` sleeping | 0.0690–0.0733 | 0.5601–0.5652 | **0.6291–0.6386** | **8.443–8.495** (met `<= 16.6`) |
| `Rich` (2-pair ABBA) | `4,096` burst + `61,440` sleeping | 0.0598–0.0709 | 0.5816–0.5898 | **0.6414–0.6607** | **8.519–8.541** (met `<= 16.6`) |

Notes: Early-Z depth seeding (`fs_depth_seed` logarithmic reverse-Z from `hit_pos.w`), indexed
24-vertex provoking-vertex face shading, coarse `hit_pos` occlusion culling, and conservative
`column_map` open-sky DDA reduced `"rubble draw"` from `2.14 ms` to `0.415–0.593 ms` for a full
`65,536`-chip ring. Total `march GPU` holds `7.42–7.64 ms` (`Floor`) and `8.44–8.54 ms` (`Rich`),
both well below `16.6 ms` with `> 8 ms` headroom (`"rubble step"` `0.0195–0.073 ms` well below
`0.20 ms`, while drawing all `65,536` 12-triangle boxes in-frustum sits ~`0.20–0.48 ms` above the
pre-implementation sub-pass estimate).

## Notre-Dame `5 cm` stained glass, bespoke sculptures and chandelier polish ([Plan 0179](../plans/done/0179-notre-dame-stained-glass-bespoke-sculptures-and-tour.md), [ADR-0132](../adrs/0132-pull-evaluated-5-cm-hybrid-cathedral-source-and-shared-prefabs.md), 2026-12-28)

Post-polish settled RTX 3080 Laptop `Floor` and `Rich` `1920x1080` (`960x540` internal FSR 2 scale 2,
`--source notre-dame --settle-far --census --frames 60`, `r_full = 32, r_lod = 34`, `b0e85f8c5`,
unbroken `exclusive` perf lock, ROG Zephyrus G15 GA503QS, AMD Ryzen 9 5900HS, NVIDIA GeForce RTX
3080 Laptop GPU 8 GB, P0 `1740–1755 MHz`, 1-min load `4.45–6.69`, loaded: indicative, `pool_full = 0`;
`live/p5-nfr/*/run.log`, [`docs/plans/logs/0179.md`](../plans/done/logs/0179.md)):

| cell (`1920x1080`) | profile | `hit` (ms) | `far` (ms) | `skyA` (ms) | `frox` (ms) | `light` (ms) | `den` (ms) | `comp+` (ms) | `gpu frame` (ms) | `wall` p50 (ms) | `frame CPU` p50 (ms) |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `parvis 15:00` | Floor | 1.182 | 0.282 | 2.434 | 2.029 | 1.334 | 0.924 | 1.632 | **10.732** (met) | 14.68 | 2.78 |
| `nave 12:00` | Floor | 1.285 | 0.210 | 2.653 | 1.468 | 1.877 | 2.259 | 1.608 | **12.307** (met) | 15.73 | 2.51 |
| `south-rose 12:00` | Floor | 1.483 | 0.109 | 3.522 | 2.032 | 1.134 | 1.739 | 1.646 | **12.356** (met) | 15.42 | 1.94 |
| `choir 22:00` | Floor | 0.962 | 0.164 | 3.305 | 1.388 | 1.680 | 2.254 | 1.621 | **12.388** (met) | 16.09 | 2.52 |
| `parvis 15:00` | Rich | 1.175 | 0.281 | 2.424 | 3.664 | 2.774 | 0.924 | 1.656 | **13.975** (met) | 17.87 | 2.56 |
| `nave 12:00` | Rich | 1.275 | 0.210 | 2.638 | 2.618 | 4.345 | 2.262 | 1.640 | **15.991** (met) | 19.41 | 2.52 |
| `south-rose 12:00` | Rich | 1.486 | 0.109 | 3.522 | 3.739 | 2.422 | 1.742 | 1.664 | **15.497** (met) | 19.02 | 2.45 |
| `choir 22:00` | Rich | 0.961 | 0.164 | 3.301 | 2.275 | 3.284 | 2.251 | 1.638 | **14.893** (met) | 18.54 | 2.47 |

All 8 settled `Floor` (`10.73–12.39 ms`) and `Rich` (`13.98–15.99 ms`) cells meet `<= 16.6 ms` with
came-bridged 5-tap stained-glass froxel shafts, exterior glass reflectance, and 8 fixed-slot `BOUNCE`
nave/choir chandelier lights active.

## Five-level far clipmap (`4.096 km` @ 10 cm, `2.048 km` @ 5 cm) and `MeshPool` eviction ([Plan 0201](../plans/done/0201-five-level-far-clipmap-and-mesh-pool-eviction.md), [ADR-0142](../adrs/0142-two-tier-far-horizon-five-clip-levels-and-toroidal-heightfield-skirt.md), 2026-12-28)

2-pair interleaved ABBA (`A = base 51d7f471a` runtime-identical to `main f1a39de76`, 3 clip levels;
`B = b6e97c2f2`, 5 clip levels with `r_clip = 17` on `L1..L4`, `22` on `L5`, and covered +
past-`far_limit` `MeshPool` eviction) on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS uncapped,
NVIDIA GeForce RTX 3080 Laptop GPU 8 GB, Vulkan driver `615.78.08`, `1920x1080` output from
`960x540` internal FSR 2 scale 2, `--settle-far --frames 120` via `batch-lib.sh`, `--profiler-dump`
on `mountains`/`ruins`/`outdoor` and PassTimer + `FarStats` on `notre-dame` to stay under the
3-lane `6G` cgroup cap, unbroken `exclusive` perf lock, 1-min load `2.48–14.16`, loaded: indicative;
`live/p4-abba/`, [`docs/plans/logs/0201.md`](../plans/done/logs/0201.md)):

| scene & profile (`1920x1080`) | base A1 / A2 `gpu` (ms) | tip B1 / B2 `gpu` (ms) | tip `far raster` (ms) | tip `hit` (ms) | tip `far + hit` (ms) | tip `sky aerial` (ms) | tip `light` (ms) | tip `liquid` (ms) | standing |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---|
| `outdoor 08:00` Floor | 11.306 / 11.287 | **10.440 / 10.441** (`-0.86`) | 1.112 / 1.112 | 1.002 / 1.002 | **2.114 / 2.114** | 2.349 / 2.349 | 1.017 / 1.016 | 0.000 / 0.000 | **met** (`<= 16.6`, `f+h <= 3.0`) |
| `outdoor 08:00` Rich | 13.326 / 13.315 | **12.448 / 12.457** (`-0.87`) | 1.108 / 1.111 | 1.001 / 1.001 | 2.109 / 2.112 | 2.348 / 2.363 | 1.476 / 1.482 | 0.000 / 0.000 | **met** (`<= 16.6`) |
| `ruins lake 12:00` Floor | 10.590 / 10.616 | **11.061 / 11.091** (`+0.47`) | 1.093 / 1.095 | 1.112 / 1.115 | **2.205 / 2.210** | 2.252 / 2.259 | 1.580 / 1.588 | 0.254 / 0.251 | **met** (`<= 16.6`, `f+h <= 3.0`) |
| `ruins lake 12:00` Rich | 12.278 / 12.324 | **12.845 / 12.853** (`+0.55`) | 1.108 / 1.102 | 1.126 / 1.126 | 2.234 / 2.228 | 2.268 / 2.274 | 2.157 / 2.157 | 0.358 / 0.354 | **met** (`<= 16.6`) |
| `notre-dame parvis` Floor | 9.846 / 9.473 | **9.710 / 9.748** (`+0.07`) | 0.259 / 0.260 | 1.100 / 1.108 | **1.359 / 1.368** | 2.452 / 2.456 | 0.819 / 0.824 | 0.136 / 0.137 | **met** (`<= 16.6`, `f+h <= 3.0`) |
| `notre-dame parvis` Rich | 11.288 / 11.490 | **11.598 / 11.619** (`+0.22`) | 0.259 / 0.263 | 1.100 / 1.107 | 1.359 / 1.370 | 2.454 / 2.455 | 1.145 / 1.152 | 0.226 / 0.228 | **met** (`<= 16.6`) |
| `mountains lake 12:00` Floor | 16.807 / 15.720 | 17.643 / **16.422** (`+0.77`) | 2.076 / 1.907 | 3.181 / 2.925 | 5.257 / 4.832 | 2.104 / 1.971 | 2.606 / 2.402 | 2.631 / 2.422 | **met** on cool pair 2 (`<= 16.6`; pair 1 at 96 C load 13–14) |
| `mountains lake 12:00` Rich | 19.469 / 19.425 | 20.466 / 20.406 (`+0.99`) | 1.900 / 1.917 | 2.949 / 2.936 | 4.849 / 4.853 | 1.977 / 1.969 | 3.687 / 3.661 | 3.610 / 3.584 | pre-existing over `16.6` on base (`19.45 ms`) |

## Toroidal heightfield far skirt to 20 km ([Plan 0202](../plans/done/0202-toroidal-heightfield-far-skirt-to-twenty-kilometres.md), [ADR-0142](../adrs/0142-two-tier-far-horizon-five-clip-levels-and-toroidal-heightfield-skirt.md), 2026-12-28)

2-pair interleaved ABBA (`A = base b6e97c2f2` Plan 0201 5-level clipmap without Tier 2 skirt;
`B = 1b27df8c9` Plan 0202 tip with 4-ring `320^2` toroidal heightfield skirt + cloud depth clipping) on ROG
Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS uncapped, NVIDIA GeForce RTX 3080 Laptop GPU 8 GB at
`1740 MHz` P0, Vulkan driver `615.78.08`, `1920x1080` output from `960x540` internal FSR 2 scale 2,
`--settle-far --frames 120 --profiler-dump` via `batch-lib.sh`, unbroken `exclusive` perf lock,
1-min load `5.20–18.72`, loaded: indicative; `live/p3-abba/`, [`docs/plans/logs/0202.md`](../plans/done/logs/0202.md)):

| scene & profile (`1920x1080`) | base A1 / A2 `gpu` (ms) | tip B1 / B2 `gpu` (ms) | tip `far skirt` (ms) | tip `cloud march` (ms) | tip `cloud recon` (ms) | tip `composite` (ms) | standing |
|---|---:|---:|---:|---:|---:|---:|---|
| `mountains lake 12:00` Floor | 18.833 (96 C) / 16.450 | 16.640 / **16.516** | **0.047 / 0.046** | 0.196 / 0.194 | 0.114 / 0.114 | 0.432 / 0.428 | **met** (`skirt < 0.30`, Floor `<= 16.6` on pair 2) |
| `mountains lake 12:00` Rich | 20.522 / 20.499 | 20.602 / 20.549 (`+0.065`) | **0.046 / 0.046** | 0.261 / 0.259 | 0.114 / 0.113 | 0.467 / 0.466 | **met** (`skirt < 0.30`; Rich pre-existing `> 16.6` on base) |
| `ruins lake 12:00` Floor | 11.104 / 11.037 | **11.126 / 11.144** (`+0.065`) | **0.046 / 0.046** | 0.136 / 0.136 | 0.112 / 0.112 | 0.451 / 0.451 | **met** (`skirt < 0.30`, `<= 16.6`) |
| `ruins lake 12:00` Rich | 12.889 / 12.934 | **13.046 / 12.997** (`+0.110`) | **0.046 / 0.046** | 0.170 / 0.169 | 0.114 / 0.113 | 0.462 / 0.460 | **met** (`skirt < 0.30`, `<= 16.6`) |
| `cave` Floor (indoor `None`) | 2.671 | **2.678** (`+0.007`) | **0.000** (`0` dispatches) | 0.000 | 0.000 | 0.197 | **met** (`0.000 ms`, `+0 B`) |

## Nepal Himalayas public-domain DEM world (`5.2 km` Khumbu relief + `20 km` skirt, [Plan 0203](../plans/done/0203-nepal-himalayas-public-domain-dem-world.md), [ADR-0142](../adrs/0142-two-tier-far-horizon-five-clip-levels-and-toroidal-heightfield-skirt.md), `f7849e913`, 2026-12-28)

Settled 1080p readings (2-pair ABBA on `tarn` and `amadablam` plus paired Floor/Rich on `glacier`
and `summit`) on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS uncapped, NVIDIA GeForce RTX 3080
Laptop GPU 8 GB at `1740–1755 MHz` P0, Vulkan driver `615.78.08`, `1920x1080` output from `960x540`
internal FSR 2 scale 2, `--source nepal --time 14:00 --settle-far --frames 180 --profiler-dump`
via `batch-lib.sh`, `perf-lock.sh exclusive`, 1-min load `4.10–7.33`, loaded: indicative;
`live/p4-rtx-abba/`, [`docs/plans/logs/0203.md`](../plans/done/logs/0203.md)):

| shot & profile (`1920x1080`) | `gpu frame` (ms) | wall p50 (ms) | `far raster` (ms) | `hit` (ms) | `far skirt` (ms) | `light` (ms) | `liquid` (ms) | `sky aerial` (ms) | `froxel scatter` (ms) | standing |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|
| `tarn` Floor (pair 1 / 2) | **11.170 / 10.681** | 14.481 / 13.504 | 1.028 / 0.972 | 0.979 / 0.925 | 0.681 / 0.649 | 1.006 / 0.962 | 1.201 / 1.138 | 2.017 / 1.909 | 1.111 / 1.047 | **met** `<= 16.6` (skirt note below) |
| `tarn` Rich (pair 1 / 2) | **12.764 / 12.898** | 15.717 / 15.858 | 0.968 / 0.983 | 0.930 / 0.942 | 0.649 / 0.653 | 1.271 / 1.292 | 1.541 / 1.555 | 1.937 / 1.975 | 2.255 / 2.291 | **met** `<= 16.6` |
| `amadablam` Floor (pair 1 / 2) | **9.890 / 9.807** | 12.820 / 12.983 | 0.999 / 1.008 | 0.746 / 0.743 | 0.643 / 0.638 | 0.920 / 0.909 | 0.039 / 0.039 | 2.376 / 2.351 | 1.066 / 1.050 | **met** `<= 16.6` |
| `amadablam` Rich (pair 1 / 2) | **11.171 / 11.262** | 13.965 / 14.010 | 0.998 / 1.016 | 0.742 / 0.750 | 0.636 / 0.646 | 0.995 / 1.001 | 0.039 / 0.039 | 2.363 / 2.380 | 2.279 / 2.302 | **met** `<= 16.6` |
| `glacier` Floor | **10.743** | 13.976 | 1.079 | 0.825 | 0.422 | 1.495 | 0.039 | 2.405 | 1.055 | **met** `<= 16.6` |
| `glacier` Rich | **12.677** | 16.050 | 1.100 | 0.840 | 0.425 | 1.990 | 0.039 | 2.441 | 2.318 | **met** `<= 16.6` |
| `summit` Floor | **7.541** | 10.025 | 0.343 | 0.472 | 0.738 | 0.351 | 0.000 | 1.764 | 1.069 | **met** `<= 16.6` |
| `summit` Rich | **8.840** | 11.551 | 0.343 | 0.469 | 0.736 | 0.362 | 0.000 | 1.755 | 2.330 | **met** `<= 16.6` |

Note on `gpu:far skirt` (`0.422–0.738 ms` vs Plan 0202's `0.046 ms` on `mountains`/`ruins`): on `nepal`'s
`5.2 km` relief (`max_z = 48,000` vs `cam_z = 2,900` -> `dz_top = 45,100` voxels), `far_skirt.wgsl`'s
single global `max_z` early-skip cone reads `max_sin = 0.75` (`48.5 deg`), so open sky rays below
`48.5 deg` march `4..20 km` before missing. All Floor and Rich frames remain `3.7–9.1 ms` below `16.6 ms`;
per-sector horizon-angle culling in `far_skirt.wgsl` is logged as a Plan 0203 / Plan 0202 follow-up.

## Weather 2: moving storm fronts, 3D forked lightning and subterranean zones ([Plan 0182](../plans/done/0182-storm-fronts-forked-lightning-cave-weather-and-audio.md), [ADR-0134](../adrs/0134-moving-storm-fronts-forked-lightning-weather-zones-and-procedural-storm-audio.md), 2026-12-28)

2-pair interleaved ABBA (`A = --weather clear`, `B = --weather front`) on `ruins lake 09:30` plus
an active 3D forked-bolt capture (`ruins canyon 09:30 --weather front --frames 1045
--profiler-freeze-at 1040`, Strike 1 contact `t = 0.0 s`) on ROG Zephyrus G15 GA503QS (AMD Ryzen 9
5900HS uncapped, NVIDIA GeForce RTX 3080 Laptop GPU 8 GB, driver `615.78.08`, `1740 MHz P0`,
`1920x1080` output from `960x540` internal FSR 2 scale 2, `batch-lib.sh` unbroken `exclusive` perf
lock + 30-frame P0 warmup, 1-min load `7.62–9.38` loaded: indicative; `live/p5-rtx/`,
[`docs/plans/logs/0182.md`](../plans/done/logs/0182.md)):

| cell (`1920x1080`) | profile | `cloud sky` (ms) | `cloud march` (ms) | `composite` (ms) | `lightning` med / peak (ms) | `precip` (ms) | `gpu frame` med30 (ms) | `frame targets` (B) |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| `floor-clear-1` | Floor (`Clear`) | 0.047 | 0.129 | 0.242 | 0.000 / 0.000 | 0.000 | 10.585 | 614,694,108 |
| `floor-front-1` | Floor (`Front`, curtain/bow) | 0.057 | 0.182 | 0.280 | 0.000 / 0.000 | 0.000 | **10.409** (met) | 614,694,108 |
| `floor-front-2` | Floor (`Front`, curtain/bow) | 0.056 | 0.181 | 0.278 | 0.000 / 0.000 | 0.000 | **10.319** (met) | 614,694,108 |
| `floor-clear-2` | Floor (`Clear`) | 0.048 | 0.131 | 0.239 | 0.000 / 0.000 | 0.000 | 10.079 | 614,694,108 |
| `floor-bolt` (`canyon`) | Floor (`Front`, active bolt) | 0.057 | 0.181 | 0.344 | 0.000 / **0.006** | 0.016 | **11.910** (met) | 637,083,212 |
| `rich-clear-1` | Rich (`Clear`) | 0.048 | 0.162 | 0.244 | 0.000 / 0.000 | 0.000 | 12.990 | 632,480,988 |
| `rich-front-1` | Rich (`Front`, curtain/bow) | 0.057 | 0.237 | 0.282 | 0.000 / 0.000 | 0.000 | **13.232** (met) | 632,480,988 |

Distant rain curtains + antisolar rainbow + storm-cloud belly tint add **`+0.098..+0.102 ms`** on
`Floor` (`+0.122 ms` on `Rich`, well under `<= 0.20 ms`). Active 3D forked lightning (`lightning.wgsl`)
peaks at **`0.006 ms`** (`0.004 ms` p99, `0.000 ms` between strikes, `<= 0.25 ms` met), giving a
combined curtain/bow + cloud-pocket + active bolt + composite flash delta of **`+0.16–0.17 ms`**
(**met** `<= 0.45 ms`, 2.6x under budget) with total `gpu frame` **`10.32–11.91 ms`** `Floor` and
**`13.23 ms`** `Rich` (**met** `<= 16.6 ms`).

## LRO moon albedo, crater relief and disc exposure ([Plan 0209](../plans/done/0209-lro-moon-albedo-relief-and-disc-exposure.md), [ADR-0148](../adrs/0148-mipmapped-orthographic-moon-hemisphere-in-night-data-and-decoupled-disc-radiance.md), 2026-12-29)

2-pair interleaved ABBA (`A = main b654498eb`, `B = b764a93a2` Phase 2 tip) on `ruins --shot lake
--time 00:00` (`--settled-start --frames 120 --lamp off --profiler-dump`) plus untimed VRAM checks
on `cave` and `ruins lake 12:00`, ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS uncapped, NVIDIA
GeForce RTX 3080 Laptop GPU 8 GB, driver `615.78.08`, `1755 MHz P0` across all 8 timed cells,
`1920x1080` output from `960x540` internal FSR 2 scale 2, `batch-lib.sh` unbroken `exclusive` perf
lock + 30-frame P0 warmup, 1-min load `8.03–17.74` loaded: indicative; `live/p2-abba/`,
[`docs/plans/logs/0209.md`](../plans/done/logs/0209.md)):

| cell (`1920x1080`, `ruins lake 00:00`) | profile | `liquid` (ms) | `composite` (ms) | `gpu frame` med30 (ms) | `frame targets` (B) |
|---|---|---:|---:|---:|---:|
| `floor-a1` / `floor-a2` (base `b654498eb`) | Floor | 0.445 / 0.445 | 0.312 / 0.310 | 12.366 / 12.311 | 619,012,560 |
| `floor-b1` / `floor-b2` (`b764a93a2`) | Floor | 0.442 / 0.438 | **0.316 / 0.315** (`+0.0045`) | **12.453 / 12.364** (met) | 619,187,168 (`+174,608`) |
| `rich-a1` / `rich-a2` (base `b654498eb`) | Rich | 0.510 / 0.525 | 0.306 / 0.313 | 13.953 / 14.301 | 636,799,440 |
| `rich-b1` / `rich-b2` (`b764a93a2`) | Rich | 0.535 / 0.539 | **0.318 / 0.320** (`+0.0095`) | **14.448 / 14.476** (met) | 636,974,048 (`+174,608`) |

`composite` delta reads **`+0.0045 ms`** on `Floor` and **`+0.0095 ms`** on `Rich` (**met**
`<= +0.05 ms`), settled `gpu frame` holds **`12.36–12.45 ms`** `Floor` and **`14.45–14.48 ms`**
`Rich` (**met** `<= 16.6 ms`), and `cave` (`551,931,892 B`) and `ruins lake 12:00`
(`618,841,308 B`) hold **`+0 B`** exact.

## Volumetric fire plumes, voxel flames and drifting smoke ([Plan 0181](../plans/done/0181-volumetric-fire-plumes-and-editor-media-placement.md), [ADR-0133](../adrs/0133-local-participating-media-use-a-temporal-world-meter-froxel-volume-with-bounded-game-writable-emitters.md), 2026-12-29)

2-pair interleaved ABBA (`A = main e993b8d3`, `0` thermal media; `B = 4fcf740d3` Plan 0181 Phase 7, `14`
simultaneous active fire plumes: `10` `CourtyardBrazier` + `4` `GateTorch` with coupled flickering
lights) on `--source outdoor --castle --castle-shot approach --time 20:30 --settled-start --frames
120 --profiler-dump`, ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS uncapped, NVIDIA GeForce RTX
3080 Laptop GPU 8 GB, driver `615.78.08`, `1740 MHz P0` across all 8 timed cells, `1920x1080`
output from `960x540` internal FSR 2 scale 2, `batch-lib.sh` unbroken `exclusive` perf lock +
30-frame P0 warmup, 1-min load `6.22–19.60` loaded: indicative; `live/phase7-abba/`,
[`docs/plans/logs/0181.md`](../plans/done/logs/0181.md)):

| cell (`1920x1080`, `castle approach 20:30`) | profile | `froxel scatter` (ms) | `thermal draw` (ms) | `froxel + thermal` (ms) | `gpu frame` med30 (ms) | `wall` p50 (ms) | `frame targets` (B) |
|---|---|---:|---:|---:|---:|---:|---:|
| `floor-a1` / `floor-a2` (base `e993b8d3`) | Floor | 1.091 / 1.096 | 0.000 / 0.000 | 1.091 / 1.096 | 11.001 / 10.978 | 14.520 / 14.703 | 596,306,912 |
| `floor-b1` / `floor-b2` (`Plan 0181`, `14` plumes) | Floor | 1.423 / 1.384 (`+0.310`) | 0.119 / 0.117 | **1.542 / 1.501** (`+0.428`) | **14.178 / 13.887** (met) | 17.923 / 17.682 | 605,469,712 |
| `rich-a1` / `rich-a2` (base `e993b8d3`) | Rich | 2.167 / 2.164 | 0.000 / 0.000 | 2.167 / 2.164 | 12.168 / 12.185 | 15.933 / 15.674 | 614,093,792 |
| `rich-b1` / `rich-b2` (`Plan 0181`, `14` plumes) | Rich | 2.757 / 2.757 (`+0.592`) | 0.117 / 0.117 | **2.874 / 2.874** (`+0.709`) | **15.484 / 15.371** (met) | 19.077 / 19.223 | 623,256,592 |

For all **`14` simultaneous active fire plumes** in castle `approach`, `froxel_scatter +
thermal_draw` adds **`+0.428 ms`** on `Floor` (`+0.310` + `+0.118`, `0.031 ms/plume`) and
**`+0.709 ms`** on `Rich` (`+0.592` + `+0.117`, `0.051 ms/plume`), scaling to **`~+0.245 ms`
`Floor` / `~+0.405 ms` `Rich`** for `8` simultaneous plumes (**met** `<= +0.35 / +0.55 ms`).
Settled `gpu frame` stays under `16.6 ms` on both profiles (**`13.89–14.18 ms`** `Floor`,
**`15.37–15.48 ms`** `Rich`; the remaining `+2.5 ms` total frame delta vs `e993b8d3` is `gpu:light`
`+1.14 ms`, `atrous` `+0.69 ms`, and `probes + gather` `+0.52 ms` from activating `14` analytic
`Light::BOUNCE` point lights where `e993b8d3` had `0`). Persistent vertex/particle buffers are
**`+0 B`**; the `+9,162,800 B` `frame targets` delta breaks down identically to `+4,147,200 B`
(`3.96 MiB`) for `RubbleState`'s shared lazy `1920x1080 Depth16Unorm` z-buffer (`+0 B` when rubble
is active or fire is absent) plus `+5,015,600 B` (`4.78 MiB`) for `ProbeVolume` lazily activated by
brazier `Light::BOUNCE`.

## Water 1.5: coastal surf foam, beach swash, caustics and submerged sun shafts ([Plan 0207](../plans/done/0207-coastal-surf-foam-caustics-and-underwater-shafts.md), [ADR-0146](../adrs/0146-stateless-inline-ocean-surf-foam-beach-swash-caustics-and-underwater-shafts.md), 2026-12-29)

2-pair interleaved ABBA (`A = main 8777576e5`, `B = 05148cffb`) on `beach shore`, `ruins lake`,
submerged `beach reef` and submerged `ruins lake` (`--eye 1448.0,1406.0,-685.0,0.0,20.0`, all at
`--time 12:00 --settle-far --frames 120 --profiler-dump`) plus untimed dry `cave` VRAM identity,
ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS uncapped, NVIDIA GeForce RTX 3080 Laptop GPU 8 GB,
driver `615.78.08`, `1740 MHz P0` across all 32 timed cells, `1920x1080` output from `960x540`
internal FSR 2 scale 2, `batch-lib.sh` unbroken `exclusive` perf lock + 30-frame P0 warmup,
1-min load `6.58–11.94` loaded: indicative; `live/p5-abba/`,
[`docs/plans/logs/0207.md`](../plans/done/logs/0207.md)):

| cell (`1920x1080`, `12:00`) | profile | `hit` A / B (ms) | `liquid` A / B (ms) | `hit + liquid` Δ (ms) | `march GPU p50` B1 / B2 (ms) | `frame targets` (B) |
|---|---|---:|---:|---:|---:|---:|
| `beach shore` (open sea, `foam=1`) | Floor | 2.494 / 2.538 | 2.719 / **2.488** | **-0.187** | **14.971 / 14.624** (met) | 618,841,308 (`+0`) |
| `beach shore` (open sea, `foam=1`) | Rich | 2.498 / 2.580 | 3.055 / **2.870** | **-0.103** | 17.605 / 18.030 (base 17.52/17.84) | 636,628,188 (`+0`) |
| `ruins lake` (inland, `foam=0`) | Floor | 1.144 / 1.146 | 0.324 / **0.301** | **-0.021** | **12.042 / 11.975** (met) | 618,841,308 (`+0`) |
| `ruins lake` (inland, `foam=0`) | Rich | 1.180 / 1.166 | 0.443 / **0.416** | **-0.041** | **14.275 / 13.990** (met) | 636,628,188 (`+0`) |
| `beach reef` (submerged, `4`/`6`-tap) | Floor | 1.622 / 1.548 | 1.116 / **1.142** | **-0.048** | **11.068 / 11.003** (met) | 618,841,308 (`+0`) |
| `beach reef` (submerged, `4`/`6`-tap) | Rich | 1.635 / 1.551 | 2.131 / **2.163** | **-0.052** | **13.538 / 13.483** (met) | 636,628,188 (`+0`) |
| `ruins sub` (submerged, `4`/`6`-tap) | Floor | 1.818 / 1.823 | 0.449 / **0.566** | **+0.122** | **13.876 / 13.833** (met) | 618,841,308 (`+0`) |
| `ruins sub` (submerged, `4`/`6`-tap) | Rich | 1.815 / 1.845 | 1.116 / **1.277** | **+0.191** | 18.047 / 18.014 (base 17.45/17.50) | 636,628,188 (`+0`) |

All `Floor` cells (above-water and submerged) hold `march GPU p50 <= 14.97 ms` (**met `<= 16.6 ms`**);
above-water `beach shore` and `ruins lake` are **`-0.021..-0.187 ms` net faster** in `hit + liquid`
thanks to retiring `WaterReflection::Off` and keeping foam/caustic temporaries disjoint from
`liquid_trace_world_hit`; submerged `4`/`6`-tap shafts add **`+0.026..+0.117 ms`** `Floor` and
**`+0.032..+0.161 ms`** `Rich` in `gpu:liquid`; dry `cave` (`551,931,892 B`) and every wet cell hold
**`+0 B` exact** VRAM.

## Sub-voxel meadow grass, wildflowers, gust wind and entity bending ([Plan 0127](../plans/done/0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md), [ADR-0129](../adrs/0129-near-camera-sub-voxel-vegetation-is-a-cosmetic-toroidal-gpu-sub-brick-pool-marched-with-ray-shear-wind.md), 2026-12-29)

2-pair interleaved ABBA (`A = --grass off`, `B = --grass on` at locked defaults: `2.5 cm` `4x`,
`R = 32.0 m`, `[26.0, 32.0 m]` taper, `Wind { direction_deg: 35.0, strength: 3.0, gust_scale_m:
14.0, gust_speed: 3.5 }`, `PUSH_RECOVERY_S = 2.2 s`) on `outdoor --spawn meadow --woods biomes
--time 15:30` plus `ruins` (`Floor` & `Rich`) and `cave` `+0 B` control (`--settled-start
--frames 150 --render 1920x1080 --profiler-dump`, built over `b8095820f`), ROG Zephyrus G15
GA503QS (AMD Ryzen 9 5900HS uncapped, NVIDIA GeForce RTX 3080 Laptop GPU 8 GB, driver `615.78.08`,
`1740 MHz P0`, `1920x1080` output from `960x540` internal FSR 2 scale 2, `batch-lib.sh` unbroken
`exclusive` perf lock + 30-frame P0 warmup, 1-min load `7.87–9.35` loaded: indicative;
`live/p6-abba/`, [`docs/plans/logs/0127.md`](../plans/done/logs/0127.md)):

| cell (`1920x1080`) | profile | `hit` (ms) | `far raster` (ms) | `subvoxel fill` (ms) | `atrous` (ms) | `fsr2 input` (ms) | `gpu frame` med30 (ms) | `march GPU` p50 (ms) |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| `meadow` `off` (pair 1 / 2) | Floor | 1.006 / 1.004 | 1.589 / 1.586 | 0.000 | 0.267 / 0.267 | 0.062 / 0.062 | 12.227 / 12.192 | 12.239 / 12.294 |
| `meadow` `on` (pair 1 / 2) | Floor | **1.775 / 1.777** (`+0.771`) | 1.608 / 1.620 | **0.000** | 0.267 / 0.268 | 0.063 / 0.064 | **13.151 / 13.271** (met) | **13.125 / 13.006** |
| `meadow` `off` (pair 1 / 2) | Rich | 1.039 / 1.049 | 1.646 / 1.665 | 0.000 | 0.269 / 0.268 | 0.062 / 0.063 | 14.626 / 14.695 | 14.365 / 14.276 |
| `meadow` `on` (pair 1 / 2) | Rich | **1.826 / 1.805** (`+0.772`) | 1.672 / 1.631 | **0.000** | 0.268 / 0.290 | 0.063 / 0.067 | **15.552 / 15.511** (met) | **15.119 / 15.367** |
| `ruins` `off` / `on` | Floor | 1.146 / **1.634** (`+0.488`) | 1.054 / 1.066 | **0.000** | 0.273 / 0.273 | 0.084 / 0.084 | 12.140 / **12.662** (met) | 12.017 / **12.549** |
| `ruins` `off` / `on` | Rich | 1.178 / **1.675** (`+0.497`) | 1.085 / 1.089 | **0.000** | 0.274 / 0.274 | 0.084 / 0.084 | 14.316 / **14.889** (met) | 14.184 / **14.631** |
| `cave` `on` (no grass mats) | Floor | **0.534** | 0.000 | **0.000** | 0.275 | 0.062 | **2.687** (met) | **2.683** |

At locked defaults (`R = 32.0 m`, `wind = 3.0`), inline `2.5 cm` bitmask DDA + wind ray shear adds
**`+0.771 ms`** (`Floor`) / **`+0.772 ms`** (`Rich`) in `gpu:hit` on grazing meadow hills and
**`+0.488 ms`** / **`+0.497 ms`** on `ruins` (`far raster + hit` **`2.700 ms <= 3.0 ms`** met on
`ruins`; `3.390 ms` on `meadow` with `far raster 1.614 ms`), `0.000 ms` steady-state `subvoxel
fill`, `0.000 ms` `atrous` delta (host-face `+Z` `bake::Store` anchoring), and `+0.001 ms` `fsr2
input`. All settled `Floor` (`12.66–13.27 ms`) and `Rich` (`14.89–15.55 ms`) frames hold **met
`<= 16.6 ms`**.

## Endless crystal cave emitter stress and hue-keeping tone map ([Plan 0167](../plans/done/0167-endless-crystal-cave-and-hue-keeping-tone-map.md), 2026-12-29)

Release build (`--features profiler`, tree over `df56f8821` with paired whole glowing + whole
translucent Naica crystals and locked `tone_map_hue_keeping`), ROG Zephyrus G15 GA503QS (AMD
Ryzen 9 5900HS uncapped, NVIDIA GeForce RTX 3080 Laptop GPU 8 GB, driver `615.78.08`, `1740 MHz
P0`, `1920x1080` output from `960x540` internal FSR 2 scale 2, `batch-lib.sh` unbroken
`exclusive` perf lock + 30-frame P0 warmup, 1-min load `7.86–14.53` loaded: indicative;
`live/p6-rtx-nfr/`, [`docs/plans/logs/0167.md`](../plans/done/logs/0167.md)):

- **7-hue emitter stress (`--source crystals --path crystals --path-mode tour --bake-thread on
  --frames 900`, Floor):** `light demand` p50/p99 `2,380,128 / 2,535,655`, `light place` p50/p99
  **`0.545 / 1.001 ms`** (**met** `<= 2.0 ms`), `light note` `0.000 / 0.094 ms`, `evicted` `0 / 23`,
  `blocking reads 0`; `wall` p50 `6.820 ms`, `frame CPU` p50 `1.621 ms`, `march GPU` p50
  **`3.553 ms`** (`p99 5.895 ms`), upscale/tone/post **`1.682 ms`** (`composite 0.153 + fsr2 1.099
  [rcas 0.096] + bloom 0.410 + exposure 0.020`, **met** `<= 3.0 ms`).
- **Hue-keeping tone map & upscale (`--source ruins --shot lake --time 17:30 --settle-far --frames
  120`, 2 repeats each):**

| cell (`1920x1080`, `ruins lake 17:30`) | profile | `composite` (ms) | `fsr2 rcas` (ms) | `fsr2` total (ms) | `bloom` (ms) | `upscale/tone/post` (ms) | `march GPU p50` (ms) |
|---|---|---:|---:|---:|---:|---:|---:|
| `rtx-ruins-1730-floor-1` / `2` | Floor | 0.282 / 0.282 | 0.093 / 0.092 | 0.992 / 0.989 | 0.434 / 0.431 | **1.727 / 1.721** (met) | **11.069 / 11.033** (met) |
| `rtx-ruins-1730-rich-1` / `2` | Rich | 0.284 / 0.285 | 0.093 / 0.093 | 0.994 / 0.995 | 0.448 / 0.443 | **1.745 / 1.742** (met) | **12.764 / 12.824** (met) |

## Consolidated post-`v0.100.0` headroom, editor and CPU micro-deltas (`v0.104.0`)

Moved here from `../nfr.md` §2 on 2026-12-30 so `nfr.md` holds current `v0.104.0` standings while retaining every per-plan delta and commit on the RTX 3080 Laptop + Ryzen 9 5900HS dev reference:

- **Headroom subsystem breakdown (`2.6 ms` line, `1920x1080` FSR 2 `scale = 2`):**
  - `EntityMirror` (`92e8aff0` / `3b7505b9`, cave Floor): `0` entities `hit` `0.521 ms`, `36` spiders (`505/2048` parts) `hit` **`3.169 ms`** (`march GPU` **`5.572 ms`**, met), `256` spiders `15.939 ms`; `64` slimes (`hall`, `ef90746a`) **`3.406 ms`** Floor / **`3.725 ms`** Rich (met); `64` spiders `damaged` vs `base` (`ec88822b`) **`4.254 vs 4.303 ms`** (met); 64-spider locomotion CPU `tick` **`0.873 ms <= 1.5 ms`** (`13f92267`, met, `3.73x` faster vs `3.254 ms` at `fdafa4f8`).
  - Shallow-water PDE (`water wave`): **`0.033–0.039 ms`** p50 across `ruins` and `nepal` (`<= 0.15 ms` met; `0.000 ms` on dry scenes).
  - Pre-5-level (`3-level` clipmap) settled reference totals (`Floor` / `Rich`): castle `nave` **`7.25 / 8.07 ms`**, `outdoor --woods biomes` **`12.07 / 13.72 ms`**, `FungalGrove` **`10.20 / 11.68 ms`**, `beach shore` **`12.76 / 14.98 ms`** (`14.62–14.97 ms` Floor with Water 1.5 `05148cffb`), `beach overlook` **`13.28 / 15.86 ms`**, `cave` **`2.67 ms`** Floor.
- **Streaming, `alloc`, profiler and `BakeQueue` CPU micro-deltas:**
  - `PoolAlloc` `u64` bitsets (`51d7f471a`, Plan 0204) cut isolated `alloc` p50 `0.520x` (`485 vs 933 µs`), 32-shard `ImagePool` cut `notre-dame` `alloc` p50 `2.49–2.92 -> 0.02 ms` (`take image` `6.60 -> 0.000 ms`), and multi-chunk incremental steps cut `request chunks` p50 `35.25 -> 3.04 ms`.
  - `BatchPool` (`31146136`) + `O(1)` `Shadow` ready sets (`a50497fc`) cut `BakeQueue` step p50 `-18.9%` (`3.54 -> 2.87 ms` on `ruins` flight) while `a50497fc` cut flight `far_us` p99 `-38.1%`, `far scroll` `-68.6..-77.4%`, and `copy_us` p50 `16 -> 4 µs`.
  - `ScopeInterner` `Arc<str>` (`4098b3d5`, Plan 0189) eliminated per-frame profiler string cloning alongside `ea5b2fb8` (`+0.09 ms` at 227 scopes on `level`, `+0.52 ms` inside spread at 4,522 scopes on `cave`).
- **`svet-editor` per-feature overhead breakdown (`ruins` Floor 1080p, ADR-0115):**
  - Base `egui` (`e3f559e1` & `74595597`): CPU **`+0.50 ms`**, `egui` GPU **`0.042 ms`** p50 (p99 `0.052–0.242 ms`, total `-0.05 ms`).
  - `Profiler` tab (`74595597`) & replay tap (`9aa3b4e7` / `c2e4c7ea`, Plan 0193): closed **`+0.0 ms`** / `+0 allocs`, open **`+0.291 ms`** CPU p50 (`< +0.3 ms`); `gpu:thumb` **`0.004–0.006 ms`** (`< 0.06 ms`), `encode+drain` **`0.031–0.034 ms`** (`< 0.10 ms`).
  - Floating Timing HUD (`220b082e`, Plan 0186): hidden **`+0.0 ms`** / `0` polls, expanded **`+0.136 ms`** UI (`gpu:egui` **`+0.006 ms`** `< +0.10 ms`).
  - Creative belt (`0c6a9385`, Plan 0198) & `Tab::Specimens` (`bc7c5a8d3`, Plan 0199): `flythrough` `gpu:hud` **`0.0512 ms`** (`< 0.10 ms`, `0` allocs); `svet-editor` `egui` GPU **`0.040–0.042 ms`** p50 (`frame CPU` `+0.061..+0.239 ms`, `+0.000 ms` `Tab::Specimens` open delta).

## Post-M10 shader math hot paths and capability-driven `SHADER_F16` ([Plan 0110](../plans/done/0110-the-math-hot-paths-measured-then-cut-shader-math-f16-and-the-integer-root.md), ADR-0088, 2026-12-30)

Release build (`--features profiler`, branch `plan-0110` over `ab4f12741` `v0.104.0`), ROG Zephyrus
G15 GA503QS (AMD Ryzen 9 5900HS uncapped, NVIDIA GeForce RTX 3080 Laptop GPU 8 GB, Vulkan driver
`615.78.08`, `1740–1755 MHz P0`, `batch-lib.sh` unbroken `exclusive` perf lock + 30-frame P0
warmup, 1-min load `6.90–13.99` loaded: indicative; [`docs/plans/logs/0110.md`](../plans/done/logs/0110.md)):

- **Phase 1 (`override STORE_FADING = false` + `f32` hot-path rewrites, 2-pair ABBA `ruins --shot lake --time 12:00 --settle-far --frames 120`, `1920x1080` FSR 2 scale 2; `3fe4683b6` vs `ab4f12741`):**

| pass / metric (`1920x1080`) | Floor base -> kept | Floor mean delta | Rich base -> kept | Rich mean delta |
|---|---:|---:|---:|---:|
| `gpu:temporal` (`STORE_FADING = false` + `f32` cuts) | `0.948 -> 0.792 ms` | **`-0.156 ms` (`-16.5%`)** | `0.953 -> 0.795 ms` | **`-0.159 ms` (`-16.6%`)** |
| `gpu:composite` | `0.285 -> 0.168 ms` | **`-0.117 ms` (`-41.1%`)** | `0.288 -> 0.168 ms` | **`-0.120 ms` (`-41.7%`)** |
| `gpu:froxel depth` | `0.185 -> 0.130 ms` | **`-0.055 ms` (`-29.7%`)** | `0.183 -> 0.132 ms` | **`-0.051 ms` (`-27.7%`)** |
| `march GPU p50` | `12.655 -> 12.218 ms` | **`-0.438 ms` (`-3.5%`)** | `14.588 -> 14.121 ms` | **`-0.468 ms` (`-3.2%`)** |

  `STORE_FADING = false` alone contributed `-0.094 ms` (`-9.9%`) Floor / `-0.099 ms` (`-10.4%`)
  Rich, with the remaining `temporal`/`store_read` cuts adding `-0.060 ms` (`-7.0%`). `shade`,
  `froxel`, `froxel integrate` and `cloud_march` rewrites measured `< 5%` and were reverted.
- **Phase 2 (capability-driven `Features::SHADER_F16` `alias hf = f16`, `+0` knobs, 2-pair ABBA `ruins --shot lake --time 12:00 --settle-far --frames 120`, `1920x1080`; `40049c1b9` vs `3fe4683b6`):**
  Of 10 disjoint hot shaders probed, `bloom.wgsl` cleared `>= 5%` across all 3 scopes (`bloom up`
  `-29.0%` Floor / `-31.8%` Rich, `bloom threshold` `-21.0%` / `-20.6%`, `bloom down` `-25.6%` /
  `-22.3%`; combined `bloom` **`0.428 -> 0.315 ms` (`-26.3%`)** Floor / **`0.444 -> 0.322 ms`
  (`-27.6%`)** Rich; pure `f16` vs `f32` attribution `-17.7%` to `-27.5%`). The other 9 passes
  measured `< 5%` and stayed `f32`.
- **Phase 3 (`2560x1440` Floor AB `outdoor --settle-far --frames 120`, `40049c1b9` vs `ab4f12741`):**
  `march GPU p50` **`16.487 -> 15.784 ms`** (**`-0.703 ms`**, wall `20.342 -> 19.669 ms`:
  `composite -0.197`, `bloom -0.191`, `temporal -0.180`, `froxel depth -0.131 ms`).
- **Phase 4 (`enable f16;` scoped strictly to `hf`-using `bloom.wgsl` + `P_LIGHT_RICH*`/probe pre-warm in `Frame::prepare_startup`):**
  Eliminates lazy main-thread `P_LIGHT_RICH` compiles on `Floor -> High -> Rich` switching (`0`
  lazy pipelines) while holding warm `ShaderCache` `building the pipelines` at **`105.9 ms`**
  (`cave` Floor), **`100.4 ms`** (`cave` Rich) and **`192.9 ms`** (`ruins` Floor, 32 passes).

## Near-camera sub-voxel hanging vines, opt-in still canopy fringes and `Rich` shadow dapple ([Plan 0174](../plans/done/0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md), 2026-12-30)

Release build (`--features profiler`, commit `53ddb56a8`), ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS, NVIDIA GeForce
RTX 3080 Laptop GPU 8 GB, `1920x1080` output from `960x540` internal FSR 2 scale 2, `--wind 3`,
`180` frames, `batch-lib.sh` unbroken `exclusive` perf lock + 30-frame P0 warmup, 1-min load
`4.93–9.59` loaded: indicative; `live/p5-rtx/`, [`docs/plans/logs/0174.md`](../plans/done/logs/0174.md)).
Phase 4 locked defaults: `Portable`/`Performance` = `Off`, `Floor`/`High` = `Vines` (ceiling-pinned
overhang vines & weeping willow tendrils, clean `10 cm` trees), `Rich` = `RichVines` (`Vines` +
`4^3` macro-mask sun dapple), opt-in `Fringes`/`RichDapple` (strictly still `0`-wind 6-face leaf
fringes); all tree-crown wind shear deleted.

| cell (`1920x1080`, `--wind 3`) | profile / mode | `gpu:hit` (ms, pair 1 / 2) | `far raster` (ms) | `subvoxel fill` (ms) | `gpu:light` (ms) | `fsr2 input` (ms) | `gpu frame` p50 (ms) | live slots / max (`overflow`) |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| `outdoor --trees forest --spawn grove` | Floor `off` | 2.031 / 1.862 | 1.303 / 1.206 | 0.000 | 0.617 / 0.562 | 0.062 | 13.557 / 12.700 | 5,534 / 5,630 (`0`) |
| `outdoor --trees forest --spawn grove` | **Floor `vines`** | **2.049 / 1.962** (`+0.059`) | 1.181 / 1.132 | **0.000** | **0.557 / 0.530** | **0.061** | **12.705 / 12.293** (met) | **5,246 / 5,630 (`0`)** |
| `outdoor --trees forest --spawn grove` | **Rich `rich-vines`** | **2.077 / 1.974** | 1.196 / 1.134 | **0.000** | **0.943 / 0.898** | **0.061** | **14.343 / 13.689** (met) | **5,246 / 5,630 (`0`)** |
| `outdoor --trees forest --spawn grove` | Floor `fringes` (opt-in) | 2.942 / 3.055 | 1.138 / 1.177 | 0.000 | 0.550 / 0.576 | 0.062 | 13.313 / 13.695 (met) | 5,630 / 5,630 (`226`) |
| `ruins --shot facade` | Floor `off` | 1.941 / 1.982 | 0.398 / 0.406 | 0.000 | 1.091 / 1.118 | 0.086 | 13.536 / 13.789 | 1,189 / 5,630 (`0`) |
| `ruins --shot facade` | **Floor `vines`** | **1.970 / 2.006** (`+0.026`) | 0.402 / 0.407 | **0.000** | **1.096 / 1.114** | **0.086** | **13.562 / 13.831** (met) | **1,369 / 5,630 (`0`)** |
| `ruins --shot facade` | **Rich `rich-vines`** | **2.001 / 2.054** | 0.408 / 0.414 | **0.000** | **2.036 / 2.126** | **0.086** | **15.932 / 16.358** (met) | **1,369 / 5,630 (`0`)** |
| `ruins --shot facade` | Floor `fringes` (opt-in) | 2.026 / 2.029 | 0.406 / 0.408 | 0.000 | 1.119 / 1.124 | 0.086 | 13.814 / 13.799 (met) | 1,620 / 5,630 (`0`) |

Untimed pool check (`rtx` lock) on dense `outdoor --trees forest --spawn forest` under `Floor`
(`Vines`) and `Rich` (`RichVines`): `5,246 / 5,630` slots (`22.01 MiB` live, `25.84 MiB <= 26 MiB`
reserved, `+0 B` VRAM over Plan 0127, **`overflow = 0`**). Deleting tree-crown wind shear and
locking `Vines`/`RichVines` defaults cut `grove` `gpu:hit` by `-1.719 ms` (`3.725 -> 2.006 ms`)
and `ruins facade` by `-0.465 ms` (`2.453 -> 1.988 ms`, `far+hit 2.372–2.413 ms <= 3.0 ms` met),
with `+0.000 ms` `subvoxel fill` and `fsr2 input`, and `0` sub-brick shadow reads on `Floor`.

## Post-lock `ChangeFeed` ring, worker-freed evictions and `r_full = 32` `96 m/s` streaming CPU ([Plan 0216](../plans/done/0216-read-only-chunk-handle-and-streaming-clip-retention.md), [ADR-0152](../adrs/0152-read-only-chunk-handles-batched-change-feed-and-ephemeral-clip-cells.md), `9390e43fc`, 2026-12-30)

Release build (`--features profiler`, commit `9390e43fc` over `c056b56e4`), ROG Zephyrus G15 GA503QS
(AMD Ryzen 9 5900HS capped `12 jobs 16G`, NVIDIA GeForce RTX 3080 Laptop GPU 8 GB, Vulkan driver
`615.78.08`, `1290–1740 MHz`, `batch-lib.sh` unbroken `exclusive` perf lock + 30-frame P0 warmup,
1-min load `3.64–5.37` loaded: indicative; `live/p4-rtx-v3/`, [`docs/plans/logs/0216.md`](../plans/done/logs/0216.md)):

- **2-pair interleaved ABBA `notre-dame --glide 1920 --day-cycle --day-length 24 --frames 600` (`96 m/s`, `5 cm`, `r_full = 32, r_lod = 34`, `Floor` `1920x1080`):**

| cell | `stream: take arrivals` p50 / p99 (ms) | `mirror sync: pull` p50 / p99 (ms) | combined p50 (ms) | `request chunks` p50 (ms) | `update+poll+sync` p50 (ms) | mirrored post-frame-0 |
|---|---:|---:|---:|---:|---:|---:|
| `base-A1` (`c056b56e4`) | `15.467 / 32.397` | `11.726 / 16.542` | `27.193` | `2.996` | `46.469` | `2,669` |
| `tip-B1` (`9390e43fc`) | **`11.748 / 27.157`** | **`0.786 / 3.038`** | **`12.534`** (`-53.9%`) | **`2.187`** | **`32.264`** | **`46,497`** |
| `tip-B2` (`9390e43fc`) | **`11.496 / 23.982`** | **`0.783 / 2.161`** | **`12.279`** (`-55.4%`) | **`2.223`** | **`31.425`** | **`49,135`** |
| `base-A2` (`c056b56e4`) | `15.763 / 32.025` | `11.754 / 17.201` | `27.517` | `2.912` | `45.225` | `2,062` |

  Combined `stream: take arrivals` + `mirror sync: pull` p50 mean dropped from **`27.355 ms` ->
  `12.407 ms` (`-14.949 ms`, `-54.65% >= 50%` met)**, `mirror sync: pull` p50 dropped **`-93.3%`**
  (`11.740 -> 0.785 ms`, `0` `held check` sorts, `unread_changes` `0/0`), and post-frame-0 mirrored
  throughput increased **`19.6x`** (`2,366 -> 47,816` chunks).
- **Interactive tester paths & settled `beach` (`Floor` `1920x1080`, `exclusive`, load `2.29–8.45`):**
  `--path outdoor` (`4,404` frames) `update + poll + sync` p50 **`0.020 ms <= 1.0 ms`** (`poll` p50
  `0.005 ms`); `--path ruins` (`6,660` frames) `update + poll + sync` p50 **`0.410 ms <= 1.0 ms`**
  (`poll` p50 `0.025 ms`); settled `beach` (`240` frames) `update + poll + sync` p50 **`0.018 ms <=
  1.0 ms`** (p99 `0.050 ms`).

## Coalesced default `ComputePass`es, 2-timestamp `PassTimer`, and `SunTerms` bitmask scans ([Plan 0218](../plans/done/0218-subvoxel-pool-race-froxel-rest-and-coalesced-passes.md), `b59c0dde6`, 2026-12-31)

Release build (`--features profiler`, branch `plan-0218` at `ea134bbe3` / `b59c0dde6` over
`c056b56e4`), ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS uncapped, NVIDIA GeForce RTX 3080 Laptop
GPU 8 GB, Vulkan driver `615.78.08`, `1740 MHz P0`, `Profile::Floor` `1920x1080` from `960x540`
FSR 2 scale 2, `--settle-far --frames 150`, `batch-lib.sh` unbroken `exclusive` perf lock +
30-frame P0 warmup, 1-min load `3.39–11.19` loaded: indicative;
[`docs/plans/logs/0218.md`](../plans/done/logs/0218.md)):

- **Coalesced `ComputePass` encoding (`PassTimer::set_whole_frame` + idle `svet-editor` `None` gating):**
  default outdoor `Frame::encode` coalesces from `28` per-pass `ComputePass`es down to **`1` (`<= 6`
  met)** in both untimed (`None`) and 2-timestamp whole-frame `PassTimer` glance mode (`+0 B` VRAM,
  `0` unwritten-query validation errors across standard and post-FSR 2 `precip` end-render frames).
- **2-pair interleaved ABBA (`c056b56e4` vs `plan-0218`):**
  - `outdoor --spawn meadow --woods biomes --time 15:30`: CPU `frame encode` p50 **`1.323 / 1.597 ms`
    -> `0.980 / 0.910 ms`** (**`-0.515 ms` mean, `-35.3%`**); CPU `far sun term` p50 **`0.015 /
    0.016 ms` -> `0.002 / 0.002 ms`** (**`-0.014 ms`, `7.8x` faster** `trailing_zeros()` dirty-word
    scan + `BindCache::io_at`); `frame CPU p50` **`4.393 / 5.309 -> 3.280 / 3.091 ms`**
    (`-1.665 ms`); `march GPU p50` `12.698 / 12.652 -> 12.629 / 12.614 ms` (`-0.053 ms`).
  - `beach --shot reef` (submerged `z = -38`, hoisted octants + scale-matched `eff_m = max(mip - k,
    0)` `level_columns` horizon taps): `march GPU p50` `10.931 / 10.933 -> 10.906 / 10.926 ms`
    (`-0.016 ms`), `gpu:light` p50 `0.948 / 0.951 -> 0.954 / 0.952 ms`, `gpu:water wave` `0.043 ->
    0.041 ms`, CPU `far sun term` `0.013 -> 0.002 ms` (`6.5x` faster).
  - `ruins --shot lake`: `march GPU p50` `12.595 / 12.990 -> 12.642 / 12.626 ms` (`-0.159 ms` mean),
    `gpu:light` p50 `1.723 / 1.802 -> 1.729 / 1.716 ms` (`-0.040 ms` mean), CPU `far sun term`
    `0.017 / 0.014 -> 0.004 / 0.002 ms`.
  - `ruins --path ruins` (`--report`, coalesced 2-timestamp `PassTimer`): `wall p50` `20.751 ->
    20.447 ms` (`-0.304 ms` streaming in motion), whole-frame `gpu_ms.p50` `13.445 / 13.682 ms`.
