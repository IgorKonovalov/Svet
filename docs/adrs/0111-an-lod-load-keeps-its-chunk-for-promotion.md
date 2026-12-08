# ADR-0111: An LOD load keeps its chunk for promotion

> **Status:** accepted (2026-12-06, Plan 0135's close)
> **Date:** 2026-12-05
> **Related plan(s):** [Plan 0135](../plans/done/0135-generation-that-keeps-up-with-fast-flight.md) (Phase 3, which runs only if Phase 1's reading asks for it)

## Context

A chunk that enters the LOD-only ring with no persisted copy is generated whole by the source,
reduced to its mips and dropped (`svet-world` `stream/workers.rs`, `load_lod`). When the focus
brings it into the full ball, `load_full` generates it again. In a straight flight every chunk
of the leading cap is paid twice: by Plan 0132's arithmetic, at 30 m/s and the default radii
(16 and 24 chunks) about 8 480 LOD loads and 3 770 promotions a second, against about 2 700
full loads a second landed from 8 workers in the owner's window of 2026-12-05
(`docs/plans/logs/0132.md`, Phase 8; RTX 3080 Laptop box, loaded).

The source is pure in the coordinate (ADR-0003), an LOD-only chunk is invisible to edits, and a
chunk with a persisted copy never takes this path. So the chunk `load_lod` drops is exactly the
chunk `load_full` would build.

The cost of keeping it is RAM. The resident full chunks read 0.44 GB for the full ball
(`docs/nfr.md` section 3), about 26 KB a chunk; the ring holds 40 700 chunks, so the whole ring
kept is about 1.0 GB. **That figure is a guess** (the ring's mix of uniform and surface chunks
is unread), against section 3's 4 GB line and a process peak near 1 GB today.

Plan 0033's brief 0 measures the marched clipmap against a raster of the clip levels, and
either outcome may replace the LOD shell with clip level 1, which the source's `coarse_chunk`
fills at a fraction of a full generation. A decision here must stand whether the shell stays
or goes.

## Decision

We keep the chunk an LOD-only load generated, beside its mips, in a keep the streamer owns, and
a full load of that chunk takes it from the keep instead of calling the source. The keep is
bounded by `StreamConfig::keep_cap_bytes` (512 MiB by default, a proposal Plan 0135 reads; 0
turns the keep off and is today's behaviour). Over the cap the entries farthest from the focus
leave first; an entry also leaves when its chunk leaves LOD residency. The keep changes no
voxel, no mip, no event and no order: a promotion from it is bit-equal to a generation, and
only the count of source calls moves.

## Consequences

### Positive
- A chunk that enters the ring and then the ball is generated once. Where the workers serve
  the ring (a flight slow enough, or a supply raised by Plan 0135's Phase 2), the generations
  a second fall from ring entries plus promotions to ring entries alone.
- No `WorldSource` change, no change to what an LOD-only chunk is or how it is drawn: the
  shell's future stays Plan 0033's.
- If the shell goes, the keep goes with `load_lod` in one removal.

### Negative
- RAM: up to the cap, for chunks nothing reads until promotion. On a 16 GB baseline it draws on
  section 3's 4 GB line beside the resident chunks and the persistence cap.
- It buys nothing while the ring starves: at 30 m/s today the full loads take every worker, no
  LOD load runs, and a chunk enters the ball ungenerated. The keep pays only once the supply
  exceeds the full ball's demand.
- A chunk at the ring's rim that the flight passes beside is kept and never promoted; the cap
  and the farthest-first rule bound that waste, they do not remove it.
- One more store with a byte cap in the streamer, and its counters in `StreamStats`.

## Alternatives considered

### Alternative A: the shell from the source's coarse path

`load_lod` calls `coarse_chunk` at level 1 (one call for 8 chunks' volume, read at 9 to 31 ms
against 5.2 to 6.3 ms a full chunk under `biomes`), so the ring costs a fraction and the full
generation happens once, at promotion. It is the larger win (a guessed 1.6x to 5x on the ring).
It lost here on timing, not on merit: it builds a second road to what Plan 0033's clip level 1
already is, before the owner's window on brief 0 decides whether the shell survives. It stays in
`docs/backlog.md` ("A LOD chunk is a full generation, mipped") for Plan 0033's rewrite.

### Alternative B: a `WorldSource` hook for an LOD-only load

A source answers an LOD-only load from a cheaper path (an undecorated inner source, fewer
passes). It still generates twice, changes the trait every source implements, and makes the
shell differ from the chunk it promotes to (decoration appears at promotion). It helps only a
decorated source, and the vines are off by default.

### Alternative C: no keep; raise the supply only

Cut the generation's cost or add workers, and leave the second generation. Simplest, and it is
what Plan 0135 does first. It lost as the whole answer because the second generation is 3 770
of 12 250 generations a second by arithmetic, which no cut of the source removes.

## Outcome (2026-12-06, Plan 0135's close)

Built as decided, with one change of shape: the cap is a `Streamer` setter,
`Streamer::set_keep_cap_bytes` with `DEFAULT_KEEP_CAP_BYTES` (512 MiB), not a
`StreamConfig::keep_cap_bytes` field, so the struct's literals across the workspace stay as
they are; 0 still turns the keep off. A flight of 8 steps generates 649 chunks with the keep
and 753 without, with equal hashes and events (`crates/svet-world/tests/stream.rs`). At full
outdoor residency the keep held the whole ring under the default cap, 454 MiB at 11.4 KiB a
chunk (the 1.0 GB guess above read high), and the process peak rose from 1.70 to 2.57 GB. The
negative named above held in the owner's window: at 30 m/s the ring still starves, and the
keep pays at about 12 m/s and in the headless glides that drain. Readings:
`docs/plans/logs/0135.md`, Phases 3 and 4.
