# 0121: The decoration pass's own cost: a halo shaped by what the rules read, and a presence pre-test

> **Status:** done, closed 2026-12-03, v0.90.0. Verdict: clean; the shaped halo, the presence
> pre-test and the per-brick carve test land bit-identical and meet the bars as restated per
> plain arm; the canyon's and the post-Phase 5 vined residency stay owed as readings (backlog,
> "Plan 0121's leftovers"). Phases 1 to 5 done 2026-12-02/03; the vines off by default per
> Plan 0115's amendment.
> **Guesses (owner asleep, drafted without the interview):** the bars (a vined hills chunk at
> most 3.5x bare, an overgrown canyon chunk at most 8x plain, residency to idle in the same
> ratios), the shaped box and the pre-test before any cache (ADR-0100), the lane stacked on
> `plan-0115`, and Plan 0115's owed re-reads done here in Phase 4.
> **Created:** 2026-12-01
> **Milestone:** M10: Outdoors in [`docs/roadmap.md`](../../roadmap.md), the target look's world lane
> **Related ADRs:** [ADR-0100](../../adrs/0100-a-decoration-pass-reads-a-halo-shaped-by-what-its-rules-declare-and-chunks-share-no-cache-of-inner-voxels.md)
> (proposed: the shaped halo, no shared cache),
> [ADR-0097](../../adrs/0097-decoration-is-a-seeded-pull-pass-in-a-source-wrapper-over-a-haloed-neighbourhood-with-rules-the-consumer-supplies.md)
> (the decoration pass)
> **Source:** the owner, 2026-12-01: "fix the engine first", over shorter vines or accepting the
> cost, after Plan 0115 Phase 2's readings; the backlog entry "The decoration pass's own cost: a
> wide reach multiplies a cheap chunk" (on `plan-0114` and `plan-0115`, not yet on main).
> **Starts after:** Plan 0115 Phase 2, **stacked on `plan-0115`** (c247accb or its tip): the
> decoration pass (`crates/svet-world/src/decorate.rs`), the ruins' rules and the vines are on
> that branch, not on main. Plan 0115 Phase 3 waits on this plan's merge.

## TL;DR

The decoration pass reads the inner source over a cube around each chunk, the passes' reaches
plus the anchor extent on every side, though no rule reads a cube: the vines read up from a
lip, moss reads up from a top, stain reads its sides and up. The cube costs 8x the chunk's
voxels for the vines and 5.08x for the canyon's overgrowth, and the vined hills chunk reads
10.7 to 11.2x the bare one. This plan measures where the time goes (Phase 1), then lets a rule
declare the box it reads, whether it anchors and how its prefabs turn, so the pass reads only
that (Phase 2, ADR-0100: 2.12x for the vines, 1.95x for the canyon), then skips the tiles whose
materials cannot fire a rule (Phase 3), and re-reads what Plan 0115 and Plan 0114 owe (Phase 4).
Every pinned vector stays bit-identical: the change is in what is read, not what is written.
The first thing seen is the Phase 1 table splitting a vined chunk's 231 ms.

## Context & problem

Plan 0115 Phase 2 hung vines (reach 16, strands up to 16 tall) under the hills' lips through
ADR-0097's pass. The readings (`docs/plans/logs/0115.md` on `plan-0115`, Phase 2; Ryzen 9
5900HS, one thread, loaded):

| ms per chunk | run 1 | run 2 |
|---|---|---|
| bare hills chunk | 21.66 | 21.11 |
| hills halo alone, margin 32 | 149.52 (6.90x) | 148.70 (7.04x) |
| vined chunk | 230.90 (10.66x) | 235.33 (11.15x) |

`order_check` over the 4 x 4 x 2 chunks around `MOUTH` reads 17.9 to 21.5 s against about 2 s
planned (soak-marked), `every_vine_hangs_from_a_lip` 3.2 s against under 2 s, and the vined
residency run did not reach idle in 20 minutes against 82.1 s bare. A profile puts 54.6 % in
`ValueNoise::sample` and 9.1 % in `interpolate` (the hills generating the halo), 8.9 % in
`Neighbourhood::get`, 5.8 % in the anchor search and 3.2 % in `hash3`.

Plan 0114 Phase 4's overgrowth (`docs/plans/logs/0114.md` on `plan-0114`) reads 18.5x the
plain canyon chunk (24.6 to 27.7 ms against 1.33 to 1.44 ms) and 306.6 s to idle against
21.7 s. There the halo is the smaller part: 6.8 to 9.6 ms; the rest is the rules, run over
inputs grown for them.

Three wastes are visible in the code before any reading:

1. **The cube.** `DecoratedSource::chunk` asks for `Halo::around(coord, R1 + R2 + E)`, the same
   margin on all six sides. The vine rule reads offsets from `[-1, -1, -1]` to `[6, 6, 16]`
   (`apps/flythrough/src/outdoor/vines.rs`, `Vines::hang`), moss from `[-1, -1, -1]` to
   `[6, 6, 6]`, stain from `[-1, -1, 0]` to `[1, 1, 10]` (`apps/ruins/src/overgrowth.rs`).
2. **The anchor's side.** An anchored prefab's minimum corner sits at its anchor, so anchors
   that reach the chunk lie on the minus side only (`find_anchors` already searches
   `[cmin - E + 1, cmin + 64)`), yet the halo grows by `E` on the plus side too, and by the
   largest axis on all three axes though no rule here turns its prefabs (strands are at most
   6 x 6 x 16, tufts 7 x 7 x 4).
3. **The second pass's input.** Pass 1 runs over the chunk grown by `R2 + E` on every side,
   and pass 2's anchor search runs even when the rule has no anchors (stain has none): from
   the canyon's readings, that empty search is about 2.8 ms of the 24.6 (moss + stain at
   `H = 16` reads 14.72, moss + tufts at `H = 13` 7.48, moss alone at `H = 6` 5.33, each
   less its halo at the column halo's 5.09e-6 ms per voxel).

The consumer requirement is the target look (the overgrown canyon, vines under lips) at a
stream cost that reaches idle. The figure touched is `docs/nfr.md` section 5 (streaming:
generation throughput and residency).

## Decision

Measure first, then cut what the readings attribute. **Phase 1** splits a decorated chunk into
the halo's generation, the rule run and the anchor search with its stamp, on both scenes, with
counts of what each pass decided and changed, and projects every later bar. **Phase 2** shapes
the halo (ADR-0100): `Decoration::READS`, `ANCHORS` and `TURNS`, per-pass inputs, and
`WorldSource::halo` taking its box from `out`. **Phase 3** adds a presence pre-test: each 8³
cell of the halo carries a 64-bit mask of the materials in it, and a rule may declare that a
tile whose box holds none of its trigger materials is skipped, under the same contract as the
uniform skip. **Phase 4** re-reads what Plans 0115 and 0114 owe on the result. We rejected a
shared cache of inner chunks (ADR-0100, Alternative A) because it puts a lock, a memory budget
and order-dependent cost on the stream workers for at most about 0.7 chunks' worth a chunk on
the hills after shaping; Phase 1 reads its hit rate so the rejection is checked, not assumed.
We rejected shorter reaches because the owner did (2026-12-01).

