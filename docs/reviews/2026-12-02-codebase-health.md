# Codebase health review, 2026-12-02: size, layering, performance, tests, comments

> **Written:** 2026-12-02, on main at `745df928` (v0.89.0), in the `arch-review-1202` worktree.
> **How:** read-only. Nothing was built or run on the GPU: four parallel read passes (layering,
> performance, test quality, comments and docs), plus counts from `node scripts/loc.mjs`,
> `node scripts/velocity.mjs`, `git grep`, `cargo metadata` and `awk` over the `impl` blocks.
> The main claims were re-checked by hand: the `Frame` count, the entity tree's stack depth and
> the gate reading in `gpu_look.rs`. **Asked for by the owner:** "estimate current codebase
> complexity and size, review it for best code practices, layer violations, performance
> pitfalls, outdated comments, tests that test nothing; give a maintainability score".

**Verdict: maintainability 7 / 10.**

- The core is in good shape.
  - The headless crates keep their layering. Mechanical gates hold the rules: determinism,
    clocks, file size, doc links, comment hygiene, test tiers.
  - The gate tier has no hollow test, and there are 2 TODOs in 124k functional lines.
- What costs the score is concentrated in three places:
  - **`svet-render`'s API surface doubled** while the plan meant to shrink it waited.
  - **The testbed has become the engine's runtime.** `apps/flythrough` is larger than
    `svet-render`, holds streaming, loading and queue policy a second consumer would rewrite,
    and reaches into `#[doc(hidden)] internals`.
  - **The docs read every session are too large for an agent**: the backlog is 2,336 lines and
    the roadmap 1,089.

The owner amended Plan 0071 from this review the same day (four picks). The runtime layer and
the small fixes are in the backlog.

## 1. Size and complexity

| measure | value | source |
|---|---|---|
| Rust code, non-test | 115,451 lines | `loc.mjs` |
| Rust test code | 102,074 lines (test : code 0.88) | `loc.mjs` |
| WGSL | 8,079 lines in 45 files | `loc.mjs`, `git ls-files` |
| Rust files | 627 | `git ls-files` |
| largest areas | `apps/flythrough` 48.1k, `svet-render` 39.0k, `svet-world` 10.6k; the other 8 crates 1 to 3.5k each | `loc.mjs` |
| `#[test]` | 1,959 (flythrough 933, render 463, world 228) | test pass |
| ignored | 274: soak 139, reading 133, sole 2; none without a reason | test pass |
| workspace deps / lockfile packages | 37 / 456 | `Cargo.toml`, `Cargo.lock` |
| `unsafe` | 45 sites, all counting allocators, test support or `GlobalAlloc` for readings; none in a hot path | `git grep` |
| `#[allow]` | 99; 53 are `disallowed_methods` with a `reason` (clocks for readings), 20 `too_many_arguments` | `git grep` |
| TODO/FIXME/XXX/HACK | 2 | `git grep` |
| ADR / Plan citations in code | 903 / 710 | docs pass |
| markdown under `docs/` | 184.5k lines: plans/done 84k, logs 49k, ADRs 17.5k, active plans 16.4k | docs pass |
| velocity, last 14 days | 1,155 commits, 29 plans closed, 188k code lines touched; 1.47x the window before | `velocity.mjs` |

**Judgement.**

- This is a mid-sized engine: about 124k functional lines.
- The essential complexity sits in `svet-render`: the bake, light store, FSR 2 and mirror
  together are about 39k Rust and 8k WGSL.
- The accidental complexity sits in two places:
  - the testbed's size;
  - the render API's breadth: `Frame` has 186 pub fns, `GpuWorld` 81, and the root re-exports
    about 237 names plus about 100 in `internals`.
- The test-to-code ratio and the gate scripts are well above usual for a project this young.

## 2. Layering and coupling

**Clean:**

- `cargo metadata` matches `CLAUDE.md`. svet-world has no normal deps. svet-sim, svet-entity
  and svet-net depend on svet-world only. svet-audio depends on cpal plus svet-world.
- No headless crate pulls in `wgpu` through a feature.
- No gameplay vocabulary in `crates/`. (`svet_entity::Player` is a clip player; `ClipPlayer`
  would read better.)

