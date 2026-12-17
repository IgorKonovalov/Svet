# Review of tests, documentation and agent processes (2026-12-17)

> **Written:** 2026-12-17 by a fresh reviewer on main `6ea2d558`.
> **Asked for by the owner:** investigate why plans take longer and longer to implement — long
> tests, excessive documentation, and ineffective handshakes between agents.
> **Scope & evidence:** read-only audit of all 131 closed plans (`0001`..`0142`), 14-day git
> history (`2026-12-03`..`2026-12-17`, 1,131 commits), `scripts/velocity.mjs`, `scripts/loc.mjs`,
> `Cargo.toml`, `.config/nextest.toml`, `scripts/test-changed.mjs`, `.github/workflows/ci.yml`,
> `crates/svet-render/src/test_support.rs`, the harness under `.agents/plugins/voxel-engine/`
> (skills, `lane-rules.md`, `lane-run.sh`, `lane-check.sh`, `perf-lock.sh`, `batch-lib.sh`,
> `live-runner-lib.sh`, `archive-live.sh`, hooks), and live post-Dec-15 evidence from active
> lanes `plan-0144` and `plan-0145`.
> **Not repeated:** cuts already approved in [`2026-12-14-speed.md`](2026-12-14-speed.md),
> [`2026-12-15-velocity.md`](2026-12-15-velocity.md), and Unit A of
> [`2026-12-17-deep-audit.md`](2026-12-17-deep-audit.md) (Lavapipe `PipelineCache`, lazy
> default-off passes, `heavy-cpu` on `default`, `flythrough-test-support` `.rlib`). Every
> finding below is a bottleneck **still firing on 2026-12-16/17** after those cuts.

## Verdict

Plans slowed down for a structural reason: **every safeguard was added at the per-phase or
per-lane level, and its cost compounds with workspace size**. Across the 131 closed plans,
median plan wall span grew from **9.9 h** (`0001`..`0025`, 10 commits/plan) to **36.2 h**
(`0121`..`0142`, 28 commits/plan), and active 2-to-5-phase plans (`0144`, `0145`) still run
**30 to 48+ hours** after the Dec 14–15 speed cuts. Over the last 14 days (1,131 commits on
`main`), **only 22.1 % (250) are production code commits** (`feat`/`fix`/`perf`/`refactor`);
**66.6 % (753)** are pure `docs` (477), merges (219) and `wip` context-exhaustion checkpoints
(57).

Four newly measured root causes dominate today:

1. **Test-build multiplication (`quick` builds 72 GPU binaries + 22 examples and links with GNU `ld`):**
   A 4-file incremental edit in `plan-0144` spent **2m 23s compiling/linking** and only **34 s**
   running 991 CPU tests, because `test-changed.mjs` passes no Cargo target filter (`--lib`/`--test`),
   `lane-run.sh` wipes `RUSTFLAGS=""` (disabling `/usr/bin/mold`), `flythrough` builds at
   `opt-level = 2`, and per-phase `--clippy` compiles `wasmtime`/`cranelift`. One 30-hour lane
   (`plan-0145`) wrote **90 GB** of `target/` artifacts.
2. **Broken RTX fast-path and lock/warmup semantics:**
   Five GPU tests fail permanently on RTX (two from a process-global `PipelineCache` cross-device
   panic in `test_support.rs`; three from lavapipe-pinned hashes/sizes), forcing a **217 s**
   lavapipe rerun on every phase; `binariesNaming` explodes 1 requested binary into **54 of 72**
   GPU binaries + **103 s** of `sole` tests; and `batch-lib.sh` drops `perf-lock.sh` between
   warmup and cell 1 (and between A and B), causing false `1245 MHz` retakes and `399 MHz`
   CPU-throttled voids while parallel build slots run unchecked.
3. **Documentation shifted from plans into readings logs and backlog:**
   Markdown sits at **241,925 lines / ~3.0 million words** (`1.54x` functional Rust+WGSL). The
   800-line plan cap cut active plans to a 533-line median, while `docs/plans/logs/` ballooned to
   an all-time high **721-line median** (860 mean; `0145` is 823 lines at Phase 5), `backlog.md`
   grew to **27,391 words** (~40k tokens read on every architect interview and close), and the
   7-step close ceremony is still run manually by an LLM.
4. **Heavy multi-agent handshakes, mid-lane `main` churn and triple-gating:**
   Fourteen days saw **51 `merge: arch-*`** amendment worktrees (4 in 4 hours on `0145`),
   **61 `merge: main into plan-*`** merges (each invalidating Cargo fingerprints and forcing a
   cold `lto = "thin"` release rebuild of `live/base-target`), **57 `wip` checkpoints** (4 dev
   sessions for 5 phases on `0145`), and **3 to 4 redundant runs** of `build`/`quick`/`clippy`/doc
   gates between dev tip, main merge, close review and merge-to-main.

```mermaid
flowchart LR
    subgraph Build["1. Test & Build Multiplier"]
        Q["quick compiles 72 gpu_* + 22 examples\nthen skips them (143s build / 34s run)"]
        M["lane-run.sh wipes RUSTFLAGS\nGNU ld on 67-96 MB bins, 90 GB/lane"]
        R["5 permanent RTX fails + binariesNaming\n1 binary -> 54 bins + 103s sole + 217s lvp"]
    end
    subgraph Docs["2. Doc & Log Inflation"]
        L["logs/NNNN.md median 721 lines\ngate dumps + failed rigs + option essays"]
        B["backlog.md 27k words\nmanual 7-step close ceremony"]
    end
    subgraph Agents["3. Agent Handshakes"]
        A["51 arch-* side worktrees/14d\n60-90k cold tokens per amendment"]
        MC["61 main-into-lane merges/14d\ninvalidates target/ + cold base release"]
        TG["Triple-gating at close\ndev tip -> review gate -> merge gate"]
    end
    Build --> Agents
    Docs --> Agents
```

---

## 0. The numbers behind the slowdown