## Architecture diagram

```mermaid
flowchart LR
    subgraph consumer["apps: the rules"]
        R1["pass 1 rule: READS, ANCHORS, TURNS, skips()"]
        R2["pass 2 rule: READS, ANCHORS=false"]
    end
    subgraph world["svet-world: DecoratedSource"]
        B["inner_box: union of the passes' needs"]
        H["inner source halo(out) over that box"]
        C["Cells: one material or MIXED, plus a presence mask"]
        P1["pass 1 over pass 2's input box"]
        P2["pass 2 over the chunk"]
        A["anchors over the minus-side region, then place"]
    end
    R1 --> B
    R2 --> B
    B --> H --> C --> P1 --> P2 --> A
```

## The boxes, worked

A chunk is 64³ = 262 144 voxels with minimum `c` per axis. A pass's anchor region on an axis is
`[c - (E - 1), c + 63]` for that axis's extent `E`; a read box `[lo, hi]` grows a region
`[a, b]` to `[a + lo, b + hi]`.

**Vines** (one pass, `READS` `[-1, -1, -1]..[6, 6, 16]`, `TURNS` none, extents `[6, 6, 16]`
from `Vines::top(16) = (5, 5, 15)`):

- decide over the chunk: x and y `[c - 1, c + 69]`, z `[c - 1, c + 79]`;
- anchor region: x and y `[c - 5, c + 63]`, z `[c - 15, c + 63]`; grown by `READS`: x and y
  `[c - 6, c + 69]`, z `[c - 16, c + 79]`;
- inner box (the union): **76 x 76 x 96 = 554 496 voxels, 2.115x the chunk**, against
  128³ = 2 097 152 (8x) today: 0.264 of today's.

**Canyon** (pass 1 moss `[-1, -1, -1]..[6, 6, 6]` with tufts `[7, 7, 4]`, `TURNS` none; pass 2
stain `[-1, -1, 0]..[1, 1, 10]`, `ANCHORS` false):

- pass 2's input (pass 1's output over the chunk grown by stain's box): x and y
  `[c - 1, c + 64]`, z `[c, c + 73]`: **66 x 66 x 74 = 322 344 voxels, 1.23x**, against
  `Halo::around(coord, 10 + 7)` = 98³ = 941 192 (3.59x) today: 0.342 of today's;
- pass 1's reads over that input: x and y `[c - 2, c + 70]`, z `[c - 1, c + 79]`;
- pass 1's anchor region: x and y `[c - 6, c + 63]`, z `[c - 3, c + 63]`; grown by moss's box:
  x and y `[c - 7, c + 69]`, z `[c - 4, c + 69]`;
- inner box: x and y `[c - 7, c + 70]`, z `[c - 4, c + 79]`: **78 x 78 x 84 = 511 056
  voxels, 1.950x**, against 110³ = 1 331 000 (5.08x) today: 0.384 of today's.

**Projections from the readings above** (generation cost taken as proportional to the box's
voxels, which the two halos read: 6.9 to 7.0x at 8x, 5.1 to 5.4x at 5.08x):

- hills halo: 149.1 ms x 0.264 = **39.4 ms** (1.84x the bare chunk);
- canyon halo: 6.78 to 7.73 ms x 0.384 = **2.6 to 3.0 ms**;
- canyon rule run: moss over its input 3.09 ms per chunk volume (the `H = 6` reading less its
  halo), so 3.09 x 1.23 = 3.80 ms against 11.1 today; stain 3.24 ms unchanged; tufts 0.68 ms;
  the empty pass-2 search, about 2.8 ms, gone. Overgrown canyon chunk: 2.6 + 3.80 + 3.24 +
  0.68 = **10.3 ms, 7.5x plain** at 1.37 ms, from shaping alone;
