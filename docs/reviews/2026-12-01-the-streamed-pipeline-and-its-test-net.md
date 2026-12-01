# Architecture review, 2026-12-01: the streamed pipeline after Plans 0107 to 0111, and the test net under it

> **Written:** 2026-12-01, on main at `d2900926` (v0.85.0), in an agent worktree. **Read-only:**
> no cargo, no GPU, no gate or soak run (the RTX 3080 was in use by other lanes). The figures are
> readings already in the tree or in GitHub Actions logs, named by run, plan and machine, or they
> say "unread" or "derived". Line counts come from `node scripts/loc.mjs` today and from a plain
> line count of every tracked `.rs` and `.wgsl` file at `75ca4713` (the last review's commit)
> against today's, comments and tests included; the last review printed no `loc.mjs` table.
> **Scope:** what merged to main since
> [the review of 2026-11-26](2026-11-26-work-off-the-render-thread.md): Plans
> [0109](../plans/done/0109-a-blocked-chunk-is-checked-again-when-its-blocker-clears-the-start-on-a-streamed-world.md),
> [0108](../plans/done/0108-the-start-up-readings-a-shorter-pre-roll-and-the-cold-pipelines-split.md),
> [0107](../plans/done/0107-the-mirrors-slot-image-packed-on-the-stream-workers.md),
> [0111](../plans/done/0111-the-stagger-in-flight-on-streamed-scenes-read-quiet-after-plan-0107-then-cut.md)
> and [0089](../plans/done/0089-deterministic-simulation-testing-seeded-scenarios-a-simulated-channel-a-mirror-oracle-and-gates.md),
> each with its readings log, and the `chore-soak` merge `8d62fbae`. Plans 0101, 0105, 0106 and
> 0093 merged in the same window and are read only where they meet these. Each plan had a fresh
> close review; this one does not redo them. It reads how the work fits together.
> **What this is not:** a plan or an ADR. The owner picks first.

## Verdict

**The five plans fit together into one streamed pipeline with one owner at each stage and
`svet-world` still pure, but the test net under it is broken: the weekly soak cannot finish on a
hosted runner, so the only CI net for the soak and sole marks has been missing for three
weeks.**

## 1. How the work fits together

### The streamed pipeline, stage by stage

Plans 0107, 0109 and 0111 each changed one stage of the same path, and ADR-0089 ties two of
them. Read from the code, today:

| Stage | Thread | Owner, file | Bound a frame | Set by |
|---|---|---|---|---|
| Generate a chunk, its face masks, its slot image | stream workers (`ThreadPlan::workers`) | `svet_render::ChunkWork` (`bake/faces.rs:242`) composing `FacePrep` and `ImageHook` (`gpu_world/image.rs:363`) | images held at most 64 MiB (`DEFAULT_IMAGE_CAP_BYTES`, `image.rs:329`) | the consumer installs the hook (`apps/flythrough/src/setup.rs:732-740`) |
| Hand results across | worker to render thread | `svet_world::Prepared` (an `Arc<dyn Any>`) inside `StreamEvents` | none | - |
| `poll`: insert under the store's lock, sweep | render thread | `svet-world` `stream/mod.rs` | evictions and demotions 256 a poll (`EVICT_PER_POLL`, `stream/mod.rs:55`); inserts **uncapped** | a constant, not in `StreamConfig` |
| Take the images and the masks | render thread | `GpuWorld::apply_events` (`gpu_world/mod.rs:935`) and `Frame::take_prepared` (`frame/baked.rs:472`), both fed the same events by the app | none | the app routes both (`run/frame.rs:51`) |
| `sync`: select, allocate, copy | render thread | `GpuWorld` (`gpu_world/`) | 2 MiB of bytes (`SYNC_BUDGET_MIB`, `apps/flythrough/src/streaming.rs:18`) **and** 6 ms of time (ADR-0089, `build.sync_budget_time`); the pre-roll syncs unbudgeted | the app; `MirrorConfig::new` keeps no time budget |
| Notes for the bake's shadow | render thread | `bake/queue/shadow.rs` | a delta across a window move since Plan 0111 6a | - |
| The bake step | bake thread (ADR-0083) | `bake/queue/` with `ThreadPlan::listers` listers | - | - |
| Apply the write lists | render thread | `bake/link.rs` | 2 MiB a frame (`DEFAULT_APPLY_CAP`, `link.rs:28`); an over-cap list alone | `--apply-mib` |

Every stage has one owner and results cross as ordered data applied at one point of the frame,
as the two rules from the last review ask. The slot image is a pure function of the chunk and
the material flags. The flags it captures (`ImageHook::new` reads them once) cannot change
under a live reload: a reload that changes a row's flags asks for a restart
(`apps/flythrough/src/materials.rs:158-166`). Nothing in the pipeline breaks a rule. The
findings below are about where its knobs live.

### `svet-world` and the dev-only crate

- **Purity holds.** `node scripts/check-determinism.mjs` exits 0 (no unmarked spawn, no
  environment read, no float in the integer paths, across the four deterministic crates).
  `svet-world`'s 310 changed lines add `EVICT_PER_POLL`, a deferral list kept sorted, the
  `SpillIo` seam and `#![deny(clippy::iter_over_hash_type)]`, with every allowed hash iteration
  marked. No `wgpu` outside `svet-render` and `svet-app`. The image crosses the crate line as an
  opaque `Prepared`, so `svet-world` knows nothing of slots.
- **`svet-dst` is dev-only in fact, not in name.** It is `publish = false`, and no engine crate
  takes it as a normal dependency (`svet-render` takes it as a dev-dependency for the mirror
  oracle). It **is** a default member, by the owner's choice at Plan 0089's pre-flight, and
  ADR-0073's Outcome records it. See nit N1 for the side effect.
- **`svet-net` gained two wire messages** for the DST plan (`Boundary`, `Start`). That is a
  change to ADR-0007's message set, recorded only in ADR-0073's Outcome (minor m5).

### Growth since 2026-11-26

`node scripts/loc.mjs` today: functional code 113 747 lines (Rust 106 073 and WGSL 7 674), Rust
tests 95 982, a test-to-code ratio of 0.90, and markdown 166 567.

Line growth by crate (all `.rs`/`.wgsl` lines, tests included, `75ca4713` to `d2900926`):
`svet-render` +7 831 (to 79 692), `apps/flythrough` +5 570 (to 117 498), `svet-dst` +5 167 (new),
`svet-net` +842, `svet-world` +310, `svet-app` +270. The other crates are within a few lines of
where they were.

- **`svet-render`'s growth is the bake module:** `bake/` grew 4 600 lines, to 26 470 of the
  crate's 79 692. `gpu_world/` grew 1 036 lines (the image, its tests). Largest risers:
  `bake/held.rs` 466 to 1 197 lines (Plan 0105's dig estimate), `bake/queue/shadow.rs` 542 to
  992, two new split-test files of 648 and 461 lines, and `gpu_world/image.rs` at 619.
- **No god module yet.** Each file owns one job. Two places sit on a seam instead: the
  workers' composite `ChunkWork`/`ChunkPrepared` sits in `bake/faces.rs` and carries the
  mirror's image (m2), and `bake/` owns the queue, the CPU light estimates and the thread link
  in one tree.
- **Many files sit just under the 1 200-line cap.** `node scripts/check-file-size.mjs` passes.
  But `held.rs` (1 197), `shaders/temporal.wgsl` (1 197), `cli/tests.rs`, `cli/flags.rs`,
  `toggles.rs`, `cli/mod.rs`, `frame/settings.rs`, `gpu_world/mod.rs` and `run/frame.rs` are
  all within 70 lines of it (see m4).

## 2. Findings

### Major

**M1. The weekly soak cannot finish on a hosted runner, so the soak and sole marks have no CI
net.**

- **What:** the soak ran red on 2026-11-16, 11-23 and 11-30. On 11-30 `chore-soak` greened its
  nine failures, and the re-dispatch (run 46530095220) died after 2 h 03 min with "The hosted
  runner lost communication with the server". That run left no log (`gh run view --log` is
  empty). The scheduled run of the same morning (46420451145) did finish. Its nextest wall was
  **6 449.6 s** for 120 tests on a 4-vCPU `ubuntu-latest`. Ten tests ran over 600 s. The
  slowest were `gpu_outdoor` `flicker::a_dig_changes_nothing_outside_its_reach` (4 072 s),
  `gpu_fsr2` `fsr2_at_scale_1_keeps_stripe_edges_sharp_at_arms_length` (2 337 s),
  `flicker::a_fresh_hole_holds_its_value_until_its_light_lands` (1 940 s), `gpu_wobble`
  `the_defaults_hold_still_at_rest_and_the_far_holds` (1 885 s) and
  `the_underground_eye_reads_no_sky` (1 284 s). Together those ten tests take about two thirds
  of the tier's serial time. On the dev reference `gpu_wobble`'s forest test read 391 s loaded
  (Plan 0104), so the CI runner is about five times slower on that test.
- **Where:** `.github/workflows/soak.yml:16-35` (one job, `timeout-minutes: 300`, no
  artifacts) and `.config/nextest.toml:113-119`. `ci-soak` moves every test into `@global`,
  so nextest runs as many tests as there are CPUs (4) and has no `terminate-after`. Nothing sets
  `LP_NUM_THREADS` anywhere in the repository. `docs/nfr.md:679`: "the soak tier has no
  budget".
- **Why it fits badly, derived:** every lavapipe test rasterizes on as many threads as the
  machine has. Every `gpu_outdoor` test also starts a headless fly-through child, whose
  `ThreadPlan::here` sizes its own pool on 4 CPUs: 2 workers, 1 lister, the bake thread and
  the render thread. Four such tests at once put about 36 runnable threads on 4 vCPUs. Whether
  memory (16 GB on the runner) or CPU starvation killed the runner's agent is **unread**: the
  dead run kept nothing. Nothing ends a runaway test before the 300-minute job cap, and no
  budget says what the tier may cost.
- **Why it matters:** the gate never runs a soak mark. `chore-soak` found nine soak tests that
  ADR-0082's history-off default and Plan 0097's highlight cap had broken unseen for up to
  three weeks (`docs/backlog.md`, "The soak tier's two open readings"). With the weekly run
  dead, a default flip in Plan 0112 or 0033 can break the soak tests again, and nothing will
  say so. The one sole mark has no CI run at all.
- **Fix proposal (not applied).** It is one chore, and the architect writes the budget line:
  1. **Shard.** Add `strategy: { fail-fast: false, matrix: { part: [1, 2, 3] } }` and run
     `cargo nextest run --workspace --profile ci-soak --run-ignored only --no-fail-fast
     --status-level pass --partition hash:${{ matrix.part }}/3`, with `timeout-minutes: 120`
     a shard. Public-repo hosted runners cost nothing, so three shards run side by side, and a
     lost runner loses a third of the run, not all of it.
  2. **Fit the threads to 4 vCPUs.** In `[profile.ci-soak]` set `test-threads = 2`, and on the
     step set `env: LP_NUM_THREADS: "2"`. That gives at most 2 tests of 2 rasterizer threads,
     plus a child's 5. The serial sum then spreads over three runners instead of crowding
     one.
  3. **Kill a runaway by name.** In `[[profile.ci-soak.overrides]]` add `slow-timeout = {
     period = "300s", terminate-after = 6 }`: a test still running at 30 minutes fails by
     name instead of holding the runner.
  4. **Keep evidence of a death.** Add `[profile.ci-soak.junit] path = "junit.xml"`. Start
     `vmstat -t 30 > target/vmstat.log &` before nextest, and upload both with
     `actions/upload-artifact` under `if: always()`. A lost runner skips post-steps, so this
     helps only the shards that live, but the shards that live then say how close they came
     (the peak in `free` and `vmstat`).
  5. **Give the tier a budget** in `docs/nfr.md` section 7: each shard under 60 minutes on
     `ubuntu-latest`. On CI, a soak test over 15 minutes is a finding: shorten it, or move it
     to `mod reading` if it is a measurement and not a check. The five tests named above are
     the first to read against that line.
  6. **Re-read:** one `workflow_dispatch` of the sharded job. Then
     `node scripts/test-times.mjs` on each shard's log.
- **Route:** a chore (`soak.yml`, `.config/nextest.toml`, and `scripts/check-test-tiers.mjs`
  if it checks the profile's form). The section 7 line is the architect's (owner question 1).
  Whether a plan that flips a default runs the soak marks it reaches is owner question 2.

### Minor

**m1. The thread counts are in two places again, and the library ignores a consumer's worker
count.**

- **What:** Plan 0107 Phase 7 put the counts in `ThreadPlan`
  (`crates/svet-render/src/threads.rs:10-40`). A day later Plan 0108 put the start-up
  pipeline threads in the app: `default_pipeline_threads`
  (`apps/flythrough/src/cli/loading.rs:82`), with its own `available_parallelism` read
  (`loading.rs:59`). The library's own defaults call `ThreadPlan::here(None)`
  (`bake/queue/mod.rs:716`, `frame/baked.rs:196`), so a consumer who sets
  `StreamConfig::workers` gets listers sized for the default worker count. Only the
  fly-through threads its own count through (`run/loading/pre_roll.rs:55`).
- **Why it matters:** this is exactly the silent break the last review named ("A consumer who
  picks a different worker count breaks the sum silently"). It has moved, not gone. The floor
  has no idle core, so a wrong sum costs the frame there.
- **Route:** a chore. `ThreadPlan` gains `pipelines`. A `Frame` or bake builder takes a
  `ThreadPlan` the consumer builds once from its worker count, in place of `here(None)`.

**m2. One packing switch is held in three places, and the workers' composite lives in the
bake module.**

- **What:** the slot image's packing is held in three places. `MirrorConfig::packing`
  (`gpu_world/mod.rs:334`) and the `ImageHook`'s atomic (`image.rs:382`) each hold a copy, and
  the app keeps them in step: it flips both on `U` (`apps/flythrough/src/run/keys.rs:95-103`)
  and builds the hook with the same value (`setup.rs:732-740`). `MirrorConfig::new` defaults
  to `Workers`. But a consumer who installs no hook gets the inline path with no word that it
  did. The same `StreamEvents` must also reach two takers, `GpuWorld::apply_events` and
  `Frame::take_prepared`, and the consumer does that routing. `ChunkWork` and `ChunkPrepared`
  (`bake/faces.rs:242-281`) serve the mirror as much as the bake.
- **Why it matters:** ADR-0089 made `workers` the default on the strength of the image. A
  consumer who copies the README's minimal window and streams a world reads the default as
  "on" and gets "off". The backlog's "Plan 0107's leftovers" already holds the neighbouring
  symptom ("`mirror pack` shows where it does nothing").
- **Route:** the same chore as m1. `GpuWorld` makes the hook it reads, for example
  `GpuWorld::chunk_work(&table)` returning the composite to install. `set_packing` then flips
  the one value. The composite moves to a `prep` module beside `bake/` and `gpu_world/`. The
  consumer guide gets one paragraph naming the two takers.

**m3. The frame's streaming budgets are spread over three crates, with no table.**

- **What:** there are six bounds on one frame's streaming work: the evictions a poll
  (`EVICT_PER_POLL`, a `svet-world` constant, not in `StreamConfig`), the sync's bytes (2 MiB,
  an app constant), the sync's time (6 ms, an app default; none in `MirrorConfig::new`), the
  bake's apply (2 MiB, `svet-render`), the held images (64 MiB, `svet-render`) and the
  pre-roll's exemption from the time budget (`Run::restore_sync_budget`). `poll`'s inserts
  have no bound at all; ADR-0089 rejected one as its Alternative A. Whether the 2 MiB byte
  budget still binds anywhere under the 6 ms one is **unread**.
- **Why it matters:** these are two mechanisms for one job (the sync's bytes and time), and a
  consumer tuning for the floor has to find them in three crates. `docs/nfr.md` section 2 has
  the hitch line but not the knobs.
- **Route:** the architect adds a table of these bounds to `docs/nfr.md` section 2 (owner,
  default, setting). A backlog entry gets the reading that decides whether the byte budget can
  go: the quiet cave and castle paths with the byte budget lifted, `over_33ms` and the sync's
  p99 against today's. `EVICT_PER_POLL` moves into `StreamConfig` when a consumer asks.

**m4. Files sit just under the size cap, and `bake/` is a third of the renderer.**

- **What:** see the growth section. `bake/held.rs` (1 197 lines) holds about 450 lines of
  tests inline. Most files near the cap are the fly-through's CLI and toggles, which grow a
  flag at a time; the CLI grew from 205 to 215 flags since the last review.
- **Why it matters:** the cap gate splits a file when it crosses a line count, not when it
  takes a second job. The next plan to touch `held.rs` or `gpu_world/mod.rs` will split it
  under pressure, inside a phase.
- **Route:** a backlog entry. At the next plan that touches `bake/`, move `held.rs`'s tests to
  `held/tests.rs` and the prep composite out (m2). No plan of its own.

**m5. ADR-0007's message set changed without a note on ADR-0007.**

- **What:** `crates/svet-net/src/message.rs:12-13` adds `Boundary` (tag 5) and `Start`
  (tag 6). Only ADR-0073's Outcome records them.
- **Why it matters:** M9's transport plan will start from ADR-0007, and the wire set it reads
  there is short by two messages.
- **Route:** a dated note on ADR-0007 pointing at ADR-0073's Outcome (an architect doc chore).

**m6. The roadmap contradicts itself on the slot image.**

- **What:** `docs/roadmap.md:943-953` says Plan 0107's slot image "stays a setting, off".
  The next entry (`roadmap.md:954-963`) and ADR-0089 say it is the default. The M10 heading
  (`roadmap.md:767`) lists closes up to Plan 0105 and stops there, though the entries for Plans
  0107 to 0111 sit under it.
- **Route:** a dated "since Plan 0111 the default" clause on the 0107 entry, and the four
  closes in the heading (an architect doc chore).

**m7. The backlog keeps taken entries at full length.**

- **What:** the rule says an entry "leaves when a plan or ADR takes it. Replace its body with
  one line" (`docs/backlog.md:12-13`). Taken but still long:
  - "Slot words packed on the workers" (`backlog.md:1297`, about 30 lines, Plan 0107);
  - "The cold first start" (`:730`) and "The light pre-roll holds the first frame 6 to 7 s"
    (`:739`), both Plan 0108;
  - "A soak dig test red since Plan 0098's defaults" (`:608`), fixed by `afeaf633` in
    `chore-soak` with its body unchanged;
  - "The weekly soak's underground eye" (`:656`, done 2026-11-25, 25 lines).

  The file is 2 127 lines.
- **Why it matters:** the architect reads the backlog at every interview and close, and a
  taken entry reads as open work.
- **Route:** one backlog pass (owner question 4).

**m8. The docs disagree with the tree in four places.**

- **CLAUDE.md's map** leaves out `docs/entities.md`, `scripts/record-clip.sh`,
  `scripts/record-screen.sh` (all added 2026-11-16) and the root `LIGHT-FEEDBACK.md` (Plan
  0049's live session, a plan dropped 2026-11-03). The commit goes in the `.claude/` repo.
- **`docs/development.md`'s layout table** (lines 10-20) has no `svet-dst` row.
- **`docs/nfr.md:680`** says "the close review runs the soak tests of the crates its plan
  changed". The owner's rule of 2026-11-19, in the architect skill, says no soak run at the
  close. One of the two is wrong, and owner question 2 decides which.
- **Route:** a doc chore for the first two; the nfr sentence follows owner question 2.

### Nits

- **N1.** Because `svet-dst` is a default member (`Cargo.toml:15`) and enables `svet-net`'s
  `test-logic` and `sim` features (`crates/svet-dst/Cargo.toml:17`), resolver 3 unifies those
  features into any workspace-wide build. A plain `cargo build` then links `svet-net`'s test
  logics into the fly-through's dev binary. The release workflow builds with `-p`
  (`release.yml:42`), so the tester archive is unaffected. Accept it, or say so in ADR-0073's
  Outcome.
- **N2.** Plan 0111's `Status:` line carries eleven "Was:" clauses, about 2 KB.
  `check-plan-size.mjs` bounds the Implementation log, not the status. At the next close, keep
  the final status and one "Was:" line.
- **N3.** `ci.yml:8-11` runs the whole gate on every push. Docs-only pushes on 11-29 and 11-30
  took 30 to 38 minutes each. A `paths-ignore` cannot be used as it stands, because the doc
  gates run in the same job. Splitting the doc gates into their own job would let the cargo
  job skip `docs/**`. Runner minutes are free on a public repo, so this matters only if CI
  queueing slows the lanes.

## 3. Settings that stay off, and dead arms

The owner's rule: cheap off-modes stay as settings, costly unused ones go.

- **`--mirror-pack inline`:** the inline path is the edit path for every dirty brick, so it is
  built and tested whatever the setting. Off costs one atomic load a chunk. **Keep.** It is
  listed as not a setting in `NOT_SETTINGS` (`svet-render/src/settings.rs:576`), on the
  reasoning that the bytes are identical under both; the identity test
  (`gpu_mirror_image`) holds that.
- **`--sync-ms 0`:** a `None` in one comparison. **Keep.** It is the consumer's library
  default.
- **`--pre-roll off`:** documented as "a reading's arm". Cheap. **Keep.**
- **ADR-0089's pair:** both now on by default, so no arm of it stays off forever.
- **No costly arm found unused** in the five plans. The reading knobs (`set_bake_depth`,
  `set_bake_slots`, `set_apply_cap`) are listed in `NOT_SETTINGS` with reasons.

## 4. Test and CI health

- **The gate:** CI's push run on main is green from 2026-11-28 15:43 on. The two reds before
  that, the switched loading test after the 0111 merge and the Windows packaging test, were
  fixed by `chore-loading-bound` and `chore-package-test-windows`. The push run takes 30 to
  41 minutes against the gate step's 45-minute cap (`ci.yml:86`), close to the cap.
- **The soak:** M1.
- **`node scripts/velocity.mjs`, its last three lines:**

  ```
  the 14 days before 2026-11-17: 753 commits over 14 active day(s), 268345 code lines, 72910 doc lines, 26 plan(s) closed
  the last 14 days: 1006 commits over 15 active day(s), 163076 code lines, 99943 doc lines, 28 plan(s) closed
  commits per active day: 1.25x the window before
  ```

  Commits rose and code lines changed fell to 0.61 of the window before, while doc lines rose
  to 1.37. Plan 0111 alone is 1 503 lines with a 1 908-line readings log. This is not half the
  window before, so not a finding by the skill's rule. It is a reading for the owner: the
  reading-heavy regime (exploration, by-eye gates) now writes about one doc line for every
  1.6 code lines it changes.

## 5. Recommended next steps

1. **The soak chore (M1)**, before the next plan that flips a default. No GPU and no perf lock;
   one dispatch to read it.
2. **One consolidation chore (m1 and m2):** `ThreadPlan` takes the pipeline threads and the
   consumer's worker count, and `GpuWorld` owns its image hook. Small and engine-side. It fits
   before Plan 0110 or beside the target-look plans, since neither touches
   `threads.rs` or `gpu_world/image.rs`.
3. **One architect doc pass (m3, m5, m6, m7, m8):** the budgets table in nfr section 2, the
   ADR-0007 note, the roadmap's slot-image line and heading, the backlog trimmed, and the
   development table. The CLAUDE.md map goes in the `.claude/` repo.

## 6. Owner questions

1. **How should the soak run on CI?**
   - (a) **Recommended:** three hosted shards with the thread caps and the 30-minute kill of
     M1, plus a 60-minute shard budget in nfr section 7.
   - (b) One larger paid runner (8 or 16 cores), the profile unchanged.
   - (c) Off CI: a weekly local run on the dev box under the perf lock, its log kept.
   - (d) Cut the tier: every soak test over 15 minutes on CI moves to `mod reading`, and the
     rest runs as today.
2. **Should a default flip reach the soak marks before the next weekly run?**
   - (a) **Recommended:** a plan that changes a default, or a profile's value, names in that
     phase the soak binaries that read it. Its tip runs those binaries' soak marks once with
     `test-changed.mjs`, and the close still runs no soak. `nfr.md:680` is rewritten to say
     this.
   - (b) The weekly run only (today's rule, which needs question 1 to work); `nfr.md:680` loses
     its sentence.
   - (c) Every close runs the soak marks of its crates, as `nfr.md:680` says now. This reverses
     the owner's rule of 2026-11-19.
3. **The thread and packing consolidation (m1, m2):**
   - (a) **Recommended:** one chore now, as in step 2.
   - (b) Wait until the consumer's first integration asks.
4. **The backlog's taken entries (m7):**
   - (a) **Recommended:** one pass that cuts every taken entry to its one line.
   - (b) Leave them; the next close review trims what it touches.
5. **The root `LIGHT-FEEDBACK.md`:**
   - (a) **Recommended:** move it to `docs/references/`, beside the other source material.
   - (b) Delete it (the plan it served was dropped; the tag `archive/plan-0049` keeps the rig).
   - (c) Keep it at the root and add it to the map.

## 7. The owner's answers (2026-12-01)

1. **(c)**: the soak tier leaves CI. It runs weekly on the dev box under the perf lock, and its
   log is kept. `soak.yml` loses its schedule, and `nfr.md` section 7 and
   `docs/development.md` say so. This goes in the chore of section 5.
2. **(b)**: the weekly run only. `nfr.md:680` loses its sentence.
3. to 5. were not asked. They take the recommended option under the owner's standing rule
   ("other questions take the recommended option"): **3 (a)** the chore now; **4 (a)** one pass
   that cuts the taken backlog entries; **5 (a)** `LIGHT-FEEDBACK.md` moves to
   `docs/references/`.