### Historical trajectory across 131 closed plans (`docs/plans/done/`, `git log`)

| Plans | Count | Plan lines (avg / med) | Log lines (avg / med) | Commits / plan (avg) | Wall span < 14 d (avg / med) |
|---|---:|---:|---:|---:|---:|
| `0001`..`0025` | 25 | 606 / 583 | 0 / 0 | 10.0 | 19.7 h / 9.9 h |
| `0026`..`0050` | 22 | 782 / 809 | 728 / 0 | 27.9 | 67.9 h / 32.8 h |
| `0051`..`0075` | 24 | 761 / 561 | 617 / 482 | 27.0 | 72.9 h / 44.3 h |
| `0076`..`0100` | 21 | 1,250 / 877 | 883 / 543 | 35.2 | 106.5 h / 67.2 h |
| `0101`..`0120` | 18 | 796 / 564 | 784 / 542 | 23.8 | 65.1 h / 20.0 h |
| `0121`..`0142` | 21 | 529 / 533 | **860 / 721** | 28.0 | 65.6 h / **36.2 h** |

### Where commits go (`main`, `2026-12-03`..`2026-12-17`, 1,131 commits)

| Category | Commits | Share | Notes |
|---|---:|---:|---|
| Production code (`feat`, `fix`, `perf`, `refactor`) | **250** | **22.1 %** | Actual engine and app changes |
| Tests and golden re-blesses (`test(...)`, `re-bless`) | 78 | 6.9 % | Includes 14+ golden re-blesses in 2 weeks |
| Pure `docs` (`plans`/`adrs` 311, amendments 49, reviews/backlog/nfr 117) | **477** | **42.2 %** | Nearly 2x production code commits |
| Merges (`lane->main` 107, `main->lane` 61, `arch->lane` 51) | **219** | **19.4 %** | 112 mid-lane merges |
| `wip(...)` context/stop checkpoints | **57** | **5.0 %** | Mid-phase stops and session handoffs |
| Other (`chore`, `ci`, `style`) | 50 | 4.4 % | Scripts, harness, CI |

### Workspace build & documentation footprint (`2026-12-17`)

- **Code vs tests vs docs (`scripts/loc.mjs`):** `148,969` Rust code + `8,478` WGSL (`157,447`
  functional) vs **`121,626` Rust tests** (`0.82x`; `flythrough` alone has `69,770` test LOC vs
  `58,732` code LOC) vs **`241,925` Markdown lines** (~3.0 M words: `docs/plans/done/` 1.34 M,
  `docs/plans/logs/` 1.09 M, `docs/adrs/` 236k, `docs/reviews/` 125k, `docs/plans/` 76k,
  `docs/nfr/` 67k, `CHANGELOG.md` 43k, `docs/backlog.md` 27k).
- **Cargo targets (`cargo metadata`):** `25` packages, **`187` integration test binaries** (`72`
  `gpu_*` + `115` CPU; `flythrough` alone has `44` `gpu_*` + `25` CPU + `10` examples = `83`
  targets), `22` examples, `17` benches. Each `flythrough`/`svet-editor` test executable is
  **67 to 96 MB**.
- **Disk usage on the 930 GB LUKS+btrfs SSD (151 GB free):** `target/` `130 GB` (`90 GB`
  incremental, `36 GB` deps), `plan-0145/target/` `62 GB` + `live/base-target` `14 GB` +
  `live/tip-target` `14 GB` (**90 GB** in one 30-hour lane), `plan-0144/target/` `59 GB` +
  `live/target-p1` `0.7 GB`, `soak-night/target/` `28 GB` — **~308 GB** total.

---

## 1. Tests, builds and locking: why verification dominates wall time

### 1.1 `quick` compiles and links 72 `gpu_*` binaries + 22 examples only to skip 100 % of them

- **Where:** `scripts/test-changed.mjs:540-550`, `.config/nextest.toml:69-72`.
- **Evidence:** In `plan-0144` Phase 2 (`p2-quick.log:1-15`), changing 4 files took **2m 23s
  (143 s)** to compile/link and **34.3 s** to execute 991 CPU tests (`177.3 s` total). Line 15
  reads: `Starting 991 tests across 48 binaries (41 tests and 71 binaries skipped, including 71
  binaries via profile.quick.default-filter)`. `plan-0145`'s `merge-quick.log:14` skips **72**
  compiled `gpu_*` binaries the same way.
- **Mechanism:** `test-changed.mjs` passes `-p <pkg> --profile quick` with **no Cargo target
  flags**. Because `profile.quick.default-filter = 'not binary(/^gpu_/)'` is a negative filter,
  nextest invokes `cargo test --no-run -p flythrough ...` over **every** integration test binary
  (all 72 `gpu_*` binaries at 67–93 MB each) and **every** example (22 examples, `2.5 GB` in
  `plan-0145/target/debug/examples`) before discarding them. The reverse happens in `gpu` mode
  (`--binaries gpu_x`): `-p flythrough` compiles all 25 CPU integration tests and 10 examples
  just to run one `gpu_*` binary.
- **Fix:** In `test-changed.mjs`, derive explicit Cargo target flags from `cargo metadata`:
  - For `--profile quick`: pass `--lib --bins` plus `--test <name>` only for non-`gpu_*`
    integration targets of the selected packages (and never build examples).
  - For `--profile gpu --binaries ...`: pass `--test <name>` only for the selected `gpu_*`
    targets (no `--lib`, no `--bins`, no CPU tests, no examples).
  - For `soleCommand`: pass `--test <file_stem>` only for the targets that own the in-reach `sole`
    tests.
- **Expected savings:** cuts incremental `quick` and single-binary `gpu` build+link time by
  **60 to 80 %** (from ~143 s down to ~25–45 s on a render edit) and halves `target/debug/deps`
  disk writes.

### 1.2 GNU `ld` linking (`RUSTFLAGS` wiped), `opt-level = 2` on `flythrough`, and `wasmtime` in per-phase clippy