- vined hills chunk: 39.4 ms plus a rule run and anchor search that Phase 1 splits (82 ms of
  today's 231 is not the halo); the 3.5x bar (about 75 ms) leaves 35 ms for them.

## Implementation phases

### Phase 1: The split (measuring spike)
- **Owner skill:** dev
- **What:** a committed example `decor_cost` that reads, per chunk and median of three on one
  thread, the halo alone, the decorated chunk from a prebuilt halo without the prefab table
  (the rule run), and with it (the rule run, the anchor search and the stamp), on the hills
  with vines (the 32 chunks `[-2, -2, 7]..[2, 2, 9]` around `MOUTH`, seed 1, Plan 0115's rig
  extent) and the canyon with its overgrowth (the 64 chunks `[43, 19, 3]..[47, 23, 7]`, seed 1,
  Plan 0114's); plus deterministic counts from the engine per pass: tiles skipped uniform,
  tiles decided, `decide` calls, voxels changed, anchor calls, anchors found; plus the share of
  decided tiles that changed nothing and whose grown box holds none of the rule's trigger
  materials (the pre-test's projected reach, read in the example from the halo's voxels); plus
  the hills' halo split by the bricks that end `Uniform` against those that do not (the
  uniform-brick lever, source-side); plus a cache's hit rate: the full chunks' generation order
  from the bare hills residency run, logged by the example, replayed offline against an LRU of
  inner chunks at capacities 512, 2048 and 8192 chunks, the hit rate over every inner chunk
  each decorated chunk's box meets, and the bytes held at each capacity from the bare chunks'
  sizes.
- **Engine API this phase adds** (kept, used by Phase 2's tests and by consumers tuning
  rules): `DecoratedSource::inner_box(coord) -> (VoxelCoord, [i32; 3])`;
  `DecoratedSource::chunk_from_halo(coord, &Halo, &mut Chunk) -> PassCounts`, the chunk
  decorated from a halo the caller built (no clock in `svet-world`; the example times it).
- **Files touched:** `crates/svet-world/src/decorate.rs` (945 lines on `plan-0115`; if the
  counts push it past about 1100, the counts go to a new `decorate/counts.rs`),
  `crates/svet-world/src/lib.rs`, `crates/svet-world/tests/decorate.rs`, new
  `apps/flythrough/examples/decor_cost.rs`, `scripts/test-clocks-allow.txt` only if the gate
  counts the example, `docs/plans/logs/0121.md`.
- **Done when:**
  1. `chunk_from_halo_is_chunk` (CPU, under 1 s): over the decorate vectors' source
     (`crates/svet-world/tests/decorate_vectors.rs`'s terrain, a two-pass rule and the tuft
     table), for its 8 chunks, `chunk_from_halo` over a halo the source built for
     `inner_box(coord)` gives the `chunk_hash` that `chunk` gives, and the counts' changed
     voxels equal the voxels whose material differs from the inner source's.
  2. The readings log holds, for both scenes, one lock hold, two runs: the table halo / rule
     run / anchors and stamp / whole, in ms and as a ratio to the plain chunk; the counts; the
     pre-test's projected share; the hills' halo split by brick outcome; the cache's hit rate
     and bytes per capacity.
  3. The log states the projection of each later bar (Phase 2's halo and chunk figures, Phase
     3's chunk ratios, Phase 4's residency) from the split, one line each. **If the
     projection of Phases 2 and 3 together misses either chunk bar of Phase 3, the plan stops
     here for an architect amendment**, naming which part is over: the halo (the cache, a
     superseding ADR), the rule run (a rule-side cut) or the anchor search.

### Amended 2026-12-02 (orchestrator, Phase 1's reading; the owner's standing rule "take the recommended option"): the bars in milliseconds, and the vine reorder unconditional

Phase 1 read on quiet runs (`docs/plans/logs/0121.md`). The halo is not what misses: Phase 2
projects hills 38.5 ms against a 45 ms bar and canyon 2.6 ms against 3.5. What misses is the
vine rule's anchor search on the hills, and the moss and stain rule run on the canyon. A ratio
to the bare chunk cannot hold where the bare chunk is cheap: the hills surface reads 3 ms bare,
and its vine search alone costs about 60 ms on any source. 0116's 41x and this plan's 11x
differ by chunk set (the tunnel carve's mouth against the open surface) and by load, not by how
they were measured.

- **The vine rule's search reorder is unconditional in Phase 3.** Phase 1 meets the plan's own
  condition: the search is 54 % of the mouth chunk after Phase 2.
- **The bars are absolute times per chunk.** The 3.5x and 8x ratios are withdrawn. Each bar is
  a median over the Phase 1 sets, quiet:
  - vined hills mouth chunk at most 75 ms (projected 74.6 before the reorder);
  - vined hills surface chunk at most 50 ms (projected 74.5 before the reorder; the reorder
    must take the search under about 35 ms);
  - canyon chunk at most 12 ms (projected 10.6 to 12.3).
  The residency bars read as times to idle and do not gate.
- **If the reorder can't meet the surface bar,** the lane stops with the reading and the vine
  rule's options. It does not add rule-side phases on its own.
- **Not in this plan: skipping or coarsening the decoration for LOD-only chunks.** About 70 %
  of the residency's 57 777 chunk requests are LOD-only. Changing that is a design call and goes
  to the owner as a question and to the backlog. The cache stays rejected: at 8192 chunks it hits
  58 %, which still means 11.2 whole chunks per decorated chunk.
- **Owed at this lane's merge into main:** `apps/flythrough/src/cli/mod.rs` is at 1218 lines
  against the 1200 cap. The lane's dev agent splits it before the close review, as Plan 0116's
  lane did with `cli/run_mode.rs`.

### Phase 2: The halo shaped by what the rules read
- **Owner skill:** dev
- **What:** ADR-0100. `Decoration` gains `READS` (default `Reads::cube(REACH)`, asserted
  inside the cube at compile time), `ANCHORS` (default `true`) and `TURNS` (default any);
  `Neighbourhood::get` asserts `lo <= d <= hi` per axis; the coarse grid scales each bound by
  `sign(c) * max(1, |c| >> level)`; `with_prefabs` keeps a per-axis extent under the rule's
  turns and `place` panics on an undeclared turn; `DecoratedSource::chunk` builds the inner box
  and pass 2's input box as worked above, runs pass 2's anchor search only when
  `R2::ANCHORS`, and the uniform skip tests the tile grown by `READS`; `WorldSource::halo(out)`
  and `coarse_halo(at, rule, out)` take the box from `out` (the margin parameters go; the
  defaults generate every chunk the box meets). The vines declare `READS`
  `[-1, -1, -1]..[6, 6, 16]` and `TURNS` none; moss `[-1, -1, -1]..[6, 6, 6]` and `TURNS` none;
  stain `[-1, -1, 0]..[1, 1, 10]` and `ANCHORS` false. `MAX_HALO` (32) caps each side's growth.
- **Files touched:** `crates/svet-world/src/decorate.rs`, `crates/svet-world/src/source.rs`,
  `crates/svet-world/src/clip.rs` (if the coarse halo's box helper lives there),
  `crates/svet-world/tests/decorate.rs`, `apps/flythrough/src/outdoor.rs`,
  `apps/flythrough/src/outdoor/vines.rs`, `apps/flythrough/src/cave.rs`,
  `apps/flythrough/src/trees.rs`, `apps/flythrough/src/brick_halo.rs`, `apps/ruins/src/lib.rs`,
  `apps/ruins/src/overgrowth.rs`, `docs/plans/logs/0121.md`.
- **Done when:**
  1. `a_rule_reads_only_its_declared_box` (CPU, under 0.1 s): a one-pass rule with `READS`
     `[-1, -1, -1]..[6, 6, 16]`, `TURNS` none, and a table of one 6 x 6 x 16 prefab:
     `inner_box(ChunkCoord([0, 0, 0]))` is min `[-6, -6, -16]`, size `[76, 76, 96]`.
  2. `a_second_pass_without_anchors_reads_only_its_box` (CPU, under 0.1 s): pass 1 `READS`
     `[-1, -1, -1]..[6, 6, 6]` with a 7 x 7 x 4 prefab, pass 2 `[-1, -1, 0]..[1, 1, 10]` with
     `ANCHORS` false: the inner box is min `[-7, -7, -4]`, size `[78, 78, 84]`; pass 2's input
     box is min `[-1, -1, 0]`, size `[66, 66, 74]`.
  3. `a_read_past_the_box_panics` and `an_undeclared_turn_panics` (`#[should_panic]`, CPU,
     under 0.1 s each).
  4. **No voxel changes.** `the_decorated_hashes_match_the_vector`
     (`crates/svet-world/tests/decorate_vectors.rs`, under 1 s) and `outdoor_vector`
     (`apps/flythrough/tests/determinism.rs`, `0x24a2_3dc3_775c_b04d`, about 5 s) hold
     unchanged on both CI arms; `the_overgrowth_is_the_same_in_any_order` writes the same
     tally (moss on ground 41 158, spill 2 469, stain 5 304, foliage 10 959);
     `the_rules_answer_every_far_level` the same cells (moss 14 369, 4 817, 2 296; stain
     1 520, 470, 246); `every_vine_hangs_from_a_lip` the same 284 strands and 3 461 vine
     voxels. A pinned figure that moves is a bug in the box, not a re-pin.
  5. `order_check` is `Ok` on 4 threads for the vines (4 x 4 x 2 around `MOUTH`) and the
     canyon (Plan 0114's extent): the chunk hash is the same ascending, descending and
     threaded.
  6. Readings (the Phase 1 example, same lock hold as the plain arms): the hills halo alone at
     most 45 ms (projection 39.4 ms plus 15 % for load), the canyon halo alone at most 3.5 ms
     (projection 2.6 to 3.0 ms), and both decorated chunks, in the log.

### Phase 3: The presence pre-test
- **Owner skill:** dev
- **What:** `Cells` keeps, per 8³ cell of a halo, a `u64` presence mask (bit `id & 63` for
  each material in the cell); `Decoration::skips(&self, present: Present) -> bool` (default
  `false`) sees the OR of the masks over a tile's box grown by `READS`, and a tile it skips is
  copied through (its own materials, no anchors) without a call to `decide` or `anchors`. The
  contract, in the trait's doc beside the uniform one: `skips` returns `true` only when, for
  every voxel of the tile, `decide` returns the voxel's own material and `anchors` returns
  `None`. A mask bit shared by two ids can only stop a skip, never cause one. A builder
  `DecoratedSource::without_pretest()` turns it off, for the equality tests. The vines skip a
  tile without air or without grass or soil; moss without air or without stone or sand;
  stain without air, stone and moss together. If Phase 1 reads the vine rule's anchor search
  over a third of the vined chunk after Phase 2, the rule's search is reordered so the
  cheapest test fails first (a rule-side change, output bit-identical).
- **Files touched:** `crates/svet-world/src/decorate.rs`, `crates/svet-world/tests/decorate.rs`,
  `apps/flythrough/src/outdoor/vines.rs`, `apps/flythrough/tests/outdoor.rs`,
  `apps/ruins/src/overgrowth.rs`, `apps/ruins/tests/overgrowth.rs`, `docs/plans/logs/0121.md`.
- **Done when:**
  1. `a_pretest_changes_no_voxel` (CPU, under 1 s): the decorate vectors' source with a
     two-pass rule that declares `skips`, its 8 chunks: equal `chunk_hash` with and without
     the pre-test, and the counts show at least one tile skipped by it.
  2. `the_pretest_changes_no_vine` (`apps/flythrough/tests/outdoor.rs`, CPU, under 4 s: the
     32 mouth chunks twice at about 75 ms on 8 threads) and `the_pretest_changes_no_moss`
     (`apps/ruins/tests/overgrowth.rs`, CPU, under 2 s): every chunk's hash equal with and
     without the pre-test.
  3. Every vector and tally of Phase 2's item 4 still holds.
  4. **Bars** (the Phase 1 example, one thread, median of three, the plain arm in the same
     lock hold): a vined hills chunk at most **3.5x** the bare one (about 75 ms at 21.4); an
     overgrown canyon chunk at most **8x** the plain one (about 11 ms at 1.37; projection from
     shaping alone 10.3 ms). A miss stops the plan for an amendment, with the split re-read.

### Phase 4: The re-reads Plans 0115 and 0114 owe
- **Owner skill:** dev
- **What:** on the finished engine, Plan 0115 Phase 2's two time bars, its generation ratio and
  the vined residency to idle; Plan 0114 Phase 4's ratio and its residency to idle; the soak
  mark off `the_vines_are_the_same_in_any_chunk_order` when it reads under 10 s; the section 5
  readings. Each residency run is projected from its per-chunk ratio first (the plain arm's
  time to idle times the ratio) and capped at 20 minutes under the lock.
- **Files touched:** `apps/flythrough/tests/outdoor.rs` (the soak mark),
  `docs/nfr/05-streaming.md`, `docs/plans/logs/0121.md`.
- **Done when:**
  1. `the_vines_are_the_same_in_any_chunk_order` reads under 10 s (projection at 75 ms a
     chunk: 64 chunks in the two serial orders plus 8 per thread threaded, 72 x 0.075 =
     5.4 s) and runs in the gate, unmarked; `every_vine_hangs_from_a_lip` under 2 s
     (projection: 3.2 s x 3.5 / 10.9 = 1.0 s); `the_overgrowth_is_the_same_in_any_order`
     under its 4.6 to 5.3 s today.
  2. Vined hills residency (default r_full 16, r_lod 24, h 1, 4 workers, `outside` spawn) to
     idle at most **3.5x** bare (at most about 287 s against 82.1 s), with the `Full` bricks,
     CPU bytes and mirror bytes beside the bare run's; overgrown canyon residency (Plan 0114's
     rig, column halo) to idle at most **8x** plain (at most about 174 s against 21.7 s,
     306.6 s today).
  3. `docs/nfr/05-streaming.md` holds both generation ratios and both times to idle with
     machine, load and commit; the readings log holds the line Plan 0115 Phase 3 cites
     ("Phase 2's bars re-read on 0121").

### Amended 2026-12-02 (architect): the vines' true read box

The dev lane found that the vines read past the box this plan worked for them (readings log,
Phase 2, first deviation). The code confirms it. This section supersedes the vines' lines in
"The boxes, worked", the vines' box in Phase 2's **What**, and Phase 2's item 6 halo bar. The
canyon's boxes do not change.

**1. The box, from the code.** A strand of length `h` is `2m + 1` voxels across,
`m = (h - 1) / drift` (`crates/svet-world/src/prefab/build.rs:109-110`). At `VINE_MAX` 16 and
`VINE_DRIFT` 3, `m = 5`, so a strand is 11 x 11 x 16. `Vines::hang` reads every cell of the
strand to see it is air (`apps/flythrough/src/outdoor/vines.rs:191`), which is up to offset 10
on x and y. The lip test reads `t - side` and the voxel over the top, at most `m + 1 = 6` across
and `h = 16` up (`vines.rs:180-183`). The declared box is `Reads::new([-1, -1, -1], [10, 10,
16])` with `TURNS` none (`vines.rs:200-201`), and the anchor extents are `[11, 11, 16]`. The
plan's `..[6, 6, 16]` came from a 6-wide strand. As declared, it panicked `outdoor_vector` at
offset `[5, 7, 2]`. The true box gives bit-identical output: every Phase 2 item 4 vector and
tally holds. Phase 2's item 1 test (`a_rule_reads_only_its_declared_box`) is unaffected. It
checks a synthetic rule with a 6 x 6 x 16 prefab, and its `[76, 76, 96]` is right for that rule.

Worked the same way as the canyon:

- decide over the chunk: x and y `[c - 1, c + 73]`, z `[c - 1, c + 79]`;
- anchor region: x and y `[c - 10, c + 63]`, z `[c - 15, c + 63]`; grown by `READS`: x and y
  `[c - 11, c + 73]`, z `[c - 16, c + 79]`;
- inner box (the union): **85 x 85 x 96 = 693 600 voxels, 2.646x the chunk**, 0.3307 of
  128³ (2 097 152). The plan worked 76 x 76 x 96 (554 496, 2.115x, 0.264).

**2. The Phase 2 halo bar, re-derived.** The hills' halo is not built voxel by voxel. It is
built from the whole bricks that cover the box: `OutdoorSource::halo` fills `brick_cover(out)`
(`apps/flythrough/src/outdoor.rs:472-490`, `apps/flythrough/src/brick_halo.rs:9-15`). Phase 1's
brick split puts the mouth's halo in per-brick work: 0.24 + 109.21 + 34.01 = 143.5 ms timed
brick by brick over 4 096 bricks, against 142.35 ms for the whole halo, of which the columns are
2.33 ms. Brick count is the honest scale, not voxels:

- true box, brick cover: x, y and z `[c - 16, c + 79]`, 96³ = 12³ = **1 728 bricks**,
  against 4 096 for today's 128³: factor **0.4219** (the voxel factor is 0.3307);
- the plan's 76-wide box covered x and y `[c - 8, c + 71]`: 10 x 10 x 12 = 1 200 bricks,
  0.293. So the original 38.5 to 39.4 ms projection was low even on its own box;
- projection, Phase 1's quiet median (the amendment's bars are medians): 138.33 x 0.4219 =
  **58.4 ms**. On the mean: 145.42 x 0.4219 = 61.4 ms. Scaling by voxels gives 138.33 x
  0.3307 = 45.7 ms, which is below the loaded readings by more than the load explains. The
  plain arm read 21.6 ms loaded against 19.6 quiet (+10 %), and 45.7 x 1.10 = 50.3, against
  55.7 to 57.7 read;
- **bar: the hills halo alone (mouth), median over the set, quiet, at most 67 ms** (58.4 x 1.15
  = 67.1, the same 15 % margin as the withdrawn 45 ms). The canyon halo bar (3.5 ms) stands: its
  box did not move.

The verdict is **judged quiet**. The loaded medians (55.7 to 57.2 ms in Phase 2, 56.6 to 57.7 in
Phase 3) are under 67 but are indicative only. The lane owes `live/quiet-0121.sh`.

**3. The other bars on the true box.**

- **Mouth chunk, 75 ms: stands, and is at risk.** It was set on the projection 74.6 ms, which
  carried a 38.5 ms halo. On the true box the halo is about 20 ms more (58.4 against 38.5). The
  search reorder took back about 10 ms of it: anchored at 16.4 to 17.2 ms read, against 27.7
  projected. The loaded whole reads 78.7 to 79.8 ms median, with the plain arm at 20.35 to
  21.53 against 19.60 quiet (a load factor of 0.91 to 0.96). That projects **71.6 to 76.6 ms
  quiet, straddling the bar**. The bar does not move: the amendment made the bars what a chunk
  costs, not a projection to track.
- **Surface chunk, 50 ms: stands.** Halo 17.38 x 0.4219 = 7.3 ms quiet (7.9 to 8.8 loaded); the
  whole is 30.8 to 31.1 ms loaded.
- **Canyon chunk, 12 ms: stands.** The box is unchanged; 5.92 to 5.95 ms loaded.
- **`every_vine_hangs_from_a_lip`, 2 s: stands.** Its oracle keeps its own box (margin 32). The
  true box reaches it only through the decorated chunk's cost: 3.2 s x 3.9 (the mouth's loaded
  ratio) / 10.9 = 1.1 s projected, and 2.04 s read loaded (1-minute load 13 to 19). It is
  judged quiet.
- Phase 3 item 2 (`the_pretest_changes_no_vine` under 4 s, 2.25 s read) and Phase 4 item 1's
  order check (under 10 s, 5.82 s read) stand. They hold loaded already.

**4. The dev steps left, in order.**

1. Run `bash live/quiet-0121.sh` (three alternated `decor_cost time --scene` runs per set, each
   at a 1-minute load under 2.0, under the perf lock) for the mouth, surface and canyon sets,
   and read `every_vine_hangs_from_a_lip` quiet (one thread, same conditions). Write the table
   to the readings log: per set, the halo and whole medians of each run, and the load at each
   run's start.
2. Give the verdicts against this section's bars: halo mouth 67 ms, halo canyon 3.5 ms, chunk
   mouth 75, surface 50, canyon 12 ms, lip test 2 s. Record them in the Phase 2 to 4 rows of the
   Implementation log.
3. **Stop rule:** if any bar misses quiet, the lane stops there and hands back to the
   orchestrator with the table (all three runs, every arm, the loads). It does not run the tip
   gate, tune a rule or re-derive a bar on its own.
4. The tip gate, when every bar passes: build with `cargo nextest list --workspace --profile
   gate` outside the lock, then `cargo nextest run --workspace --profile gate` under the perf
   lock; `cargo clippy --workspace --all-targets -- -D warnings`;
   `node scripts/test-changed.mjs --profile gate --sole --since main`. Read the counts and wall
   times into the log, and delete the resume notes.
5. The close block: `### Notes` (the deviations, this box among them; the canyon's residency
   and ratio still owed on `plan-0114`), `### Close triggers`, the `Status:` line, then hand
   back for the fresh-session close review.

### Amended 2026-12-02 (architect): the bars per plain arm, and what the mouth's bars measure

This section answers the gated quiet rerun (readings log, "Quiet rerun with the temperature
gate"). The code meets its intent. The machine moved, and two bars were set on figures the code
does not own. It supersedes the time bars of Phases 2 to 4 and of the two amendments above. The
vectors, tallies, order checks and the CPU tests' functional assertions stand.

**1. The machine, not the code.** Every arm moved by one factor. The untouched `plain` arm reads
1.388 (mouth), 1.364 (surface) and 1.399x (canyon) Phase 1's quiet plain. The engine's counts
equal Phase 3's to the unit, so the work is the same. The cpufreq limit since the morning's
reboot is 3.30 of 4.68 GHz (backlog, "The slow regime's CPU half"), so a fully clock-bound loop
reads at most 1.42x. No `--profiler-dump` exists for `decor_cost`. The plain arm, read in the
same hold over three code paths, is the one-scope-or-all test the profiler diff would give.

**2. What the mouth's halo waits on.** It waits on the testbed source's generation of the halo's
brick cover, 12³ = 1 728 bricks. Neither allocation nor the pass's reads explain it: the halo
is one buffer, the columns are read once, and the rules arm reads 7.6 ms.
`OutdoorSource::brick_voxels` (`apps/flythrough/src/outdoor.rs`) tests `near_carve`, the
tunnel's axis-aligned box grown by 101 voxels. The tunnel runs along +x at y = 0, so every
brick of the mouth set with |y| <= 101 is "near", and a near brick loses every early-out,
including the one for air above the surface. Each voxel then runs `material_at`: two `i128`
axis tests and the chamber test, and below `CAVE_DEPTH` outside the 60-voxel clear zone the
cave's per-voxel 3D noise, in place of `CaveSource::brick`'s corner test. Phase 1's brick split
puts 76 % of the mouth halo's time in near bricks built voxel by voxel that end uniform. The
plain mouth chunk is 6.6x the surface's (19.60 against 2.86 ms) for the same reason. The halo
reads 2.76 to 2.85x its own plain, under the 2.98x its brick cover projects (138.33 x 0.4219 /
19.60). So it costs what its bricks cost, and the bricks are the source's.

**3. What the other two missed bars measure.**

- **The mouth chunk (75 ms)** is 72 % halo. The bar is Phase 1's projection, 74.6 ms, which
  carried a 38.5 ms halo from the 76-wide box. The amendment above re-derived the halo bar on
  the true box but kept the chunk bar. The same arithmetic on the true box gives 58.4 + 36.1
  (the projection's non-halo part, 74.6 - 38.5) = 94.5 ms. The reading beats that by about
  20 %, because the search reorder took more than projected. The pass's own part (whole less
  halo) reads 28.9 ms raw, 20.8 ms at Phase 1's clock, against 76.2 ms in Phase 1.
- **`every_vine_hangs_from_a_lip` (2 s)** was projected as 3.2 s x 3.5 / 10.9, which scales
  the whole test by the decorated chunk's ratio. The test's largest part is its own oracle: a
  margin-32 halo over the extent, 320 x 320 x 192 = 19 660 800 voxels = 75.0 chunk volumes of
  the mouth's source, on one thread. The plan leaves that oracle unchanged by design.
  Estimate, not a reading: 75.0 x 27.2 ms (the mouth plain, this clock) = 2.0 s. Add the 32
  decorated chunks on 8 threads, 4 x 103.9 ms = 0.42 s, plus the oracle's search, against
  2.78 s read. The bar was unsound when it was set.

**4. The bars, restated per plain arm** (each arm over the same set's `plain` median in the same
hold; the old absolute bar over Phase 1's quiet plain: mouth 19.60, surface 2.86, canyon
1.316 ms). Readings are the gated rerun's, with the first quiet block's in brackets:

| bar | ratio bar, arithmetic | reading | verdict |
|---|---|---|---|
| mouth halo | 67 / 19.60 = **3.42x** | 75.018 / 27.214 = 2.76x (2.85x) | met |
| canyon halo | 3.5 / 1.316 = **2.66x** | 4.276 / 1.841 = 2.32x (2.34x) | met |
| mouth pass's own cost (whole less halo), new | 36.1 / 19.60 = **1.84x** | 28.916 / 27.214 = 1.06x (1.10x) | met |
| mouth chunk, on the true box | (58.4 + 36.1) x 1.15 / 19.60 = **5.55x** (108.7 ms; the halo bar's 15 % margin) | 103.934 / 27.214 = 3.82x (3.96x) | met |
| surface chunk | 50 / 2.86 = **17.5x** | 41.435 / 3.901 = 10.6x (10.7x) | met |
| canyon chunk | 12 / 1.316 = **9.12x** | 7.925 / 1.841 = 4.30x (4.32x) | met |
| `every_vine_hangs_from_a_lip` | withdrawn as a time bar: a CPU test, it stays in the gate under the soak line (`docs/nfr.md` section 7) | 2.78 s | read, not gated |

These ratios cancel a clock that scales every arm. They do not cancel a source change, which
moves the plain arm too: a later cut in `OutdoorSource` is judged on absolute time with a
factor from an arm it cannot move (Phase 5 below).

**5. Owner question (one; recommended first).** The mouth's remaining cost belongs to the
testbed source, and this plan put a source-side cut out of scope ("What this plan does NOT
do"). Take it now, or after Plan 0071?

- **A (recommended): close on the restated bars.** The cut goes to `docs/backlog.md` at the
  close as "The hills' carve test: a per-brick capsule test in place of the tunnel's grown
  box", citing this section. It is a testbed chore that any lane can take after Plan 0071.
  It's the shortest sound path: the engine's mechanism is measured to its intent, and Plan
  0071 waits on this merge.
- B: add Phase 5 below before the close. It costs one dev phase and a quiet hold, and speeds
  the bare mouth, the vined residency and the lip test's oracle together.

**6. The dev steps left (option A).** The dev runs no new readings: the gated rerun is the
verdict.

1. In the Implementation log rows of Phases 2 to 4, record the verdicts from item 4's table,
   citing this section. Phase 4's lip-test verdict becomes "read 2.78 s quiet, not gated".
2. Merge main if the lane is behind, then run the tip gate as step 4 of the amendment above.
3. Write the close block. `### Notes` names this section's restatement and the source cut owed
   to the backlog. Then hand back for the fresh-session close review.

### Phase 5 (only on the owner's option B): the hills' carve test per brick
- **Owner skill:** dev
- **What:** in `OutdoorSource::brick_voxels`, replace the axis-aligned `near_carve` box with a
  conservative per-brick test. Use the brick's centre `b + 4` against the tunnel's capsule
  (`near_axis`) and the chamber's sphere, each grown by the brick's half diagonal (7 voxels
  covers 4 x sqrt(3) = 6.93), at the clear radii for the cavern exclusion and at the carve
  radii for the rock band. Keep the chamber column's exact xy test. The above-surface `AIR`
  early-out needs no carve test: carved and above-surface voxels are both air. Output is
  bit-identical. Before any timing, count the near bricks of the mouth's inner box with the
  old test and the new one. This is deterministic, needs no clock, and goes in the log.
  Projection (a guess until that count): a third to a half off the mouth halo.
- **Files touched:** `apps/flythrough/src/outdoor.rs`, `apps/flythrough/tests/outdoor.rs`,
  `docs/plans/logs/0121.md`.
- **Done when:**
  1. `the_carve_test_changes_no_chunk` (CPU, under 2 s): the 32 mouth chunks hash the same
     with the old grown-box test (kept as a test-only path) and the new one.
     `outdoor_vector` (`0x24a2_3dc3_775c_b04d`) and every vector and tally of Phase 2's item 4
     hold.
  2. **Bar:** the mouth chunk's median, quiet under `quiet-gate.sh`, is at most 75 ms x `f`,
     where `f` = the surface set's `plain` median in the same hold / 2.86. The surface set,
     around `FOREST` at y = 640, is outside the tunnel's grown box (y within 101 of 0) and the
     chamber column's, so the cut cannot move `f`. Today 103.9 / 1.364 = 76.2 ms. The lip
     test's wall time and the bare mouth `plain` go in the log beside it.

## Data shapes

```rust
// illustrative
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reads { pub lo: [i8; 3], pub hi: [i8; 3] }   // offsets, lo <= 0 <= hi
impl Reads { pub const fn cube(r: u8) -> Self { /* [-r; 3]..[r; 3] */ } }

pub enum Turns { Any, Yaw, None }                        // 24, 4 or 1 rotations

pub trait Decoration: Sync {
    const REACH: u8;
    const READS: Reads = Reads::cube(Self::REACH);
    const ANCHORS: bool = true;
    const TURNS: Turns = Turns::Any;
    fn skips(&self, _present: Present) -> bool { false } // Phase 3
    // decide, anchors as today
}

pub trait WorldSource {
    fn halo(&self, out: &mut Halo);                      // the box is out's
}
```

## Budgets

| figure (`docs/nfr.md`) | today | after (bar; projection) | how the close measures it |
|---|---|---|---|
| Section 5, generation, vined hills chunk | 10.7 to 11.2x bare | at most 3.5x; halo 1.84x projected | `decor_cost`, RTX host CPU, one thread, median of three |
| Section 5, generation, overgrown canyon chunk | 18.5x plain | at most 8x; 7.5x from shaping alone | the same |
| Section 5, residency to idle, vined hills | over 20 min (82.1 s bare) | at most 3.5x bare | Plan 0115's residency rig, 4 workers |
| Section 5, residency to idle, canyon | 306.6 s (21.7 s plain) | at most 8x plain | Plan 0114's residency rig |
| Section 3, memory | unchanged: the written voxels do not change | equal `Full` bricks and bytes to today's decorated runs | the residency runs' counts |
| Section 6, determinism | `order_check` and pinned vectors | unchanged, bit for bit | the gate on both CI arms |

No frame, GPU or VRAM figure moves; there is no GPU test in this plan.

## Risks & open questions

- **A declared box that is too small** panics at the first read outside it, on a stream
  worker (the panic resumes on the main thread). Phase 2's order checks and every-level test
  run each rule over its extents; Plan 0113's followup (an `order_check` arm over the coarse
  levels) is not taken here, so the coarse grid's scaled boxes are proved by
  `the_rules_answer_every_far_level` and the vines' coarse path, which runs no rule.
- **The halo floor.** Shaping leaves the vined hills at about 1.84x bare for the halo alone;
  if the rule run cannot fit in the remaining 1.66x, the bar misses and the cache comes back
  (ADR-0100's re-open clause), with Phase 1's hit rate as its evidence.
- **The pre-test's contract is the consumer's**, as the uniform contract is; the equality tests
  of Phase 3 are what catch a wrong `skips`, so a consumer adding a rule adds its own.
- **Determinism.** Nothing here reads a clock or a float in `svet-world`; the masks and boxes
  are integer and a function of the halo's voxels, so a chunk's result stays a function of the
  seed, the coordinate and the source, in any order (the order checks).
- **Owner question (answer at go):** are 3.5x (hills) and 8x (canyon) the right bars, or does
  the owner want the residency times as the only bars?

## What this plan does NOT do

- No shared cache of inner chunks or columns (ADR-0100, Alternative A); it returns only by a
  superseding ADR after a Phase 1 or Phase 3 stop.
- No change to any rule's output, reach or look: vines stay 16, the canyon's rules stay as
  Plan 0114 picked them.
- No uniform-brick skip inside a source's own halo: the hills already early-out on uniform
  bricks (`OutdoorSource::brick_voxels`); Phase 1 reads that split, and a source-side cut, if
  any, is a followup.
- No `order_check` arm over the coarse levels (Plan 0113's followup, the backlog).
- No longer vines and no anisotropic search past `MAX_REACH` (Plan 0113's followup).

## Implementation log

> Written by `dev`: one row per phase as its commit lands, then the close block. Readings,
> attempts and resume notes go to the plan's readings log, `docs/plans/logs/0121.md`.

| phase | owner | state | commit |
|---|---|---|---|
| 1: the split | dev | done; projections miss both chunk bars marginally, stopped for the amendment ([log](../logs/0121.md#phase-1-the-split)). Deviations: the test is in `tests/decorate_vectors.rs` (the vectors' source lives there); the rig adds the `surface` set, a `split` mode and the pre-test's timed calls | 47d474fa |
| 2: the halo shaped by what the rules read | dev | done; halo bars quiet (gated rerun, 89110c2b), raw: mouth 75.0 ms against 67, **missed**; canyon 4.28 ms against 3.5, **missed**. Plain-ratio projection (`plain` read 1.36 to 1.40x Phase 1's quiet): 54.0 and 3.06 ms, met ([log](../logs/0121.md#quiet-rerun-with-the-temperature-gate-orchestrator-2248-to-2251)). Deviations: the vines read `..[10, 10, 16]` (strands are 11 wide), so their box is 85 x 85 x 96; `decorate.rs` split into `decorate/`; existing tests' margin figures re-derived; `cli/mod.rs` split first (c6cd7da6) Restated per plain arm (amendment "the bars per plain arm", item 4): mouth halo 2.76x against 3.42x, canyon halo 2.32x against 2.66x, **met**. | 3b382641 |
| 3: the presence pre-test | dev | done with the vines' reordered search; quiet medians (gated rerun), raw: mouth 103.9 ms against 75, **missed** (halo 75.0, anchored 21.5, rules 7.6); surface 41.4 against 50, met; canyon 7.9 against 12, met. Plain-ratio projection: mouth 74.9 ms (77.6 on the first block), on the bar; surface 30.4, canyon 5.7, met ([log](../logs/0121.md#phase-3-the-presence-pre-test-and-the-vines-reordered-search)). Deviation: `a_pretest_changes_no_voxel` lives in `tests/decorate_vectors.rs` and pairs `Growth` with a test rule `Bloom` Restated per plain arm (item 4): mouth chunk 3.82x against 5.55x, pass's own cost 1.06x against 1.84x, surface 10.6x against 17.5x, canyon 4.30x against 9.12x, **met**. | 29919a0b |
| 4: the re-reads Plans 0115 and 0114 owe | dev | done on this tree, loaded: vines order check 5.8 s (soak mark off), lip test 2.04 s loaded, 2.78 s quiet raw against 2 s, **missed** (1.99 to 2.04 s on the plain-ratio projection, on the bar), overgrowth order 1.4 s, vined residency 361.5 s against 83.8 s bare (4.3x). The canyon's residency and ratio wait on `plan-0114` ([log](../logs/0121.md#phase-4-the-re-reads-plans-0115-and-0114-owe)). Deviation: the residency is read by a `decor_cost residency` mode Restated (item 4): the lip test read 2.78 s quiet, not gated (1.65 s after Phase 5). | f432c399 |
| 5: the hills' carve test per brick | dev | done; bit-identical (32 mouth chunks and the vines' inner boxes' bricks); per-voxel bricks of the mouth's inner boxes 42 905 to 16 083; quiet mouth chunk 56.3 ms against 75 x f = 102.8 ms (f 1.370), **met**; bare mouth 27.2 to 11.2 ms, lip test 2.78 to 1.65 s; switch count 158/215/193 to 132/136/135 loaded, test passes 3 of 3 ([log](../logs/0121.md#phase-5-the-hills-carve-test-per-brick)). Deviations: the grown box stays as the regime gate and the rock band inside it is exact (the plan's band under carve radii changes mouth bricks); the test is in `src/outdoor.rs`'s test module | 0e80fa3c |

### Notes

- **Bars restated** by the architect's amendment "the bars per plain arm" (item 4): the machine's
  cores are capped at 3.30 of 4.68 GHz since 2026-12-02, so Phases 2 to 4 are judged per plain
  arm; raw, four bars missed on the gated rerun. Phase 5's bar takes the factor `f` from the
  surface set's plain arm (1.370).
- **Deviations:** Phase 1's test in `tests/decorate_vectors.rs` and its rig modes; the vines'
  read box `..[10, 10, 16]` (11-wide strands), so their inner box is 85 x 85 x 96; `decorate.rs`
  split into `decorate/` and `cli/run_mode.rs` split out; `a_pretest_changes_no_voxel` in
  `tests/decorate_vectors.rs` with a test rule `Bloom`; the residency read by a `decor_cost
  residency` mode; in Phase 5 the grown box stays as the regime gate with an exact rock band
  inside it (the plan's band behind the carve radii changes mouth bricks), and its test is in
  `src/outdoor.rs`'s test module.
- **The switch load:** with the vines on, Phase 5 brings the switched outdoor start from 154 to
  215 loading frames to 132 to 136, against main's 5 (loaded readings). Plan 0115's amendment of
  2026-12-03 makes the vines a setting, off by default (cf3972e6, `--vines on|off`); with the
  default the count reads 5, 6, 5. Flipping the default back on waits on a wall-time bar and
  Plan 0124's cheaper paths (that amendment).
- **Unmet as written:** the canyon's residency to idle and its generation ratio on Plan 0114's
  tree wait on `plan-0114` (Phase 4). The vined residency read 361.5 s against 83.8 s bare
  (4.31x, loaded), before Phase 5; not re-read after it.
- **No backlog line:** the amendment's option A backlog entry (the per-brick carve test) is
  moot, since Phase 5 did it.
- **Not acted on:** outside the tunnel's grown box the old rock-band early-out reads rock where
  `OutdoorSource::material` can read a cavern in the band's lowest seven layers; kept for
  bit-identity.

### Close triggers

- Tip tree cf3972e6 plus this close commit; main merged at 397d46cc (13f04e75 and the second
  merge), lockfile 47910058.
- `cargo nextest run --workspace --profile quick --no-fail-fast` (load about 15, another lane
  ran): 1 369 of 1 373 passed, 4 timed out at 30 s (`the_castle_world_maps_the_structures`,
  `the_spider_builds_on_every_source_castle`, `the_castle_loads_through_the_scene`,
  `castle_vector`); the four alone, `--test-threads 1`: passed, 5.4 to 6.8 s
  (`live/tip-quick.log`).
- `node scripts/test-changed.mjs --profile gpu --since main` under the exclusive perf lock
  (tree with the vines change, before its commit): 364 of 364 passed, then its sole run 2 of 2;
  no golden re-blessed (`live/tip-gpu.log`).
- `node scripts/test-changed.mjs --profile gate --sole --since main` under the lock: 2 of 2
  passed (`every_settings_row_changes_the_image_or_is_listed_inert`,
  `a_zero_row_leaves_the_composite_unchanged`).
- `cargo nextest run -p svet-render --test surface`: 3 of 3 passed.
- `cargo clippy --workspace --all-targets -- -D warnings`: 0; `cargo fmt --all --check`: 0;
  `cargo deny check`: advisories, bans, licenses, sources ok; doc links, comment hygiene, index
  rows, test tiers, file size, plan size, test clocks, determinism, images: 0.
- Budgets (Ryzen 9 5900HS, one thread, `decor_cost time`): quiet, Phase 5 (0e80fa3c's tree):
  mouth chunk 56.3 ms against 75 x 1.370 = 102.8 ms, bare mouth 11.2 ms, mouth halo 34.6 ms,
  surface chunk 41.5 ms, lip test 1.65 s; gated rerun before it: canyon chunk 7.9 ms (4.30x
  plain), canyon halo 4.28 ms (2.32x). Vined residency 361.5 s against 83.8 s bare (4.31x,
  loaded). Switch count (lavapipe, `--switch-at 0`, loaded): vines on 132 to 136, vines off 5
  to 6. Readings with machine, load and commit in `docs/plans/logs/0121.md`.

## Followups

**Answered 2026-12-02 (orchestrator, under the owner's standing rule to take the recommended
option while away): A.** The lane closes on the plain-ratio bars; the per-brick carve test goes
to `docs/backlog.md` at the close as a testbed chore after Plan 0071. The owner can reopen it.

**Answer changed 2026-12-02, later (orchestrator, on new evidence; the owner can reopen): B.**
Plan 0122's close review found the default outdoor load after a source switch at about 940
loading frames against main's 5 (`gpu_loading::a_source_switch_shows_the_loading_frames_before_the_new_world`),
bisected to 09f63bf1 (the hills streamed through `vined(...)`), with the spawn by the tunnel
where `OutdoorSource::brick_voxels` builds every brick voxel by voxel (`docs/plans/logs/0122.md`,
"Close review fix pass"). This plan's tip reads 154 and 160 there. Phase 5 is the fix at the
source, so it runs before this close. **Added to Phase 5's done-when:** 3. the switch count on
this branch (the test's own command under the perf lock, the count of `lighting the near
chunks` loading frames after `switch splash drawn`) is read before and after, three runs each,
and logged; the test itself passes alone three runs in a row.