| sev | finding | where | fix |
|---|---|---|---|
| major | `Frame` 186 pub fns (98 at the 2026-11-12 review); 48 `set_*` duplicate `RenderSettings` fields that `apply_settings` already takes; `GpuWorld` 81 (62) | `crates/svet-render/src/frame/mod.rs` 83, `baked.rs` 37, `bake_thread.rs` 22 | **Plan 0071 amended 2026-12-02**: ratchet Phase 0, light handle and `apply_settings`-only in Phase 3 |
| major | The testbed does consumer work through `#[doc(hidden)] internals`: mirror budget from bin and page constants, `QueueView` from `view_half_angle`, `UNIT_BYTES`, a trait over `VolumePool` | `apps/flythrough/src/scene.rs:132-195`, `run/queue.rs:363`, `run/hud_lines.rs:60`, `entities/pool.rs:26-48` | **Plan 0071 Phase 4** (amendment) |
| major | About 3k lines of engine policy live in the app: the streaming radius from mirror pressure (`streaming.rs` 531), the bake queue's per-frame step (`run/queue.rs` 1019), start-up staging (`run/loading.rs` 889 + `loading/pre_roll.rs` 303), entity pool recovery (`entities/pool.rs` 312) | `apps/flythrough/src/` | backlog: "An engine runtime layer" (its own plan and ADR) |
| minor | Seeded world generation (cave, outdoor, trees, castle) is gated as deterministic engine code but lives in the app | `scripts/check-determinism.mjs:46-55` | the runtime-layer entry's sibling; Plan 0123 already moves terrain primitives into `svet-world` |
| minor | Determinism gate gaps: `iter_over_hash_type` misses `.iter()`/`.keys()`/`.drain()` chains over `RandomState` maps; svet-net is not float-scanned; all of `stream/` is float-exempt. No bug today (hand-checked sites sort or fold) | `stream/residency.rs:6`, `support.rs:16`, `stream/mod.rs:1008` | backlog chore |
| minor | Dev-dependency direction inverted: `svet-script-wasm` dev-depends on the app crate `flythrough-logic`; `svet-tester` depends on the whole `flythrough` lib | `crates/svet-script-wasm/Cargo.toml` | backlog chore |
| minor | Files cut at the 1,200 cap rather than by topic: `cli/mod.rs` 1199 + `cli/flags.rs` 1193 are one table; `run/{tests,menu_tests,structure_tests}.rs`; two files named settings (`svet-render/src/settings.rs` 1192, `frame/settings.rs` 1187 is the `Params` uniform) | `apps/flythrough/src/cli/`, `crates/svet-render/src/frame/settings.rs` | backlog chore: split CLI by topic, rename `frame/settings.rs` to `frame/params.rs` |

## 3. Performance pitfalls

The hot paths are tuned with care:

- Bind groups are cached, and uniforms are written only when they change.
- The light table is cached by epoch.
- The bake queue uses an Fx-style hasher.
- The audio callback neither locks nor allocates on the usual path.

Pipelines built on first use belong to Plan 0103, the march's math to Plan 0110, and the near
wait to Plan 0124. None of the findings below is major.

| sev | finding | where | fix |
|---|---|---|---|
| minor | The entity library is deep-cloned every frame (names, clips, pose) to detect a reload that happens at most once a second | `apps/flythrough/src/entities/placed.rs:315-317`, `library.rs:189` | clone an `Arc` and compare; build only on change |
| minor | `split_frames` grows by 16 B a frame for the whole session (about 8 MB/h at 144 fps), and `split_line` copies it for a percentile | `apps/flythrough/src/run/queue.rs:165, 260-271` | the ring `Series` from `report.rs:622` |
| minor | Style and colour tables are rebuilt every frame only to compare them | `run/frame.rs:1110-1123`, `frame/mod.rs:445` | a generation counter on `Modes` |
| minor | Linear find and `Vec::insert` under the stream workers' queue lock; a suspicion at large `r_lod`, not measured | `svet-world/src/stream/mod.rs:476, 502` | an index map and a heap; measure first |
| minor | The world's chunk, dirty, LOD and clip maps use SipHash with `RandomState`, which is slower and non-deterministic in iteration order | `svet-world/src/store.rs:47,135,239`, `stream/residency.rs:75` | reuse the bake queue's `ChunkHasher` (also closes the determinism gap above) |
| nit | Small per-frame `Vec`s; whole HUD grid uploaded each frame; params uniform written twice; several `device.poll` per frame | `lights.rs:259`, `bloom.rs:250-296`, `hud.rs:371,482,500`, `exposure.rs:844` | scratch buffers; compare-before-upload; one poll |
| nit | The audio `retire` path can drop the last `Arc` of a source on the callback when the retire channel is full | `svet-audio/src/mixer/mod.rs` (`retire`) | push to a bounded graveyard that the game thread drains |
| nit | The entity tree's traversal stack is `array<u32, 8>` and pushes only `if (top <= 6)`. Safe today: one entity per leaf with `MAX_ENTITIES = 64` gives depth 6. Raising the cap would silently drop subtrees | `shaders/entity.wgsl:158,187`, `entities/mod.rs:58` | a `const` assertion tying the stack size to `MAX_ENTITIES` |
| gap | `nfr.md` has no per-frame allocation line, so the `allocs/frame` HUD row has nothing to judge against | `docs/nfr.md` | a budget line at the next performance plan |