- **Where:** `lane-run.sh:60-63`, `Cargo.toml:9-29, 168-208`, `scripts/test-changed.mjs:479-484, 532-537`.
- **Evidence:**
  - `/usr/bin/mold` and `/usr/bin/clang` are installed on the dev box, yet there is no
    `.cargo/config.toml` and `lane-run.sh:63` sets `export RUSTFLAGS="${RUSTFLAGS-}"` (empty),
    forcing single-threaded GNU BFD `ld` across 512 executables (`67–96 MB` each) in `plan-0145`.
  - `Cargo.toml:181-182` compiles all `58,732` LOC of `flythrough` + `69,770` test LOC at
    **`opt-level = 2`** in `dev`/`test` (slowing every edit-compile cycle), while leaving
    `svet-render` (`44,019` LOC: CPU greedy meshing, brick packing, readback diffs) at
    **`opt-level = 0`**.
  - `test-changed.mjs:532-537` (`--clippy`) inherits `--features flythrough/wasm,flythrough/profiler,flythrough/far-read`
    from `.github/workflows/ci.yml:181` on **every phase**. That compiles `svet-script-wasm` +
    `wasmtime` + `cranelift-codegen` (`78 MB` `.rlib` sitting in `plan-0145/target/debug/deps`!)
    + `tokio` in every cold render lane — contradicting `Cargo.toml:9-10` ("`wasmtime` is a heavy
    build").
  - `apps/editor` (`Cargo.toml:28`, +41 `egui` crates, `96 MB` `svet_editor` + `93 MB`
    `gpu_editor`) is in `default-members` and depends on `flythrough`, so every `svet-render` or
    `svet-world` change compiles and tests `svet-editor` in `quick` and `cargo build`.
  - Running `cargo build`, narrowed `quick`, narrowed `gpu`, `cargo test --doc`, and `--clippy`
    with 5 different `-p` / `--features` sets produces 5 distinct Cargo feature-unification hash
    sets per lane (`36 GB` `incremental` + `23 GB` `deps` in `plan-0145`, `90 GB` `incremental`
    on `main`), driving btrfs/LUKS IO PSI over 20 and stalling other lanes' build slots.
- **Fix:**
  - Enable `mold` (`-Clinker=clang -Clink-arg=-fuse-ld=mold`) on Linux via `.cargo/config.toml`
    (or `lane-run.sh` when `/usr/bin/mold` is present, replacing the empty `RUSTFLAGS=""` wipe
    with `mold` + no `-Csplit-debuginfo=unpacked`).
  - Drop `flythrough/wasm` from per-phase `test-changed.mjs --clippy` unless `svet-script-wasm`
    or `flythrough/logic` is in the changed set (keep full features at tip/close and CI).
  - Remove `apps/editor` from `default-members` (keep it in `members`, CI `--workspace`, and
    selected when `apps/editor` itself changes — or decouple `editor` from `flythrough` via Unit G).
  - Measure `opt-level = 1` on `flythrough` (or keep `opt-level = 2` only on `flythrough` lib /
    world-gen crates, not the 69 integration test binaries) + `opt-level = 1` on `svet-render`
    CPU packing/meshing hot modules.
  - Drop redundant `cargo build` from `dev/SKILL.md` Step 3 (step 2 `quick` and step 4 `clippy`
    already compile the changed crates) and scope `cargo test --doc` per phase to `-p <changed>`.
  - Fix `archive-live.sh:27` to exclude `*-target/`, `target-*/`, `base-*/`, `tip-*/` so lane
    archives never rsync `28 GB` of scratch targets into `~/Work/svet-live-archive/`.

### 1.3 `binariesNaming` + automatic `sole` runs explode "1 fast RTX binary" into 54 binaries + 103 s of `sole`

- **Where:** `scripts/test-changed.mjs:331-338, 402-418, 588-618, 740-746`.
- **Evidence:**
  - In `plan-0145` (`merge-gpu-no-record.log:9-18`), running `lane-check.sh ... gpu_no_record`
    for **1 binary** matched touched public symbols (`Lighting`, `Settings`, `Store`, etc.) via
    `binariesNaming`'s unparsed word regex and expanded it to **54 of 72 GPU binaries (337 tests)**!
  - In `plan-0144` Phase 2 (`0144.md:206-208`), `lane-check.sh 12 16G gpu_shader_portability`
    took **0.4 s** for the requested binary — and then `soleCommand` ran **6 unrelated `sole`
    tests taking `102.9 s` (257x overhead)**, repeating those same `sole` tests 4 times across
    `0144` and again after every merge in `0145` (`65.7 s` RTX + `85.8 s` lavapipe).
  - Five un-ignored gate tests in `gpu_bake`, `gpu_entities` and `gpu_dynamic_lights` took
    **29.3 to 38.8 s each even on the RTX 3080** (`merge-gpu-no-record.log:24-25, 63-73`), well
    over the 10 s soak line.
- **Fix:**
  - Run `soleCommand` **only at tip/close** (`--sole` or `--profile gate`), not appended to every
    per-phase `--binaries` `lane-check.sh` call.
  - Make `--binaries` strict by default (named binaries + touched `tests/gpu_*.rs` + explicit
    `test-changed-gpu.json` path map); move `binariesNaming` heuristic behind `--auto-pick` or
    restrict it to changed function names (excluding core omnipresent structs like `Lighting`,
    `Settings`, `Frame`, `GpuWorld`, `Store`, `Params`).
  - Mark the 5 30–39 s RTX tests `soak` (or shorten their frame counts) once the soak triage
    lands, and give RTX runs a separate nextest group (`rtx = { max-threads = 1 }` or `2` only
    after fixing the global `PipelineCache` bug below) instead of coupling RTX to `lavapipe`.

### 1.4 Five permanent RTX test failures break Rule 9c and add a 217-second lavapipe tax per phase

- **Where:** `crates/svet-render/src/test_support.rs:209-249`, `apps/flythrough/tests/gpu_far_field/`,
  `crates/svet-render/tests/gpu_frame.rs`.
- **Evidence (`plan-0145`, `0145.md:450-458, 506-507`, `merge-gpu-no-record.log:87-120`):**
  Every RTX `lane-check.sh` fails on the exact same 5–6 tests, forcing a **217.1 s** lavapipe
  rerun (and in Phase 3, a base + tip lavapipe rerun!) just to prove they weren't broken:
  1. `flythrough::gpu_entities::the_probes_and_the_bake_see_no_entity` and
     `svet-render::gpu_frame::world_rig_is_deterministic`: panic in `wgpu-core` with
     `Cannot get non-existent resource PipelineCacheId(0,1)`. **Root cause:** `test_support.rs:209-239`
     stores one process-global `PipelineCache` via `gpu_util::set_pipeline_cache`. When a test
     creates two `wgpu::Device`s in one process, `device_2` overwrites the global slot with a
     cache handle bound to `device_2`, and `device_1` panics when passing `device_2`'s handle to
     `create_compute_pipeline`.
  2. `gpu_far_field::clip::a_held_back_neighbor_shows_no_side` and
     `clip::an_unmirrored_level_reads_as_haze`: assert hardcoded lavapipe frame hashes without
     checking `test_support::hardware_named()` or carrying `golden` in their names.
  3. `gpu_frame::frame_bytes_hold_the_store_and_no_emissive_history`: asserts lavapipe's exact
     unaligned byte total (`298,560,040` B vs NVIDIA's `432,777,768` B).
- **Fix (belongs in Unit A):** Key `gpu_util`'s test pipeline cache by `device.global_id()` (or
  attach it per-device / thread-local map instead of a single global `Option`), and gate the
  three lavapipe-pinned hash/size assertions on `!test_support::hardware_named()` (or add
  `golden` / `lavapipe_only` naming so `--adapter rtx` skips them cleanly).

### 1.5 Broken lock granularity, false `1245 MHz` retakes and unpaused CPU builds in `batch-lib.sh` / `perf-lock.sh`

- **Where:** `batch-lib.sh:154-245`, `perf-lock.sh:122-144`, `quiet-gate.sh:39-50`.
- **Evidence (`plan-0144` `0144.md:188-191, 244-266`; `plan-0145` `0145.md:261-280`):**
  1. **Per-cell lock release breaks ABBA pairs and warmups:** `_b_run` (`batch-lib.sh:161`) takes
     and releases `perf-lock.sh exclusive` *per cell* — including between `<cell>.warmup` and
     `<cell>`! In `0145`, another lane took the lock for **10 min** between `h1` and `h2` and
     **9 min** between `h2` and `b2`, dropping the GPU to `210 MHz` and flipping `CAPPED` mid-pair
     (`void by lane rule 7`).
  2. **False `1245 MHz` cold-GPU retakes:** `quiet_stamp before` runs *before* `flythrough`
     starts. On an RTX 3080 Laptop, the GPU drops to P2/idle (`1245 MHz`) within ~1–2 s after
     `.warmup` exits, so in `0144` Phase 2 **7 of 8 runs** read `1245 MHz` in `quiet before`
     (triggering `.warmup` + `.cold` + retake = **3x 600-frame runs for 1 cell**!) even though
     the GPU ran at `1740 MHz` during rendering.
  3. **`perf-lock.sh exclusive` does not pause `lane-run.sh` CPU builds:** While `0144` Phase 2
     held `perf-lock.sh exclusive` to measure a CPU `frame encode + frame submit` stop bar,
     parallel Cargo builds drove 1-minute load to **26.20** and throttled the 5900HS to
     **399 MHz** (`wall p50` doubled `13.2 -> 28.5 ms`, `frame encode +1.32 ms`, `frame submit
     +1.65 ms`). In `0145.md:277`, the lane even ran its own `quick` tier beside its own
     `exclusive` pair (`load 19.1`).
- **Fix:**
  - Hold `perf-lock.sh exclusive` across a whole `batch_section` (one ABBA set, capped at 20 min)
    rather than dropping it between warmup and cell 1 or between A and B.
  - Read GPU clock *inside* the steady-state run (one `nvidia-smi` sample from `flythrough` or
    at the end of warmup / mid-run), not on an idle GPU before process launch; cut warmup from a
    full 600-frame run to a 30-frame P0 wake-up.
  - Have `lane-run.sh` check `perf-lock.sh`'s `exclusive` lock (or `.git/svet-perf.exclusive`
    sentinel) before admitting new CPU build slots (already-running compiles finish; no new build
    starts during an exclusive 3-to-8-minute timing batch).

