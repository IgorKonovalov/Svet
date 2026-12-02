# 0091: The frame profiler: scopes across the threads, a GPU lane, a dump the agent ranks, budget scopes and a HUD ticker with a frozen frame

> **Status:** done (2026-12-01, v0.86.0, closed by a fresh architect review: every phase done, the owner kept Tracy as the deep view at Phase 12b ("tracy can stay"); ADR-0099 accepted and superseding ADR-0092, ADR-0077's Outcome added; the loaded readings' quiet re-reads and the dump's write time are the backlog's "Plan 0091's leftovers"). Was: in-progress (approved 2026-11-19, the owner: "all recommended": questions answered on their recommendations; go re-confirmed 2026-11-30: "start plan 0091")
> **Created:** 2026-11-19
> **Milestone:** M7 in `docs/roadmap.md` ("an in-app profiler overlay with GPU timestamps")
> **Related ADRs:** [ADR-0077](../../adrs/0077-frame-profiling-through-the-profiling-facade-with-puffin-behind-an-app-feature.md)
> (proposed: the `profiling` facade, puffin behind an app feature); builds on
> [ADR-0009](../../adrs/0009-testbed-hud-as-embedded-bitmap-font-overlay-pass.md) (the overlay
> draws the view) and [ADR-0061](../../adrs/0061-the-apps-input-is-menu-first-a-minimal-fixed-key-set-one-overlay-menu-with-a-palette-from-one-key-table.md)
> (a menu entry, not a key)

## TL;DR

The engine's threads get `profiling::scope!`s (the frame's encode and submit, the sync's
stages, the queue step, the bake loop, the tick, the movers, the workers), collected by puffin
only when the fly-through is built with `--features profiler`. A run with `--profiler-dump
DIR` writes the last 240 frames as a Chrome trace (`trace.json`, opened in Perfetto), a text
tree (`tree.txt`: self and total ms, calls, max, per scope) and `scopes_top` in `run.json`;
`node scripts/profile-top.mjs DIR` ranks a dump and diffs two, which is how an agent reads a
stall. `PassTimer`'s 23 passes join as a `gpu` lane. A `budget_scope!` carries its `nfr.md`
line and counts overruns into `run.json`. A counting allocator under the feature puts
`allocs/frame` on the HUD and defends Plan 0016's allocation-free HUD claim with a test. Last,
the stats overlay gains a frame ticker: 240 bars with 16.6 and 33.3 ms guides, a menu entry
freezes it, `Left`/`Right` pick a frame, and the frozen frame's top scopes per thread are rows
on the grid. The first thing the reader sees: `tree.txt`'s head on a `--glide 300` cave run,
`sync 11.9 ms (self 0.1)  light place 11.2 ms  scan 10.8 ms  ...`. Without the feature the
fly-through, the tester and every `crates/` build carry no collector and no scope code.

## Context & problem

Roadmap M7 owes "an in-app profiler overlay with GPU timestamps"; the GPU half exists
(`crates/svet-render/src/frame/timer.rs`, `PassTimer`, 23 passes of `FRAME_PASSES`, read
without waiting through a readback ring) and the HUD prints its rows against `nfr.md`
section 2 (`apps/flythrough/src/hud/stats.rs`). The CPU half is a set of lap tables written
one stall at a time: `StageClock` in `gpu_world/window.rs`, `StepStages` in
`bake/stages.rs`, the `sync:` line's `SYNC_FIELDS` in `report.rs`, the `frames:` line in
`run/hud_feed.rs`. None of them sees a thread other than the one it was written for, none can
be frozen at the frame the owner saw stutter, and each new question has needed a new table.

The backlog (`docs/backlog.md`) holds the questions this unblocks, each waiting on "a profile
of X": the light placement's eviction scan in a windowed glide (the owner's staggers at 30 to
40 s; why the window's light buffer fills and the headless glides' does not), the CPU settle
outdoors (a `step CPU p50` of 7.9 to 15.0 ms on a world with no emitter for 7 to 10 s after
every load), the sync's `alloc` stage (p99 7.4 to 8.8 ms, a perf profile named `fill_slot` and
`BufferViewMut::drop` at about 3 % each), the RTX's submits under their slice (a lap on the
dispatch), the first-block fade's CPU under `chain`, the queue step's `filter` cost, the loading
frames' stutter (a pre-roll bake step of 70 to 140 ms), and the spider mover's tick at twice
its guess (a profile of `Walkers::tick` at 64 spiders). The comparison with another voxel engine of 2026-11-19
(`docs/backlog.md`, "Ideas from another voxel engine") showed the shape that answers them: per-thread scope
trees per frame, a frame ticker with click-to-freeze, a hot-function list, a jobs view, an
allocation count on the status bar, and `WARN_TIMED_FUNCTION` for a scope with a budget.

The figures it touches: `nfr.md` section 2 (the frame's CPU, which must not move with the
feature off and moves by a stated amount with it on) and section 7 (the build; the feature adds
two crates to one build). The dependency rule: `svet-world` takes nothing; the engine is a
library, so a consumer pays nothing unless it enables a collector (ADR-0077).

## Decision