## 4. Tests

There is **no hollow test in the gate.**

- 160 tests have no assert in their own body. 135 of them are ignored readings or soak
  wrappers. The other 25 call asserting helpers, naga-validate, or fuzz for panics.
- No test returns early on an unset `SVET_*` variable.
- A missing golden panics unless `SVET_BLESS=1`.
- There are no tautologies such as `assert!(true)`, apart from the three self-comparisons in
  the last row of the table below.

| sev | finding | where | fix |
|---|---|---|---|
| major | GPU tests skip as passes when no adapter is found. `test_support::missing()` returns `None` and the test returns green unless `SVET_REQUIRE_SOFTWARE_ADAPTER=1`; CI sets it, `test-changed.mjs` and the local gate do not. A close review on a machine with lavapipe hidden shows a green gpu tier that tested nothing. About 625 call sites | `crates/svet-render/src/test_support.rs:39`, `scripts/test-changed.mjs` | `test-changed.mjs --profile gpu` and the gate profile set the variable; the backlog entry "Two process-spawning GPU tests skip silently" folds in |
| minor | A reading runs in the gate under a name that claims a comparison: its only assert repeats a byte-equality made at line 269, then it renders 4 images and prints | `apps/flythrough/tests/gpu_look.rs:288` `contour_dark_specks_with_and_without_shadows` | move it to `mod reading` (and save its lavapipe time) |
| minor | Readings named like bars they never check: `a_thin_far_wall_does_not_leak`, `a_canopy_absorbs_by_path_length`, `a_drift_lags_under_half_a_voxel`, `the_pipeline_cache_pays` and others | `svet-render/tests/gpu_sun/reading.rs:124,317,440`, `apps/flythrough/tests/gpu_outdoor.rs:379,611`, `gpu_frame.rs:747` | rename to the reading (`reads_…`), or restore the bar |
| minor | Readings that do assert but no tier ever runs (inside `mod reading`, filtered out of soak and full) | `apps/flythrough/tests/gpu_outdoor/dig_depth.rs:1163,1176` | mark them soak, or drop the asserts |
| minor | Strict forms run only in the weekly soak: gate variants are looser by design (3 voxels against 1.5, 32 frames against 64, one queue order of three) | `gpu_outdoor.rs:150`, `gpu_sun.rs:1127`, `gpu_queue.rs:285` | keep, as owner policy (2026-11-19); listed so the soak's failures are read |
| nit | `assert!(locked > 0)` passes with one pixel of thousands | `apps/flythrough/tests/gpu_fsr2.rs:788` | a share floor |
| nit | Change detectors and in-process self-equality (`IDLE_STEPS == 3`, `f(x) == f(x)`); harmless, since pinned fixed vectors carry cross-platform determinism | `run/settle.rs:172`, `tests/determinism.rs:162,181` | drop or leave |

## 5. Comments, dead code and docs

**The gates pass:**

- `check-doc-links.mjs`: 1,681 links resolve.
- `check-comment-hygiene.mjs`: 640 sources.
- Every cited plan exists, and 3 `dead_code` allows each carry a reason.
- `CLAUDE.md`'s map matches the tree.