### 1.6 Structural test bloat: 187 test binaries and fragile whole-scene soak goldens

- **Where:** `apps/flythrough/tests/` (69 binaries), `crates/svet-render/tests/` (31),
  `crates/svet-world/tests/` (22), `crates/svet-audio/tests/` (12).
- **Evidence:** Every `tests/*.rs` file is a separate Rust compilation unit and 70-MB link. In
  addition, whole-scene outdoor goldens (`far_field_default.png`, `far_field.png`,
  `ruins_lake.png`) couple 5+ lighting subsystems together, causing **14+ re-bless commits in
  two weeks**; in `plan-0145`, a single golden conflict with `main` forced bisecting 4 scratch
  trees on lavapipe + a 10-minute re-bless and verification cycle (`0145.md:630-677`). Meanwhile
  `121` `mod reading` `#[ignore]`d tests run in no tier and assert nothing.
- **Fix:** After Unit A extracts `flythrough-test-support` `.rlib`, consolidate CPU integration
  tests into 1 multi-module binary per crate (`tests/cpu.rs` with submodules, reducing 115 CPU
  binaries to ~15 — eliminating ~100 links per `quick`/CI build!). Enforce the weekly review's
  reading-test cull (`2026-12-15-weekly.md` finding 3) and stop re-blessing whole-scene soak
  goldens on `main` while a render lane modifying those shaders is `in-progress`.

