# NFR section 3: memory, the readings

> The budget and its table are in `../nfr.md` section 3; this file holds every reading
> taken against it, in the order recorded, each naming its machine, scene and commit.
> New readings go here. A reading that replaces a proposal also updates the budget line
> in `nfr.md`. A bare `§N` in this text is a section of `nfr.md`.

## World in VRAM: 3 GB, the mirror's bytes by look (Plans 0039 and 0054)

**The contour-sharp default leaves the mirror's bytes unchanged (Plan 0039's fix pass, the
merged binary of 4d68e91 against main's binary of dedd83c, both adapters):** the level reads
157 872 640 B live and 259 203 264 B allocated under both, and the streamed flight's full
residency (17 077 full and 40 700 LOD-only chunks) 871 679 852 B live and 3 221 014 080 B
allocated under both; the flights' peaks differ with the flight (882 016 044 to 996 021 932
B live across both binaries).

**The `face` default carries no attribute and no band term (Plan 0054's close readings, main
`28948a5`'s release binary against `86611cc`'s, RTX 3080 Laptop GPU, exclusive perf lock and
memory cap, one quiet round each at a start load of 1.75 to 1.99, `r_full` 16; logs
`renders/plan-0054-live/p4c/close/` (local)).** The level: main's default 157 872 640 B live and
259 203 264 B allocated; the `face` default 62 846 720 B live and 88 285 376 B allocated. The
streamed flight's full residency (17 077 full and 40 700 LOD-only chunks): main's default 871
679 852 B live, peak 992 795 308 B, 3 221 014 080 B allocated; the `face` default 502 928 492 B
live, peak 532 183 724 B, the same allocation. The then opt-in `--look field` (the field look
left the tree with Plan 0133), as a reading of an option: the level 159 089 984 B live (96 243 264 B of band slots over 418 668 band bricks), 223
027 392 B allocated; the flight 941 827 116 B live (438 898 624 B of band slots over 1 829 483
band bricks), peak 967 839 468 B, against Plan 0054 owner answer 4's 106 and 530 MB.

**The `face` default's frame targets (Plan 0054's review fix, `Frame::frame_bytes` printed by
`frame_bytes_add_the_histories_and_the_output_target` in `apps/flythrough/tests/gpu_upscale.rs`,
1080p output from 1280 x 720 internal, lavapipe, exclusive perf lock).** Main `28948a5` reads
130 267 168 B; Plan 0054's tip before the fix (`3d6718d`) 145 012 800 B, the split walk's
hand-off list (16 B of header and 16 B a pixel, 14 745 616 B) and its 16 B dispatch words
allocated in every frame; after the fix 130 267 216 B, main's plus the 32 B placeholder list
and the 16 B dispatch words. The full list is allocated by the first frame that runs the split
walk (`--look field` with a crisp row); `only_a_split_frame_allocates_the_split_list` in
`apps/flythrough/tests/gpu_look.rs` pinned both, until the field look and its split walk left
with Plan 0133.

## Everything else in VRAM: 1.5 GB, the frame's targets (Plans 0024 to 0041)