We instrument with the `profiling` facade at the lockfile's `=1.0.18`, in `svet-render` and the
apps, and collect with puffin 0.20.0 behind the fly-through's `profiler` feature (ADR-0077).
Our exporter owns the GPU lane, the Chrome trace, the text tree and `scopes_top`; the HUD owns
the in-app view on the overlay's text grid. We rejected `tracing` plus Tracy (two facades, a
C++ client, a cost that cannot compile out) and our own collector (re-writing what puffin does
well; the parts we need to own are the same under either choice). We take puffin's live TCP
server (`puffin_http`) and its viewer binary off the table for now: Perfetto reads the dump and
the HUD is the live view; `puffin_http` is a one-line addition if the owner wants puffin's own
viewer (it adds `crossbeam-channel` and puffin's `packing` features).

## Architecture diagram

```mermaid
flowchart LR
    subgraph render[svet-render]
        E[encode / submit scopes]
        S[sync stage scopes]
        Q[queue step scopes]
        T[PassTimer timestamps]
    end
    subgraph app[flythrough, feature profiler]
        L[frame loop, tick, movers, workers: scopes]
        P[puffin: per-thread streams, 240 frames]
        X[exporter: gpu lane, trace.json, tree.txt, scopes_top]
        H[HUD: ticker, frozen frame rows]
        B[budget scopes, allocs/frame]
    end
    E --> P
    S --> P
    Q --> P
    L --> P
    T --> X
    P --> X
    P --> H
    B --> X
    X --> R[run.json, DIR/]
    R --> A[scripts/profile-top.mjs]
    R --> V[Perfetto]
```

`svet-world` is absent from the diagram on purpose: its ops and its streaming workers are timed
from outside, by the scopes around the calls that enter it.

## Implementation phases

Every phase carries exactly one `**Owner skill:**`: `dev` or `human`. The phases before the
owner's window (Phase 8) are exploration for the HUD's look only; the data, the exporter and the
script are asserted by tests as each phase names.

### Phase 1: The walking skeleton: scopes on the frame loop, puffin behind `profiler`, `--profiler-dump` writes a Chrome trace
- **Owner skill:** dev
- **What:** `profiling = { version = "=1.0.18", default-features = false }` in the workspace
  table, a dependency of `svet-render` and `flythrough`; the fly-through gains the feature
  `profiler = ["dep:puffin", "profiling/profile-with-puffin"]` with `puffin = { version =
  "=0.20.0", default-features = false, optional = true }`. Scopes on the frame loop (`frame`,
  `update`, `poll`, `sync`, `queue step`, `encode`, `submit`, `present`) and
  `profiling::finish_frame!()` once per frame; `svet-render`'s `Frame::encode` and the sync's
  entry get a `profiling::scope!`. A new module `apps/flythrough/src/profiler/` (`mod.rs`,
  `chrome.rs`) holds the collector's on/off, the frame view of the last 240 frames (the HUD's
  `RING`) and the Chrome trace writer: one `X` event per scope (`name`, `ts` and `dur` in
  microseconds, `pid` the process, `tid` the thread's index, `args.thread` its name), written
  by `--profiler-dump DIR` at exit, or at the moment a frozen frame is taken (Phase 7). Under
  the feature off, `--profiler-dump` prints `profiler: built without the feature` and exits 2.
- **Files touched:** `Cargo.toml`, `Cargo.lock`, `crates/svet-render/Cargo.toml`,
  `crates/svet-render/src/frame/encode.rs` (one line; the file is at 1194 of 1200, so the scope
  goes in `Frame::encode`'s caller in `frame/mod.rs` if it does not fit),
  `crates/svet-render/src/gpu_world/mod.rs`, `apps/flythrough/Cargo.toml`,
  `apps/flythrough/src/profiler/{mod.rs,chrome.rs}`, `apps/flythrough/src/run/frame.rs`,
  `apps/flythrough/src/cli/flags.rs`, `apps/flythrough/src/cli/mod.rs`, `docs/flythrough.md`,
  `.github/workflows/ci.yml` (one `cargo check -p flythrough --features profiler` beside the
  `wasm` check, so the instrumented path compiles in CI), `deny.toml` (nothing expected: puffin
  and byteorder are MIT OR Apache-2.0; the phase records `cargo deny check`'s exit).
- **Done when:** `cargo tree -p flythrough -e normal | grep -c puffin` prints 0 without the
  feature and `cargo tree -p flythrough --features profiler -e normal` lists `puffin v0.20.0`
  and `byteorder` as the only crates not in the tree before (asserted by hand in the readings
  log, with `cargo deny check` exit 0). A headless test under the feature,
  `apps/flythrough/tests/profiler.rs` (CPU-only, lavapipe not needed: it drives the exporter on
  frames puffin recorded from a loop of scopes, about 1 s), reads a `trace.json` whose events
  are valid Chrome trace events (every event has `ph: "X"`, `ts`, `dur`, `pid`, `tid`, `name`),
  whose `frame` scopes number exactly the frames run, and whose `encode`-named child lies
  within its `frame` parent's `[ts, ts + dur]`. A headless fly-through run on the level
  (`--frames 120 --profiler-dump DIR`) on the RTX writes the file and Perfetto opens it (a
  reading in the log: file size and frames). The gate's `cargo clippy --workspace --all-targets
  -- -D warnings` passes with and without the feature.

### Phase 2: Scopes across the engine's threads, checked against the stage clocks
- **Owner skill:** dev
- **What:** the sync's stages (`gpu_world/window.rs` `StageClock`'s lap sites, each a scope
  with the stage's `SYNC_FIELDS` name), the queue step's stages (`bake/stages.rs` `Laps`' lap
  sites, each a scope with the `STEP_STAGES` name), the bake loop's submit and wait, the
  belt's copy; in the fly-through, `server.tick` (the tick's scope wraps `svet-net`'s call,
  which stays unscoped inside), `Walkers::tick` (wraps `svet-sim`'s movers from outside), the
  audio feed's call, the entities' pose work; every thread the fly-through spawns registers a
  name (`profiling::register_thread!`): `loading`, `gen <n>`, `icons`. `svet-world`'s streaming
  workers (`stream/mod.rs`) stay uninstrumented: their work shows as the gap between a chunk's
  request and its arrival, which the backlog's per-job tracking entry takes later. The
  `wgpu-core` scopes that light up under the feature are folded by the exporter under the
  engine scope that called them (a `fold` list of prefixes: `wgpu_core::`, `wgpu_hal::`), so
  the tree and the HUD show engine scopes, and the Chrome trace keeps them all.
- **Files touched:** `crates/svet-render/src/gpu_world/window.rs`,
  `crates/svet-render/src/gpu_world/stage.rs`, `crates/svet-render/src/bake/stages.rs`,
  `crates/svet-render/src/bake/queue/step.rs`, `crates/svet-render/src/bake/*.rs` (the loop's
  submit), `apps/flythrough/src/run/frame.rs`, `apps/flythrough/src/run/loading.rs`,
  `apps/flythrough/src/setup.rs`, `apps/flythrough/src/entities/icon.rs`,
  `apps/flythrough/src/profiler/chrome.rs`.
- **Done when:** on a headless `--glide 300` cave run of 600 frames with the feature on (RTX,
  quiet), the dump's per-frame sum of the sync's stage scopes agrees with the same frames'
  `sync:` stage totals (the existing `StageClock`, the oracle) within 5 % over the run, and
  the queue step's scopes agree with `StepStages::sum` within 5 %; both written to the readings
  log with the clocksource named (the TSC entry in `docs/backlog.md`). The `profiler.rs` test
  gains a case: a trace built from two named threads lists both `tid`s with their names, and a
  scope whose name starts with `wgpu_core::` is absent from the tree while present in the
  trace. Nothing in `crates/svet-world/`, `crates/svet-net/`, `crates/svet-sim/` or
  `crates/svet-audio/` changes (`git diff --stat` of the phase).

### Phase 3: The text tree, `scopes_top` in `run.json`, and the ranking script
- **Owner skill:** dev
- **What:** `--profiler-dump DIR` also writes `tree.txt`: one row per scope path (`main /
  frame / sync / light place`), aggregated over the dump's frames: calls, total ms, self ms,
  max ms, per-frame self p50 and p99, sorted by self total, indented as a tree, with a flat
  "hot list" of the 25 scopes by self below it. `run.json` gains `scopes_top`: the 20 scopes
  by self p50 with `{name, thread, self_p50_ms, self_p99_ms, calls_per_frame}` (written only
  when the feature and the flag are on; `null` otherwise, like `peak_rss_bytes`). `scripts/
  profile-top.mjs DIR [--against DIR2] [--top n] [--thread name]` prints the hot list, and with
  `--against` the per-scope delta of self p50 sorted by its size, exit 0; it is the agent's way
  to read a stall and to compare a fix against its base. `report.rs` is at 1140 lines: the field
  and its writer live in `apps/flythrough/src/profiler/report.rs`, and `report.rs` gains the
  call only.
- **Files touched:** `apps/flythrough/src/profiler/{tree.rs,report.rs,mod.rs}`,
  `apps/flythrough/src/report.rs`, `apps/flythrough/tests/profiler.rs`,
  `scripts/profile-top.mjs`, `scripts/profile-top.test.mjs`, `docs/flythrough.md`, `CLAUDE.md`
  (the scripts roster).
- **Done when:** the `profiler.rs` test feeds a fixed frame set (built in the test: 100 frames,
  `encode` 2.0 ms a frame, `sync` 1.0 ms with a 20 ms spike on frame 50) and reads `tree.txt`'s
  first hot row as `encode` with self p50 2.0 and `sync`'s p99 as 20 ms, and the same two rows
  in `run.json`'s `scopes_top` (the two writers read one aggregate). `node --test
  scripts/profile-top.test.mjs` passes on a fixture dump under `scripts/fixtures/` (the two
  rows above, and `--against` a copy with `sync` halved prints `sync` first with a negative
  delta). A test of the ignored-feature path: `run.json`'s `scopes_top` is `null` on a run
  without the flag.

### Phase 4: The GPU lane from `PassTimer`
- **Owner skill:** dev
- **What:** each frame's 23 pass durations (`Frame`'s `PassTimer`, read without waiting
  through `try_read_all_ms`, so they arrive one to three frames late) are written by the
  exporter as spans on a `gpu` lane (`tid` after the CPU threads, name `gpu`), placed end to end
  from their own frame's `submit` scope's start, in `FRAME_PASSES` order, each labelled
  `gpu:<pass>`; the bake loop's submits appear the same way on `gpu bake` when the bake's
  timer has a reading. The Chrome trace carries `args.placement: "approximate: at the frame's
  submit"`. `tree.txt` and `scopes_top` include the `gpu:` scopes (their "self" is their
  duration). No new timestamps are written: the lane is a view of what the HUD already reads.
- **Files touched:** `apps/flythrough/src/profiler/{chrome.rs,tree.rs,gpu.rs}`,
  `apps/flythrough/src/run/hud_feed.rs` (hands the per-frame pass times to the profiler; the
  file is at 973 lines, so the hand-over is one call), `apps/flythrough/tests/profiler.rs`.
- **Done when:** the `profiler.rs` test feeds 23 pass durations for 10 frames and reads a `gpu`
  lane whose spans per frame are contiguous, in `FRAME_PASSES` order, and sum to the frame's
  given total exactly (the same `f64`s). On lavapipe the `PassTimer` is `None`
  (`TIMESTAMP_QUERY` absent), so a headless run there writes a trace with no `gpu` lane and no
  error (asserted by a run of `flythrough --frames 16 --profiler-dump` on lavapipe in the gate
  test `gpu_profiler.rs`, about 4 s: a `Frame::new` at 2.4 to 2.8 s plus 16 frames). On the RTX
  a `--frames 120` level run's `gpu:` scopes sum per frame to the HUD's GPU frame total within
  0.01 ms (same source; a reading in the log).

### Phase 5: Budget scopes: a scope that carries its `nfr.md` line and counts its overruns
- **Owner skill:** dev
- **What:** `budget_scope!(name, line_ms)` in the fly-through: a `profiling::scope!` plus a
  duration read (an `Instant` pair with the clippy allow and its reason, as the shell's pacing
  reads carry) compared with the line; an overrun increments the scope's counter and, with the
  feature on, writes an instant event (`ph: "i"`) named `over: <name>` into the trace. The lines
  are the HUD's constants (`hud/stats.rs` `FRAME_LINE_MS`, `MARCH_LINE_MS`, `UPLOAD_LINE_MS`,
  the lighting, denoise and upscale lines; one table both read), applied to `frame`, `sync`
  (the streaming line, 1.0 ms), the `queue step` (no line in `nfr.md` yet: the backlog's "The
  bake's slice and the queue's step have no line"; the scope carries a provisional 1.0 ms,
  labelled so) and the GPU passes' groups through the HUD's existing comparison. `run.json`
  gains `budget_overruns: [{scope, line_ms, frames, over}]`, always written (the counters cost
  one compare a scope, feature or not; the owner may ask for them under the feature instead),
  and the HUD's stats page gains a row `over: frame 3/240  sync 12/240  step 0/240`.
- **Files touched:** `apps/flythrough/src/profiler/budget.rs`, `apps/flythrough/src/hud/stats.rs`
  (the constants move to one table the budget scopes and the rows share; the file is at 949),
  `apps/flythrough/src/run/frame.rs`, `apps/flythrough/src/profiler/report.rs`,
  `apps/flythrough/tests/profiler.rs`, `docs/flythrough.md`.
- **Done when:** a test drives a budget scope with a 1.0 ms line over 100 frames whose fed
  durations exceed it on 7 and reads `{frames: 100, over: 7}`; a table test asserts each budget
  scope's line equals the HUD row's constant for the same stage (one source). The HUD row shows
  on the stats page (the overlay test that reads rows, `hud/stats/tests.rs`, gains the row).
  `run.json` of a headless level run carries `budget_overruns` with the five scopes.

### Phase 6: Allocation counting per frame under the feature
- **Owner skill:** dev
- **What:** a counting `#[global_allocator]` wrapper over `System` in the fly-through, compiled
  only under `profiler`: relaxed atomic counts of allocations and bytes, read and reset by the
  frame loop each frame, so the HUD's stats page gains `allocs/frame <n> (<bytes>)` and the
  trace gains a counter event (`ph: "C"`, `allocs`) per frame; `run.json`'s `scopes_top` block
  gains `allocs_per_frame_p50` and `_max`. The tester build does not enable the feature, so its
  allocator stays `System`.
- **Files touched:** `apps/flythrough/src/profiler/alloc.rs`, `apps/flythrough/src/main.rs` (the
  attribute under `cfg(feature = "profiler")`), `apps/flythrough/src/hud/stats.rs`,
  `apps/flythrough/src/profiler/{chrome.rs,report.rs}`, `apps/flythrough/tests/profiler.rs`.
- **Done when:** a test under the feature records the counter, runs `FrameStats::record` and
  the `HudStats` refresh of a shown page for 240 frames with unchanged inputs, and reads zero
  allocations between the two readings: Plan 0016's "allocation-free refresh" as an assertion.
  A second case allocates a `Vec` of 10 and reads exactly 1 allocation. A headless level run
  with the feature on prints `allocs/frame` p50 and max in the readings log (a figure, not a
  bar: the frame path's allocation count has no line yet; the close proposes one from it).

### Phase 7: The HUD ticker and the frozen frame
- **Owner skill:** dev (exploration: the look is the owner's in Phase 8; the data is tested)
- **What:** the stats overlay's frame strip becomes the ticker: 240 bars (`RING`), one a
  frame, with 16.6 and 33.3 ms guides, the newest at the right. A menu entry `profiler freeze`
  (Debug page; shortcut none, per ADR-0061's minimal set; the owner may bind one) stops the
  ring and the collector, marks the frozen state in the entry's row and a banner (`profiler:
  frozen at frame 1842`), and `Left`/`Right` move the pick over the bars (the picked bar
  highlighted). Under the pick, per thread, the frozen frame's rows: the thread's name, then
  its top 8 scopes by self (`name  self ms  total ms  calls`), engine scopes only; a bar per
  scope drawn in the row with the overlay's box tiles (ADR-0075's tiles) proportional to the
  frame. `profiler dump` (a second entry) writes the dump of the frozen 240 frames to the
  `--profiler-dump` directory or `./profile-<time>` at once. Without the feature the entries
  read `profiler: built without the feature` and are grey. Mouse click on a bar is not in this
  phase: `svet_app::Input` reports no cursor position (the backlog's "Mouse pointing and text
  events" entry), and the cursor is locked in flight; the keyboard pick does the same job.
- **Files touched:** `apps/flythrough/src/hud/stats.rs`, `apps/flythrough/src/hud/stats/` (a
  new `ticker.rs` and `frozen.rs`; `stats.rs` is at 949 lines), `apps/flythrough/src/hud/menu/
  entries.rs`, `apps/flythrough/src/toggles.rs`, `apps/flythrough/src/hud/modes.rs` (the banner;
  at its cap, so the text comes from `profiler/`), `apps/flythrough/src/profiler/freeze.rs`,
  `apps/flythrough/src/run/keys.rs`, `docs/flythrough.md`.
- **Done when:** a headless overlay test freezes on a fed ring of 240 frames with one 30 ms
  frame at index 100, picks it with `Left` presses, and reads the rows under it: the frame's
  time, the thread `main`, and its top scope `sync` first with its self ms; a second test
  reads the menu row's three states (`off`, `frozen at frame N`, `built without the feature`)
  and the banner text. A still of the frozen overlay on the RTX (the level, a dig) is in the
  readings log for Phase 8. The HUD refresh with the ticker shown still allocates nothing per
  frame (Phase 6's test gains the ticker page).

### Phase 8: The owner's window: does the profile place a known stutter?
- **Owner skill:** human
- **What:** two runs on the RTX laptop (Linux, Hyprland), the feature on. (a) The streamed
  cave at `--glide 300` for 60 s: the backlog's eviction-scan staggers at 30 to 40 s; freeze at
  one, read the frozen frame's rows, then open the dump in Perfetto and `tree.txt`. (b) The
  outdoor scene for the 10 s after load (the CPU settle entry: `step CPU p50` 7.9 to 15.0 ms on
  a world with no emitter); freeze within the settle. For each, the owner says whether the
  profile places the fault (which scope, which thread) and which of the three views told them
  (HUD rows, Perfetto, the tree), and what the ticker should show that it does not.
- **Files touched:** `docs/plans/logs/0091.md` (the owner's words, the stills, the dumps'
  hot lists).
- **Done when:** the owner has named, for (a) and (b), the scope they believe is the fault or
  said the profile does not place it; and has picked the HUD's shape (rows per thread as drawn,
  or fewer rows and a flame row) for Phase 9.

### Phase 9: Names that read alone, and counters beside the timings
- **Owner skill:** dev
- **What:** (amended 2026-12-01, ADR-0092) every scope the level, the cave and the outdoor runs
  emit gets a name that reads without its parent (`mirror sync`, `slot alloc: belt copies`,
  `light queue: place`, not `sync`, `alloc`, `copy`), and a row in one table,
  `profiler/names.rs`: the name, its group (`frame`, `world sync`, `light queue`, `bake`,
  `stream`, `gpu`), and one line saying what it does. A scope missing from the table fails a
  test. No two scopes share a name, which settles the two `submit` rows. A counter API in the
  app, `profiler::counter(name, value)`, reads values the HUD already holds each frame: chunks
  streamed in and out, bricks uploaded, bytes uploaded, the bake queue's depth, lights in the
  list, allocations and bytes, entities. The values go into a ring beside the scopes' frames
  and into the dump as `ph: "C"` events. The Chrome dump drops wgpu's own scopes unless
  `--profiler-dump-wgpu` is given; they were 99.8 % of the events and made the cave's
  276 MB.
- **Files touched:** `apps/flythrough/src/profiler/{names.rs,counters.rs,chrome.rs,mod.rs}`,
  the scope sites in `crates/svet-render`, `crates/svet-world` and `apps/flythrough` (names
  only), `apps/flythrough/tests/profiler.rs`, `docs/flythrough.md`.
- **Done when:**
  - A test runs 60 headless level frames and 60 cave frames under the feature, and asserts
    that every scope name seen has a row in `names.rs` and that the names are unique.
  - A counter test feeds 240 frames and reads each counter's last value and maximum.
  - The cave's 240-frame dump without `--profiler-dump-wgpu` is under 20 MB (a worked bound:
    the engine's own events are about 0.2 % of 276 MB, under 1 MB, plus counters). The size
    goes in the readings log.
  - The feature-off build lists the same crates as before (`cargo tree -e normal` diff empty).

### Phase 10: The stat overlay (exploration: the look is the owner's in Phase 12)
- **Owner skill:** dev
- **What:** the owner's first picture, drawn with the text overlay (ADR-0092). It replaces
  Phase 7's frozen rows and keeps its ticker, freeze and pick. It is one menu page, `stats:
  profiler`, with no shortcut by ADR-0061 (the owner may bind one). Top to bottom:
  - **At a glance:** `frame 19.2  main 18.7  bake 4.0  gpu 9.1 ms`, each coloured against the
    budget table: green under its line, yellow up to 1.5 times the line, red above.
  - **The frame graph:** the 240-frame ticker with the 16.6 and 33.3 ms guides and the frame
    line. Pause freezes it. `Left` and `Right` pick a frame; live, the table shows the last
    60 frames' mean.
  - **The timers table:** per thread group, the scope tree indented. The columns are calls,
    inclusive ms, inclusive % of the parent, self ms, and a bar of the inclusive share. Rows
    are sorted by inclusive time. The top 5 children of each parent are shown, and the rest
    fold into `N other entries  x.xx ms`. Each row carries the `names.rs` name. The line of the
    selected row shows below the table.
  - **Counters:** the Phase 9 counters for the shown frame, or their mean when live.
- **Files touched:** `apps/flythrough/src/hud/stats/{profiler_page.rs,ticker.rs,frozen.rs}`
  (`frozen.rs` is folded into the page), `apps/flythrough/src/hud/menu/entries.rs`,
  `apps/flythrough/src/profiler/freeze.rs`, `apps/flythrough/tests/profiler.rs`,
  `docs/flythrough.md`.
- **Done when:**
  - A headless overlay test on a fed ring of 240 frames, frame 100 at 30 ms with `mirror sync`
    at 20 of it, reads the page paused on frame 100: the at-a-glance `frame 30.00` in red,
    `mirror sync` as the main thread's first child at 20.00 ms and 66.7 %, and a fold row when
    a parent has over 5 children.
  - Live, the table reads the 60-frame mean of the fed values.
  - Phase 6's allocation test reads zero allocations with the page shown, live and paused.
  - A still of the page on the RTX (the cave at `--glide 300`, paused on a spike) goes in the
    readings log for Phase 12. No golden yet; Phase 13 writes it after the window.

### Phase 11: The live viewer beside the fly-through
- **Owner skill:** dev
- **What:** `puffin_http = "=0.17.0"` under the `profiler` feature.
  - `--profiler-serve [addr]` (default `127.0.0.1:8585`) starts the server at launch, and the
    banner says where it is.
  - `--profiler-viewer` also starts `puffin_viewer --url <addr>` as a child process when it is
    on the PATH. Otherwise it prints the pinned install line once, as a reason.
  - The GPU lane is reported as a thread named `gpu` through puffin's user-scope API, so its
    passes show beside the CPU threads.
  - `scripts/install-profiler-viewer.sh` runs `cargo install puffin_viewer --version =0.23.0
    --locked`.
  - `docs/development.md` gains a "Profiling" section: the two views, the flags, and how to
    find a spike (pause on the tall bar in the overlay, then open the same frame in the
    viewer).
- **Files touched:** `Cargo.toml` (the exact pin), `apps/flythrough/Cargo.toml`,
  `apps/flythrough/src/profiler/{serve.rs,gpu.rs,mod.rs}`, `apps/flythrough/tests/profiler.rs`,
  `scripts/install-profiler-viewer.sh`, `docs/development.md`, `docs/flythrough.md`.
- **Done when:**
  - A test under the feature starts the server on an ephemeral port, runs 30 headless level
    frames, and checks from a TCP client that the stream's frames carry the `frame` scope and
    a `gpu` thread. It takes under 5 s, and is CPU-only apart from the headless run's adapter.
  - `cargo deny check` passes, and the crates new to `Cargo.lock` are listed in the readings
    log.
  - The feature-off tree is unchanged.
  - A manual check on the RTX shows the viewer connected, recorded in the readings log by
    the agent with a still.

### Phase 12: The owner's window, again: does the profile place a known stutter?
- **Owner skill:** human
- **What:** Phase 8's two runs: the cave at `--glide 300` and the outdoor hills' first 10 s,
  with the overlay page shown and `--profiler-viewer`. In each run the owner pauses on a spike
  in the overlay and reads its table, then finds the same frame in the viewer.
- **Done when:** for each run, the owner has named the scope and thread they believe is the
  fault, or said the views still do not place it. In that case the architect amends again,
  and Tracy (ADR-0092 Alternative A) is the next candidate. The owner has also answered:
  whether the overlay's layout stays as drawn; whether the GPU should be timed on every frame
  under the feature; which counters are missing.

### Phase 13: The window's picks, the overhead readings and the budget lines
- **Owner skill:** dev
- **What:** the overlay changes the owner asked for in Phase 12, and the overlay's golden on
  lavapipe, a fed ring paused on a spike (`gpu_hud_golden`, the repo's golden floor). Then
  the readings the old Phase 9 named:
  - **The overhead against `nfr.md` section 2:** the frame CPU p50 and p99 on the level and
    the `--glide 300` cave, headless, RTX, quiet, 600 frames, three runs each. Three builds:
    (i) the base commit, (ii) the tip with the feature off, (iii) the tip with the feature on
    and the server serving.
  - **The size of the work:** the scope count per frame, and the dump's write time for 240
    frames.
  - **`nfr.md` section 2** gains "the profiler's overhead". With the feature off, it must be
    within the base's run-to-run noise, because the facade's macros expand to nothing. With
    the feature on, the figure in ms a frame, proposed under 0.2 ms at about 300 scopes, a
    guess until read.
  - **`queue step`'s provisional 1.0 ms line** is replaced by its p50 times 1.5, or stays
    provisional, stated either way.
  - **Section 7** records the feature build's added compile time. `docs/roadmap.md` M7's
    profiler item points here.
- **Files touched:** the files Phase 12 names, `apps/flythrough/tests/gpu_hud_golden.rs`,
  `docs/nfr.md`, `docs/nfr/02-frame-budget.md`, `docs/roadmap.md`, `docs/flythrough.md`,
  `docs/plans/logs/0091.md`.
- **Done when:**
  - The three readings and the scope counts are in `docs/nfr/02-frame-budget.md`, with the
    machine, the commit and the clocksource.
  - The feature-off frame CPU p50 at the tip is within the base's three-run spread.
  - The feature-off crate list matches the base's.
  - The golden passes on lavapipe in under 10 s.
  - The gate tier passes at the tip, with the feature and without.

### Amended 2026-11-30 (orchestrator, on the owner's standing go): Phase 1's dependency count

Phase 1's done-when and the Budgets line read "puffin and byteorder the only crates not in the
tree before". The intent is the cost to the workspace: with the feature, flythrough's tree also
takes `anyhow`, `either` and `itertools 0.14.0`, which the lockfile already held. The done-when
reads **"`puffin` and `byteorder` the only crates new to `Cargo.lock`"**; the three are recorded
in the readings log. Phase 1's reading (logs/0091.md) meets it. Separately, the Chrome trace
keeps wgpu's own scopes (99.8 % of events, 74 MB for 120 level frames on the RTX): Phase 3
records the trace size of a 240-frame dump in the readings log, and a size the agent cannot
read with its own tools is a question for the architect, not a change in the phase.

### Amended 2026-12-01 (orchestrator, on the owner's standing go): Phase 3's spike fixture

Phase 3's fixed frame set put one 20 ms `sync` spike in 100 frames and expected p99 20 ms. The
fly-through's one rank statistic (`report::nearest_rank`) puts that frame at rank 100, so p99
reads 1.0 ms; that is correct, not a fault. The fixture takes **two** spike frames (frames 50
and 51), so p99 reads 20 ms and `max` 20 ms; the percentile definition stays the one the
fly-through already uses. The fix lands as its own commit before Phase 4.

### Amended 2026-12-01 (orchestrator, on the owner's standing go): Phase 4's lavapipe test

Phase 4's GPU test assumed lavapipe has no `TIMESTAMP_QUERY`; llvmpipe on LLVM 23 has it, so
the dump carries both lanes there, and the drafted run took 79 s (debug, loaded), not 4 s. The
no-timer path keeps its CPU-test cover. The test turns around: `tests/gpu_profiler.rs` asserts
that a lavapipe run's dump has a `gpu` lane whose spans per frame are contiguous from that
frame's `submit` and sum to the timer's set for that frame, and a `gpu bake` lane. It is marked
`#[ignore = "soak"]`, and `.github/workflows/soak.yml` gains a step
`cargo nextest run -p flythrough --features profiler --profile ci-soak --run-ignored only -E
'binary(gpu_profiler)'`, because the workspace soak step builds without the feature. Whether a
profiler session should time every frame (today the lanes fill only on the timer's frames: a
headless run without `--hud` gets its last 30) is an owner question for Phase 8's batch.

### Amended 2026-12-01 (orchestrator, on the owner's standing go): Phase 8's stutters

Phase 8's (a) named the eviction-scan stagger and (b) the outdoor CPU settle; Plan 0096 (closed
2026-11-23, "no stagger") took both, so they may not reproduce. Phase 7's reading found a
stutter that exists today: on the streamed cave at `--glide 300` the slowest frames are led by
the queue and recur about every 21 s (31.4, 52.6, 74.4, 95.7, 117.4 s; 110 ms at 31.4 s), with
`queue step / forget` (self, outside its named stages) at 62.9 ms of a 71.3 ms step. **(a)
becomes that stutter**: freeze at about 31 s or 53 s, pick the tall bar, read the rows, then
Perfetto and `tree.txt`. **(b) stays** as written; if the settle no longer shows, the owner says
so and that is (b)'s verdict. The batch also carries two owner questions: should a profiler
session time the GPU on every frame (Phase 4), and should the frozen rows name a scope by its
path rather than its leaf (two `submit` rows on one thread today, Phase 7).

## Data shapes

```rust
// illustrative
/// What `--profiler-dump` writes; the frames are puffin's, the gpu lane and the counters ours.
pub struct Dump {
    pub frames: Vec<FrameRecord>,      // the last RING frames, oldest first
    pub threads: Vec<ThreadName>,      // tid -> name, "gpu" last
    pub budget_overruns: Vec<Overrun>, // {scope, line_ms, frames, over}
}
pub struct FrameRecord {
    pub index: u64,
    pub start_ns: i64,
    pub end_ns: i64,
    pub scopes: Vec<ScopeRecord>,     // {tid, name, start_ns, end_ns, depth}
    pub gpu_ms: Option<[f64; 23]>,    // FRAME_PASSES order, None where no timer
    pub allocs: Option<(u64, u64)>,   // (count, bytes), feature profiler only
}
/// run.json's `scopes_top` row.
pub struct ScopeTop { pub name: String, pub thread: String,
    pub self_p50_ms: f64, pub self_p99_ms: f64, pub calls_per_frame: f64 }
```

The Chrome trace is the Trace Event Format's JSON array: `X` events for scopes (`ts`, `dur` in
microseconds, `pid`, `tid`, `name`, `cat` one of `engine`, `wgpu`, `gpu`, `app`), `M` metadata
events for thread names, `i` instant events for overruns, `C` counter events for allocations.

## Budgets

- `nfr.md` section 2, the frame's CPU: feature off, no change (the mechanism and a reading;
  Phase 9); feature on, a new "profiler overhead" line, proposed under 0.2 ms a frame at about
  300 scopes, read in Phase 9 on the level and the `--glide 300` cave, RTX 3080 Laptop,
  headless, quiet, `cargo run --release -p flythrough --features profiler -- --frames 600`.
- `nfr.md` section 2, the queue step's line: the budget scope carries a provisional 1.0 ms;
  Phase 9 states it or replaces it from the reading.
- `nfr.md` section 7, the build: the feature build's added time, read once (`cargo build
  --release -p flythrough --features profiler` against without, warm).
- Dependencies: `puffin =0.20.0` and `byteorder` under the feature only; `profiling =1.0.18`
  already in the lockfile; `cargo deny check` exit 0 at every phase (the licences are MIT OR
  Apache-2.0, in `deny.toml`'s allow list).
- The HUD's allocation-free refresh (Plan 0016): kept, asserted by Phase 6's test.

## Risks & open questions

- **puffin's clock and the unstable TSC.** puffin reads its clock inside its crate, per scope
  enter and exit; on the RTX laptop a `CLOCK_MONOTONIC` read costs about 1.7 us under `hpet`
  (the backlog's TSC entry), so 300 scopes a frame could read about 1 ms on that box, far over
  the proposed line. Phase 9 reads it with the clocksource named; if it binds, the scopes inside
  hot loops (per brick, per sample) come out, and the line is stated per clocksource.
- **`wgpu-core`'s scopes.** Under the feature every `wgpu-core` and `wgpu-hal` scope lights up
  (144 and 60 at 30.0.1), on every command and resource call, which is the bulk of the scope
  count. Phase 2 folds them; if their cost dominates Phase 9's reading, the plan asks the owner
  whether to keep them (they show wgpu's own validation cost) or scope the facade off for wgpu
  (not possible per crate through the facade; the alternative is our own thin macro that
  compiles to `profiling::scope!` only in our crates, an S amendment).
- **The GPU lane is approximate.** A pass's timestamps are read one to three frames after its
  submit, and the lane is placed at its own frame's submit, not on the GPU's clock; the trace
  says so in its `args`. Aligning the two clocks needs a calibration (wgpu has no timestamp
  calibration API), a followup if the owner needs it.
- **Click-to-freeze.** The owner asked for a click; `Input` has no cursor position and the
  cursor is locked in flight. Phase 7 freezes by a menu entry and picks by keys. **Owner
  question 1:** take it as drafted (recommended: the pointing entry's Wayland grab quirks are
  their own plan), or add `Input::cursor` and an unlocked cursor while frozen in Phase 7 (S to
  M, and the first consumer of the backlog's pointing entry).
- **Audio.** The device callback runs inside `svet-audio` on cpal's thread; a scope there needs
  `profiling` as a dependency of `svet-audio` (no-op by default, no new crate). **Owner question
  2:** leave `svet-audio` unscoped and time the app's feed call only (recommended: the crate's
  "depends on `svet-world` only" stays true, and the callback's cost has a figure already in
  `nfr.md` section 9), or add the facade there.
- **The flag's name.** `--profile NAME` is the render profile (ADR-0055); the plan names the
  feature `profiler` and the flag `--profiler-dump` to keep the words apart. **Owner question
  3:** `--profiler-dump` (recommended) or the owner's `--profile-dump`.
- **Budget overruns always counted.** Phase 5 counts overruns feature or not (one compare a
  scope, so the tester's report carries them). If Phase 9's feature-off reading moves, the
  counters move under the feature.
- **File caps.** `encode.rs` (1194), `report.rs` (1140), `frame.rs` (1009), `hud_feed.rs`
  (973) and `hud/modes.rs` sit near 1200; every phase puts its code in `profiler/` and
  `hud/stats/` and leaves one call in each capped file. `scripts/check-file-size.mjs` gates it.

## What this plan does NOT do

- No `puffin_http` server or `puffin_viewer`: Perfetto reads the dump, the HUD is the live
  view; one line and two crates if the owner asks.
- No Tracy backend: a later `profiler-tracy` feature through the same facade (ADR-0077).
- No scopes in `svet-world`, `svet-net`, `svet-sim` or `svet-audio` (question 2 aside): the callers
  time them. No per-job tracking of the streaming and bake jobs (reserve and retire frames):
  the backlog's entry, S on top of this plan.
- No sampling profiler: `perf` stays the tool for a hot loop with no scope.
- No fixes to the stalls it profiles: the eviction scan, the settle, `alloc`, the fades, the
  dispatch lap and `Walkers::tick` keep their backlog entries, each now "read with Plan 0091's
  dump first".
- No mouse pointing on the overlay (question 1).
- No world-space debug lines (the backlog's entry; M7's debug views).

### Amended 2026-12-01 (architect, the owner's Phase 8 verdict): the views replaced, Phase 9 split into 9 to 13

Phase 8 ran on 2026-12-01. The owner could place neither stutter with the HUD rows, Perfetto
or the tree: "this profiler doesn't tell me absolutely anything ... it should maybe be a
separate app opened together with ours ... research how performance profiling are done in
unreal and godot engines, and make it usable. right now its not human readable and noone would
use it". The research is
[docs/references/frame-profilers-in-engines.md](../../references/frame-profilers-in-engines.md).
The owner picked both views, the overlay and the live viewer (ADR-0092), and declined a trial
of Tracy first.

The collection side (Phases 1 to 6) stands. Phase 7's ticker, freeze and pick stand; its
frozen rows are replaced by Phase 10's page. The old Phase 9 becomes:
- Phase 9: the names and the counters;
- Phase 10: the overlay;
- Phase 11: the live viewer;
- Phase 12: the owner's second window;
- Phase 13: the picks, the readings and the lines, the old Phase 9's work.

The plan's title and TL;DR keep their wording. The HUD ticker is now the overlay's frame graph.

### Amended 2026-12-01 (orchestrator, architect's call): Phase 9b, the dump folds runs of a short scope

Phase 9's cave dump read 52.0 MB against the 20 MB bar (d6edbcc5). The extra 38 MB is one
scope, `staging belt: write`, at about 1200 events a frame. The bar's worked bound assumed
wgpu's scopes were 99.8 % of the events; they were 64.7 %. That scope is the very cost Plan 0117
targets, so it stays scoped; the fix goes in the export, not the instrument.

**Phase 9b (dev):**
- **What:** the Chrome dump folds a scope's calls under the same parent and frame into one
  event when there are more than 64 of them. The folded event spans first start to last end,
  is named as the scope, and carries `args.calls`, `args.total_ms` and `args.max_ms`.
  `--profiler-dump-all` turns the fold off. `tree.txt` and `scopes_top` already aggregate and
  stay as they are. The live stream to puffin_viewer (Phase 11) is not folded.
- **Done when:**
  - A test on a fed frame with 1200 calls of one scope under one parent reads one event with
    `calls: 1200` and the summed time. With `--profiler-dump-all` it reads 1200 events.
  - The cave's 240-frame dump (RTX, release, the same flags as Phase 9's reading) is under
    20 MB. The size goes in the readings log.
- **Beside it:** Phase 9's names test is soak-marked (234 s on lavapipe), so the gate holds no
  check of the names table. Add a CPU test that asserts the table's rows are unique and that
  every `budget_scope!` and counter name the code declares has a row. A source scan is
  acceptable.

Phase 9b's state goes in Phase 9's Implementation log row; there is no new row, because the log is at its cap.

### Amended 2026-12-01 (architect, the owner's Phase 12 verdict): Tracy as a trial, then our own or Tracy

Phase 12 ran on 2026-12-01. puffin_viewer stayed blank ("No profiling data") for the whole
session; the overlay's page redraws every frame. The owner: "without ability to step through
frames it doesnt really make sense. I need to be able to stop and see why this or that frame
was slower than others ... a higher level graph indicating how long each frame took, and if
there is a frame that longest ability to check it ... zoom in and out". On Tracy: "it is
external dependency, we can use it as example but later reimplement something similar with
only features we need. but lets check first ... if I need to load and reload things better
drop this idea right away and build our own app". The workflow under test is **change a
setting in the running fly-through and see the profile change, live, without a reload**.

Phase 12 is done with the verdict "the views do not place it". The plan's own fallback (Phase
12's done-when, ADR-0092 Alternative A) applies: Tracy is tried. Two phases go in before 13:

**Phase 12a (dev): a `profiler-tracy` feature, the trial build.**
- **What:**
  - The fly-through gains a `profiler-tracy` feature that turns on `profiling`'s Tracy
    backend: every existing scope, both CPU threads and the GPU lane, with no new call
    sites. If `profiling` 1.0.18's `tracy-client` pin conflicts with the GPU lane's needs,
    record that and use what the pin allows. The puffin feature stays and is not changed.
  - A frame mark per frame and a plot of the frame's wall time.
  - **A message on Tracy's timeline for every setting change**, from the menu, a key or a
    flag at start (`colour.grain = on`, `profile = rich`). This is what makes "change a
    setting, see the step" readable.
  - `scripts/install-tracy.sh` builds the Tracy profiler, the version `tracy-client`'s pin
    names, from its tagged source tarball with a pinned checksum. No distro package (owner
    rule: nothing that cannot be pinned). If it needs system packages, it lists them and
    stops.
  - The capture is kept by the viewer when the fly-through exits; `--profiler-tracy-save`
    is not built (Tracy's own save does it).
- **Done when:**
  - With the feature, a headless run of 120 level frames streams to Tracy's capture tool
    (`tracy-capture`, built by the same script), and the capture holds the frame marks, a
    named CPU scope from the main and bake threads, a GPU pass and one setting message. Read
    with `tracy-csvexport`.
  - With the feature off, the crate list matches the base's.
  - `cargo deny check` passes with the new crates named in the readings log.

**Phase 12b (human): the trial window.**
- **What:** one run, the cave at `--glide 300`, with Tracy open beside it. The owner (1) pauses
  on the frame graph, finds the tallest frame and opens it; (2) zooms the timeline in and out;
  (3) changes one setting in the running fly-through (the AO ramp, or the profile) and reads
  the step around its message on the timeline; (4) closes the fly-through and checks that the
  capture stays.
- **Done when:** the owner picks one of:
  - **Tracy stays** as the deep view behind the feature. Phase 13 then drops puffin_viewer
    and `--profiler-serve`, and keeps puffin for the dump only.
  - **Tracy as the reference only.** Phase 13 drops the Tracy feature again, and a plan for
    our own profiler view (a tab of Plan 0118's inspector app, ADR-0093, on the same
    connection) is drafted, with Tracy's frame graph, pick, zoom and setting marks as its
    scope.

**The overlay on the screen (Phase 13's work, whichever pick):** the page shrinks to the stat
overlay engines keep always on (Unreal's `stat unit` and `stat unitgraph`, Godot's frame-time
view): one row of frame, main, bake and GPU in ms, and a small frame-time strip of the last
2 s against the budget line. Tables, trees and the per-frame rows leave the screen for the
deep view. A key freezes the strip on the next frame over the budget. The owner looks at
this in the Phase 12b window too.

The Implementation log gets no new rows (it is at its cap). Phases 12a and 12b are recorded in
Phase 12's row and the readings log.

### Amended 2026-12-01 (architect, the owner's Phase 12b verdict): Tracy stays; Phase 13 rewritten

Phase 12b ran on 2026-12-01 (cave, `--glide 300`, Tracy v0.14.0). The owner: "i think that it
placed the stutter"; "i can zoom, read the step around the message without reload but in
interface there is quite a bit of unknown"; "tracy can stay I think. can we install it
automatically when someone wants to setup project? also we need a help readme on how to use
it". The pick is **Tracy stays** as the deep view behind `profiler-tracy`. The noise in the
owner's captures: eight threads named `main` (our workers never name themselves to Tracy);
`[unknown]` and `_RNv...` ghost zones (Tracy's call-stack sampling, on through `profiling`'s
default `tracy-client` features, which cannot demangle Rust v0 symbols); `gilrs` and the
driver's `[vkps]`/`[vkcf]` threads (system tracing); `gpu bake` reading "Invalid context 1"
with red spans.

**Phase 13 is replaced by this list (dev).** Its readings and lines stay as written, plus:
- **The noise.** Every thread the fly-through and the engine spawn registers its name with
  Tracy under the feature (stream workers, mirror pack workers, the bake thread, the disk
  thread), through one helper; `svet-world` and the other headless crates gain no Tracy
  dependency (the name goes through `profiling::register_thread!` or the app's spawn sites).
  Sampling, context switches and system tracing are off by default (Tracy's runtime switches,
  set before the client starts) and `--profiler-tracy-sampling` turns them on. The `gpu bake`
  context is fixed so its spans read valid.
- **puffin_viewer goes.** `--profiler-serve`, `--profiler-viewer`, `puffin_http`,
  `scripts/install-profiler-viewer.sh` and their docs are removed. `profiler` (puffin) stays
  for the dump and `scopes_top` the agents read.
- **Install at setup.** `scripts/setup-dev.sh` installs the pinned developer tools in one
  step (the ones `docs/development.md` names, cargo-nextest, cargo-deny and the rest at their
  pins), and Tracy through `scripts/install-tracy.sh` (Linux: the pinned source build;
  Windows: Tracy's official prebuilt release archive by sha256). `--no-tracy` skips it.
  `docs/development.md`'s setup section points at the script.
- **The guide.** `docs/profiling.md`: build with the feature and open Tracy; what each track
  is (our named threads, the GPU contexts, `frame ms`, Messages) and what to ignore; the
  workflow the owner used (pause, the tallest frame, zoom and pan, Statistics, Find zone, a
  setting change and the step after its message, Compare on two saved captures); the puffin
  dump for agents. `CLAUDE.md`'s map and `docs/development.md` point at it.
- **The overlay** shrinks as the Phase 12 verdict says (one row, a 2 s strip, freeze on the
  next over-budget frame), and the golden is of that.
- **Done when (additions):** a headless capture (`tracy-capture`, as Phase 12a) lists no
  thread named `main` but the main thread, and no zone named `[unknown]` without
  `--profiler-tracy-sampling`; the `gpu bake` GPU spans export with valid times; the feature
  off and `profiler` builds' crate lists hold no `puffin_http`; `setup-dev.sh --dry-run`
  prints every pin it would install.

## Implementation log

> Written by `dev`: one row per phase as its commit lands, then the close block. **The phases
> above are the contract. This section records what happened.** Observations, never conclusions:
> no pass list, no self-assessment. Deviations and unmet done-whens are **always** disclosed.
> Keep it shorter than `## Implementation phases`. Readings, gate counts, attempts, sweeps and
> resume notes go to the plan's readings log, `docs/plans/logs/0091.md` (started from
> `templates/readings-log.md`), and this section links it once it exists.

| phase | owner | state | commit |
|---|---|---|---|
| 1: the walking skeleton | dev | done; deviations in Notes | 7dbbfc1c |
| 2: scopes across the threads | dev | done; deviations in Notes | 2eb3cc7b |
| 3: tree, `scopes_top`, script | dev | done; done-when met after the 2026-12-01 amendment; deviations in Notes | 79e3d9a7; amendment 28647802 |
| 4: the GPU lane | dev | done after the 2026-12-01 amendment; deviations in Notes | a4b113ba; amendment dfdbcc53 |
| 5: budget scopes | dev | done; deviations in Notes | 0e06fecd |
| 6: allocation counting | dev | done; deviations in Notes | 748e2acc |
| 7: the ticker and the frozen frame | dev | done; deviations in Notes | 18c0a8ad |
| 8: the owner's window | human | done 2026-12-01: the views place neither stutter (owner); the views are replaced by the 2026-12-01 amendment | |
| 9: names and counters | dev | done; 9b (2026-12-01 amendment): the dump folds runs, the cave dump 3.5 MB (bar 20); deviations in the readings log | d6edbcc5; 9b e2cb5bf0 |
| 10: the stat overlay | dev | done (exploration); the entry is `profiler page`; still for Phase 12 in the readings log; deviations there | b4228baf |
| 11: the live viewer | dev | done; the level-run stream test is soak (170 s), the gate's is a CPU stream test; deviations in the readings log | 5ae9946c |
| 12: the owner's window, again | human | done 2026-12-01: the views do not place it (owner; the 2026-12-01 amendment). 12a (dev): `profiler-tracy` done, a headless capture read by `tracy-csvexport`; deviations in the readings log. 12b (human): done 2026-12-01, Tracy stays (owner; the 2026-12-01 amendment) | 12a 9289d947 |
| 13: picks, readings, lines | dev | done: the done-whens and readings in the readings log; the queue step's line stays provisional; the compile time's added cost not separable under load; deviations there | 97f7f4c1, f0b055fe, 080ba435, 338ddeeb, 01bd0b98; readings committed with this row |

### Notes

Readings, gate counts and the drift table: [`logs/0091.md`](../logs/0091.md).

- Phase 1: `--profiler-dump`'s row lives in `profiler/mod.rs` (chained from `flags.rs`); the
  collector is an inline module of `profiler/mod.rs`; `cli/parse.rs`, `lib.rs` and `main.rs`
  changed outside Files touched (a field default, the module, the session's start and dump).
- Phase 1: the `present` scope covers the presenter pass's encode; the surface's `present()`
  call is in `svet-app`'s shell and has no scope. The `sync` scope is the engine's
  (`GpuWorld::sync`), not the frame loop's.
- Phase 1: CI runs the profiler test (`nextest -E 'binary(profiler)'`) in place of a `cargo
  check`, and its clippy step adds `flythrough/profiler`.
- Phase 1, done-when not met as written: with the feature, `cargo tree -p flythrough -e normal`
  adds five crates, not two: `puffin`, `byteorder` and also `anyhow`, `either`, `itertools
  0.14.0` (already in the workspace's lockfile and tree; `Cargo.lock` gains `puffin`,
  `byteorder` and a `profiling-procmacros` entry that no build compiles). `cargo deny check`
  exit 0.
- Phase 2: changed outside Files touched: `gpu_world/mod.rs` and `gpu_world/slot.rs` (lap sites
  of the sync), `bake/queue/open.rs` (the opening's laps), `frame/baked.rs` (the lockstep step's
  `setup` stage), `run/edit.rs` (`server tick`). `bake/stages.rs` is unchanged.
- Phase 2: scope names are `SYNC_FIELDS` without `_us` (`light_place`, `light_note`) and
  `STEP_STAGES` as written. Where a stage's region crosses a loop or a call, its scope runs to
  the end of the enclosing function or block, so `list` nests in `checks` and `touched` in
  `forget`; the reading takes each stage scope's time less its stage-scope children's.
- Phase 2: threads keep their tree names (`start-up build`, `entity icons`, `svet bake`); the
  world's generation threads, unnamed before, are `gen <n>`. `register_thread!` is a no-op
  under puffin, which names a lane by the std thread name.
- Phase 2: the fold is `Dump::engine_view` in `profiler/mod.rs`, not `chrome.rs`; it folds by
  the `FOLD` prefixes and by the `wgpu` category (the scope's source file): wgpu's scope names
  carry no module path (0 of 742 228 wgpu events in the cave dump start with `wgpu_core::`).
- Phase 2: scopes beyond the phase's list: `bake step` and `books` (bake thread), `belt copy`,
  `belt finish`, `bake submit`, `bake wait`, `generate`, `build gfx`, `icon`, `tick`, `audio`,
  `walkers step`, `entities feed`.
- Phase 2: the 5 % readings' oracle is a temporary `eprintln!` at `StageClock::stop` and the
  step's last lap, built into a copy of the binary and not committed. The readings are loaded
  (1-minute load 7.1 and 7.7), not quiet.
- Phase 3: at 79e3d9a7 the fixed set's one 20 ms `sync` frame read p99 1.0 ms (nearest rank
  puts it at rank 100). After the 2026-12-01 amendment the set has two 20 ms frames (50, 51) and
  the test asserts `sync` p99 20.0 and max 20.0; the done-when is met. The two fixture trees and
  `profile-top.test.mjs` follow.
- Phase 3: changed outside Files touched: `run/tour.rs` (the report's `scopes_top` from
  `profiler::scopes_top()`), `tests/path.rs` (two `RunReport` literals gain the field),
  `scripts/fixtures/README.md` (the `profile-top/` section). `RunReport` gains a field in
  `report.rs` beside the writer's call. `CLAUDE.md`'s scripts roster is not in this repository's
  tree: its line goes to the orchestrator.
- Phase 3: `scopes_top`'s `name` and the hot list's rows are the scope's path (`frame / sync /
  alloc`), the hot list's prefixed `[thread]`; `tree.txt`'s siblings sort by self total.
- Phase 3: the session's collector is a process global, so the report's writer takes the frames
  (`profiler::scopes_top`) and the dump at exit writes those same frames; frames after the
  report's write are not in the dump.
- Phase 3: `profile-top.mjs` reads `tree.txt`, never `trace.json`; `--against DIR2` prints
  DIR2's self p50 less DIR's.
- Phase 4, done-when not met as written: lavapipe here (llvmpipe, LLVM 23.1.3) has
  `TIMESTAMP_QUERY`; with `--hud` its `PassTimer` is `Some` and the dump carries `gpu` (15 of
  16 frames) and `gpu bake` lanes. The debug run of `--level --hud --frames 16 --render 64x36`
  took 79.1 s (load 22). After the 2026-12-01 amendment `tests/gpu_profiler.rs` asserts the
  `gpu` lane (contiguous sets of 22 from a `submit`, each set's length its `args.ms` sum) and
  the `gpu bake` lane, `#[ignore = "soak"]` (71.8 s on lavapipe, load 2.74), required-features
  `profiler`, and `soak.yml` runs it in its own step.
- Phase 4: changed outside Files touched: `crates/svet-render/src/frame/timer.rs`
  (`PassTimer::try_read_all_ms_aged`, the set's age in resolves, which places a set on the
  frame that drew it), `profiler/mod.rs` (`Category::Gpu`, `FrameRecord`'s `gpu_ms` and
  `bake_gpu_ms`, the collector's filing), `run/frame.rs` (the read becomes `read_passes`, one
  call). `hud_feed.rs`'s `read_passes` does the read and the hand-over.
- Phase 4: the lanes are built at write time from `FrameRecord`'s sets: `Dump::engine_view`
  (the tree, `scopes_top`) turns them into scopes on `gpu` / `gpu bake`; `chrome.rs` writes
  them with `args.placement` and `args.ms` (the handed-over `f64`). Span ends are the running
  sum rounded to the nanosecond. A frame without a `submit` scope starts its spans at its start.
- Phase 4: the bake lane is one `gpu:bake` span a frame: the live queue's step's `ms` when its
  `read_submits` > 0, filed on the frame the step ran in (the queue's stats carry no submit
  frame), from that frame's `submit`.
- Phase 4: no new timestamps: the lane fills only on frames the timer already runs on (HUD
  shown, the autopilot's flight, `--report`, the last 30 frames of `--frames`); a headless
  `--frames N` run without `--hud` has a lane on its last 30 frames only.
- Phase 5: seven budgets, not five: `frame`, `sync`, `queue step` and the GPU groups `gpu
  march`, `gpu lighting`, `gpu denoise`, `gpu upscale` (one line each; the HUD's lighting row
  compares two). `run.json`'s `budget_overruns` holds all seven; the HUD row names the three
  CPU ones.
- Phase 5: the HUD's lighting, denoise and upscale lines (6.0, 3.0, 1.5) are the ones before
  Plan 0069's rebalance; `nfr.md` section 2 reads 4.0, 2.0 and 3.0. The table keeps the HUD's
  values and says so in each row's `nfr` text.
- Phase 5: the `sync` budget reads the sync time the fly-through already measured (the
  streamed and the bounded path), not a second clock pair; the `frame` budget is the `frame`
  scope (`budget_scope!(Budget::Frame)`), loading frames included; the `queue step` is
  `budget_scope!(Budget::Step, ...)` in place of its `scoped!`.
- Phase 5: the HUD row counts a window of the last 240 frames (frames that read the budget,
  frames with a reading over), rolled when the `frame` budget closes; `run.json` counts the
  whole run. The row sits under `cpu`, hidden while `HudStats::over` is `None` (`fixed()`).
- Phase 5: the overrun marks are `Dump::marks` (not in `FrameRecord`), filed by the collector
  when the frame closes, written as `i` events with `args.ms` and `args.line_ms`.
- Phase 5: changed outside Files touched: `profiler/mod.rs` (`Mark`, `Dump::marks`, the
  collector's filing), `profiler/tree.rs` (a test literal), `run/hud_feed.rs` (one line: the
  row's counts), `report.rs` (`RunReport::budget_overruns` and its writer), `run/tour.rs` (the
  report's field), `tests/path.rs` (two literals).
- Phase 5: no headless level run writes `run.json` (`--report` needs `--path`); the reading is
  a `--path cave` run.
- Phase 6: `run.json`'s `scopes_top` is an array, so `allocs_per_frame_p50` and
  `allocs_per_frame_max` are top-level keys beside it (`RunReport::allocs_per_frame`), `null`
  without a collector. The level run's figure is printed on the dump's line at exit
  (`profiler: ... allocs/frame p50 N max M`), since a level run writes no `run.json`.
- Phase 6: the count is the process's (every thread's), closed by `profiler::alloc::frame()` at
  the top of `Run::frame`, just before `finish_frame!`; a `realloc` counts as one allocation of
  its new size; `Collector::dump` closes the count of the frame in flight. The trace's `C` event
  carries `args.allocs` and `args.bytes`, at the frame's start on tid 0.
- Phase 6: the test's "HudStats refresh" is the stats page's per-frame fields (`fps`,
  `frame_ms`, `over`, `allocs`) set by hand and `HudStats::write_rows` into reused buffers, as
  Plan 0016's test did; `Run::refresh_hud_stats` needs a window. Two refreshes grow the buffers
  before the reading.
- Phase 6: `the_trace_holds_one_frame_scope_per_frame_with_encode_inside` gains a `C` arm (its
  binary now installs the counter, so each frame carries an `allocs` counter).
- Phase 6: changed outside Files touched: `profiler/mod.rs` (`FrameRecord::allocs`, the
  collector's filing, `allocs_per_frame()`, the exit line), `profiler/{gpu.rs,tree.rs}` (test
  literals), `run/frame.rs` (the one `alloc::frame()` call), `run/hud_feed.rs` (one line),
  `report.rs` (the field and its two keys), `run/tour.rs` (one line), `tests/path.rs` (two
  literals), `hud/stats/tests.rs` (the row's test). No new dependency.
- Phases 7 and 9: their deviations (and Phase 9's unmet dump-size bar) are in the readings log.

### Close triggers

- **What shipped:** feature (filled at the close review from the readings log).
- **Public API changed:** `svet-render`: `spawn_named`, `spawn_scoped_named`, `PassTimer::try_read_all_ms_aged`, `HudOverlay::set_pick`.
- **Budget readings:** `docs/nfr/02-frame-budget.md`, "The frame profiler's overhead" (ea5b2fb8, RTX, loaded 6.8 to 31.4).
- **Gate at the tip:** close review at 02bd1e7b: 1651 of 1651 in 1131.4 s (load 16.1), clippy, fmt, deny, doctests 0.
- **Outstanding `human` phases:** none (8, 12 and 12b done 2026-12-01).

## Followups

- Per-job tracking of streaming and bake jobs (`docs/backlog.md`, "Per-job performance
  tracking"), on this plan's lanes.
- A GPU-to-CPU clock alignment for the `gpu` lane, if the approximate placement misleads.