---

## 2. Excessive documentation and ceremony

### 2.1 Readings logs (`docs/plans/logs/`) became the new verbosity sink

- **Where:** `docs/plans/logs/*.md` (83,172 lines, 1.09 M words), `dev/SKILL.md:79-86`,
  `templates/readings-log.md`.
- **Evidence:** After the Dec 4 800-line cap shrunk active plans (median 877 -> 533 lines),
  readings logs grew to an all-time high **median 721 lines** (`0121`..`0142`), and `plan-0145`'s
  log reached **823 lines** before Phase 5 finished. Despite the 2026-12-08 rules review (`D11`)
  recommending dropping per-phase gate counts and placing `### Resume notes` at line 1,
  `templates/readings-log.md` and `dev/SKILL.md:81` still require per-phase gate counts (which
  Mode 4 ignores!) and place `### Resume notes` at the bottom (line 472 of 823 in `0145.md`).
  Agents also type full failed-rig essays, duplicated log tables and 15-line verbatim architect
  option prompts into `logs/NNNN.md`, burning slow LLM output tokens and polluting downstream
  context.
- **Fix:**
  - Make `logs/NNNN.md` **compact, structured facts only** (target <= 250 lines/plan):
    1. `### Resume notes` is **always the first section** (deleted on close).
    2. **No per-phase gate counts** (Mode 4 reruns the gate anyway; record only `tip check exit 0 at <sha>`).
    3. **No duplicated `live/*.log` tables or option essays:** cite `live/<file>.log` / commit SHA
       and keep only the decisive summary rows that feed a bar, budget or owner question.
    4. **No `What changed` prose chapters** duplicating `git show --stat` / commit messages.
  - Drop `Implementation log` previous-row SHA backfilling (`dev/SKILL.md:80`) and `### Close
    triggers` (`What shipped` + repeated gate counts): `Refs: Plan NNNN Phase N` in commit
    trailers already maps phases to SHAs (`2026-12-08` review `D13`/`D14`).

### 2.2 Plans still duplicate ADRs, work around header caps, and over-specify unverified micro-details

- **Where:** `templates/plan.md`, `scripts/check-plan-size.mjs:77-87`, `docs/plans/0144-*.md:4`,
  `docs/plans/0145-*.md:4`.
- **Evidence:**
  - `check-plan-size.mjs` capped `> **Status:**` to 40 words, so `0144` and `0145` added a new
    `> **Owner answers:**` header line right underneath (66 words in `0144`).
  - `templates/plan.md` still forces 13 sections (including mandatory `Architecture diagram`
    mermaid fences that no log or review cites, and `Context & problem` + `Decision` restating
    paired ADRs).
  - More importantly, plans guess exact shader/rig internals without a 2-minute code check: in
    `0145`, ADR-0119 assumed `level_box` checked mirrored chunks (it checks window bounds),
    Phase 4 guessed a 0.5 step where base was 0.195 and missed `store_geometry`'s outer column,
    and Phase 5 claimed level tiles had no dip when the dark step lived in level tiles —
    generating **4 amendments in 4 hours**.
- **Fix:**
  - Slim `templates/plan.md`: when a paired ADR exists, omit `Context & problem` and `Decision`
    (2-sentence summary + ADR link); make `Architecture diagram` optional (only for new
    cross-crate data flows); ban `> **Owner answers:**` header essays.
  - Before approving a render/perf plan, require a **3-line code-fact check** (read the actual
    function/WGSL condition the mechanism relies on — e.g. `level_box`, `store_geometry`) instead
    of prescribing guessed test-rig thresholds (`"base is 0.5"`, `"5 s on lavapipe, a guess"`).
    Write phases as **goal + invariants + exact acceptance property + budget**, letting `dev`
    pick internal helper/rig geometry without an amendment.

### 2.3 `docs/backlog.md` (27,391 words) and the 7-step manual close ceremony

- **Where:** `docs/backlog.md` (2,372 lines / 27,391 words), `architect/SKILL.md:19, 250-265`.
- **Evidence:** Every architect interview and close loads `docs/backlog.md` (~40,000 tokens!) in
  full. At close, an LLM spends 10–15 turns executing a mechanical 7-step ceremony (`git mv`,
  bi-directional relative link repair across `docs/`, running 4 doc gates twice, removing the
  roster row, updating `adrs/README.md`, running `shoot-images.mjs --check`).
- **Fix:**
  - Split `docs/backlog.md` into an active **short index** (`<= 3,000` words: 1-line title, area,
    date, pointer) and per-area or archived detail files (or archive done/superseded entries
    monthly), so architect sessions grep the relevant area instead of loading 40k tokens.
  - Add a deterministic **`node scripts/close-plan.mjs NNNN`** script that moves
    `docs/plans/NNNN-*.md` to `done/`, rewrites incoming/outgoing relative links, removes the
    `docs/plans/README.md` roster row, and runs the 4 doc gates **once** (~2 s total instead of
    10+ LLM turns).

---

## 3. Ineffective handshakes between agents

### 3.1 The 6-step side-worktree amendment loop (`51` `merge: arch-*` in 14 days; `4` in 4 hours on `0145`)

- **Where:** `orchestrate/SKILL.md:44-53`, `lane-rules.md:156-169`.
- **Evidence:** When a dev phase hits a plan mismatch or noisy bar miss, the workflow executes:
  `dev wip commit + 100-line log essay + stop` -> `orchestrator` -> `git worktree add arch-NNNN-x`
  -> `link.sh` -> **cold-spawn fresh `architect` subagent (~60–90k input tokens)** -> optional
  owner `ask_question` -> plan edit + doc gates + commit -> `orchestrator` merges `arch-NNNN-x`
  into `plan-NNNN` and deletes worktree -> wakes or cold-respawns `dev`. Across 14 days this
  fired **51 times** (3.6/day); `0145` paid it **4 times in 4 hours** (`arch-0145-y`, `-z`,
  `-w`, `-v`).