| sev | finding | where | fix |
|---|---|---|---|
| major | The 2026-11-12 drift chore is still open after three weeks: `description = "placeholder"` on the two core crates; 25 "contour" lines in `world_budget.rs` for ADR-0011's removed layout (it prints a `contour` argument that is now `field: bool`) | `crates/svet-{world,render}/Cargo.toml`, `apps/flythrough/examples/world_budget.rs` | the backlog entry, corrected: "reservoir" is live (`emissive.wgsl:120-157`) and leaves the entry |
| minor | Code cites superseded or rejected ADRs for a mechanism a later one owns: ADR-0092 (by 0099) in 4 profiler headers, `tracy.rs:1` still calls Tracy "the trial"; ADR-0040 (rejected) for the field band; ADR-0036 (by 0043) in the stillness tests | `apps/flythrough/src/profiler/{counters,names,tracy}.rs:1`, `hud/stats/profiler_page.rs:1`, `census.rs:8`, `tests/gpu_emissive_stillness.rs:1` | re-cite 0099, 0041, 0043 |
| minor | `docs/flythrough.md` claims "every flag" and misses 5: `--atrous-iterations`, `--light-floor`, `--lights`, `--lights-bounce`, `--light-hooks` | `apps/flythrough/src/cli/flags.rs:159,169,802,829`, `cli/settings.rs:86` | add the rows |
| minor | `//! TODO` is the whole module doc of a 626-line module | `apps/flythrough/src/run/mod.rs:1` | one paragraph |
| minor | 7 `Frame` and 1 `GpuWorld` pub fns with no caller | see Plan 0071's amendment | Plan 0071 Phase 3 |
| minor | Index preambles carry changelog narration: "Next free number" lines of 1,830 and 2,389 characters | `docs/adrs/README.md:14`, `docs/plans/README.md:10` | reduce to the number; `check-index-rows.mjs` could cap the line |
| nit | A foreign project name in seeded fixtures ("Ritmolux ADR-0127") | `scripts/fixtures/comment-hygiene/seeded.rs:13,16` | rename |

**The docs load.**

- 72 % of the markdown is cold archive: closed plans, logs and reviews. That is cheap.
- The cost is in the files every session reads:
  - `docs/backlog.md`: 2,336 lines, 169 KB, 178 entries. Its own rule is "under about ten
    lines" per entry.
  - `docs/roadmap.md`: 1,089 lines.
  - `docs/plans/README.md`: 537 lines.
  - The M10 plans drafted in October and amended since: 0033 at 2,127 lines, 0037 at 1,283.
- An agent can't read the backlog whole, so entries get missed. This review found two that had
  been open for three weeks.
- A backlog review in the series `*-backlog-review.md` that archives done and moot entries,
  plus a rewrite of the M10 plans at their start rather than another amendment, would cut most
  of this.

## 6. The score

| dimension | score | why |
|---|---|---|
| Layering of the engine crates | 9 | the dependency graph matches the map; determinism and clocks are gated mechanically |
| API surface and the consumer's path | 5 | `Frame` 186, `internals` leaking into the app, no example to a frame (Plan 0071 owns it) |
| Module structure | 6 | the testbed is the biggest crate and holds engine policy; splits at the file cap rather than by topic |
| Tests | 8 | 0.88 test : code, no hollow gate test, sound goldens; the GPU-skip-as-pass hole and misnamed readings |
| Performance hygiene | 8 | caches and dirty checks everywhere; only minor per-frame allocations; no allocation budget |
| Comments and docs in code | 8 | 2 TODOs, gated links and hygiene; a dozen stale ADR citations; one placeholder module doc |
| Process docs | 6 | strong ADR and plan discipline, but the per-session reading load has outgrown an agent's context |
| **overall** | **7** | weighted toward the first four rows |

What moves it to 8:

- Plan 0071 as amended.
- The runtime-layer plan.
- The skip-as-pass fix.
- A backlog archive pass.

None of these is a rewrite.

## 7. What went where

- **Plan 0071, amended 2026-12-02** (owner picks: ratchet first, light handle plus `debug`,
  `internals` in 0071, runtime separate, run alone after the lanes): sections 2 and 5's surface
  rows.
- **`docs/backlog.md`:**
  - "An engine runtime layer out of the testbed" (section 2).
  - "GPU tests skip as passes outside CI" (section 4; supersedes the two-test entry).
  - "Codebase review 2026-12-02: small fixes" (the minor and nit rows of sections 2 to 5 not
    owned elsewhere).
  - The 2026-11-12 drift entry, corrected.