**The frame's targets (Plan 0024 Phase 11, `Frame::frame_bytes` printed by `flythrough
--autopilot --headless --seed 1 --render 1920x1080`):** 308 736 000 B with full-resolution
lighting and 195 379 200 B at half resolution, against the 1.5 GB line; the light-sample buffer
adds 16 MiB plus its 16 KiB candidate table (2^20 samples of 16 B), the blue noise 16 KiB and
the emission scale 256 KiB. Per pixel at full resolution: the hit buffer twice (48 B), the
translucent layers 8 B, the irradiance 8 B, the accumulation and moments twice (32 B), the
filter's pair 16 B, the reservoirs twice (32 B), the output 4 B, and the gradient strata 8 B
per 9 pixels. The plan's projection was about 276 MB.

**The probe volume (Plan 0029 Phase 4, 83ae737's tree, the same autopilot command):**
`Frame::frame_bytes` reads 254 216 224 B at 1080p with half-resolution lighting, 58 837 024 B
above Plan 0024's 195 379 200: the atlases 50 331 648 B, the state 131 072 B, the update list,
ray buffer and uniform 4 227 104 B (the volume, 54 689 824 B, printed as `autopilot: probe
volume`), and the gather's lighting-grid target 4 147 200 B (8 B per lighting pixel). The
plan's bar (amended 2026-10-22, owner) counts all of it: 58 837 024 B and no more, against the
1.5 GB line.

**The frame's targets with the upscaler (Plan 0030 Phase 5, `Frame::frame_bytes`, 1080p
output):** 124 621 440 B at scale 1.5 (1280 x 720 internal): the 86 835 840 B of Plan 0024's
frame at 1280 x 720, plus the composite's `rgba8` target grown to the output size (4 608 000
B) and two output-size `rgba16float` histories (33 177 600 B); 228 556 800 B at scale 1 with
the jitter on (195 379 200 B of the frame plus the histories); 195 379 200 B at scale 1 with
the jitter off, as before. Plan 0030 Phase 8 (12c6c57): unchanged at 124 621 440 B at scale
1.5; the light-change clip adds no target (the upscale pass's settings are a 96 B uniform).

**The frame's targets under FSR 2 (Plan 0041 Phase 6, 6e64744's tree, `Frame::frame_bytes`,
1080p output, the probe volume included as the fly-through runs it):** our upscaler at 1.5
reads 181 154 464 B (Plan 0030's 124 621 440 B plus the probe volume and its gather target,
56 533 024 B at that lighting size); FSR 2 at 1.5 reads 305 574 892 B, which is ours less
the two output-size histories (33 177 600 B, not allocated in FSR mode) plus FSR 2's
inventory, 157 598 028 B: 66 355 200 B at the render size (72 B a pixel: the rgba32float
colour input, depth, motion, the masks, the reconstructed previous depth, the dilated depth,
two dilated motions, the lock luma, the prepared colour and the dilated masks), 91 238 400 B
at the output size (44 B a pixel: the rgba16float upscaled colour twice, which RCAS also
writes into, the lock status twice, the luma history twice and the new locks) and 4 428 B
for the luminance pyramid's two stored mips, the exposure texels and the 1 x 1 debug weight.
`frame_bytes_under_fsr2_swap_the_histories_for_fsr2s_inventory` asserts the sum. FSR 2 at
scale 1 reads 494 763 692 B; Plan 0024's frame with the probe volume 254 216 224 B.

## World in VRAM and RAM: the first census and the streamed residency (Plans 0001 to 0015)

**Readings (dev reference, 2026-10-16, Plan 0001 Phase 4 commit, `flythrough` cave seed 1,
`cargo run --release -p flythrough --example world_budget`):**

| Extent (chunks) | `Full` fraction | CPU bytes | Mirror bytes (no LOD) |
|---|---|---|---|
| 20 × 20 × 8 (the level, 128 × 128 × 51 m) | 23.41 % | 399.6 MiB | 383.8 MiB |
| 32 × 32 × 32 (204.8 m cube) | 20.79 % | 3661.6 MiB | 3496.2 MiB |

With occupancy masks (Plan 0001 Phase 8), the level-size mirror reads 402 449 984 B from the
fly-through's first sync. Both measured `Full` fractions are above the 10 % assumption above; the cave is about 29 %
air with caverns on a 6.4 m lattice.

With 8-bit palette indices (Plan 0002 Phase 4, ADR-0004) the level-size mirror reads
207 681 088 B: pool 196 407 296 B (512 B for each of the 383 608 `Full` bricks, no wide chunk),
masks 8 B per brick, records 2560 B per chunk (512 entries and a 256-entry `u16` palette),
table 4 B per chunk, from `apps/flythrough/tests/gpu_level_mirror.rs` on the dev box.

With the traversal hierarchy (Plan 0015 Phases 2 and 3) the same level-size mirror reads
232 436 992 B: pool 196 407 296 B as above, masks 72 B per `Full` brick (27 619 776 B: a
64-byte opaque mask per slot in groups of eight, plus two translucent words), records 2624 B
per chunk (16 words of brick bits, 512 entries, the palette), table 4 B per chunk, from the
same test on the dev box (lavapipe).

**Streamed residency (dev reference, Plan 0002 Phase 8, unbounded cave seed 1 around its spawn,
hysteresis 1, `cargo run --release -p flythrough --example world_budget -- --stream
R_FULL,R_LOD`, 16 workers, Ryzen 9 5900HS).** Mirror bytes at 8-bit palette indices (ADR-0004):
512 + 8 B per `Full` brick or mip-brick, 2560 B per record for full and LOD-only chunks alike,
plus the `W^3` chunk table. (Since Plan 0015 Phase 3 a slot carries 512 + 72 B and a record
2624 B; the example counts the new figures, the table below keeps the readings taken at the
old ones, and the paragraph after it holds Plan 0015's.) CPU bytes: full chunks' slot arrays and `Full` bricks, LOD-only
chunks' mip-brick slots and `Full` mip-bricks. In every row about 18.5 to 18.8 % of a full
chunk's bricks and about 39 % of the ring's mip-bricks are `Full`.

| r_full | r_lod | Full chunks | LOD-only chunks | CPU MiB | Mirror MiB (full) | Mirror MiB (LOD) | Mirror MiB (total) |
|---|---|---|---|---|---|---|---|
| 10 | 14 | 4 169 | 7 344 | 634.2 | 205.7 | 123.4 | 329.2 |
| 10 | 18 | 4 169 | 20 236 | 1 006.2 | 205.7 | 336.0 | 541.9 |
| 12 | 16 | 7 153 | 9 924 | 1 012.7 | 355.9 | 165.5 | 521.5 |
| 12 | 20 | 7 153 | 26 248 | 1 486.2 | 355.9 | 436.0 | 792.2 |
| 16 | 20 | 17 077 | 16 324 | 2 210.0 | 855.1 | 270.5 | 1 126.0 |
| 16 | 24 | 17 077 | 40 700 | 2 915.9 | 855.1 | 673.9 | 1 529.5 |

**With the traversal hierarchy (dev reference, Plan 0015 Phase 6, d3d2f1c, headless, NVIDIA
GeForce RTX 3080 Laptop GPU, Ryzen 9 5900HS):** mirror bytes at 512 + 72 B per `Full` brick
or mip-brick and 2624 B per record. The level (`--level --seed 1`) holds 232 436 992 B live
and 238 303 552 B allocated (207 886 080 and 213 662 016 B at 106998d, before the masks grew).
The streamed defaults at rest after full residency (`--seed 1 --frames 3000`, 17 077 full and
40 700 LOD-only chunks) hold 1 786 641 644 B live and 1 865 490 412 B allocated
(1 607 517 932 and 1 679 368 172 B at 106998d). The autopilot's flight
(`--autopilot --headless --render 1920x1080`) peaks at 1 889 760 188 B live and
2 714 672 620 B allocated, against Plan 0002's 1 672 823 572 B live and 2 431 425 836 B
allocated: about 217 MB more live and 283 MB more allocated, under the 3 GB line; the
residency latency wanted-to-mirrored reads p95 493 ms, max 1804 ms over 72 849 chunks
(p95 472 ms, max 2362 ms at e564f44), against the 500 ms proposal.

## World in VRAM and RAM under motion: the 3 GB and 4 GB lines (Plan 0002)

**Under motion (dev reference, Plan 0002 fix pass, 076b1c4, headless `flythrough --autopilot`,
unbounded cave seed 1, r_full 16, r_lod 24, h 1, 15 workers, RTX 3080 Laptop GPU, NVIDIA
610.57.04, Ryzen 9 5900HS, two runs):**

- **World VRAM:** the mirror peaked at 1 672 823 572 and 1 692 743 692 B by live accounting
  (`GpuWorld::mirror_bytes`) and at 2 431 425 836 B allocated (`GpuWorld::allocated_bytes`,
  both runs), against the 3 GB line, then read on allocated bytes (buffers grew by half
  again and never shrank). At full residency, 1 603 820 012 B live and 1 675 304 748 B
  allocated. Since Plan 0017 (ADR-0013) the line is read on live bytes against the reserved
  budget; the readings below replace these allocated figures.
- **World RAM:** resident chunks account for 3 242 091 312 and 3 239 741 232 B at peak (slot
  arrays, `Full` bricks and mips), and persisted RAM for 233 616 B. The process peak RSS
  (`VmHWM`, the whole fly-through, dev reference) reads 3 869 564 928 and 3 873 890 304 B,
  about 3.87 GB against the 4 GB line. RAM is the tightest margin at these defaults; they are
  revisited on the baseline card at M2.
  Since Plan 0021 (ADR-0012's packed brick, closed 2026-10-20) the reading is 0.44 GB of
  resident chunks and about 0.97 to 1.01 GB `VmHWM` on the dev box ("The packed brick" below);
  it replaces these figures, and the 4 GB line holds with room.
  Since Plan 0027 (ADR-0022, closed 2026-10-21) the mirror also holds its staging belt's
  mapped chunks in host RAM: 1 to 2 chunks of 4 MiB in flight (§2's quiet runs), at most
  `BELT_KEEP_CHUNKS` (3, 12 MiB) between syncs, a transient burst of about 56 chunks during
  the bounded level's unbudgeted first sync, released once its copies complete.

## Attribute pages and size-classed slots (Plans 0005 to 0028)

**Attribute pages (dev reference, Plan 0005, RTX 3080 Laptop GPU).** The contour attribute
(`u16` per voxel) lives in attribute pages of the pool: 1040 B more live per `Full` brick of a
full chunk, and a page holds 1364 bricks in 4096 slots. At the level (`flythrough --level
--headless --seed 1 --frames 1`, 6d77f12): 207 681 088 B live and 213 334 144 B allocated
without attribute pages; 606 633 408 B live and 613 759 104 B allocated with them
(`--look contour`), a live rise of exactly 1040 x 383 608 B. 128 B more with 64-byte material
rows at 37b22fa. Streamed (`flythrough --autopilot --headless --look contour`, 37b22fa, r_full
16, r_lod 24, h 1, 15 workers): at full residency 3 309 723 820 B live and 4 103 413 164 B
allocated, over the 3 GB line, against Plan 0002's 1 675 304 748 B allocated in face mode; the
run then stopped in its outbound flight on `wgpu error: Out of Memory` on the 8 GiB card, so
no peak was read. A recorded miss: ADR-0011 keeps contour planes, and fitting this footprint
under the 3 GB line is owed to the surface follow-up plan (Plan 0005 follow-up 2).
Since Plan 0015's masks an attribute-page brick costs 1168 B more live (two 512 B attribute
slots and their two 72 B mask entries). At the level (`flythrough --level --headless --seed 1
--look contour --frames 3`, Plan 0013 Phase 5, RTX 3080 Laptop GPU, exclusive perf lock,
1-minute load 3.47): 680 491 136 B live, the face level's 232 436 992 B plus 1168 x 383 608 =
448 054 144 B, under a 797 779 456 B reservation. The layout is unchanged; surface-only
attribute storage is ADR-0012's mirror-slot plan.

**Size-classed slots, projected (arithmetic, not a reading; Plan 0028 Phase 1, `world_budget
--chunks 20x20x8 --census` and `--stream R,24 --surface`, cave seed 1, dev box).** A `Full`
brick's slot is 64-byte units (mask, header, 0/1/2/4 plane units or 16 of raw ids: 2, 3, 4, 6
or 18 units) in bins of 2, 3, 4, 6, 8, 12, 16, 20, 24 and 36 units; a record is 2112 B. With
contour attributes a full chunk's brick adds a surface-mask unit and `ceil(n / 32)` units for
its `n` chunk-local surface voxels (an air face neighbour inside the chunk, or the chunk's
face). The level: pool 56 075 200 B, records 6 758 400 B, 62 846 720 B with table and rows
(232 436 992 B live today). Streamed, at full residency (57 777 records):

| residency | plain look | contour look | surface voxels (chunk-local / exact plane) | attribute units per brick |
|---|---|---|---|---|
| 12/24 | 409 969 196 B | 563 102 380 B | 37 518 244 / 23 899 197 (1.570) | 3.07 |
| 14/24 | 451 317 548 B | 700 607 596 B | 61 043 072 / 39 015 306 (1.565) | 3.08 |
| 16/24 | 502 928 492 B | 871 679 852 B | 90 331 692 / 57 703 350 (1.565) | 3.08 |

**Size-classed slots, read (dev reference, Plan 0028 Phase 2, RTX 3080 Laptop GPU, exclusive perf
lock, 1-minute load 5.2 to 8.8).** The level (`flythrough --level --headless --seed 1 --frames 1
--look plain`, and `apps/flythrough/tests/gpu_level_mirror.rs` on lavapipe) holds 62 846 720 B live
(56 075 200 B of 2-, 3- and 4-unit slots, 3200 records of 2112 B, the table, the rows) under an
88 285 376 B reservation, against 232 436 992 B live before; its first sync uploads 63 027 696 B
in 405 writes in 342 ms against 500 ms for the pre-plan binary (1d1e67c, 232 617 968 B in 435
writes) in the same session, lights included (65 to 67 ms in both). The streamed plain spawn at
full residency (16/24, `--frames 3000`) holds 502 928 492 B live against 1 786 641 644 B, as
projected.

**Surface-only contour attributes, read (dev reference, Plan 0028 Phase 3, RTX 3080 Laptop GPU,
exclusive perf lock, 1-minute load 9.5 to 10.2).** The level in the default look (`flythrough
--level --headless --seed 1 --frames 3 --look contour`) holds 157 872 640 B live (680 491 136 B
before) under a 259 203 264 B reservation; its first sync uploads 158 053 616 B in 826 writes in
687 and 690 ms against 652 and 659 ms for 1d1e67c (232 617 968 B), the chunk-local surface
masks computed on the render thread; the attribute pass's initial fill of its 383 608 bricks
reads 34.7 and 47.2 ms against 55.2 ms. The default autopilot flight (`--autopilot --headless
--seed 1`, same load) keeps `r_full` 16 with no radius change and no deferral, peak pressure
0.6447 (records; units 0.3027), peak 1 003 260 588 B live, where 1d1e67c lowered `r_full` to 12
at pressure 0.911 with 2 864 318 452 B live.

**The streamed default at `r_full` 16 (dev reference, Plan 0028 Phase 4, RTX 3080 Laptop GPU,
exclusive perf lock, 1-minute load 1.49 to 9.53 from the other lanes' work; `flythrough
--autopilot --headless --seed 1`, paired with 1d1e67c).** The default look reaches full
residency at 16/24 (17 077 full, 40 700 LOD-only chunks) with `r_full` 16: 871 679 852 B live
there, peak 941 911 020 B over the flight, peak pressure 0.6514 (records; units 0.2701), no
radius change, no sync with a deferral, return hash matching; 1d1e67c settled at `r_full` 13
with 2 864 309 692 B live, pressure 0.911 and four radius changes. Plain: 502 928 492 B at
full residency, peak 532 183 724 B, against 1 786 641 644 and 1 890 756 140 B. Fragmentation at
full residency (the fly-through's `bins:` line): 11 908 spare units of 11 705 061 live (0.10 %)
in the default look over six bins (2, 3, 4, 6, 8 and 12 units), 3817 of 5 943 321 (0.06 %) in
plain over two; the same figures on the slow adapter's runs.

## The reserved budget and the pressure rule (Plans 0013 and 0017)

**The reserved budget (dev reference, Plan 0017 Phase 4, ef37395, headless `flythrough
--autopilot --headless`, unbounded cave seed 1, h 1, 15 workers, RTX 3080 Laptop GPU, Ryzen 9
5900HS, exclusive perf lock, 1-minute load 10.6 to 23.2 from other builds on the box, two runs
each).** The mirror reserves its pool, masks and records once at startup (`--mirror-budget`,
default 3072 MiB) and never reallocates; `allocated_bytes` is the budget rounded down to whole
pages and records. Records are reserved for the residency's ball over 0.7 (93 239 at 16/24,
244 659 136 B; 72 690 at 14/22) instead of the window cube. Pressure is the larger of pool-slot
and record occupancy; the fly-through lowers `r_full` a chunk after 30 frames above 0.9 and
restores it after 300 frames under 0.7, down to 6. A sync writes the nearest chunks that
fit and defers the rest, which stay queued (ADR-0013 Outcome). No run stopped on
out-of-memory; every return hash matched. The face rows, every column, are at ef37395; the
contour rows, every column including full residency, were re-taken at b474737 (the partial
sync with its per-chunk check), at load 13.6 to 26.0.

| run | split (slots, records) | full residency live | flight peak live / budget | peak pressure (slots, records) | radius changes, final r_full | deferrals: syncs (empty), chunks, longest streak | reserve, first frame |
|---|---|---|---|---|---|---|---|
| 16/24 face | 5 095 424, 93 239 | 1 786 641 644 B, 0.620 | 0.5844, 0.5667 | 0.6473 (0.5803, 0.6473); 0.6200 (0.5643, 0.6200) | none, 16 | none | 83.1, 87.1 ms; 2669 (cold), 554 ms |
| 16/24 contour | 5 095 424, 93 239 | 2 864 309 692 B at r_full 13, 0.911 (both runs) | 0.8894, 0.8894 | 0.9114 (0.9114, 0.6197); 0.9114 (0.9114, 0.6197) | 4 each (16 to 12), ends 12 | 1 (0), 1605, 1; none | 100.6, 96.2 ms; 2330 (cold), 857 ms |
| 14/22 face | 5 185 536, 72 690 | 1 312 177 076 B, 0.612 | 0.4339, 0.4179 | 0.6469 (0.4203, 0.6469); 0.6118 (0.4063, 0.6118) | none, 14 | none | 82.2, 97.9 ms; 564, 1105 ms |
| 14/22 contour | 5 185 536, 72 690 | 2 607 896 708 B, 0.822 (both runs) | 0.8747, 0.9198 | 0.9020 (0.9020, 0.6118); 0.9442 (0.9442, 0.6327) | none, ends 14; 1 (14 to 13), ends 13 | none; 15 (0), 19 801, 3 | 105.4, 197.3 ms; 673, 1030 ms |

Contour fits the 3 GB line at both radii only by the rule: at 16/24 it settles at r_full 12
(11 513 full, 46 264 LOD-only chunks at full residency, r_full 13), at 14/22 it stays at 14 or
drops to 13 in the flight. With attribute pages the pool runs out of pages while slots are
spare in plain pages that each hold a live mip-brick. Those syncs upload what fits and defer
the rest; no sync was empty and every deferral streak cleared within 3 syncs (the bar is 90).
The one 16/24 deferral came at pressure 0.796, under the 0.9 trigger, and cleared in its own
sync with no radius change; the 14/22 deferrals came at 0.855 to 0.944, after the decrease to
13 (tick 796, first deferral at tick 807). Two of the four runs deferred nothing. A recorded
finding, not a miss of the line: live bytes peak at 2.96 GB under 3 GB. At 52cf84d, before the
per-chunk check, the same runs read longest streaks of 1, 3, 2 and 6 syncs. These readings stand
at the close tip (16e17a7, v0.17.0): the later fixes change only the wide path (more than 256
materials) and syncs that write nothing, neither of which these runs reach. Deferring under
the 0.9 trigger with attribute pages is page fragmentation, Plan 0017's open followup.

**The default look (dev reference, Plan 0013 Phase 7, `flythrough --autopilot --headless
--seed 1` with no `--look`, so contour with detail and attribute pages, r_full 16, r_lod 24, h 1,
the 3072 MiB default reservation, same machine, exclusive perf lock, 1-minute load 3.6 to
11.1, two runs).** Reserved 3 220 387 776 B (5 095 424 slots, 93 239 records). Both runs:
`r_full` 16 to 15 to 14 to 13 at pressure 0.960, 0.982, 0.918 (ticks 469, 499, 664), full
residency at r_full 13 with 2 864 309 692 B live, pressure 0.911, then 13 to 12 at 0.911
(tick 905) and back to 13 at 0.669 and 0.651 (ticks 2444, 2088), ending at 13; lowest 12.
Peak live 2 864 318 452 B, peak live / budget 0.8894, peak pressure 0.9114 (slots 0.9114,
records 0.6513 and 0.6495). Run 1 deferred nothing; run 2 deferred 5032 chunks over 10 syncs
at pressure 0.755 to 0.763, none empty, longest streak 3. Both returned `return: 2 chunks,
hash match` with no wgpu error. The default look therefore holds full detail to the radius
the rule settles at, 12 to 13 chunks (76.8 to 83.2 m), against this section's "about 100 m",
until ADR-0012's mirror-slot plan stores the attribute for surface voxels only; `--look
plain` holds 16 (102 m). Since Plan 0028 (surface-only attributes, below) the default holds
`r_full` 16 (102 m) at 0.87 GB live with pressure 0.65: the "about 100 m" figure is met in both
looks on the dev reference.

**The pressure rule's gate (Plan 0017 Phase 3, same machine and flags, r_full 16, r_lod 24,
no `--look`, `--mirror-budget 1930`: 3 043 328 slots and 93 239 records, 2 021 964 224 B,
reserved in 63.0 and 70.7 ms).** Run 1 (06d1f17, load 24.1): `r_full` 16 to 15 to 14 at
pressure 0.920 right after full residency, back to 15 at 0.676 in the flight; run 2 (ef37395,
load 18.3): 16 to 15 at 0.920, back to 16 at 0.688. Both: 0 syncs past the reservation, peak
pressure 0.9197 (slots 0.9197, records 0.6227 in run 2), peak live / budget 0.8836, return hash
match, `r_full` never under 14. Run 3 (b474737, partial sync with its per-chunk check, load 19.8 to
14.9): 16 to 15 to 14 at 0.920, back to 15 at 0.604; 0 deferred chunks, peak pressure 0.9197
(slots 0.9197, records 0.6488), peak live / budget 0.8836, hash match. At 3072 MiB the same
flight makes no change (peak pressure 0.6363 and 0.6473, 0.6200).

## World in RAM: 4 GB, the brick pool and the packed brick (Plans 0014 and 0021)

**Brick-array pool (Plan 0014, retired by Plan 0021).** The pool added at most 8 MiB per world (8192 arrays x 1 KiB); the fly-through held a 4096-array reserve (2326 KiB pooled after the `B` bench, 5850218, dev reference). Plan 0021 retired it: a `Full` brick's box is 72 to 352 B and is allocated on the edit path (11.2 ns per expansion; below).

**The packed brick (dev reference, Plan 0021 Phase 8, ADR-0012, Ryzen 9 5900HS, RTX 3080
Laptop GPU, 8440aa9 with Phase 8's two printouts, exclusive perf lock, 1-minute load 8.4 to
14.2 from other lanes' builds).** A `Full` brick is a mask, an ascending palette and bit
planes in one of five classes (72, 136, 200, 352 or 1024 B by material count), behind the
same 16-byte slot. The autopilot (`flythrough --autopilot --headless --render 1920x1080`,
streamed defaults, alternated with main at 5ca4151 in the same window): **resident chunks peak
at 441 596 664 B and the process `VmHWM` at 965 971 968 B**, against 3 242 091 312 B and
3 886 219 264 B for main (Plan 0002's 3.24 GB and 3.87 GB), under the 4 GB line; a second
Phase 8 run read 441 555 208 B and 1 009 381 376 B. `world_budget` CPU bytes: the level
60 807 552 B (58.0 MiB, against 399.6 MiB in the table above), the streamed defaults
415 231 624 B (396.0 MiB: full 274 067 464, LOD 141 164 160, against 2915.9 MiB). The census
at rest (`--census`): the level's 383 608 `Full` bricks hold 1 material (275 466), 2 (107 325)
or 3 to 4 (817); the streamed defaults' 1 640 292 `Full` bricks and 1 158 516 `Full`
mip-bricks hold 1 or 2. Mirror bytes are unchanged by construction: the level reads
232 436 992 B live.

## The showcase cavern (Plan 0038)

**The showcase cavern beside the level (Plan 0038 close, 2026-10-28, b9f4b08, `world_budget
--source showcase --census` and `--chunks 20,20,8 --census`, seed 1, release, the dev
reference; arithmetic from the generated worlds, no timing):** the showcase's 1176 chunks hold
71 046 `Full` bricks (26 187 of 1 material, 44 859 of 2) against the level's 383 608 in 3200
chunks: CPU bytes 17 620 080 against 60 807 552, mirror bytes 14 453 792 against 62 846 720,
and the fly-through's bounded budget (`level_mirror_budget(world, chunks, contour)`, dig
headroom included) 134 604 544 B against 259 203 328 B. Live in the fly-through: 33 003 744 B
of mirror in 134 604 480 B allocated. Light samples 29 806 of the 1 048 576 reserved (amber
3792, crystal 13 497, amethyst 1552, ember 10 965; the fullest chunk 2880 of its 8192 cap), so
no new VRAM. Phase 5's census at 654d3c6, before Phase 6a moved the ore, read 71 282 `Full`
bricks and 99 326 samples.

## Everything else in VRAM: the overlay, exposure, the emissive history and the probe volume (Plans 0010 to 0052)

**Stats HUD (arithmetic, Plan 0010; ADR-0009).** The overlay holds about 130 KiB of VRAM
under "everything else": a 128 KiB cell buffer at the 256 x 128 cap layout (`u32` per cell),
a 1 KiB sample buffer (256 `f32`), the font and a small parameter block, under the 200 KiB ADR-0009 states.

**Eye adaptation (Plan 0040 close, 2026-10-28; ADR-0033).** `Frame::frame_bytes` on the level
at 1920x1080 internal (same quiet runs as §2's eye-adaptation reading, both adapters): 254 216 224
B at main 05a3a28, 254 476 352 B at 8a3fff3, +260 128 B: the meter's 240 x 135 tiles (259 200 B),
the 32-byte state and its uniform copy, the pass's 96-byte parameters and three 256-byte
read-back buffers. The plan projected +0.26 MB.

**The emissive accumulation in `f32` (Plan 0047 Phase 2, the close's reading at v0.36.0; ADR-0036).** The temporal pass's
accumulation pair is `rgba32float`, 16 B more per lighting pixel. `Frame::frame_bytes` printed by
`flythrough --autopilot --headless --seed 1 --render 1920x1080` (RTX 3080 Laptop, exclusive perf
lock, 1-minute load 7.7, loaded): 184 956 992 B at the default (`own` 1.5, half: 640 x 360
lighting), +3 686 400 B over the merged base (the FSR 2 entry's 181 154 464 B plus the eye
adaptation's meter at 1280 x 720, 116 128 B); 262 770 752 B at scale 1, half (960 x 540
lighting), +8 294 400 B over the eye adaptation's 254 476 352 B. The plan's bar is 16 B per
lighting pixel at most.

**The probe volume on demand (Plan 0052 Phase 4, the close's reading at v0.37.0).** A `Frame`
builds its `ProbeVolume` only on the first encode with indirect light on (or on
`probes()`, `probes_mut()` or a spacing change), so the default frame (indirect off) no longer
holds it. The volume is 54 689 824 B: 12 615 680 + 1 056 768 words of atlases, state and scratch
(54 689 792 B) and its 32-byte uniform. **Reading** (`crates/svet-render/tests/gpu_frame.rs`,
lavapipe, a 64 x 64 frame, exclusive perf lock, 1-minute load 2.2, `1fdac4d`): `frame_bytes`
412 008 B with indirect off, before an encode and after one; 55 101 832 B after an encode with
it on, +54 689 824 B, equal to `ProbeVolume::bytes`; the test asserts the figure. The
fly-through turns indirect light on by default, so its frame is unchanged: `flythrough
--autopilot --headless --seed 1 --render 1920x1080 --adapter NVIDIA` (release, RTX 3080 Laptop,
exclusive perf lock, 1-minute load 9.3 to 17.8, loaded; the close review on `200607c`) prints
frame targets 184 956 992 B, the 0047 figure above, of which the probe volume is 54 689 824 B
(atlases 50 331 648 B, state 131 072 B, update list, rays and uniform 4 227 104 B, spacing 16).
With `--indirect off` it would hold 130 267 168 B (arithmetic, not read). The saving is every
engine `Frame` at `Lighting::default()`, the render tests' host RAM among them.

## Prefabs and the castle (Plans 0008, 0042, 0083 and 0120)

**Prefabs (arithmetic, Plan 0008; no reading needed).** A `Prefab` holds 2 B of material plus
one mask bit per voxel: a 16³ prefab is 8 KiB + 512 B, a 64³ one 512 KiB + 32 KiB. A parsed
`.vox` model is capped at 256³ per axis (`MAX_MODEL_EDGE`), so the largest `to_prefab`
allocation is about 50 MiB including its index buffer. `StampedSource` holds one rotated copy
of the prefab per placement, so its RAM grows with the placement count, not the prefab count.
**Reading (Plan 0042 Phase 4, 1474e59, `--castle`, release, RTX 3080 Laptop GPU, Ryzen 9
5900HS, exclusive perf lock, 1-minute load 2.4 to 13.0, so loaded and indicative):** the
generated castle keeps 21 of its 27 tiles (600 x 600 x 500 voxels split at 256): its prefabs
hold 343 566 464 B (the sum of `2n + 8 ceil(n / 64)` over the kept tiles), of which the
castle's listed voxels are 13 154 879 (about 8 % of the kept tiles' 161 678 336 voxels; the
rest is the air in each tile's box). The encoded `.vox` is 52 623 529 B. Process peak RSS (`VmHWM`,
streamed seed 1, headless, `--frames 3000`, 1280 x 720) is 1 242 440 to 1 331 404 kB
with the castle against 949 184 to 986 124 kB without it, three runs each: about 260 to 350
MiB more, the prefabs' 328 MiB plus the build's transients. Chunk generation over the 990
chunks the castle meets (`examples/castle_gen`, single thread, three runs, load 9.1 to 6.3):
mean 423.5 to 427.9 us and p99 2258 to 2380 us per chunk with the castle, against 186.2 to
188.6 us and 1650 to 1710 us for the hall alone.

**Prefabs as bricks (Plan 0083 Phase 3, ADR-0066).** A `Prefab` is now a grid of 8³ bricks,
`ceil(size / 8)` per axis: a brick whose voxels inside the box are one material and one write
bit is a 4-byte word, any other a word and 1088 B (512 materials and a 512-bit mask). A 64³
all-rock prefab holds 512 words (under 4 KB), one with a stray voxel in every brick 512 x 1088
B (about 557 KB, 1 % over the dense 544 KiB). **Reading (Plan 0083 Phase 3, the castle's
soak test `the_whole_castle_holds_its_parts`, Ryzen 9 5900HS, CPU only, three dev lanes
running):** the 21 kept tiles hold 44 966 592 B in bricks against the 343 566 464 B dense,
13.1 %.

**Reading (Plan 0120's creative pass, 2026-12-08, the castle rebuilt in `apps/castle`, RTX 3080
Laptop host, release, `--castle` start-up lines):** the hills' castle (the church in the
crusader fortress, `--source outdoor --castle`) is 139 models, 30 545 884 voxels listed,
`prefab_bytes` 146 082 780 B against the plan's bar of 200 MB (dense 609 586 586 B); the cave's
(the church in the hall's fortress) 66 models, 47 980 971 voxels listed, 59 559 992 B (dense
481 779 364 B), against 45 MB before the plan. The hills write no plinth voxels: the ground
under the outer wall is a source fill, not prefab bytes. Per phase: `docs/plans/logs/0120.md`.

**`castle_gate_golden`'s build bar (2026-11-05, tree on 42e39ce, lavapipe, Ryzen 9 5900HS, exclusive perf lock, 1-minute load 4.53 to 5.59, so loaded).** `VmHWM` read right after `gate_world`, before a device opens, under a bar of 300 MiB: 164 642 816 B cold, 164 888 576 B warm, 173 621 248 B with `MESA_SHADER_CACHE_DISABLE=true`; 469 794 816 B with every tile built, which fails it. The whole process's peak, printed with no bar: 1 175 887 872 B cold, 1 002 000 384 B warm, 1 171 296 256 B with the cache disabled. This bar replaces the 1 GB figure in Plan 0042's Phase 3 done-when, whose whole-process peak is the frame's and cannot see the tiles it builds. The real RAM budget stays the autopilot's `VmHWM` in section 3.

## Everything else in VRAM: the frame's targets since FSR 2 became the default (Plans 0055 to 0062)

**`frame_bytes` under the fly-through's FSR 2 default (Plan 0055 Phase 2, tree on 4ec2b34).**
The fly-through's `frame targets` line at scale 1.5: 1080p FSR 2 309 377 468 B against ours
184 957 040 B; 2530 x 1378 FSR 2 483 147 556 B against ours 273 897 312 B. `Frame` alone at 1080p
output (`frame_bytes_under_fsr2_swap_the_histories_for_fsr2s_inventory`, lavapipe): FSR 2
254 687 644 B against ours 130 267 216 B.

**`frame_bytes` with the table as the emissive store (Plan 0057 Phase 7, 2de29c6, `frame_bytes_hold_the_table_and_no_emissive_history`, lavapipe).** 223 130 488 B asserted at the default, where lavapipe's 128 MiB storage binding holds the table at 2^21 cells; 323 793 784 B at 2^22, the size on the RTX (+ 100 663 296, arithmetic). Against Phase 6's 163 488 480 B: the table + 58 720 256 at 2^21 (+ 159 383 552 at 2^22, 201 326 592 B in all), the blend list 921 616, the walk's 92, the blend's 44. About 22 % of section 3's 1.5 GB line for everything else in VRAM at 2^22. The owner gave no words on the figure.

**`frame_bytes` under the loaded light (Plan 0059 Phase 12, 393aa68, the autopilot's exit line, RTX 3080 Laptop GPU, 2530 x 1378 from 1687 x 919, FSR 2 at 1.5).** The default live queue 888 490 396 B against the table's 620 054 940 B in the same build (+268 435 456 B). The store's use: 1.8 MB at the hall's 445 chunks, 15.4 MB at the level's 3168 (Phase 9's vein run).

**`frame_bytes` with the direct target (Plan 0058 Phase 2, 4854340, `frame_bytes_hold_the_direct_pair` and `frame_bytes_hold_the_store_and_no_emissive_history`, lavapipe).** The direct target and its accumulation pair, three `rgba16float` textures on the lighting grid, add 5 529 600 B at 1280 x 720 internal on the half tier (640 x 360 lighting pixels; the 1920 x 1080 runs' internal size under FSR 2 at 1.5). That takes the inventory to 124 737 616 B before the store's pool and 258 955 344 B with lavapipe's 128 MiB pool. The lights uniform (2064 B at sixteen slots) is not counted in `frame_bytes`.

**`frame_bytes` with the entity mirror (Plan 0062 Phase 5, c872cb1, `entity_bytes_are_in_the_inventory`, lavapipe, 192 x 108).** `Frame::frame_bytes` adds `EntityMirror::bytes()`: the tree (4096 B), the instances (65 536 B) and the default 8 MiB pool, 8 458 240 B in all, asserted against the layout constants. The frame reads 10 415 696 B with the default mirror and 2 027 088 B with no pool. The fly-through's report at 1920 x 1080 reads 531 067 340 B of frame targets, 8 458 240 B over the start commit's 522 609 100 B. Under 1 % of the 1.5 GB line.

## The outdoor worlds' mirror and the entity pool (Plans 0032 and 0078)

**The outdoor hills under the sky (Plan 0032 Phase 7, a68f2659 plus Phase 7's tree, release, headless, `flythrough --source outdoor --headless --seed 1 --render 1920x1080 --frames 300`, the frame line at the last frame).** `frame targets` 531 538 620 B with a sky and 531 067 340 B with `--sky off` (the sky's LUTs, 471 280 B), the same on the RTX 3080 Laptop GPU and on RADV RENOIR. The mirror's live bytes at the last frame: outside 12:00 285 238 700 B (RTX, the median run) and 304 608 364 B (RADV, whose slower frames reached full residency), inside 12:00 269 203 308 B and 306 412 780 B; at full residency (`full residency after` line, RTX) 304 608 364 B live of 3 221 014 080 B allocated, pressure 0.620, 17 077 full and 40 700 LOD-only chunks. The level and the cave with no sky at 356b32a1: 531 067 340 B targets, mirror 62 846 848 B and 472 331 756 B (RTX).

**The forest (Plan 0032 Phase 8, a66a9463 plus Phase 8's tree, the runs of `docs/nfr/02-frame-budget.md`'s forest table, the frame line at the last frame).** The mirror's live bytes at the forest spawn: `--trees none` 268 186 796 B (RTX) and 298 150 124 B (RADV); fill 128 320 444 012 B and 341 251 244 B; fill 64 314 235 820 B and 340 823 788 B (every run unsettled at frame 270; RADV's slower frames streamed further). The tree library is 64 shared prefabs (16 variants, 4 turns), unmeasured.

**The entity pool's bound and its waste (Plan 0078, `reload_n_times_keeps_the_pool_bounded`, `reading::the_waste_of_a_seeded_sequence` in `crates/svet-render/tests/entity_pool.rs`, deterministic, CPU).** The pool frees a model's volumes by handle into a coalescing free list, so its bytes in use equal the live models' distinct volume bytes after every free; the buffer stays 8 458 240 B at the defaults. Waste, over a seeded 10 000-call sequence of uploads and frees (one in three a free) over the default 8 MiB pool, sizes a one-voxel part, the walker's three parts, a 16-voxel and a 64-voxel cube, a quarter of them the largest: 6661 uploads; at the live peak (8 370 328 B of 8 388 608 B) the free bytes outside the largest hole are 0.16 % of the live bytes; the worst with the pool at least half live is 14.48 %. 875 refusals had the free bytes to hold the model in no one hole (a `clear` and re-upload answers them; the fly-through's `entity pool reset`), 648 found the pool full. Machine-independent; read at e8fcda3d.

## The column map and the baked store's record (Plans 0086 to 0100)

**The column map (Plan 0086 Phase 9, ADR-0070's amendment, arithmetic).** An `r32sint` texture of one texel per 2 x 2-voxel column over the mirror window's footprint, `(W 32)^2 x 4` B (`GpuWorld::column_map_bytes`): 10 653 696 B at the fly-through's streamed window of side 51 (r_lod 24, hysteresis 1), about 0.7 % of section 3's 1.5 GB line for everything else in VRAM. The CPU keeps a sheet of 1024 B per mirrored chunk that holds an opaque voxel. Not read on a device.

**The column map's coarse levels (Plan 0100 Phase 5b, `key horizon walk`; arithmetic, `GpuWorld::column_coarse_bytes`).** Rows under the map in the same texture hold the largest top of each 8 x 8 cells and of each tile, written with every tile whatever the setting: 182 784 B beside the map's 10 653 696 B at a window of side 51 (Floor, Performance, High), 104 832 B beside 6 230 016 B at side 39 (Portable); under 2 % of the map. Not read on a device. **Closed (Plan 0104 Phase 6a, arithmetic):** the rows are removed with `key horizon walk` (`GpuWorld::column_coarse_bytes` with them); the texture is the map alone, `(W 32)^2 x 4` B, and returns 182 784 B at side 51 (1632 x 1660 texels to 1632 x 1632: 10 836 480 B to 10 653 696 B) and 104 832 B at side 39 (1248 x 1269 to 1248 x 1248: 6 334 848 B to 6 230 016 B). `GpuWorld::column_map_bytes` reads those totals.

**The sky visibility channel in the store's record (Plan 0086, ADR-0070; the close review's runs of 2026-11-19 above in `02-frame-budget.md`, release, drained, loaded).** A record is 9 words (36 B) from 7: +8 B, +28.6 %, as projected. The store's live bytes at the last frame (the frame line's `store`): the hills at noon 10.6 MB over 1773 chunk blocks on the RTX 3080 Laptop (10.3 MB over 1708 on the RADV RENOIR; Plan 0032 Phase 8 read 8.8 MB on the hills before the channel, unsettled at frame 270), the forest at 15:00 11.9 MB over 1720 and 1726 blocks (15.5 MB before, at a different residency). The mirror's live bytes are unchanged by the plan (309 232 364 B on the hills, 340 840 748 B in the forest). The column map's 10 653 696 B above is arithmetic still; the frame line does not print it.

**The key light's words in the store's record (Plan 0095, ADR-0079; the runs of
`docs/nfr/02-frame-budget.md`'s Plan 0095 table, 2026-11-20, release at `b46cb3eb`'s render
code).** A record is 11 words (44 B) from 9: +8 B, +22 % (arithmetic), the far keeping the
baked record as its refinement (the owner's answer at W2). The store's live bytes at the last
frame (the frame line's `store`): the forest at 15:00 12.7 MB over 1585 to 1596 chunk blocks
(RENOIR, undrained), 13.5 MB over 1708 (RTX, undrained) and 13.6 MB over 1720 (drained, both
adapters); the hills at noon 11.0 to 12.0 MB over 1581 to 1773 blocks. Plan 0086's close read
11.9 MB in the forest over 1720 blocks and 10.6 MB on the hills over 1773 at 9 words. The frame
targets are unchanged.

## CPU memory beside the resident chunks: the shells map and the slot images (Plans 0096 and 0107)

**The stream workers' shells map (Plan 0096, ADR-0080 rule 1; the `bake queue:` and `bake
queue census:` lines of the lane's runs under `live/p9r/`, release at `91003891`'s tree,
headless, Ryzen 9 5900HS, 2026-11-23).** The map the workers keep for the no-face verdict (a
full chunk's six border layers' opaque and solid bits and its verdict, `bake/seal.rs`) holds,
at full residency: the forest at 15:00 52 210 056 B over 17 077 shells at Floor (r_full 16)
and 22 938 088 B over 7 153 at Portable (r_full 12); the hills at noon 48 686 472 B and
21 332 456 B. That is 2 851 to 3 207 B a shell (arithmetic), CPU memory, about 1.2 % of
section 3's 4 GB line for the world in RAM. The verdict costs a worker 29.6 to 39.3 us a
chunk in the mean. Not checked: whether the resident chunks' figure above counts the map.

**The mirror's slot images held between a worker and the sync (Plan 0107 Phase 5, ADR-0056,
2026-11-27, release at `103e6715`, Ryzen 9 5900HS; only under `--mirror-pack workers`).** The
hook's cap is 67 108 864 B (`DEFAULT_IMAGE_CAP_BYTES`). Peak held, chunks refused by the cap:
the RTX cave bench 67 108 288 and 67 108 608 B, 904 and 821 (2.0 and 1.9 % of the chunks); the
RENOIR's cave 67 108 736 B, 738 (3.3 %); the forest glide 25.4 to 26.6 MB, none; the eight-CPU
stand-in's cave 38 216 448 B and fresh forest 16 262 144 B, none. Held at the run's end: 0 in
every run. An image is 6 to 18 us of a worker's time in the mean; the bench of Phase 2
(`apps/flythrough/benches/slot_image.rs`, loaded) read 6 784 B held for a near-solid chunk
and 35 520 to 35 776 B for a cave surface chunk and a forest canopy chunk. Process peak RSS (`VmHWM`) `inline` /
`workers`: RTX cave 1651 and 1633 / 1671 and 1706 MB, forest 1319 and 1414 / 1304 and 1313,
RENOIR cave 830 / 771, stand-in cave 1711 / 1635, stand-in fresh forest 1167 / 1342 (one run
an arm). Under the default (`inline`) no image is made and nothing is held.

**The decoration pass on the hills (Plan 0113 Phase 5, 2026-12-01, f3bd8fe3 plus Phase 5's
tree, Ryzen 9 5900HS, exclusive perf lock).** `OutdoorSource` seed 1 streamed around the
`outside` spawn at the fly-through's default residency (r_full 16, r_lod 24, h 1: 17 077 full
and 40 700 LOD-only chunks), without and with one decoration rule (any non-air voxel under 8
voxels of sky becomes a new material, reach 8). `Full` bricks of full chunks 770 391 and
785 297 (+1.9 %); `Full` mip-bricks 551 378 and 561 742 (+1.9 %). CPU bytes 299 625 424 and
339 278 464 B (+13.2 %). Mirror bytes in the uploader's layout (`world_budget`'s count:
slots by bin, records, the `W^3` table, material rows) 304 608 556 and 345 676 716 B (290.5
and 329.7 MiB, +13.5 %): full 143 755 008 and 165 774 016 B, LOD 160 322 176 and
179 371 328 B. Rig and raw lines: [Plan 0113's readings log](../plans/done/logs/0113.md), Phase 5.

## Planted content: the grown item tables (Plan 0122)

**The tables of grown items (Plan 0122 Phase 4, 2026-12-02, 73677f10, Ryzen 9 5900HS, loaded).**
Each item stores one prefab and its far copies; the z turns are views of it. `--woods first`
(Plan 0116's rows): 26 items, 3 110 444 B. `--woods sizes` and `biomes` (the shrubs to the
giants): 52 items, 41 137 840 B of prefabs and 12 753 032 B of far copies, **53 890 872 B**,
under the plan's 192 MB cap (its projection about 125 MB). A giant broadleaf variant stores
4 684 632 / 1 485 916 B (base / far) and its build peaks at +5 740 KiB of RSS over the start
on the brick-sparse builder. Not read: the near census and the far mirror under `biomes`
(`world_budget` has no `--woods` arm). Every figure: [Plan 0122's readings log](../plans/done/logs/0122.md),
Phases 1, 3 and 4.

## The change feed: the index and the edit ring (Plan 0132)

`world_budget --stream 16,24 --seed 1` (release, the cave's unbounded source, the outdoor
residency): `feed: 57777 entries (0 gone), 0 ring, 7699684 bytes (7.34 MiB, 133.3 B an
entry)` (68336a57). The hash map sits just past a doubling (114 688 slots), so the figure is
its high side. With both caps full (4 096 `Gone` entries, 4 096 ring entries) about 8.3 MiB,
by arithmetic. The per-chunk brick masks it replaced held about 1.0 MiB at the same residency
(arithmetic). Against section 3's 4 GB of RAM: 0.2 %.

## The frame targets with the lighting at the render resolution (Plan 0136)

The fly-through's `frame targets` line at 1920 x 1080 output on `67ed9da6` (RTX 3080 Laptop and
RADV RENOIR alike): Floor, FSR 2 at 2 from 960 x 540, 533.9 MB outdoors and 532.0 MB in the
cave; High, native, 921.4 MB and 900.8 MB. Every lighting target is the hit buffer's size and
the half tier's second hit buffer is gone. `Frame::frame_bytes` at 1280 x 720 with no upscaler
reads 164 342 312 B (100 137 616 B with the half tier and its hit buffer, before Plan 0133's
removals took 104 B more), asserted by
`gpu_frame`'s `frame_bytes_hold_the_store_and_no_emissive_history`. Against section 3's 1.5 GB
for everything but the world: 36 % at Floor, 61 % at High.

## The far field's bytes with porous far copies (Plan 0142)

Plan 0142 Phase 5 (`live/p5-vram.sh`, tip `5216b71c`, RTX 3080 Laptop, High, 1920 x 1080,
`--hud`, census at frame 3000 after the far fill; exclusive perf lock a run, loads 0.8 to 2.6;
quads from the census line, the column tiles and level tables from `FarStats`):

| scene | filled after the first frame | live quads l1 / l2 / l3 (M) | pool live / top / capacity (M) | far live bytes | mirror | world live total |
|---|---|---|---|---|---|---|
| forest spawn | 11.8 s | 29.65 / 7.28 / 4.47 | 41.40 / 45.39 / 57.0 | 331.2 + 156.1 + 1.2 = 488.5 MB | 487.8 MB | 976.3 MB |
| grown woods `biomes`, vista | 28.0 s | 17.66 / 19.39 / 13.24 | 50.29 / 55.22 / 57.0 | 402.3 + 156.1 + 1.2 = 559.6 MB | 487.5 MB | 1047.1 MB |

Reserved: the quad pool's `mesh_bytes` 460 983 504 B (19.0 million quads a level at 8 B), the
column tiles 156 070 268 B and the level tables 1 245 876 B, **618.3 MB** against the owner's
0.65 GB (answer 5, 2026-12-15). `GpuWorld::mirror_bytes` counts the pool's live units, the
mirrored records, the chunk table and the material rows and leaves the far quad pool, its
columns and tables out, so the world's live total is the two summed; the cave, with no far
field, reads 503.0 MB. Process peak 3.69 GB at the forest, 3.04 GB under `biomes`.

The pool was sized from the census set's porous peak, 45.39 million quads at the forest's
spawn (`83d9f029`), plus a quarter: 57.0 million. `biomes` read later at 55.22 million, 96.9 %
of it; nothing was refused. Whether the pool rises by the same rule (to about 69 million and a
far budget of about 0.72 GB reserved) or the rule becomes "the census peak fits" is the owner's
question at Plan 0142's close.

**The owner's answer (2026-12-15): the pool rises by the rule.** The census peak is `biomes`'
55.22 million quads (the forest's spawn 45.39); a quarter more is 69.0 million, 23.0 million a
level. Reserved, read from the load's `FarStats` (RTX 3080 Laptop, High, 1920 x 1080, the
forest's vista, headless, exclusive perf lock, load 3.05): `pool_quads` capacity 69 000 000,
`mesh_bytes` 556 983 504 B (552.0 MB of quads at 8 B), the column tiles 156 070 268 B and the
level tables 1 245 876 B, **714.3 MB** against the raised budget of 0.72 GB reserved (the
quads alone with the columns and tables: 552.0 + 156.1 + 1.2 = 709.3 MB). The live bytes above
were read with the pool at 57.0 million and are not read again.

## Clip-record 1-unit masks and mirror live VRAM (Plan 0151)

Settled mirror live VRAM (`flythrough --headless --adapter NVIDIA --profile floor --render
1920x1080 --hud --settle-far --frames 10 --lamp off`, `a8109e53` vs `e04bee86`, ROG Zephyrus G15
GA503QS, RTX 3080 Laptop 8 GB, exclusive perf lock, `live/p5-vram/`): prepending `1` to `BINS`
and uploading 1-unit (`64 B`) 1-bit opaque masks (and `0`-unit solid sentinels) for `ClipChunk::Cells`
in `upload_clip_record` cuts clip-record mirror VRAM by `77-94%` with bit-identical far-field
quad counts (`44,473` clips x 3 levels).

| scene | `full residency` mirror live | settled `mirror` live | clip-record mirror delta | `gpu pool` live slots (unit frac) | `peak RSS` |
|---|---|---|---|---|---|
| `outdoor` base (`a8109e53`) | 325.64 MB | 432.68 MB | 107.04 MB | 1,911,910 (0.095) | 5,192.1 MB |
| `outdoor` tip (`e04bee86`) | 316.32 MB | **340.65 MB** (-92.03 MB, -21.3%) | **24.33 MB** (-82.71 MB, -77.3%) | 1,816,743 (0.067) | **4,641.8 MB** (-550.3 MB) |
| `ruins` base (`a8109e53`) | 221.54 MB | 440.21 MB | 218.67 MB | 1,522,746 (0.097) | 4,974.9 MB |
| `ruins` tip (`e04bee86`) | 217.31 MB | **230.52 MB** (-209.69 MB, -47.6%) | **13.20 MB** (-205.47 MB, -94.0%) | 962,140 (0.033) | **4,123.1 MB** (-851.9 MB) |

In the 1,800-frame ABBA flights (`live/p5-abba/`), process peak RSS dropped `5,230.7 -> 4,713.7 MB`
(`-517.1 MB`, `-9.9%`) on `outdoor` and `4,770.1 -> 3,837.3 MB` (`-932.8 MB`, `-19.6%`) on `ruins`.
Unit-level outdoor clip-record pool units (`flythrough::gpu_far_field::clip`, llvmpipe, seed 1,
`r_clip = 4`) fell from `60,538` units (`3,783 KiB`) to `14,925` units (`932 KiB`, `-75.3%`,
`2,832` solid multi-material bricks at `0` units).

## Shared quad index buffer (Plan 0144) and `Rgba16Float` frame targets (Plan 0149)

Moved from `docs/nfr.md` section 3 (Plan 0168).

- **Plan 0144 (`c0d67757`, ROG GA503QS, Ryzen 9 5900HS, RTX 3080 Laptop 8 GB):** shared `u32`
  quad index buffer (24 B per quad of the largest uploaded mesh, inside `mesh_bytes`; 64-cell
  bound 18.9 MB). Forest (Floor and High): `mesh_bytes` 558.6 MB (index buffer 1 574 352 B for
  65 598 quads), far reserved 715.9 MB, live pool 41.40 M quads, far live 490.1 MB, mirror live
  487.8 MB, world live total 977.9 MB. Hills: `mesh_bytes` 557.5 MB (index buffer 536 376 B for
  22 349 quads), far reserved 714.8 MB, live pool 15.00 M quads. Ruins: `mesh_bytes` 557.3 MB
  (index buffer 326 088 B for 13 587 quads), far reserved 714.6 MB, live pool 25.90 M quads.
- **Plan 0149 (`6ad8000c`, RTX 3080 Laptop 8 GB):** narrowing `r.color` to `Rgba16Float` and
  removing `luma_mip5` and `auto_exposure` cut frame-target VRAM to 377.4 MB at Portable 720p
  (-1.84 MB from 379.3), 502.2 MB at Floor 1080p (-4.15 MB from 506.3), and 877.2 MB at High
  1080p (-16.59 MB from 893.8).

## Static prefiltered far normals and `SunTerms` retirement (Plan 0156)

Paired readings (`main` `05ff1594` vs Phase 5 tip `696a9ef8`, ROG Zephyrus G15 GA503QS, RTX 3080
Laptop 8 GB `live/p5-rtx-abba/` and RADV RENOIR `live/p5-radv/`, `--settle-far`, 2026-12-20;
Phase 3 breakdown in [`docs/plans/logs/0156.md`](../plans/done/logs/0156.md)):

- **`GpuWorld` VRAM saved (`-97.81 MiB` on Floor/High, `-80.96 MiB` on Portable):** narrowing
  `level_store` from `Rgba32Uint` to `Rg32Uint` cuts `FarStats::column_bytes` from `156,070,268 B`
  to `96,126,844 B` (`-59,943,424 B` / `-57.17 MiB`), dropping `far levels` live VRAM by `57 MiB`
  across every outdoor scene (`forest` `465 -> 408 MiB`, `hills` `264 -> 207 MiB`, `ruins`
  `310 -> 253 MiB` on Floor/High; `forest` `431 -> 374 MiB`, `ruins` `263 -> 205 MiB` on
  Portable). Deleting `near_store` reclaims an additional `-42,614,784 B` (`-40.64 MiB`,
  `1632x1632 Rgba32Uint`) on Floor/High and `-24,920,064 B` (`-23.77 MiB`, `1248x1248`) on
  Portable, for **`-102,558,208 B` (`-97.81 MiB`)** total `GpuWorld` VRAM saved on Floor/High
  (exceeding the `>= 80 MiB` target) and reducing far reserved VRAM from `714.3-715.9 MB` to
  `~654.4-656.0 MB` (against the `0.72 GB` far-field budget).
- **Frame targets (`frame targets` line, `+Targets::sun_half`, `-FarSun::kept`):** adding half-res
  `Rgba8Unorm` `Targets::sun_half` adds `+230,400 B` (`+0.22 MiB`, `377,428,980 -> 377,659,380 B`)
  on Portable 720p, `+518,400 B` (`+0.49 MiB`, `529,796,420 -> 530,314,820 B`) on Floor 1080p,
  and `+2,073,600 B` (`+1.98 MiB`, `904,820,660 -> 906,894,260 B`) on High 1080p (and `+921,600 B`,
  `164,342,312 -> 165,263,912 B` at `1280x720` in `svet-render::gpu_frame`), while retiring
  `FarSun::kept` saves `-2,097,152 B` (`-2.00 MiB`) of pass scratch VRAM.

## Append-only `GpuWorld` material slab (Plan 0170, ADR-0125)

- **Pre-allocated `MAX_MATERIALS = 4096` GPU material buffer (`2013c007`, ROG Zephyrus G15 GA503QS,
  RTX 3080 Laptop 8 GB & llvmpipe Mesa 26.2.5, 2026-12-20; `crates/svet-render/tests/gpu_mirror.rs`):**
  `GpuWorld` allocates `4096 × 64 B = 262,144 B` (`256 KiB`, `< 0.02 %` of §3's 1.5 GB budget) once
  at mirror creation so runtime `.vox` imports append material rows via incremental `sync` writes
  with zero buffer reallocation and zero bind-group rebuilds (`bind_groups_built` delta `0`).

## Optical liquid targets, 4-corner water tints and far bed materials (Plan 0034, ADR-0029)

Measured on ROG Zephyrus G15 GA503QS (RTX 3080 Laptop 8 GB, `live/p5-timing/vram-*`, `c168c63d` +
Phase 5, 2026-12-21) and verified by `svet-render::gpu_liquid::dry_worlds_keep_zero_liquid_frame_bytes`:

- **Dry worlds (`cave`, `outdoor`, `castle`):** **`+0 B`** `frame_bytes` (liquid targets stay
  unallocated), **`+0 B`** `water_tints`, **`+0 B`** `level_materials`, **`+0 B`** `GpuWorld`
  material slab (`LiquidOptics` packs into the existing `MATERIAL_FLOATS == 16` row, `256 KiB`
  unchanged).
- **Lazy internal-res liquid targets (`32 B/px`: `liquid_rec` `Rgba32Uint` `16 B` + `liquid_add`
  `Rgba16Float` `8 B` + `liquid_mul` `Rgba16Float` `8 B`):**
  - `Portable` (`640 x 360` internal, `1280 x 720`): `377,774,580 -> 385,147,380 B` (**`+7,372,800 B` / `+7.37 MB`**).
  - `Floor` / `Rich` (`960 x 540` internal, `1920 x 1080`, incl. `27,622,080 B` bloom):
    `530,574,020 -> 547,162,820 B` (**`+16,588,800 B` / `+16.59 MB`**, `36.5 %` of `1.5 GB`).
  - `High` (`1920 x 1080` internal, incl. `27,622,080 B` bloom): `907,931,060 -> 974,286,260 B`
    (**`+66,355,200 B` / `+66.36 MB`**).
- **Lazy `GpuWorld` liquid metadata (liquid worlds only):**
  - `water_tints` (`Rgba32Uint`, `16 B`/column): `256 x 256` centered (**`1,048,576 B` / `1.00 MiB`**)
    on far-field liquid worlds, `16 * W_x * W_y` on near-only liquid worlds.
  - `level_materials` (`R16Uint`, 3 clip layers, mip 0): **`3,250,176 B` (`3.10 MiB`)** on
    Floor/Rich/High (`W = 23`), **`2,217,984 B` (`2.12 MiB`)** on Portable (`W = 19`).

## Shared `Turned` placements in `StampedSource` and `World::stamp` (Plan 0160)

- **Multi-placement prefab RAM (`afdc300e` / `a5704060`, ROG Zephyrus G15 GA503QS, Ryzen 9 5900HS,
  RTX 3080 Laptop 8 GB, 2026-12-21; `crates/svet-world/tests/cpu/stamp.rs`):** storing
  `prefab::Turned` (`(Arc<Prefab>, Rot)`) over `Arc`-backed `Prefab` brick buffers cuts
  `1,000` rotated placements of one `64^3` full-brick prefab (`559,176 B`, `512` full bricks)
  from `~533 MiB` materialised copies to `< 2 MiB` placement-table/BVH overhead beyond the
  single shared `Arc<Prefab>` (`Arc::strong_count == 1001`). Under `--source outdoor --castle
  --castle-shot skyline --far-field on` (`1280x720` Floor, `--settle-far`, exclusive perf lock,
  load `4.95–5.80`: loaded, indicative), `castle: placed in 0 ms` with process peak RSS
  `2,292 MiB` (`--trees none`) and `2,412 MiB` (default sparse trees) vs `1,957 MiB` bare hills.

## Sparse `4^3`-block `EntityMirror` (`512` bodies / `2048` parts, Plan 0172, ADR-0127)

Measured on ROG Zephyrus G15 GA503QS (RTX 3080 Laptop 8 GB & llvmpipe, Plan 0172 Phase 4 over
`87611731`, 2026-12-21) and verified by `svet_render::entities::tests::sparse_volume_bytes_skip_empty_blocks`
and `gpu_entities::sparse_pool::sparse_300_bodies_match_reference_hits_outlines_motion_and_sun_shadows`:

- **Reserved `EntityMirror` VRAM (`EntityMirror::bytes()`):** **`33,849,344 B` (`32.28 MiB`)** =
  `32,768 B` BVH tree (`1024` nodes) + `262,144 B` instances (`2048 x 128 B`) + `33,554,432 B`
  (`32 MiB`) `VolumePool` (**`+24.21 MiB`** over the old `8,458,240 B` / `8 MiB` `64`-body /
  `512`-part mirror).
- **G-buffer `hit_info`:** **`+0 B`** — stays `Rgba16Uint` (`12`-bit entity instance record packed
  into `bits 6..15` + `bits 3..4` when `HIT_ENTITY` is set, disjoint from `HIT_REFRACTED` /
  `HIT_UNDER_LIQUID`).
- **Sparse `4^3`-block `VolumePool` occupancy:** empty `4^3` blocks allocate `0 B` (`18` words =
  `72 B` per non-empty `4^3` block: `2` occupancy words + `16` palette-byte words). A hollow
  `64^3` wireframe allocates **`14,752 B`** vs **`296,480 B`** dense (**`4.98 %`**, `< 25 %` bar);
  an empty `16^3` part takes `1,072 B`; the 14-part `spider` rig takes `101,144 B` (`102/32768 KB`).
- **Cave Floor 1080p `frame targets` (`live/p4-entities-abba/`):** **`548,763,892 B` (`523.34 MiB`,
  `36.6 %` of §3's 1.5 GB budget)**.

## Night sky 1: star catalogue and night uniform VRAM (Plan 0037)

Read via `Frame::frame_bytes()` on ROG Zephyrus G15 GA503QS (RTX 3080 Laptop 8 GB, Floor 1080p
`live/p5-timing/` and `svet-render::gpu_night`, 2026-12-21):

- **`Night::None` / cave / daylight (`12:00`):** `NightState` reserves **`+0 B`** (`night_data`
  lazily allocated on first `set_star_catalog(Some(..))` or non-empty `set_sky_bodies`);
  `SkyUniform::airglow` adds `+16 B` (`502,951,940 -> 502,951,956 B` Floor 1080p).
- **Active night (`00:00`, `StarCatalog::earth()`, `9,096` BSC5 stars + 16 body slots):**
  `502,951,940 -> 503,123,208 B` (**`+171,268 B` / `~0.17 MB`**, `0.011 %` of the `1.5 GB` Misc
  VRAM budget: `NightUniform` `112 B` + `night_data` `171,140 B` + `SkyUniform` `16 B`;
  `StarCatalog::generate(&StarParams::default())` at `9,000` stars reserves `169,716 B`).
- **Render targets & skybox cube maps:** **`+0 B`** (procedural Milky Way and lunar maria;
  `STORAGE_BUFFERS_NEEDED == 13` and `SAMPLED_TEXTURES_NEEDED == 20` unchanged).

## LRO moon albedo-height pyramid VRAM (Plan 0209, ADR-0148)

Read via `frame targets` on ROG Zephyrus G15 GA503QS (RTX 3080 Laptop 8 GB, `1920x1080`,
`b764a93a2`, `live/p2-abba/`, 2026-12-29) and `svet-render::gpu_night::lro_moon_albedo_relief_and_fsr2_stability`:

- **Active `MoonMap::earth()` (`256 x 256`, 5 mips `256..16` = `43,648` `u32` words in `night_data`):**
  `ruins lake 00:00` Floor `619,012,560 -> 619,187,168 B` and Rich `636,799,440 -> 636,974,048 B`
  (**`+174,608 B` / `+0.17 MiB`** exact: `174,592 B` mip pyramid + `16 B` `NightUniform` growth
  `112 -> 128 B`; total active `NightState` vs `12:00` is **`345,860 B` / `~0.33 MiB`**).
- **`cave` and daylight (`ruins lake 12:00`):** **`+0 B`** (`551,931,892 B` and `618,841,308 B`
  identical to `main b654498eb`; `set_moon_map(None)` drops the allocation cleanly).
- **Bindings:** `+0` new bindings (`STORAGE_BUFFERS_NEEDED == 13`, `SAMPLED_TEXTURES_NEEDED == 25`,
  `gpu_shader_portability` MSL 2.4 clean).

## Quarter-res `SkyLuts::shaft` (Plan 0155), `-Targets::strata` (Plan 0158) and `JOB_BYTES` (Plan 0176)

Moved from `docs/nfr.md` section 3 (2026-12-25):

- **Plan 0155 (`d5c13391`, ROG Zephyrus G15 GA503QS, RTX 3080 Laptop 8 GB, 2026-12-21):** quarter-res
  `Rgba16Float` `SkyLuts::shaft` (capped at `480 x 270`, `+0 B` world/mirror) raised `frame bytes`
  by `+115,200 B` (`+0.12 MB` -> `377.77 MB`) at Portable 720p, `+259,200 B` (`+0.26 MB` ->
  `502.95 MB`) at Floor 1080p, and `<= +1.04 MB` at High 1080p (retired in open
  [Plan 0180](../plans/done/0180-temporal-froxel-volumetrics-valley-fog-and-shafts.md)).
- **Plan 0158 (`210ce380`, lavapipe `1280 x 720`, 2026-12-23):** deleting `HistoryKill::Gradient`,
  `gradient.wgsl` and `Targets::strata` reclaimed **`-819,840 B`** (`FRAME_PASSES` `27 -> 26`).
- **Plan 0176 (`f2a4086d` / `d1cb0f6c`, RTX 3080 Laptop 8 GB, 2026-12-21):** packing 6-face
  `R3G4B3` chromatic sky tints into `TINT_WORD` kept `bake::Store` at `BRICK_WORDS == 11` (`+0 B`
  VRAM, `+0 B` `frame bytes`) and shrank `JOB_BYTES` from `48 B` to `32 B` after retiring
  `KEY_WORD`.

## Multi-species 80-item grown tree library (Plan 0159) and canyon flora table (Plan 0185)

Moved from `docs/nfr.md` section 3 (2026-12-25):

- **Plan 0159 (`d5c6971b`, ROG Zephyrus G15 GA503QS, Ryzen 9 5900HS & RTX 3080 Laptop 8 GB,
  2026-12-21; [`docs/plans/logs/0159.md`](../plans/done/logs/0159.md)):** 80-item multi-species
  `Woods::Sizes` / `Biomes` prefab library holds **`90.08 MB` (`85.91 MiB`)** in RAM (`70.36 MB`
  near + `19.72 MB` far; `--woods first` holds `3.1 MB`; compressed next by
  [Plan 0191](../plans/done/0191-prefab-bit-planes-physics-scaling-and-replay-safety.md)'s `Prefab`
  palette bit-planes). On `vista`/`forest` (`--settle-far`, Floor 1080p): `sizes` default uses
  **`308-309 MiB`** far live (`28.3-28.4 M` live / `31.1-31.2 M` pooled of `69.0 M` capacity),
  `biomes` uses `566 MiB` (`62.13 M` live / `68.11 M` pooled), far reserved holds
  **`654.8 MB <= 0.72 GB`**, and mirror live reads `338.7-389.7 MB`.
- **Plan 0185 (`980dc187`, ROG Zephyrus G15 GA503QS, Ryzen 9 5900HS & RTX 3080 Laptop 8 GB,
  2026-12-22; [`docs/plans/logs/0185.md`](../plans/done/logs/0185.md)):** `ruins::shared_layers` (27
  canyon pinyon, juniper, reed and scrub items) caches **`792,968 B` (`0.756 MiB`)** in RAM
  (`606,660 B` near + `186,308 B` far), with settled `ruins` `far levels` live **`252-260 MiB`**
  (`20.88-21.92 M` quads, `<= 0.72 GB` far budget) and mirror live `188.10-268.59 MB`.

## `Targets::sun_half` retirement ([Plan 0190](../plans/done/0190-lossless-render-and-wgsl-speed-and-safety.md)) and `Prefab` palette bit-planes ([Plan 0191](../plans/done/0191-prefab-bit-planes-physics-scaling-and-replay-safety.md))

- **`Targets::sun_half` removed ([ADR-0136](../adrs/0136-discrete-gpu-frame-budget-without-an-igpu-gate-and-portable-as-a-data-preset.md),
  `dc676432`, 2026-12-25):** bare `1280x720` `Frame::frame_bytes` on lavapipe dropped
  `189,847,464 -> 188,925,864 B` (**`-921,600 B`**; `-0.23 MB` `Portable` 720p, `-0.52 MB`
  `Floor`/`Rich` 1080p, `-2.07 MB` `High` 1080p).
- **`Prefab` palette bit-planes & `Turned` crown clusters (`13f92267`, ROG Zephyrus G15 GA503QS,
  Ryzen 9 5900HS, `build_classes(1, 4, true)`, 80 items, 2026-12-25;
  [`docs/plans/logs/0191.md`](../plans/done/logs/0191.md)):** grown flora table dropped from `90.08 MB`
  (`d5c6971b`; `66.93 MB` at `a7923d9f`) to **`8.98 MB` (`8.56 MiB`: `6.98 MB` near + `2.00 MB`
  far, `-81.10 MB` / `-90.0%`)** with bit-identical `Prefab::id()` content hashes. Runtime `.vox`
  `PaletteRows::resolve` (`e2eec436`) allocates slab rows only for referenced palette indices
  (`chapel.vox` `+510 -> +6` rows across 2 structures).
- **Sparse `EntityMirror` variant palettes ([ADR-0068](../adrs/0068-an-entitys-variants-are-recipes-in-its-model-a-volume-per-part-and-a-palette-per-variant-picked-per-instance.md), [Plan 0085](../plans/done/0085-entity-variants-holding-clips-and-an-entity-stamped-into-the-world.md), `ec88822b`, 2026-12-25):** packing 4-bit `variant_slot` (`bits 24..28`) and `INSTANCE_HIDDEN` (`bit 31`) into GPU instance word `28` kept `INSTANCE_WORDS = 32` and `EntityMirror::bytes()` at **`33,849,344 B` (`+0 B` reserved VRAM)**. Appending deduplicated `256`-word (`1,024 B`) variant palettes only to volumes touched by a remap plus `leg_broken` (`18 x 6 x 16`) raised `spider.rig`'s sparse pool usage from `101,144 B` to **`130,424 B` (`+29,280 B` / `+28.6 KiB`, within `12–32 KiB` budget)**, reclaimed in full by `free_model`.

## Profiler timeline viewport replay rings ([Plan 0193](../plans/done/0193-profiler-timeline-viewport-replay-and-log-retention.md), 2026-12-25)

- **Idle / closed `Profiler` (`c2e4c7ea`, ROG Zephyrus G15 GA503QS, Ryzen 9 5900HS & RTX 3080 Laptop 8 GB):** `0 B` RAM (`ThumbnailRing`, `FramePoseRing`, and `ThumbnailTap`
  are allocated lazily on first `Record` / `Arm` and released on `Clear`).
- **Active 60 s (`3,600`-frame) 2-tier capture (`c2e4c7ea`):** `256x144` RGB8 (`110,592 B`/thumbnail) retains
  `1:1` for the newest `240` frames (`4 s`) and `1:5` (`frame_index % 5 == 0`, `12 Hz`) across the
  remaining `3,360` frames (`912–913` max thumbnails = **`96.19–96.29 MiB <= 110 MiB`**, recycling
  evicted `Vec<u8>` buffers via `Arc::try_unwrap`; dual-ring `60 Hz` + `15 Hz` ceiling verified
  `<= 110 MiB` across `3,600` frames in `profiler_replay.rs`), plus `3,600`-frame `FramePoseRing`
  (`172.8 KiB < 256 KiB`) and `live/profiles/latest/` overwritten single spike bundle on disk.

## Dedicated render-res `spec` target ([Plan 0173](../plans/done/0173-opaque-metallic-and-ggx-specular-shading.md), [ADR-0128](../adrs/0128-opaque-metallic-and-ggx-specular-shading-use-a-dedicated-light-pass-specular-target-and-rich-glossy-reflection-march.md))

- **Render-resolution `rgba16float` (`8 B/px`) `Targets::spec` (`9d2f3c66` / `497c8bc6`, RTX 3080
  Laptop 8 GB & lavapipe, 2026-12-25; [`docs/plans/logs/0173.md`](../plans/done/logs/0173.md)):**
  - `Floor` / `Rich` (`960 x 540` internal, `1920 x 1080` output, measured across `castle` cells):
    `527,376,148 -> 531,523,348 B` (**`+4,147,200 B` / `+4.15 MB`**, `35.4%` of §3's `1.5 GB`).
  - Bare `1280 x 720` (`svet-render::gpu_frame`, lavapipe): `188,925,864 -> 196,298,664 B`
    (**`+7,372,800 B`**).
  - Arithmetic scales: `+1.84 MB` `Portable` (`640 x 360`), `+16.59 MB` `High` (`1920 x 1080`).
  - **`+0 B`** `GpuWorld` material slab or mirror buffers (`Material::metallic` packs into
    `materials[id][2].x`).

## Posed entity world-bake `Prefab` footprint ([Plan 0192](../plans/done/0192-posed-entity-baked-and-stamped-into-world.md), [ADR-0069](../adrs/0069-a-posed-entity-enters-the-world-as-a-baked-prefab-clipped-to-air-through-the-stamp-op.md))

- **14-part posed `dead` spider (`be2e9ad3`, reading at `48998bba`, ROG Zephyrus G15 GA503QS, Ryzen 9 5900HS, `--release`, `death` clip end tick `36`, `Coverage::Half`, 2026-12-26; [`docs/plans/logs/0192.md`](../plans/done/logs/0192.md)):**
  - Resampled bounds `[53, 47, 34]`, `3,798` solid voxels across `155` uniform + `55` packed bricks.
  - **In-memory `Prefab::bytes()`:** **`9,096 B` (`8.88 KiB`)** via [Plan 0191](../plans/done/0191-prefab-bit-planes-physics-scaling-and-replay-safety.md) palette bit-planes.
  - **Wire / `LogFile` prefab-table `Prefab::encoded_len()`:** **`60,062 B` (`58.65 KiB`)** per unique baked corpse (plus `35 B` for the wire kind-`11` `StampPolicy::IntoAir` stamp op).
  - **VRAM:** **`+0 B`** `frame_bytes` and `0` live `EntityMirror` instance slots once `GpuWorld::sync` commits the touched world chunks.

## `5 cm` Notre-Dame pull-evaluated `r_full = 32` residency ([Plan 0177](../plans/done/0177-notre-dame-5-cm-site-and-gothic-masonry.md), [ADR-0132](../adrs/0132-pull-evaluated-5-cm-hybrid-cathedral-source-and-shared-prefabs.md))

Measured on ROG Zephyrus G15 GA503QS (Ryzen 9 5900HS uncapped, NVIDIA GeForce RTX 3080 Laptop GPU
8 GB, `1920x1080` FSR 2 `scale=2`, `World::with_voxel_size(0.05)`, `r_full = 32, r_lod = 32, h = 1`
across `137,065` full near chunks + `3 x 44,473` clip chunks out to `512 m` / `1.024 km`, commit
`f8e04275`, 2026-12-26; [`docs/plans/logs/0177.md`](../plans/done/logs/0177.md)):

- **Near mirror VRAM (`<= 3.0 GB`):** settled **`467.5–484.2 MB` (`0.47–0.48 GB`, met)** across
  `parvis` (`467.5–479.5 MB`, `812,094–864,593` full bricks), `crossing` (`479.3 MB`, `905,040`
  full bricks) and `nave` (`484.2 MB`, `916,009` full bricks); `3,489,612,352 B` (`3.49 GB`) mirror
  slab reserved (`pressure 0.603`, `units 0.059–0.064`). On software adapters with a `128 MiB`
  `max_storage_buffer_binding_size` (`63,550` records on lavapipe), `Run::clamp_radii_to_mirror`
  clamps live `(r_full, r_lod)` from `32` to `22` (`50,965` chunks).
- **Far-field clipmap & misc VRAM (`<= 0.72 GB`, `<= 1.5 GB`):** **`654,541,276 B` (`0.655 GB <= 0.72 GB`, met)**
  reserved (`column_bytes 96,126,844 + table_bytes 1,272,384 + mesh_bytes 557,142,048`),
  **`104–107 MiB` live** across `[44,473, 44,473, 44,473]` clip chunks; `frame targets = 575,734,228 B`
  (`0.576 GB <= 1.5 GB`, wet Seine water world).
- **World & process RAM (`<= 4.0 GB`):** `World` `census resident` across all `137,065` full chunks
  reads **`1,214,188,272–1,220,470,600 B` (`1.21–1.22 GB` ladder)** (`1.96–2.06 GB` `cpu bytes`,
  `86.67–87.09%` `O(1)` `Brick::Uniform` early-outs, `0` per-chunk heap allocations), and warm
  `Floor` 120-frame startup with all `137,065` near + `3 x 44,473` far chunks resident peaks at
  **`3,087,609,856 B` (`3.09 GB <= 4.0 GB` RSS, met)**. Draining `svet-render`'s `BakeQueue` across
  all `12,596` unsealed surface chunks in the `r_full = 32` ball (`--settled-start`) plus NVIDIA's
  `light (rich)` shader compile raises settled process RSS to `6.81 GB` (`Floor`, peak `8.57 GB`)
  and `8.06–8.29 GB` (`Rich`, peak `10.10–10.54 GB`), logged for capping/eviction in
  [`docs/backlog/performance-and-frame.md`](../backlog/performance-and-frame.md).

## Whorled conifers, pine scaffolds and trunk collars ([Plan 0188](../plans/done/0188-whorled-conifer-grammar-and-trunk-collars.md), 2026-12-26)

Readings on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS & NVIDIA RTX 3080 Laptop 8 GB, commit `145ce1bf`,
`planted::reading::grown_library_build_and_ram`, `planted::reading::ruins_shared_layers_build_time`,
and settled `outdoor 08:00` Floor/Rich 1080p; [`docs/plans/logs/0188.md`](../plans/done/logs/0188.md)):

- **80-item grown flora table (`build_classes(1, 4, true)`, bit-plane `Prefab`s post-[Plan 0191](../plans/done/0191-prefab-bit-planes-physics-scaling-and-replay-safety.md)):**
  **`13,157,836 B` (`12.55 MB`)** prefabs + **`3,294,176 B` (`3.14 MB`)** far copies =
  **`15.69 MB` total** (`<= 25 MB` post-`0191` bar **met**; vs `8.98 MB` sparse-cone `0191` baseline
  and `90.08 MB` pre-`0191`).
- **27-item `ruins::shared_layers` canyon flora table:** **`79,620 B` (`0.08 MB`)** prefab RAM.
- **Settled `outdoor 08:00` VRAM (1080p, `44,473/44,473` far chunks):** `far levels` live
  **`241 MiB`** (`<= 0.72 GB` budget; vs `223 MiB` at `fdafa4f8`), `mirror` live **`364.33 MB`**
  (`<= 3 GB`; vs `354.8 MB` at `fdafa4f8`), `frame targets` **`559.15 MB`** (`+0 B` vs `fdafa4f8` +
  Plan 0173 `spec`).

## Kilometre-relief alpine mountains ([Plan 0166](../plans/done/0166-mountains-with-kilometre-relief.md), 2026-12-25)

- **`--source mountains --shot lake --settle-far` (ROG Zephyrus G15 GA503QS, Ryzen 9 5900HS, RTX 3080 Laptop 8 GB,
  1080p `Floor` & `Rich`, exclusive perf lock, `c8d2fc89`, 2026-12-25; [`docs/plans/logs/0166.md`](../plans/done/logs/0166.md)):**
  - Far-field reserved VRAM: `mesh_bytes = 557,290,920 B` (`69.0 M` quad pool) + `column_bytes =
    96,126,844 B` + `table_bytes = 1,272,384 B` = **`654.7 MB` (`0.61 GiB` <= `0.72 GB` budget, met)**.
  - Settled far clip levels (`[44473, 44473, 44473]` of `44473`, `refused = [0, 0, 0]`,
    `deferred_syncs = 0`): L1 `12.97 M`, L2 `13.02 M`, L3 `13.28 M` live quads -> **`39.27 M` live
    / `42.99 M` pooled** (`62.3%` of `69.0 M` pool capacity).
  - Frame targets: `527.4 MB` (`Floor`/`Rich` 1080p); process peak RSS: **`2.51 GB`** (`2,507.7–2,514.9 MB`).

## Temporal froxel volumetrics ([Plan 0180](../plans/done/0180-temporal-froxel-volumetrics-valley-fog-and-shafts.md), [ADR-0133](../adrs/0133-local-participating-media-use-a-temporal-world-meter-froxel-volume-with-bounded-game-writable-emitters.md), 2026-12-26)

Measured via `flythrough` `frame targets` across all 4 RTX 3080 1080p ABBA scenes (`castle`,
`ruins`, `forest`, `cave`, commit `c2b49862`; [`docs/plans/logs/0180.md`](../plans/done/logs/0180.md)):

- **Lazy 3D froxel targets (three `Rgba16Float` D3 volumes + `Rg32Float` depth + `3 KiB` uniform,
  offset by `-0.52..1.04 MB` retired `SkyLuts::shaft`):**
  - `VolumetricQuality::Off`: `24 B` (`+0 B` target allocation; `558,886,228 B` castle/forest,
    `575,475,028 B` wet ruins, `556,947,492 B` cave).
  - `VolumetricQuality::Low` (`Portable`, `96x54x48`): `5.70 MiB` (`5.97 MB`) 3D + `40.5 KiB` depth.
  - `VolumetricQuality::Medium` (`Floor`/`High`, `128x72x64`): **`+14,232,640 B` (`+13.57 MiB`)**
    exact measured delta (`13.50 MiB` 3D + `72.0 KiB` depth + `3 KiB` uniform; `frame targets`
    `573,118,868 B` castle/forest, `589,707,668 B` wet ruins, `571,180,132 B` cave).
  - `VolumetricQuality::High` (`Rich`, `192x108x64`): **`+32,019,520 B` (`+30.54 MiB`)** exact
    measured delta (`30.38 MiB` 3D + `162.0 KiB` depth + `3 KiB` uniform; `frame targets`
    `590,905,748 B` castle/forest, `607,494,548 B` wet ruins, `588,967,012 B` cave).
- All tiers stay well within §3's `1.5 GB` misc VRAM ceiling (`38.2–40.5%`).

## Tropical atoll, coral lagoon and open ocean ([Plan 0183](../plans/done/0183-tropical-atoll-coral-lagoon-and-open-ocean.md), 2026-12-26)

Settled `--source beach --shot shore|overlook --time 12:00 --settle-far` readings on ROG Zephyrus
G15 GA503QS (RTX 3080 Laptop 8 GB, `1920x1080` `Floor` & `Rich`, exclusive perf lock, commit
`2a3e1a02` + Mode-4 cleanup; [`docs/plans/logs/0183.md`](../plans/done/logs/0183.md)):

- **World near mirror VRAM (`<= 3.0 GB`):** **`194.50 MB`** live (`174,235` full bricks,
  `594,313` GPU pool live slots) on `shore`, **`192.21 MB`** live (`160,989` full bricks,
  `571,341` slots) on `overlook` (**met**, `6.5 %` of `3.0 GB`).
- **Far-field clipmap VRAM (`<= 0.72 GB`):** reserved **`654.65–654.70 MB` (`0.61 GiB <= 0.72 GB`,
  met)** (`column_bytes 96.13 MB + table_bytes 1.27 MB + mesh_bytes 557.25–557.30 MB`), `refused =
  [0, 0, 0]`, `deferred_syncs = 0`; settled `far levels` live **`166 MiB`** (`shore`: `4.84 M /
  3.01 M / 1.78 M` = `9.62 M` live / `10.54 M` pooled of `69.0 M` quads) and **`161 MiB`**
  (`overlook`: `4.18 M / 3.06 M / 1.78 M` = `9.02 M` live / `9.89 M` pooled), well below `outdoor`
  (`241 MiB`) and `ruins` (`252–260 MiB`) because uniform pelagic ocean clip chunks skip meshing.
- **Frame targets / misc VRAM (`<= 1.5 GB`):** **`589,707,668 B` (`589.71 MB`)** `Floor` /
  **`607,494,548 B` (`607.49 MB`)** `Rich` (`39.3–40.5 %` of `1.5 GB`, **`+0 B`** vs wet
  `ruins lake`).

## Interior material anatomy in trees and masonry ([Plan 0194](../plans/done/0194-interior-material-anatomy-in-trees-and-masonry.md), 2026-12-26)

Readings on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS & NVIDIA GeForce RTX 3080 Laptop GPU 8 GB,
exclusive perf lock, commit `71212e75`; [`docs/plans/logs/0194.md`](../plans/done/logs/0194.md)):

- **80-item grown flora table (`build_classes(1, 4, true)`, concentric bark/sapwood/heartwood bit-plane `Prefab`s):**
  **`15,728,940 B` (`15.00 MB`)** prefabs + **`3,926,676 B` (`3.74 MB`)** far copies =
  **`18.75 MB` total** (`<= 25 MB` bar **met**; `+3.06 MB` over Plan 0188's `15.69 MB` single-wood
  table).
- **27-item `ruins::shared_layers` canyon flora table:** **`87,876 B` (`0.08 MB`)** prefab RAM
  (`+8,256 B` over Plan 0188's `79,620 B`).
- **`--source outdoor --castle --castle-shot skyline --far-field on` (`1280x720` Floor, `--settle-far`, warm shader cache, default `3,489,449,536 B` mirror budget):**
  - Bit-plane castle prefabs (`139` models, `30,545,884` voxels with ashlar/rubble-core/timber-joist layering): **`16,667,092 B` (`15.90 MiB`**, vs `609.59 MB` dense).
  - Process peak RSS: **`2,343,841,792 B` (`2,235.3 MiB` / `2.18 GiB <= 4.0 GB`**, **met**; below Plan 0160's `2,412 MiB` pre-bit-plane reading).
  - Settled VRAM (`44,473/44,473` far chunks): `mirror` live **`344.83 MB`** (`<= 3.0 GB`, `763,894` full bricks, `pressure 0.548`), `far levels` live **`229 MiB`** (`<= 0.72 GB`), `frame targets` **`430.98 MB`** (`1280x720` Floor).
  - Bare `--trees none` run (cold `light (arms)` compile): `mirror` live **`322.50 MB`** (`703,487` full bricks), `far levels` live **`186 MiB`**, peak RSS `3,113,431,040 B` (`2.90 GiB`, cold shader-compile peak).

## Toroidal shallow-water wave heightfield ([Plan 0184](../plans/done/0184-water-buoyancy-hydrodynamic-drag-and-shallow-water-waves.md), [ADR-0135](../adrs/0135-fixed-point-sub-box-buoyancy-and-toroidal-shallow-water-waves.md), 2026-12-26)

Measured via `flythrough --headless --adapter NVIDIA --render 1920x1080` `frame targets` comparing
`main` (`5ab3932a`) against `plan-0184` (`13880005`; [`docs/plans/logs/0184.md`](../plans/done/logs/0184.md)):

- **Dry worlds (`--source cave --profile floor`):** `551,931,892 B` (`main`) vs `551,931,892 B`
  (`plan-0184`) -> **`+0 B` exact** (lazy `WaterWave` targets unallocated on `!world.has_liquid()`,
  and released on wet-to-dry world switch at `f6798403`).
- **Liquid worlds (`--source ruins --shot lake`):**
  - `Floor`: `589,707,668 B` (`main`) -> `595,999,124 B` (`plan-0184`), **`+6,291,456 B` (`+6.00 MiB` exact)**
    across `2 x 512 x 512 Rg32Float` ping-pong height/velocity textures + `1 x 512 x 512 Rg32Float`
    bathymetry cache (`39.7 %` of `1.5 GB` misc VRAM ceiling).
  - `Rich`: `607,494,548 B` (`main`) -> `613,786,004 B` (`plan-0184`), **`+6,291,456 B` (`+6.00 MiB` exact)**
    (`40.9 %` of `1.5 GB` misc VRAM ceiling).
- `SAMPLED_TEXTURES_NEEDED` (`21`) and `STORAGE_BUFFERS_NEEDED` (`13`) unchanged (`+0` limit raises).

## `5 cm` Notre-Dame *La Forêt*, lead roof and `96 m` *flèche* ([Plan 0178](../plans/done/0178-notre-dame-la-foret-trusses-roof-and-fleche.md), [ADR-0132](../adrs/0132-pull-evaluated-5-cm-hybrid-cathedral-source-and-shared-prefabs.md), 2026-12-27)

Settled `r_full = 32` readings on ROG Zephyrus G15 GA503QS (Ryzen 9 5900HS, NVIDIA GeForce RTX 3080
Laptop GPU 8 GB, `1920x1080` FSR 2 `scale=2`, commit `983fc6af` / tip `5f159730e`; [`docs/plans/logs/0178.md`](../plans/done/logs/0178.md)):

- **Near mirror VRAM (`<= 3.0 GB`):** settled **`391.2–435.0 MB` (`0.39–0.44 GB`, met)** across
  `forest` (`435.0 MB`, `831,196` full bricks), `fleche` (`429.5–429.8 MB`, `788,969` full bricks)
  and `skyline` (`391.2–391.3 MB`, `531,562` full bricks; mirror pressure `0.603`).
- **Far-field clipmap VRAM (`<= 0.72 GB`):** reserved **`0.655 GB`** (`<= 0.72 GB`, met) across
  `L1..L3` including watertight analytical lead roof and `96 m` spire preservation.
- **World ladder RAM & diagnostic `r_full = 18` RSS:** `World` resident ladder across `137,065`
  full chunks at `r_full = 32` reads **`1.13–1.16 GB`** (with full-ball `BakeQueue` settled RSS
  capping at `r_full = 32` owned by [Plan 0204](../plans/done/0204-bounded-streaming-sync-eviction-and-bake-slots.md)).
  Phase 6 diagnostic runs at `r_full = 18, r_lod = 24` measured `133.2–214.8 MB` mirror live,
  `231.5–268.9 MiB` `World` ladder RAM, and **`2.08–2.89 GB <= 4.0 GB`** settled process peak RSS
  (`pool_full == 0`, `refused == 0`, `in_view waiting == 0`).

## Volumetric clouds, 3D noise and Beer Shadow Map ([Plan 0187](../plans/done/0187-volumetric-clouds-cirrus-and-beer-shadow-map.md), [ADR-0030](../adrs/0030-volumetric-cloud-shell-amortised-march-and-projected-shadow-map.md), 2026-12-27)

Measured via `flythrough --headless --adapter RTX --render 1920x1080 --source ruins --shot lake`
`frame targets` comparing `--clouds off` against active defaults (`49ae2a1d8`, Plan 0187 Phase 5;
[`docs/plans/logs/0187.md`](../plans/done/logs/0187.md)):

- **`CloudQuality::Off` (or `set_clouds(None)` / caves):** `595,999,124 B` Floor / `613,786,004 B`
  Rich -> **`+0 B` exact** (lazy 3D noise and cloud targets unallocated; matches pre-0187 `frame targets`
  byte-for-byte).
- **Active clouds (`Floor` `Medium` and `Rich` `High` at `1920x1080` from `960x540`, quarter-res `480x270`):**
  - `Floor`: `595,999,124 B` -> `614,694,108 B`, **`+18,694,984 B` (`+17.83 MiB` exact)** across
    mipped `128^3` base + `32^3` detail `Rgba8Unorm` noise (`9.29 MiB`), `2 x 512^2 Rgba16Float`
    BSM (`4.00 MiB`), `192 x 64 Rgba16Float` `cloud_sky` (`0.09 MiB`), and quarter-res `480 x 270`
    colour/depth ping-pong targets (`4.45 MiB`), `41.0 %` of `1.5 GB` misc VRAM ceiling.
  - `Rich`: `613,786,004 B` -> `632,480,988 B`, **`+18,694,984 B` (`+17.83 MiB` exact)**,
    `42.2 %` of `1.5 GB` misc VRAM ceiling.
- `SAMPLED_TEXTURES_NEEDED` raised `21 -> 23 <= 24` (`+2` via `@group(1)` `Group::Clouds`);
  `STORAGE_BUFFERS_NEEDED` (`13`) unchanged (`+0`).

## Shared `apps/flora` multi-habit tables and analytical far palms ([Plan 0199](../plans/done/0199-tree-habits-broadleaf-scaffolds-and-specimens-inspector.md), [ADR-0141](../adrs/0141-shared-flora-recipe-crate-habit-transforms-and-protocol-driven-specimens-inspector.md), 2026-12-27)

Measured on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS & NVIDIA GeForce RTX 3080 Laptop GPU
8 GB, commit `bc7c5a8d3`, `--release`, `planted::reading::grown_library_build_and_ram` +
`phase3_all_worlds_build_and_ram`, and `live/p5-rtx/` exclusive perf lock;
[`docs/plans/logs/0199.md`](../plans/done/logs/0199.md)):

- **4-world bit-plane `Prefab` + `FarCopy` RAM (`<= 30 MB` Plan 0199 bar, `<= 40 MB` Plans 0199–0200 track cap):**
  - `outdoor` (`82` items across 12 species + 7 ecological `Habit`s): **`17.30 MB`** (`14,578,044 B` / `13.90 MB` prefabs + `3,558,768 B` / `3.39 MB` far copies; `-1.45 MB` vs Plan 0194's `18.75 MB` while adding all 7 habits).
  - `mountains`: **`2.06 MB`**; `ruins`: **`0.11 MB`**; `atoll` (with analytical `L1..L3` coconut-palm `FarCopy` prefabs + multi-plate corals): **`1.06 MB`**.
  - **Combined total: `20.52 MB`** (**met** `<= 30 MB`, leaving **`19.48 MB`** inside the `40 MB` track cap for [Plan 0200](../plans/done/0200-undergrowth-boulders-driftwood-and-fungal-biomes.md)).
- **Settled RTX 3080 Floor 1080p VRAM (`live/p5-rtx/`):** `outdoor 08:00` `mirror` live **`366.24 MB`**,
  `far levels` live **`232 MiB`** (`<= 0.72 GB`), `frame targets` **`573.12 MB`** (`+0 B`); `beach
  shore 12:00` `mirror` live **`194.53 MB`**, `far levels` live **`160 MiB`** (`-6 MiB` vs Plan
  0183's `166 MiB`), `frame targets` **`596.00 MB`** (`+0 B`); `specimens` isolated stage `mirror`
  live **`33.12 MB`**, `far levels` live **`93 MiB`**.

## Cosmetic weather `FallMap` ([Plan 0036](../plans/done/0036-weather-rain-snow-wind-wet-surfaces-snow-cover-lightning.md), [ADR-0031](../adrs/0031-weather-is-cosmetic-client-state-rendered-against-a-fall-map.md), 2026-12-27)

Measured via `flythrough --headless --adapter RTX --render 1920x1080 --source ruins --shot lake`
`frame targets` comparing `--weather off` / `--weather clear` against `--weather storm` / `--weather snow`
(`fd8dbfd65`, Plan 0036 Phase 5; [`docs/plans/logs/0036.md`](../plans/done/logs/0036.md)):

- **Clear weather (`WeatherState::default()`) or `WeatherQuality::Off`:** `614,694,108 B` Floor /
  `632,480,988 B` Rich -> **`+0 B` exact** (`1 x 1` sentinel placeholder; matches `plan-0187`
  `frame targets` byte-for-byte).
- **Active weather (`Floor` `Medium` and `Rich` `High` storm or snow):**
  - `Floor`: `614,694,108 B` -> `631,995,612 B`, **`+17,301,504 B` (`+16.50 MiB` exact)** across
    double-buffered `2 x 1024 x 1024 Rg32Float` `FallMap` (`16.00 MiB`) + portable `512 KiB`
    `fall_map_close` scratch buffer + `+0 B` `precip.wgsl` particle/vertex buffers (`42.1 %` of
    `1.5 GB` misc VRAM ceiling).
  - `Rich`: `632,480,988 B` -> `649,782,492 B`, **`+17,301,504 B` (`+16.50 MiB` exact)**,
    `43.3 %` of `1.5 GB` misc VRAM ceiling.
- `SAMPLED_TEXTURES_NEEDED` raised `23 -> 24 <= 24` (`world_layout` slot `23` `FallMap`);
  `STORAGE_BUFFERS_NEEDED` (`13`) unchanged (`+0`).

## Combined `apps/flora` undergrowth, boulders, driftwood & fungal tables ([Plan 0200](../plans/done/0200-undergrowth-boulders-driftwood-and-fungal-biomes.md), [ADR-0141](../adrs/0141-shared-flora-recipe-crate-habit-transforms-and-protocol-driven-specimens-inspector.md), 2026-12-27)

Measured on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS & NVIDIA GeForce RTX 3080 Laptop GPU
8 GB, commit `43e718cdb`, `--release`, `live/p5-cpu-readings.log`, `live/p5-rtx/`,
`live/p5-rtx-sizes/`, `perf-lock.sh exclusive`; [`docs/plans/logs/0200.md`](../plans/done/logs/0200.md)):

- **Combined 4-world bit-plane `Prefab` + `FarCopy` RAM (`<= 40 MB` track cap):**
  - `outdoor` (`108` items across 12 tree species + 7 `Habit`s + 4-tier undergrowth + boulders + woodland/glowing fungi + crooked buttressed `25–40 m` giant mushrooms + bracket snags/logs): **`18.63 MB`** (`15,700,120 B` / `14.97 MB` prefabs + `3,833,372 B` / `3.66 MB` far copies; `+1.33 MB` over Plan 0199).
  - `mountains` (`31` items: conifers + alpine cushions + damped-bedding talus scree + glacial-lake shore boulders & bleached driftwood): **`2.08 MB`**.
  - `ruins` (`35` items: canyon flora + boulders + driftwood + fern pockets): **`0.12 MB`**.
  - `atoll` (palms + littoral scrub + corals + shore boulders & bleached driftwood): **`1.07 MB`**.
  - **Combined total: `21.89 MB`** (**met** `<= 40 MB`, leaving **`18.11 MB`** headroom).
- **Settled RTX 3080 1080p VRAM (`live/p5-rtx/` & `live/p5-rtx-sizes/`):** `outdoor 08:00` (`sizes`) `mirror` **`349.4 MB`**, `far levels` **`230 MiB`**; `outdoor 08:00` (`biomes`) `mirror` **`375.4 MB`**, `far levels` **`573 MiB`** (`<= 0.72 GB`); `FungalGrove 00:00` `mirror` **`388.9 MB`**, `far levels` **`573 MiB`**; `mountains lake` `mirror` **`225.8 MB`**, `far levels` **`494 MiB`**; `ruins lake` `mirror` **`254.9 MB`**, `far levels` **`258 MiB`**; `beach shore` `mirror` **`185.6 MB`**, `far levels` **`160 MiB`**.

## Active-ring `BakeQueue` RSS and `r_full = 32` `VmHWM` breakdown ([Plan 0204](../plans/done/0204-bounded-streaming-sync-eviction-and-bake-slots.md), [ADR-0143](../adrs/0143-bounded-streaming-sync-evicting-image-pool-and-active-ring-bake-store.md), 2026-12-27)

Measured on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS, NVIDIA GeForce RTX 3080 Laptop GPU 8 GB,
Vulkan driver `615.78.08`, `--release`, tip `51d7f471a` vs `main` base `5c7ca68ef`;
`live/p3-notre-dame-rss.log`, `live/p4-rtx/`, [`docs/plans/logs/0204.md`](../plans/done/logs/0204.md)):

- **CPU `World` + active-ring `BakeQueue`/`Store` (`r_full = 32` `notre-dame`, `r_bake = 20`, `live/p3-notre-dame-rss.log`):** `137,065` resident chunks, `33,401` inside `r_bake = 20`, `1,937` surface chunks, `8,328,416` faces, `9.4 MiB` `Store::words` -> `world_rss = 1.385 GB`, **`settled_hwm = 1.388 GB` (`1,388,183,552 B <= 4.0 GB`)**, down from `6.81–8.29 GB` unringed full-ball bake.
- **Full-RTX Linux `flythrough` `VmHWM` (`1920x1080`, `perf-lock.sh exclusive` / `rtx`):**
  - `10 cm` settled Floor: `beach` **`3.37 GB`**, `mountains` **`3.60 GB`**, `ruins` **`3.86 GB`**, `--path ruins` **`3.23 GB`** (all **met** `<= 4.0 GB`; `--path outdoor` `4.12 GB` vs base `4.27 GB`, Rich settled `4.23–5.02 GB`).
  - `5 cm` `notre-dame --settled-start` (`r_full = 32`, non-profiler `nd-settled-floor-rss-clean`): **`10.74 GB`** (vs `11.31 GB` on `main` `5c7ca68ef`, `-0.57 GB`; `--glide 1920` `10.60–10.73 GB` vs base `--glide 1000` `10.96–11.04 GB`). Above `4.0 GB` solely due to non-`BakeQueue` allocations: `~5.01 GB` of Vulkan buffers/targets (`3.49 GB` mirror + `0.66 GB` far + `0.61 GB` frame targets + `0.25 GB` bake pool) with NVIDIA Linux host-side backing pages plus `133,419` resident CPU `ClipChunk`s (`3 * 44,473` across `L1/L2/L3`) alongside `1.39 GB` near `World + BakeQueue`.
- **Worker `ImagePool` (`32` shards):** held peak strictly **`<= 67,108,864 B` (`64 MiB`)** across all 41 Phase 4 cells (`+0 B` VRAM).

## Tier 3 GPU micro-rubble lazy ring & depth attachment ([Plan 0196](../plans/done/0196-gpu-micro-rubble-litter-and-contact-events.md), [ADR-0138](../adrs/0138-post-upscale-instanced-wgsl-micro-rubble-over-a-sleeping-lru-ring-and-mirror-bitmasks.md), 2026-12-28)

Measured via `Frame::frame_bytes` and `svet_render::debug::rubble_bytes` on NVIDIA GeForce RTX
3080 Laptop GPU (`1920x1080` `Floor` and `Rich` `castle`, `gpu_rubble_scene::reading::rtx_1080p_castle_abba_budget`,
[`docs/plans/logs/0196.md`](../plans/done/logs/0196.md)) and `gpu_rubble` on lavapipe:

- **Idle (unedited world, `0` chips pushed):** **`+0 B` exact** (`rubble_bytes = 0 B`, `0` dispatches/draws).
- **Active `Floor` / `Rich` at `1920x1080`:** **`+8,342,392 B` (`+7.96 MiB <= 8.0 MiB` met)** —
  `4,194,304 B` (`4.00 MiB`) `65,536`-chip ring (`64 B`/chip) + `4,147,200 B` (`3.96 MiB`)
  `Depth16Unorm` z-buffer + `72 B` cube index buffer + `816 B` step/draw uniforms (`0.53 %` of
  `1.5 GB` misc VRAM ceiling).
- **Active `Portable` (`16,384`-chip ring):** `~1.00 MiB` chip ring (`+1.76 MiB` 720p `Depth16Unorm`).
- `STORAGE_BUFFERS_NEEDED` (`13`) and `SAMPLED_TEXTURES_NEEDED` (`24`) unchanged (`+0`).

## Notre-Dame `5 cm` stained glass, shared prefabs and post-Plan-0204 settled RSS ([Plan 0179](../plans/done/0179-notre-dame-stained-glass-bespoke-sculptures-and-tour.md), [ADR-0132](../adrs/0132-pull-evaluated-5-cm-hybrid-cathedral-source-and-shared-prefabs.md), 2026-12-28)

Measured on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS, NVIDIA GeForce RTX 3080 Laptop GPU 8 GB,
`--source notre-dame --settle-far --census --frames 60`, `r_full = 32, r_lod = 34`, `1920x1080`,
`b0e85f8c5`, `perf-lock.sh exclusive`, `live/p5-nfr/*/run.log`,
[`docs/plans/logs/0179.md`](../plans/done/logs/0179.md)):

- **Committed assets & `PackedClass::Wide` share:** `4` RLE stained-glass maps total **`126,500 B`
  (`123.5 KiB < 128 KiB`)**; `13` unique `.vox` prefabs (`89` `(Arc<Prefab>, Rot)` placements) total
  **`2.09 MiB < 5 MiB`** (`< 16 MiB` runtime `Prefab` RAM); `Wide` bricks hold **`369` (`0.04 %`)** on
  `parvis` and **`2,699` (`0.27–0.29 % << 3.0 %`)** inside `nave` / `south-rose` / `choir`.
- **VRAM (`Floor` & `Rich` 1080p):** settled near mirror live **`538.1–569.5 MB <= 3.0 GB`**, far
  clipmap live **`110–118 MiB`** (`654.6 MB <= 0.72 GB` reserved), frame targets **`619.7–619.9 MB`**
  `Floor` / **`637.5–637.7 MB`** `Rich` (`<= 1.5 GB`).
- **RAM (`VmHWM`, after Plan 0204 active-ring `BakeQueue`):** World ladder holds **`1,195.9–1,211.9 MiB`**
  and full-RTX settled process peak RSS reads **`3.29–3.45 GB <= 4.0 GB`** across all 8 `Floor` and
  `Rich` cells (down from `6.19–6.79 GB` pre-Plan-0204 in Phase 3).

## Five-level far clipmap VRAM and `MeshPool` covered/far-limit eviction ([Plan 0201](../plans/done/0201-five-level-far-clipmap-and-mesh-pool-eviction.md), [ADR-0142](../adrs/0142-two-tier-far-horizon-five-clip-levels-and-toroidal-heightfield-skirt.md), 2026-12-28)

Measured across all 32 settled 1080p RTX 3080 Laptop ABBA cells (`live/p4-abba/`, base `51d7f471a`
vs `b6e97c2f2`, `--settle-far`, `perf-lock.sh exclusive`; [`docs/plans/logs/0201.md`](../plans/done/logs/0201.md)):

- **Reserved 5-level far-field VRAM (`<= 0.72 GB` / `720 MB`):** **`647.0–647.2 MB`** across all
  four worlds (`column_bytes = 156.44 MB` across 5 layers of `level_columns` + `level_store` +
  2 mips, `table_bytes = 2.12 MB`, `mesh_bytes = 488.45–488.63 MB` for `60.0 M` `MeshPool` quads),
  **`-7.7 MB` below 3-level `main` (`654.6–655.0 MB`)** with **`refused == [0, 0, 0]`** and
  **`deferred_syncs == 0`** across all 32 cells.
- **Settled live `MeshPool` quads (base 3-level -> tip 5-level with `r_clip = 17/22` and covered + past-`far_limit` eviction):**
  - `outdoor 08:00`: `18.07 M` -> **`15.53 M`** (`-14.1%`)
  - `ruins lake`: `21.73 M` -> **`19.81 M`** (`-8.8%`)
  - `notre-dame parvis` (`5 cm`, `2.048 km`): `1.97 M` -> **`1.78 M`** (`-9.6%`)
  - `mountains lake` (`4.096 km` alpine massifs): `52.64 M` -> **`53.63 M`** (`+1.9%`, `58.90 M` top of `60.0 M` cap)
- **Settled Floor `VmHWM` (`10 cm` scenes `<= 4.0 GB`):** `mountains` **`2.81–2.83 GB`**,
  `outdoor` **`2.97–3.03 GB`**, `ruins` **`3.48–3.49 GB`** (all **met `<= 4.0 GB`**); `5 cm`
  `notre-dame` (`r_full = 32`) `6.78–6.79 GB` (base `6.53–6.78 GB`).

## Toroidal heightfield far skirt VRAM ([Plan 0202](../plans/done/0202-toroidal-heightfield-far-skirt-to-twenty-kilometres.md), [ADR-0142](../adrs/0142-two-tier-far-horizon-five-clip-levels-and-toroidal-heightfield-skirt.md), 2026-12-28)

Measured across all 18 RTX 3080 Laptop 1080p ABBA cells (`live/p3-abba/`, base `b6e97c2f2` vs
`1b27df8c9` Plan 0202 tip, `perf-lock.sh exclusive`; [`docs/plans/logs/0202.md`](../plans/done/logs/0202.md)):

- **Toroidal heightfield ring array (`< 4.0 MiB` budget):** **`3,276,800 B` (`3.125 MiB`)** for
  `4 x 320 x 320` `Rg32Uint` rings (`16/32/64/128 m` cells spanning `+-20.48 km`) + `112 B`
  `FarSkirtUniform` on active `macro_surface = Some` worlds (`mountains`, `ruins`, `outdoor`,
  `notre-dame`); **`0 B`** on `macro_surface = None` worlds (`cave`, `showcase`, `room`, `level`).
- **Lazy `"far skirt"` output target (`frame targets` delta at `960x540` internal FSR 2 scale 2):**
  - `mountains` / `ruins` Floor: `614,694,108 B` -> **`618,841,308 B`** (`+4,147,200 B` / **`+3.955 MiB`**)
  - `mountains` / `ruins` Rich: `632,480,988 B` -> **`636,628,188 B`** (`+4,147,200 B` / **`+3.955 MiB`**)
  - `cave` Floor (`macro_surface = None`): `551,931,892 B` -> **`551,931,892 B`** (**`+0 B`** exact, `0` dispatches).

## Nepal Himalayas public-domain DEM asset and VRAM/RAM ([Plan 0203](../plans/done/0203-nepal-himalayas-public-domain-dem-world.md), `f7849e913`, 2026-12-28)

Measured on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS, NVIDIA GeForce RTX 3080 Laptop GPU 8 GB)
across all 12 1080p cells (`live/p4-rtx-abba/`, `perf-lock.sh exclusive`;
[`docs/plans/logs/0203.md`](../plans/done/logs/0203.md)):

- **Committed DEM asset (`<= 320 KiB` budget):** `apps/nepal/assets/khumbu_dem.bin` = **`177,726 B`
  (`173.6 KiB`, met)** (`576 x 576` planar-predicted Golomb-Rice `k=2` US Public-Domain
  `NASADEM_HGT v001` Upper Khumbu `3,575..8,779 m` ASL); decoded `Arc<[i16]>` RAM = `~664 KiB`.
- **Settled VRAM (`--source nepal --time 14:00 --settle-far`):**
  - Near `mirror` live (`<= 3.0 GB`): **`138.9 MB`** (`summit`), **`205.1 MB`** (`tarn`), **`220.9 MB`** (`amadablam`), **`245.8 MB`** (`glacier`).
  - 5-level far clipmap reserved (`<= 0.72 GB`): **`647.1 MB`** across all 12 cells (`10.43–27.39 M` live quads of `60.0 M` pool, `refused = [0, 0, 0]`, `deferred_syncs = 0`).
  - `frame targets` (`<= 1.5 GB`): **`602.3–618.8 MB`** Floor / **`620.0–636.6 MB`** Rich (including `3.125 MiB` `FarSkirt` rings + `3.955 MiB` skirt target).
- **Peak RSS (`VmHWM`, `--release --features profiler --profiler-dump`):** **`2.68–3.92 GB <= 4.0 GB`** across `summit` (`2.68 / 3.15 GB`), `tarn` (`3.57–3.64 GB`), and `amadablam` (`3.79–3.92 GB`); `glacier` reads `4.01 / 4.04 GB` with `--profiler-dump` active.

## Weather 2 `LightningMesh` and subterranean `WeatherZone`s ([Plan 0182](../plans/done/0182-storm-fronts-forked-lightning-cave-weather-and-audio.md), [ADR-0134](../adrs/0134-moving-storm-fronts-forked-lightning-weather-zones-and-procedural-storm-audio.md), 2026-12-28)

Measured via `flythrough --headless --adapter RTX --render 1920x1080` (`live/p5-rtx/`,
[`docs/plans/logs/0182.md`](../plans/done/logs/0182.md)):

- **Clear weather / idle between bolts / dry caves:** `frame targets` `614,694,108 B` Floor /
  `632,480,988 B` Rich -> **`+0 B` exact** (lazy `LightningMesh` unallocated; empty `WeatherZone`s
  leave dry caves byte-identical to `WeatherQuality::Off` with `+0 B`).
- **Active 3D lightning bolt + `StormFront` + `FallMap` (`floor-bolt`, `ruins canyon` 1080p):**
  - `LightningMesh` segment buffer (`<= 1,500` segments x `48 B`): **`72,000 B` (`70.3 KiB <= 216 KiB`)**,
    lazily allocated on first bolt and released on `WeatherQuality::Off`.
  - `WeatherUniform` (`MAX_WEATHER_ZONES = 16` packed in existing `@group(0)` binding `26`):
    **`1,008 B` (`<= 1 KiB`)**, `+0` `world_layout` bindings (`SAMPLED_TEXTURES_NEEDED = 24`,
    `STORAGE_BUFFERS_NEEDED = 13` unchanged).
  - Schneider 3D cloud-pocket lightning glow: **`+0 B`** extra 3D light volume.
  - Total `frame targets` during active storm-front + 3D bolt (`floor-bolt`, `1920x1080`):
    **`637,083,212 B`** (`637.1 MB`, `42.5 %` of `1.5 GB` misc VRAM ceiling).

## Water 1.5 stateless coastal foam, swash, caustics and submerged shafts ([Plan 0207](../plans/done/0207-coastal-surf-foam-caustics-and-underwater-shafts.md), [ADR-0146](../adrs/0146-stateless-inline-ocean-surf-foam-beach-swash-caustics-and-underwater-shafts.md), 2026-12-29)

Measured across all 34 RTX 3080 Laptop 1080p ABBA + dry cells (`main 8777576e5` vs `05148cffb`,
`live/p5-abba/`, [`docs/plans/logs/0207.md`](../plans/done/logs/0207.md)):

- **Wet `Floor` (`beach shore`, `beach reef`, `ruins lake`, submerged `ruins lake`):**
  `618,841,308 B` base vs **`618,841,308 B`** tip (**`+0 B` exact**; reuses `liquid_add`/`liquid_mul`,
  `water_bathy_tex`/`water_wave_tex` and `cloud_bsm`; `SAMPLED_TEXTURES_NEEDED == 25`,
  `STORAGE_BUFFERS_NEEDED == 13`, `FRAME_PASSES` unchanged).
- **Wet `Rich` (same 4 scenes):** `636,628,188 B` base vs **`636,628,188 B`** tip (**`+0 B` exact**).
- **Dry `cave` (`Floor`, `perf-lock.sh rtx`):** `551,931,892 B` base vs **`551,931,892 B`** tip
  (**`+0 B` exact**).

## Toroidal near-camera sub-voxel grass pool ([Plan 0127](../plans/done/0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md), [ADR-0129](../adrs/0129-near-camera-sub-voxel-vegetation-is-a-cosmetic-toroidal-gpu-sub-brick-pool-marched-with-ray-shear-wind.md), 2026-12-29)

Measured across all 13 RTX 3080 Laptop 1080p ABBA + control cells (`b8095820f`, `live/p6-abba/`,
[`docs/plans/logs/0127.md`](../plans/done/logs/0127.md)):

- **Fixed up-front VRAM reservation (`<= 26.00 MiB`, `ADR-0013` / `ADR-0129`):**
  **`27,099,392 B` (`25.84 MiB`, met)** when active (`Grass::On` + grass materials registered):
  `25.66 MiB` unified `subvoxel_data` (`2 MiB` `128 x 128 x 32` toroidal directory + `23.625 MiB`
  `5,630`-slot `2.5 cm` pool at `4,400 B`/slot + `8 KiB` 65,536-bit material mask + `24 KiB`
  free stack) + `128 KiB` clear/fill work lists + `64 KiB` `128 x 128` `Rg16Float` entity push
  texture (`64 m` span, `0.5 m`/cell). Never reallocates in-frame.
- **Live slot occupancy (`R = 32.0 m`, shared-memory empty-brick skip, `overflow = 0`):**
  - `outdoor --spawn meadow` (`Floor` & `Rich`): **`5,199 / 5,630` slots (`92.3%`, `21.82 MiB` live)**, `overflow = 0`.
  - `ruins` (`Floor` & `Rich`): **`1,942 / 5,630` slots (`34.5%`, `8.15 MiB` live)**, `overflow = 0`.
  - With `Vines` / `RichVines` hanging vines & willow tendrils ([Plan 0174](../plans/done/0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md), `53ddb56a8`): **`+0 B`** additional VRAM (`25.84 MiB <= 26 MiB` shared pool), **`5,246 / 5,630` slots (`22.01 MiB` live)** in `outdoor --trees forest` (`grove` & `forest`) and **`1,369 / 5,630`** in `ruins facade`, **`overflow = 0`**.
- **Zero-cost inactive scenes (`cave`, `Grass::Off`, `Profile::Portable`):** **`+0 B` exact**
  (`551,931,892 B` `cave` `frame targets`, pool unallocated; `+0 B` `svet-world` RAM/VRAM).

## Consolidated `v0.104.0` `frame targets` ladder and unbudgeted RAM history

Moved here from `../nfr.md` §3 on 2026-12-30 so `nfr.md` stays a compact current-standings table while preserving every step of the `1920x1080` (`960x540` internal FSR 2 scale 2) `frame targets` ladder and unbudgeted RAM history:

- **1080p `frame targets` cumulative ladder (`<= 1.5 GB` misc VRAM budget, RTX 3080 Laptop):**
  - Dry `cave` without volumetrics: **`551.9 MB`** (`551,931,892 B`, `+0 B` skirt/waves/clouds/weather/grass/rubble/night).
  - With lazy 3D froxels (`c2b49862`, Plan 0180, `+0 B` `Off`, `+13.57 MiB` Floor, `+30.54 MiB` Rich): **`571.2 MB`** Floor / **`589.0 MB`** Rich `cave`; **`573.1 MB`** Floor / **`590.9 MB`** Rich dry `outdoor` / `castle` (`38.2–39.4%`).
  - Wet `ruins lake` with lazy shallow-water waves (`13880005`, Plan 0184, `+6.00 MiB`, `+0 B` dry) and lazy optical liquid (`c168c63d`, `+16.59 MB` Floor, `+0 B` dry; Water 1.5 `05148cffb` `+0 B`): **`596.0 MB`** Floor / **`613.8 MB`** Rich (clouds off).
  - Plus lazy volumetric clouds (`49ae2a1d8`, Plan 0187, `+17.83 MiB` active, `+0 B` `Off`): **`614.7 MB`** Floor / **`632.5 MB`** Rich (`41.0–42.2%`).
  - Plus Tier 2 `FarSkirt` (`1b27df8c9`, Plan 0202, `3.125 MiB < 4.0 MiB` `4x320^2 Rg32Uint` rings + lazy `+3.955 MiB` `960x540 Rgba16Float` target, `+0 B` `cave`): **`618.8 MB`** Floor / **`636.6 MB`** Rich (`mountains` / `ruins`).
  - Plus active storm/snow `FallMap` (`fd8dbfd65`, Plan 0036, `+16.50 MiB` + `512 KiB` scratch, `+0 B` clear, `+0 B` `precip`): **`632.0 MB`** Floor / **`649.8 MB`** Rich (`42.1–43.3%`), and **`637.1 MB`** Floor during an active 3D forked lightning bolt (`ruins canyon`, `42.5%`, lazy `LightningMesh` `+70.3 KiB <= 216 KiB`, `+0 B` idle, Plan 0182).
  - Fixed/lazy side pools counted inside misc VRAM: `EntityMirror` **`33.85 MB`** (`87611731`), lazy sub-voxel grass pool **`+25.84 MiB <= 26 MiB`** (`overflow = 0`, `+0 B` `cave`/`Off`/`Portable`, `b8095820f`), lazy Tier 3 micro-rubble **`+7.96 MiB`** active 1080p (`+0 B` idle, Plan 0196), night stars + LRO `MoonMap` **`+0.33 MiB`** (`+0 B` `cave`/`12:00`, `b764a93a2`, Plans 0037/0209), baked store **`11.0–13.6 MB`** (`f2a4086d`), column map **`10.7 MB`**, and `4096`-row material slab **`256 KiB`** (`2013c007`).
- **Unbudgeted RAM progression:** stream workers' shells map `~50 MB` (`91003891`), worker slot images `64 MiB` cap (`103e6715`), earlier 80-item `sizes`/`biomes` bit-plane table `8.98 MB` (`13f92267`, down from `90.08 MB` dense at `d5c6971b`; `0.756 MiB` 27-item ruins flora at `980dc187`; superseded by `21.89 MB` combined 4-world `apps/flora` at `43e718cdb`), baked 14-part `dead` spider `Prefab` **`9,096 B`** RAM (`60,062 B` wire/save, `+0 B` VRAM once synced, `be2e9ad3`, Plan 0192), `ChangeFeed` index **`5.98 MiB`** (`108.6 B`/entry, `9390e43fc`, Plan 0216, down from `7.34 MiB` at `68336a57`), and lazy `Profiler` 2-tier `256x144` RGB8 3,600-frame thumbnail ring (`0 B` idle, **`96.2–96.3 MiB <= 110 MiB`**, freed on `Clear`, `c2e4c7ea`, Plan 0193).

## Ephemeral uploaded `ClipChunk::Cells` compaction and contiguous `ChangeFeed` ring ([Plan 0216](../plans/done/0216-read-only-chunk-handle-and-streaming-clip-retention.md), [ADR-0152](../adrs/0152-read-only-chunk-handles-batched-change-feed-and-ephemeral-clip-cells.md), `9390e43fc`, 2026-12-30)

Measured on ROG Zephyrus G15 GA503QS (AMD Ryzen 9 5900HS, NVIDIA GeForce RTX 3080 Laptop GPU 8 GB,
Vulkan driver `615.78.08`, `--release`, commit `9390e43fc` over `c056b56e4`, `perf-lock.sh exclusive`;
`live/p4-world-budget-{feed,notre-dame}.log`, `live/p4-rtx-v3/`, [`docs/plans/logs/0216.md`](../plans/done/logs/0216.md)):

- **`ChangeFeed` contiguous monotonic ring (`world_budget --stream 16,24 --seed 1`, `57,777` entries):**
  replacing `BTreeMap<u64, ChunkCoord>` + `BTreeSet<u64>` with `VecDeque<(u64, ChunkCoord, ChunkState)>`
  (`24 B`/entry) cut `ChangeFeed` index RAM from `7,699,684 B` (`7.34 MiB`, `133.3 B`/entry at `68336a57`)
  to **`6,275,072 B` (`5.98 MiB`, `108.6 B`/entry, `-18.5%`)**, and `15,695,872 B` (`14.97 MiB`,
  `95.4 B`/entry) across `164,517` entries at `notre-dame` `r_full = 32, r_lod = 34`.
- **5-level `notre-dame` `World::clips` heap compaction (`world_budget --source notre-dame --seed 1`, `r_full = 32, r_lod = 34`, `126,389` clips):**
  - Before upload release: `126,389` clips (`117,146` `Uniform`, `9,243` `Cells`: `[2307, 2100, 1550, 1705, 1581]`); `World::clips` heap **`221,904,944 B` (`211.63 MiB`)**, `ClipChunk::Cells` payload **`208,981,232 B` (`199.30 MiB`)**.
  - After `World::release_clean_clips` (compacting clean `Cells` to `0 B` shared singleton `ClipChunk::Uploaded` stubs once `FarState` mesh/record upload and `LevelColumnCache` flush complete): **`0` `Cells`** remaining, `World::clips` heap **`12,923,712 B` (`12.33 MiB`, `-94.18% >= 85%` met)**, `ClipChunk::Cells` payload **`0 B` (`-100.00%`)**.
- **Full-RTX `VmHWM` (`1920x1080` `Floor`, `exclusive`):**
  - Static settled `notre-dame` (`--settle-far` ABBA & `--settled-start`): base `3.501–3.529 GB` vs tip **`3.509–3.512 GB <= 4.0 GB`** (`refused [0, 0, 0]`, `spawn hash 0x1f61bbad5bb2fdad`, rendered `frame.ppm` SHA-256 `b758c59d69e5e5173dab956ae67f0234695f013ace218b602adb9210a068fec5` bit-identical across all 4 ABBA cells; static spawn's `9,243` `Cells` total `0.209 GB` inside `glibc` worker arenas prior to release).
  - Streaming `notre-dame --glide 1920` (`96 m/s`, `600` frames, `111,090` streamed clips): releasing clean `ClipChunk::Cells` + omitting `WHOLE` masks from `GpuWorld::window.bricks` (`-13.4 MiB`) cut `VmHWM` from **`7.703 GB` (`[7.100, 8.306] GB` base) to `6.728 GB` (`[6.772, 6.684] GB` tip, `-0.98 GB`; `-1.03 to -1.08 GB` in `p4-rtx`/`p4-rtx-v2`)**; `--path outdoor` `VmHWM` **`2.73 GB`**, `--path ruins` **`2.21 GB`**, settled `beach` **`2.28 GB`**.