- **Fix:**
  - **One persistent `architect` subagent per active plan** (or per wave), messaged via
    `send_message` instead of cold-spawning a new subagent for every amendment (keeps plan/ADR/code
    context warm; eliminates 60–90k token cold reloads).
  - **Eliminate side worktrees when `dev` is stopped:** when a phase stops for an amendment, `dev`
    is idle; the orchestrator or architect edits `docs/plans/NNNN-*.md` directly in the lane's
    worktree (or on the branch) without creating/linking/merging/deleting `arch-NNNN-x`.
  - **Broaden dev autonomy on mechanism-preserving adjustments:** if a phase's *goal, public API,
    ADR, and exact invariants* hold, adjusting a test rig or fixing an adjacent sub-bug in the
    same crate (`store_geometry` inner column in `0145` Phase 4, or resetting level tiles beside
    near tiles in Phase 5) should be a **logged implementation decision**, not a mandatory stop +
    amendment round-trip. Reserve architect stops for ADR reversals, public API / knob changes,
    or genuinely loosened bars.

### 3.2 Mid-lane `main` merge churn and cold base-binary rebuilds (`61` `merge: main into plan-*` in 14 days)

- **Where:** `orchestrate/SKILL.md:30, 108-109`, `lane-rules.md:111-113`.
- **Evidence:** `plan-0145` merged `main` **3 times in 30 hours** (`9fce6d34`, `89799dc9`,
  `4eb98f8e`) because cleanup chores (`chore-arms` deleting `NoRecordSky`, `chore-soak-triage`
  re-blessing `far_field*.png`, `.agents` path migration) merged onto `main` while `0145` was
  mid-flight on the **same shaders and goldens**. Each merge caused shader/golden merge
  conflicts, invalidated Cargo fingerprints (`2m 23s+` rebuild), forced a full `quick` + `clippy`
  + RTX + lavapipe re-gate (~10–15 min), and under lane rule 7c invalidated `live/base-target`
  (`14 GB` cold `lto = "thin"`, `codegen-units = 1` release rebuild!).
- **Fix:**
  - **Drop "merge main daily" (`orchestrate/SKILL.md:30`) for 1-to-2-day lanes:** merge `main`
    into a lane **once, right before close** (unless the lane explicitly needs a newly merged
    dependency).
  - **File-ownership lock for cleanup chores:** do not merge removal/flag/golden-rebless chores
    that touch shaders, `settings/*.rs`, or golden PNGs owned by an active `in-progress` lane;
    queue them between waves.
  - **Fast base binary profile:** add `[profile.bench-fast]` (`inherits = "release"`,
    `lto = false`, `codegen-units = 16`, or use `sccache` / shared base binary cache by commit
    SHA in `~/Work/.svet-bin-cache/<sha>-<features>`) so lanes don't spend 5+ minutes and 14 GB
    rebuilding the exact same `main` release binary per worktree!

### 3.3 Context-window exhaustion and hand-rolled `live/*.sh` scripts (`57` `wip` checkpoints in 14 days)

- **Where:** `dev/SKILL.md:46-52`, `lane-rules.md:51-59, 9a-9b, 13`, `plan-0145/live/`.
- **Evidence:** `plan-0145` needed **4 fresh dev sessions** for 5 phases (`57` `wip(...)`
  commits workspace-wide in 14 days). Each dev session cold-loads ~35–60k tokens (`AGENTS.md` +
  `dev/SKILL.md` + `lane-rules.md` + plan + ADRs + log), writes 18 ad-hoc `live/*.sh` wrapper
  scripts (which had to be bulk-edited when `.claude` moved to `.agents` and lane count changed
  from `4 6G` to `12 16G`), runs 5 separate Cargo commands per phase, and maintains up to 5 full
  repo copies in `live/` (`base-tree`, `base-p3`, `base-p4`, `main-base`, `tip-p3`).
- **Fix:**
  - **Single ergonomic CLI wrapper (`scripts/lane.sh`):** replace raw `lane-run.sh <jobs> <mem>`
    + `lane-check.sh` + ad-hoc `live/run-test.sh` / `live/run-filter.sh` with one script that
    reads the active lane count from `.git/svet-lane-count` automatically (eliminating `<jobs>
    <mem>` positional args and mid-lane prompt updates — already proposed in 2026-12-08 review
    `O5` and still undone!):
    - `scripts/lane.sh phase [gpu_a,gpu_b]` -> runs `fmt` + narrowed `clippy` (no `wasm` unless
      touched) + narrowed `quick` (CPU targets only) + narrowed `--doc` + optional RTX `gpu_*`
      binaries in **one tool call**.
    - `scripts/lane.sh soak-one <crate> <binary> <test>` -> clean, prefix-approvable command
      that avoids permission-classifier denials (`0144.md:33-36`) and eliminates ad-hoc
      `live/run-test.sh` scripts.
    - `scripts/lane.sh tip` -> runs the tip check once.
  - **Fix `block-uncapped-build.js:37-39`** to allow read-only `test-changed.mjs --list-sole`
    and `--dry-run` without taking a build slot.

### 3.4 Triple-gating at close and unshared worktree builds

- **Where:** `dev/SKILL.md:98-105`, `architect/SKILL.md:167-186`, `orchestrate/SKILL.md:108-135`,
  `live-runner-lib.sh:114-118`.
- **Evidence:** On a clean plan close with zero stopping findings, the workspace runs:
  1. **Dev merge-main gate:** `quick` + `clippy` + `fmt` + GPU binaries + doc gates.
  2. **Dev Step 4 tip check:** full `--workspace --profile quick` + `--doc` + workspace `clippy`
     + `fmt` + `cargo deny` + `ci-cheap.mjs`.
  3. **Architect Mode 4 close gate:** `cargo build` + full `--workspace --profile gate` (20–40
     min exclusive lock) + `--sole --since main` + area soak + `--doc` + workspace `clippy` +
     `fmt` + `cargo deny` + `shoot-images.mjs --check` + doc gates twice.
  4. **Orchestrator merge gate on `main`:** `cargo build` + workspace `clippy` + `quick` + doc
     gates (and full `gate` again on any conflict — even a 1-line `docs/plans/README.md` roster
     conflict!).
  Meanwhile, every fresh lane starts cold without `sccache` (compiling 176–217 dependency crates
  from scratch) and `live_end next` (`live-runner-lib.sh:116`) still holds `sleep 600` (10 min
  exclusive GPU lock after a window ends).
- **Fix:**
  - **Run each check ONCE at close:**
    - Dev Step 4 stops running `--workspace` `quick`/`clippy`/`deny` if a close review runs
      immediately next on the same SHA — dev runs only the final phase's narrowed check +
      `ci-cheap.mjs`, merges `main` once, and hands off.
    - Architect Mode 4 runs the **one** authoritative close gate (`gate` + `--sole` + area soak +
      `clippy` + `--doc` + `fmt` + `deny`).
    - Orchestrator merge into `main`: if `plan-NNNN` merged `main` cleanly and `main` has not
      moved since the close gate's SHA (fast-forwardable tree equality), skip the redundant
      merge-gate build/test; if `main` moved **only in `docs/`**, run doc gates only, not `gate`!
  - **Install and enable `sccache` (or shared `CARGO_BUILD_RUSTC_WRAPPER`)** across worktrees
    so cold lane starts reuse compiled dependency `.rlib`s (`wgpu`, `ash`, `winit`, `egui`,
    `wasmtime`, `naga`) instead of recompiling 176–217 crates and writing 20+ GB per new worktree.
  - **Remove the unconditional `sleep 600` hold** unless a second window is genuinely queued.

---

## 4. Ranked cuts: impact, effort, and placement

Time savings are estimated per render/multi-phase plan from the `0141`, `0142`, `0144` and `0145`
logs (labelled "guess" where not directly timed).

| # | Cut | Saves per plan | Risk | Effort | Where it lands |
|---:|---|---|---|---|---|
| 1 | **Explicit Cargo target flags in `test-changed.mjs` (`--lib --bins --test <cpu>` for `quick`; `--test <gpu>` for `--binaries`) + stop building examples** | **20 to 45 min** + 50 % less `target/` write I/O | Low (examples still build in CI + close) | Small (half day) | **Unit A** |
| 2 | **Enable `/usr/bin/mold` (stop wiping `RUSTFLAGS=""` in `lane-run.sh`), drop `flythrough/wasm` from per-phase clippy, move `apps/editor` out of `default-members`, add `sccache`** | **30 to 60 min** (cold lane start + every phase link) + ~100 GB disk | Low (`wasm` + `editor` still checked at close & CI) | Small (half day) | **Unit A** + workstation `sccache` |
| 3 | **Fix the 5 permanent RTX test failures (`test_support.rs` per-device `PipelineCache` + `!hardware_named()` on 3 lavapipe-pinned assertions)** | **15 to 30 min** (eliminates 217 s lavapipe fallback per phase/merge) | None (improves correctness) | Small (2 hours) | **Unit A** |
| 4 | **Move `sole` out of per-phase `lane-check.sh` to tip/close only; make `--binaries` strict (no 54-binary regex explosion)** | **15 to 40 min** (4x 103 s `sole` + 300 extra GPU tests) | Low (close gate + `--sole` still runs all `sole` tests) | Small (2 hours) | **Unit A** |
| 5 | **Fix `batch-lib.sh` & `perf-lock.sh`: hold `exclusive` per section, measure GPU clock during run (not idle before), pause new CPU build slots while `exclusive` is held, 30-frame warmup** | **20 to 60 min** (eliminates cold retakes, mid-pair lock drops, 399 MHz voids) | None | Small (half day) | **Harness pass** |
| 6 | **Eliminate side-worktree amendment churn: persistent `architect` per plan via `send_message`, direct edit when `dev` is stopped, broader dev autonomy for same-crate bug/rig fixes** | **1 to 3 h** of agent latency & token reloads (`51` `arch-*` merges/14d) | Low (close review audits all deviations) | Skill edit (1 hour) | **Harness pass** |
| 7 | **Stop mid-lane `main` churn & cold base rebuilds: merge `main` once before close; queue hot-file chores between waves; shared base binary cache by SHA** | **30 to 90 min** + 28 GB/lane (`61` `main` merges/14d) | Low (merge conflict handled once, before close) | Skill edit + 20-line cache helper | **Harness pass** |
| 8 | **Deduplicate close gating + `scripts/close-plan.mjs` + `scripts/lane.sh` (auto lane count from `.git/svet-lane-count`, single phase check, clean prefix-approvable `soak-one`)** | **25 to 50 min** per close + zero permission denials | Low (every check still runs once authoritatively + CI) | Medium (1 day) | **Unit A** + **Harness pass** |
| 9 | **Trim readings logs (`Resume notes` first, drop per-phase gate counts & option essays, <= 250 lines), slim `plan.md`, split `backlog.md` index, fix `archive-live.sh` target exclusions** | **15 to 30 min** of LLM generation & ~40k tokens/architect start | None | Small (half day) | **Harness pass** + docs chore |
| 10 | **Consolidate 115 CPU integration test binaries into ~15 multi-module binaries (1 per crate) + enforce reading-test cull** | **10 to 20 min** per cold build & CI gate (~100 fewer links) | None | Medium (1 day, CPU-only) | **Follow-up chore after Unit A** |

---

## 5. What NOT to cut

- **Fresh-session close review (`architect` Mode 4) and reading every test's assertion body:**
  still the single highest-yield quality check (caught real majors/blockers in ~40 % of closed
  plans). Cut its *duplicate* runs and manual link-repair chores, never the review itself.
- **Exact deterministic bars and cross-platform determinism gates:** cheap (seconds) and zero
  false positives.
- **Safety hooks (`block-broad-git-add`, `block-attribution-trailers`,
  `block-push-and-history-rewrite`, `block-kill-by-pattern`, `block-windowed-runs`,
  `block-compositor-window-close`, `block-self-matching-wait`, `block-downgraded-model`):** zero
  measured runtime cost; keep intact.
- **The owner's windowed checks and headless rehearsals:** the cheapest judge of visual quality
  (minutes vs hours of noisy batch readings).
- **Interleaved ABBA timing pairs and `profile-top.mjs --against`:** proven diagnostic tools once
  cut 5 fixes lock release and CPU-build interference.

---

## 6. Owner questions

1. **Fold cuts 1–4 (and `scripts/lane.sh` / `close-plan.mjs` from cut 8) directly into Unit A
   (Wave 1, right after `0116`/`0144`/`0145` close)?**
   (a) Yes — fold cuts 1–4 + `lane.sh`/`close-plan.mjs` into Unit A so every Wave 2 plan
       (`0143`, Units D, E, F, G) gets the fast build/test loop immediately; cut 10 (consolidating
       115 CPU test binaries) follows as a small CPU chore.
   (b) Keep Unit A strictly as written in `2026-12-17-deep-audit.md` and run cuts 1–4 as a
       separate chore after Unit A.
   **Recommended: (a).** Unit A is already touching `test_support.rs`, `nextest.toml`, and the
   test build; adding `mold`, Cargo target filtering in `test-changed.mjs`, and the 5 RTX fixes
   multiplies Unit A's payoff for every lane after it.

2. **Install `sccache` on the dev workstation (`pacman -S sccache` or cargo binary) for shared
   cross-worktree dependency caching (cut 2)?**
   (a) Yes — configure `RUSTC_WRAPPER=sccache` in `lane-run.sh` (with a local disk cache cap,
       e.g. 20 GB) so new worktrees stop recompiling `wgpu`/`ash`/`naga`/`egui`/`wasmtime`.
   (b) No `sccache` — rely on `mold` + target filtering + removing `editor` from `default-members`
       and `wasm` from per-phase clippy first.
   **Recommended: (a).** Cold lane starts and base-binary builds are currently the largest hidden
   CPU/disk tax on parallel worktrees.

3. **Move `apps/editor` out of `Cargo.toml` `default-members` and drop `flythrough/wasm` from
   per-phase `test-changed.mjs --clippy` (cut 2)?**
   (a) Yes — both stay in `members`, full close-review clippy, and CI, and still run in any phase
       that touches `apps/editor`, `svet-script-wasm`, or `flythrough/logic`.
   (b) Keep both in every per-phase run.
   **Recommended: (a).** Saves 41 `egui` crates + `wasmtime`/`cranelift` on every render/world
   lane with zero CI coverage loss.

4. **Pause new `lane-run.sh` CPU build slots while `perf-lock.sh exclusive` is held (cut 5)?**
   (a) Yes — an exclusive timing hold (3–8 min) prevents new compiles from starting so CPU
       load doesn't throttle to 399 MHz mid-pair (already-running compiles finish).
   (b) Keep builds independent of `perf-lock.sh exclusive`.
   **Recommended: (a).** Eliminates the `399 MHz` / `load 26` CPU-scope corruption seen in
   `plan-0144` Phase 2 and `plan-0145` Phase 2.

5. **Streamline agent handshakes & close gating (cuts 6, 7, 8, 9) in one harness pass right away?**
   Specifically:
   - Persistent `architect` subagent per plan via `send_message`, no side worktree when `dev` is
     stopped, broader dev autonomy for same-crate bug/rig fixes that preserve API/ADR/exact bars.
   - Merge `main` into a lane **once before close** (drop daily merges); hold hot-file cleanup
     chores between waves; share base release binaries by commit SHA.
   - Deduplicate close gating (dev runs final phase + `ci-cheap.mjs`; close review runs the one
     authoritative `gate` + `--sole` + area soak; merge-to-main skips re-gating when `main` did
     not move or moved only in `docs/`).
   - Compact `logs/NNNN.md` (`Resume notes` first, no per-phase gate counts, no option essays),
     slim `plan.md` (no ADR restatement, optional diagram), split `docs/backlog.md` index.
   (a) Yes — apply all four in one harness pass (`~/Work/LLM_Skills/projects/voxel-engine/` +
       `link.sh`) and a short `docs/backlog.md` split chore.
   (b) Pick a subset (name which).
   **Recommended: (a).**

## 7. Owner answers (2026-12-17)

The owner took every recommendation (`1a`, `2a`, `3a`, `4a`, `5a`):

1. **Unit A widened (cuts 1–4 + `scripts/lane.sh` / `close-plan.mjs`):** folded directly into
   Unit A in [`../backlog.md`](../backlog.md) and [`../plans/README.md`](../plans/README.md)
   (Wave 1, immediately after in-progress Plans `0116`, `0144` and `0145` close); cut 10
   (consolidating 115 CPU integration test binaries) is queued as a CPU-only chore right after
   Unit A.
2. **`sccache` (cut 2):** yes — install/enable `RUSTC_WRAPPER=sccache` in `lane-run.sh` with a
   hard `15G`–`20G` disk cap while keeping `CARGO_INCREMENTAL=1` for dev builds (caching
   third-party dependencies and `--release` builds across worktrees without adding overhead to
   incremental workspace crates).
3. **`apps/editor` and `flythrough/wasm` (cut 2):** yes — move `apps/editor` out of
   `Cargo.toml` `default-members` and drop `flythrough/wasm` from per-phase `test-changed.mjs
   --clippy` (both stay in `members`, close review, CI, and when touched).
4. **Pause new `lane-run.sh` CPU builds under `perf-lock.sh exclusive` (cut 5):** yes — applied
   in the harness pass.
5. **Harness & doc cuts (cuts 5–9):** yes — applied immediately in
   `~/Work/LLM_Skills/projects/voxel-engine/` (and re-linked), plus a short `docs/backlog.md`
   index-split chore queued in [`../backlog.md`](../backlog.md).

