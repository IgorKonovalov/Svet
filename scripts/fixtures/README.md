# scripts/fixtures: the trees the repository gates bite on

The gates in `scripts/` take an optional `root` argument so they can be run against a tree other
than this repository. Each subdirectory here is such a tree, and most files in it are
**deliberately wrong in a named way**, so that "the gate still catches things" is a command anyone
can run rather than a property nobody has re-tested since the day it was written.

The gates skip this directory **by path** (`scripts/fixtures`, named once in each script) on an
ordinary run over the repository, and scan a subdirectory when it **is** the root, which is the
only way its seeded breaks are reachable. Both gates enumerate files with `git ls-files`, so a
fixture file is read only once it is tracked (`check-doc-links.mjs` and `check-images.mjs` also
read untracked files git would track, so a new page is checked before it is staged).

The trees are kept per gate, because a shared fixture that drifts into serving one gate stops
being an instrument for the other. The gates and their trees are copied from Ritmolux (the owner's
sibling repository, commit `ad375596`); ADR and backlog numbers written inside them with a
`Ritmolux` prefix are that repository's.

## `comment-hygiene/`: for `check-comment-hygiene.mjs`

```
node scripts/check-comment-hygiene.mjs scripts/fixtures/comment-hygiene
```

Expect **exit 1 and exactly thirteen findings across five files**, one per line as
`file:line -> reason`, and nothing else:

| File | Findings | Seeded as |
|------|---------:|-----------|
| `seeded.rs` | 2 | line 10, a relative link definition; line 26, the phrase `this plan` |
| `seeded-elapsed.rs` | 5 | lines 17 to 21, one per elapsed-time preposition in front of a numbered citation: `before` / `since` / `until` / `after` / `pre-` |
| `seeded-residue.rs` | 1 | line 14, the phrase `any more`, in a sentence explaining why something is absent |
| `seeded-literal.rs` | 3 | lines 13, 19 and 30, a string literal carrying a run of 12 or more spaces mid-sentence: one rejoined onto a single line, one at the width a continuation indent produces, and one still unrejoined |
| `seeded.wgsl` | 2 | line 11, a relative link in a `//` comment; line 16, a relative link after the inner close of a nested `/* */` comment |

One rejected form per line, and the counts are the instrument: a seed that stopped biting shows up
as a number that moved rather than as a silence nobody noticed. `seeded-elapsed.rs` seeds five
lines because the pattern is an alternation, and a dropped branch is the regression a single line
cannot see.

`seeded.wgsl` is what proves WGSL is read, and that it is read through the Rust lexer's rules. Its
second finding sits after the inner `*/` of a nested block comment: a lexer that closed the
comment at the first `*/` would read that line as code and report twelve.

The silences matter as much as the findings, because a gate that cries wolf gets escaped rather
than obeyed:

| Case | Seeded in | Expected |
|------|-----------|----------|
| a rustdoc intra-doc link | `seeded.rs`: `[Seeded::render]`, `[the renderer](crate::render::Renderer)` | not reported; `rustc` resolves these, so they cannot rot silently |
| a bare-number citation | `seeded.rs`, `seeded-elapsed.rs`, `seeded.wgsl` | not reported; this is the form links and datings are replaced *with* |
| the citation as a sentence's subject | `seeded.rs`: `the Plan 0045 Phase 4b defect` | not reported; `the plan` is exempt in front of a number |
| a preposition with no citation behind it | `seeded-elapsed.rs`: `after the warp and before the blur chain` | not reported; describing pass order stays legal |
| the two words adjacent across a phrase boundary | `seeded-residue.rs`: `any input with more stops` | not reported |
| an escaped false positive | `seeded.rs` line 34, `seeded-elapsed.rs` line 45, `seeded.wgsl` line 27: `hygiene-allow: <reason>` | not reported; the escape covers its own line and the next, so the narration on the line below each marker is silent |
| a comment marker inside a string | `seeded.rs`, `seeded-elapsed.rs`: a URL, a raw string, an escaped `"` | not reported; the gate lexes source rather than grepping lines |
| a correct `\` continuation | `seeded-literal.rs`: a literal wrapped across two lines with the escape present | not reported; the escape removes the newline and the next line's indent |
| a formatted block | `seeded-literal.rs`: a column table carrying a `\n` | not reported; a table's rows start at a column, so no line break in it is followed by a 12-space run |
| hand-typed alignment under twelve | `seeded-literal.rs`: `note     : ...` | not reported; nine spaces is under the width rule |

An escape with **no reason after the colon** is itself a finding. That is not seeded, since it
would make the counts above wrong, but it is asserted by the gate's own header.

## `index-rows/`: for `check-index-rows.mjs`

```
node scripts/check-index-rows.mjs scripts/fixtures/index-rows
```

Expect **exit 0**: this tree passes rather than fails, and it is half the instrument. A byte cap is
trivially red on a tree with a fat row in it, so the assertion here is the reverse: the gate
measures the rows it should and stays silent about everything else. Green means all four hold:

| Case | Seeded in `roster.md` as | Expected |
|------|--------------------------|----------|
| a row inside a region, at width | a 258-byte table row | measured, not reported |
| a second region in the same file | a bullet region below the table region | **3** regions counted in the file, proving the count is a count |
| a row outside every region | a 1,100-odd-byte unmarked table row | not measured at all |
| a fenced row inside a region | an over-cap row inside a ```` ```markdown ```` block | not measured; a document describing a roster is not one |

The third case is the gate's documented hole: a row moved past a marker escapes silently. The
per-file region count printed on success is the mitigation, so a deleted marker shows up as a
region that vanished.

## `index-rows-red/`: the same gate's other half

```
node scripts/check-index-rows.mjs scripts/fixtures/index-rows-red
```

Expect **exit 1 and exactly three breaks**, one over cap and two of the wrong shape:

| Case in `roster.md` | Expected |
|---------------------|----------|
| a 437-byte table row inside a `roster:begin cap=320` region | reported as `roster.md:25  437 bytes (cap 320)` |
| a correctly sized row in the same region | measured, not reported |
| a bullet row in a table region, well under cap, above the table header | reported as `roster.md:47  a bullet row in a table region (expected a table row; ...)` |
| the byte-identical bullet in a bullet region | not reported; the check is the row's form against its region's majority |
| a region holding one row of each form | reported once, at the region's opening line 74, naming both counts |

The two trees are siblings, each its own root, so neither run reaches the other's rows.

## `index-words/`: the indexes' word cap outside their rosters

```
node scripts/check-index-rows.mjs scripts/fixtures/index-words --today 2026-12-11
```

Expect **exit 1 and exactly one index over the word cap**:
`docs/plans/README.md -> 2001 words outside its roster, over the index cap of 2000`. The tree
holds the two capped paths: `docs/plans/README.md` at 2,001 words and no roster, and
`docs/adrs/README.md` at exactly 2,000 outside a one-row roster region of about 40 more (not
reported: the cap is inclusive and the region's lines, markers included, are not counted). With
a date before 2026-12-11 the same line is printed as a warning and the run exits 0.

## `test-tiers/`: for `check-test-tiers.mjs`

```
node scripts/check-test-tiers.mjs scripts/fixtures/test-tiers
```

Expect **exit 1 and exactly eight findings**, then the count line `8 finding(s) across 9 test
binaries` (seven test files, the `still` example and the `app` binary). The tree is two packages (`gfx`, `app`) and a `.config/nextest.toml` whose tiers select GPU binaries by
`binary(/^gpu_/)` and keep readings out of soak and full by `test(/(^|::)reading::/)`:

| Case | Seeded as | Expected |
|------|-----------|----------|
| a GPU test file without the prefix | `apps/app/tests/missing.rs` opens `wgpu::Instance` and calls `request_adapter` | `apps/app/tests/missing.rs -> opens a GPU device but its test binary \`app::missing\` lacks the gpu_ prefix: ...` |
| a file that reaches a device only through `support` | `apps/app/tests/via_support.rs` declares `mod support;`, whose `mod.rs` names `software_device` | `apps/app/tests/via_support.rs -> opens a GPU device but ...` |
| an example marked `test = true` whose test module opens a device | `apps/app/examples/still.rs` | `apps/app/examples/still.rs -> its tests open a GPU device but the example \`app::example/still\` lacks the gpu_ prefix: ...` |
| a binary's module whose test module opens a device | `apps/app/src/draw.rs`, declared by `src/main.rs` | `apps/app/src/draw.rs -> its tests open a GPU device inside the binary \`app::bin/app\`, which cannot carry the gpu_ prefix: ...` |
| a profile that drifted | `[profile.ci-windows]`'s default-filter is `all()` | `.config/nextest.toml -> [profile.ci-windows] does not have default-filter 'not binary(/^gpu_/)'` |
| a named test no source declares | the quick override's filter names `test(=old::gone_one)` beside `test(=slow_one)`, which `cpu.rs` declares | `.config/nextest.toml -> names the test \`old::gone_one\`, which no tracked source declares: ...` |
| an `#[ignore]` neither soak nor a reading | `apps/app/tests/cpu.rs`'s `stray`, `#[ignore = "slow"]` | `apps/app/tests/cpu.rs:12 -> an #[ignore] that is neither "soak", "sole: <mechanism>" nor inside \`mod reading\`: ...` |
| a file over the env-name cap | `apps/app/tests/env_five.rs` names five distinct `SVET_*` literals through a wrapper `env`, the first twice | `apps/app/tests/env_five.rs -> names 5 SVET_* environment variables, over the cap of 4: ... (SVET_FIVE, SVET_FOUR, SVET_ONE, SVET_THREE, SVET_TWO)` |
| a sole mark naming its mechanism | `cpu.rs`'s `only_one` (`#[ignore = "sole: the fixture's one mechanism"]`) | not reported |
| a soak mark, and readings | `cpu.rs`'s `slow_one` (`#[ignore = "soak"]`) and its `mod reading`, one test with a reason and one bare, braces inside a string between them; `#[ignore]` in a block comment | not reported |
| a binary or example that opens a device outside its tests | `src/main.rs`'s and `still.rs`'s `main`, `examples/plain.rs` (no `test = true`) | not reported; only `#[cfg(test)]` items are read there |
| `--headless` in a binary's own test module, nothing spawned | `src/main.rs`'s `parses` | not reported; there it counts only beside `Command::new` |
| a GPU file with the prefix | `apps/app/tests/gpu_golden.rs`, `crates/gfx/tests/gpu_draw.rs` | not reported |
| a file at the env-name cap | `apps/app/tests/env_four.rs`: four distinct names, one twice, a fifth in a comment; `env_five.rs`'s comment names a sixth | not reported; a literal is counted once and comments are stripped |
| a CPU-only file | `apps/app/tests/cpu.rs` names every entry point in comments only, and a local `device` | not reported; comments are stripped before matching |

The other profiles are green here (`quick` and `gpu` are the prefix filter and its negation,
`gate` has none, `soak` and `full` leave out `reading::`), so the eight lines above are the whole
output.

## `test-clocks/`: for `check-test-clocks.mjs`

```
node scripts/check-test-clocks.mjs scripts/fixtures/test-clocks
node scripts/check-test-clocks.mjs --self-test    # expects exit 0, 13 of 13
```

Expect **exit 1 and exactly nine findings**, then the count line `9 finding(s) across 6 files
of test code`. The tree is one crate, `crates/seeded`, and its own `scripts/test-clocks-allow.txt`
(one live row, one stale):

| Case | Seeded as | Expected |
|------|-----------|----------|
| rule 1, a sleep | `tests/seeded.rs`'s `paced_by_a_sleep` | ``crates/seeded/tests/seeded.rs:14 -> rule 1: `sleep` in `paced_by_a_sleep`: ...`` |
| rule 2, a duration against a constant | `seeded.rs`'s `bound_by_a_constant`, `t.elapsed() < LIMIT` | `crates/seeded/tests/seeded.rs:21 -> rule 2: ...` |
| rule 2 through a bound name | `seeded.rs`'s `bound_through_a_name`, `let ms = ..elapsed()..; ms < 1000.0` | `crates/seeded/tests/seeded.rs:27 -> rule 2: ...` |
| rule 2 through a clock function, an `if` that panics | `src/lib.rs`'s `#[cfg(test)]` module, `seconds_since(t) > 2.0` | `crates/seeded/src/lib.rs:30 -> rule 2: ...` |
| rule 3 | `tests/threaded.rs`, `set_bake_thread(.., true)` and no `wait_bake_step` | `crates/seeded/tests/threaded.rs:9 -> rule 3: ...` |
| rule 4 | `tests/timed.rs`'s `timed_device`, in a file that calls `.step(` | `crates/seeded/tests/timed.rs:9 -> rule 4: ...` |
| a stale allow-list row | `scripts/test-clocks-allow.txt` line 5, `removed_long_ago` | `scripts/test-clocks-allow.txt:5 -> a row whose site is gone: ...` |
| an allow-listed site | `seeded.rs`'s `the_claims_own_delay` | not reported |
| rule 1 in a soak test | `seeded.rs`'s `a_long_series`, marked `#[ignore = "soak"]` | ``crates/seeded/tests/seeded.rs:56 -> rule 1: `sleep` in `a_long_series`: ...`` |
| rule 1 in a helper only a soak test calls | `seeded.rs`'s `paced_helper` | ``crates/seeded/tests/seeded.rs:60 -> rule 1: `yield_now` in `paced_helper`: ...`` |
| a reading | `seeded.rs`'s and `timed.rs`'s `mod reading` | not reported |
| tokens in comments and strings | `seeded.rs`'s module doc and `tokens_in_strings` | not reported |
| a duration against zero or a value | `seeded.rs`'s `compared_with_zero_or_a_value` | not reported |
| production code | `src/lib.rs`'s `back_off` and `late` | not reported; only test code is read |
| the blocking wait in a declared module | `tests/waited.rs`, whose `mod support;` names `wait_bake_step` | not reported |

`--self-test` asserts the nine lines (file, line, rule, token and function), nothing beyond
them, one of the two rows used, and a floor on the repository: at least 100 files of test code
scanned and at least 5 allow-list rows matching a site, which a dead detector takes to zero.

## `determinism/`: for `check-determinism.mjs`

```
node scripts/check-determinism.mjs scripts/fixtures/determinism
node --test scripts/check-determinism.test.mjs
```

Expect **exit 1 and exactly five findings**, then the count line `5 finding(s) across 5 files`.
The tree is laid out like the repository's deterministic crates:

| Case | Seeded as | Expected |
|------|-----------|----------|
| a spawn with no marker | `crates/svet-world/src/edit.rs` line 9, `std::thread::spawn` | ``crates/svet-world/src/edit.rs:9 -> a thread spawn `thread::spawn` without the determinism marker`` |
| an environment read | `edit.rs` line 14, `std::env::var` | ``crates/svet-world/src/edit.rs:14 -> an environment read `std::env` `` |
| a float in an edit-path file | `edit.rs` line 19, `as f32` | ``crates/svet-world/src/edit.rs:19 -> floating point `f32` `` |
| tokens in a comment and a string, a tuple index `p.0.1`, a range `0..2`, a hex `0x1e3`, `env!` | `edit.rs` | not reported |
| a spawn carrying the marker, whose test exists | `src/store.rs`, citing `tests/gen.rs::thread_count_does_not_change_the_hash` | not reported |
| floats in an exempt file | `src/material.rs` | not reported |
| a float in `svet-net` | `crates/svet-net/src/lib.rs` line 4, `as f32` | ``crates/svet-net/src/lib.rs:4 -> floating point `f32` `` |
| a `.keys()` over a `RandomState` map | `crates/svet-world/src/stream.rs` line 15, `self.chunks.keys()` | ``crates/svet-world/src/stream.rs:15 -> `.keys()` over `chunks`, a RandomState map or set: its order differs per process`` |
| the same map's keys collected then sorted, its values counted, a drain under the `determinism: hash order not read` marker, a set on a fixed hasher, a local `Vec` shadowing the field's name | `stream.rs` | not reported |

The test file asserts the five lines and nothing beyond them, the exit status 1, the repository's scan clean over
at least 60 files, and, in throwaway git trees, the forms the fixture keeps silent on: a marker
naming a test that is gone, a `thread::Builder` chain, `rayon`, `env::args` after `use std::env`,
the float literals `1e3`, `2f64` and `1_000.25` against `isqrt`, `p.0.1`, `0x1e3` and `7u32`,
and `RandomState` chains through a `type` alias under a lock, a local `HashMap::new()` and an
explicit `RandomState` parameter against a map on a fixed hasher.

## `file-size/`: for `check-file-size.mjs`

```
node scripts/check-file-size.mjs scripts/fixtures/file-size
```

Expect **exit 1 and exactly three findings**, then the count line `3 file(s) over their cap`. The
tree is one crate, `crates/seeded`, whose files are a seed comment padded to the line counts named:

| Case | Seeded as | Expected |
|------|-----------|----------|
| a source file over the source cap | `src/over.rs`, 1201 lines | `crates/seeded/src/over.rs -> 1201 lines, over the source cap of 1200` |
| a test file over the test cap | `tests/over.rs`, 2001 lines | `crates/seeded/tests/over.rs -> 2001 lines, over the test cap of 2000` |
| a `tests/support/` file over the test cap | `tests/support/mod.rs`, 2001 lines | `crates/seeded/tests/support/mod.rs -> 2001 lines, over the test cap of 2000` |
| a file exactly at the cap | `src/at_cap.rs`, 1200 lines | not reported; the cap is inclusive |

## `test-times/`: for `test-times.mjs`

```
node scripts/test-times.mjs scripts/fixtures/test-times/seeded.log
```

Expect **exit 1 and exactly one test over the line**, printed as
`12.0 flythrough::gpu_castle_golden castle_gate_golden -> over the 10 s line: ...`. The seeded
log is a nextest `--status-level pass` run of four tests: one CPU test at 0.012 s, one at 9.950 s
under the line, one at exactly 10.000 s (on the line, not over it) and the one at 12.000 s. With
`--over 60`, CI's line, it exits 0.

## `profile-top/`: for `profile-top.mjs`

```
node scripts/profile-top.mjs scripts/fixtures/profile-top/base
node scripts/profile-top.mjs scripts/fixtures/profile-top/base --against scripts/fixtures/profile-top/halved
```

Two profiler dumps' `tree.txt`, written by the fly-through's own tree writer: the test
`the_tree_and_scopes_top_read_one_aggregate_of_a_fixed_frame_set` and its `halved` twin in
`apps/flythrough/tests/profiler.rs` compare the trees they write against these files byte for
byte, so a change to the format fails there first. `base`: 100 frames of `frame` holding
`encode` (2.0 ms) and `sync` (1.0 ms, 20 ms on frames 50 and 51, so its self p99 reads 20.000). Expect exit 0 with
`[main] frame / encode` first at self p50 2.000 and `[main] frame / sync` second; `halved` has
`sync` at 0.5 ms (10 ms on frames 50 and 51), and `--against` it prints `sync` first at `-0.500`.
`node --test scripts/profile-top.test.mjs` asserts both, with the exact lines.

## `runner-keys/`: for `rehearse-window.mjs --keys-only`

```
node scripts/rehearse-window.mjs --keys-only --runner scripts/fixtures/runner-keys/session.sh
```

Expect **exit 1 and exactly four loud lines**, for runs 3 to 6: no `keys:` line, `[Q]` that no
row binds, `[G]` unavailable without `--level`, and a `keys:` line with no bracketed key. Runs 1,
2 (`keys: none`) and 7 (`[G]` with `--level 1`, `[left click]`, `[3]` of the belt's `1-9`) pass.
`flythrough` is a stand-in shell script (on Windows the check runs it through `bash`) that prints a
few rows of the real `--keys` table in its columns, and
`lib.sh` is the list mode of the harness's live-runner lib, which CI cannot read.
`node --test scripts/rehearse-window.test.mjs` asserts the exact output.

## No tree: `test-changed.mjs`

`node --test scripts/test-changed.test.mjs` reads the workspace's own `cargo metadata --no-deps`
rather than a fixture tree, since the package graph is what it checks: a change to
`crates/svet-sim/src/body.rs` resolves to `-p flythrough -p svet-sim -p svet-tester` for the tests
and for `--clippy`, a root manifest change to `--workspace`, a docs and scripts change to
nothing, and `--binaries gpu_exposure` to the two packages that own a binary of that name.

## `plan-size/`: for `check-plan-size.mjs`

```
node scripts/check-plan-size.mjs scripts/fixtures/plan-size --today 2026-12-10
node scripts/check-plan-size.mjs scripts/fixtures/plan-size --today 2026-12-11
```

Before the fail date (2026-12-11) expect **exit 1 and exactly two findings**, the count line
`2 finding(s) across 4 plan(s)`, and three warnings; from that date the plan and status caps turn
into findings, **four** in all, and the What warning stays a warning:

| Case | Seeded as | Expected |
|------|-----------|----------|
| an Implementation log over the cap | `0099-seeded-log-dump.md`: a 140-bullet readings table under the log | `docs/plans/0099-seeded-log-dump.md -> Implementation log is N lines, cap 150: ...` |
| resume notes in the plan body | `0099-seeded-log-dump.md`: a `### Resume notes (...)` heading inside the log | `docs/plans/0099-seeded-log-dump.md:<line> -> resume notes in the plan body: ...` |
| a short log that names resume notes in prose | `0098-seeded-within-cap.md`: "Resume notes" in a bullet, never a heading | not reported |
| an active plan over 800 lines | `0097-seeded-long-active-plan.md`, 801 lines | `... -> 801 lines, over the active plan cap of 800: ...`, a warning before the date |
| a status line over 40 words | `0097`: 30 words, 11 on a `> ` continuation, then a `> **Source:**` field not counted | `...:3 -> status line is 41 words, cap 40: ...`, a warning before the date |
| a What over 60 words | `0097` Phase 1: a `- **What:**` bullet of 40 words and a continuation of 21, ended by the next bullet | `... -> 1 What paragraph(s) over 60 words, at line (words) 11 (61): ...`, always a warning |
| a What of exactly 60 words | `0097` Phase 2, a `**What:**` paragraph | not reported; the cap is inclusive |
| a closed plan over every cap | `done/0096-seeded-long-closed-plan.md`, 900 lines, a long status and What | not reported; only active plans are measured whole |
| a plan numbered before 0055 | none seeded; the repository's own plans up to 0054 are the case | its log not scanned; its readings stay inline |

`node --test scripts/check-plan-size.test.mjs` asserts both dates' findings and warnings exactly.

## `budgets/`: for `check-budgets.mjs`

```
node scripts/check-budgets.mjs scripts/fixtures/budgets
```

Expect **exit 1 and exactly four findings**, then the count line `4 budget finding(s)`. The tree
holds the counted sources at the repository's paths and its own `scripts/budgets.json`:

| Case | Seeded as | Expected |
|------|-----------|----------|
| a count over its cap | five flags (`--one`, `--two` with the alias `--deux`, `--three` with its names on the next line, `--four` and `--five` through two functions' `NAMES` consts in one file) against a cap of 3 | `flythrough flags -> 5, over its cap of 3` |
| a count with no budget | three `RenderSettings::FIELDS` rows, no `render settings rows` budget | `render settings rows -> 3, no budget in scripts/budgets.json: add one` |
| a raise without its note | `AutoExposure fields` at base 1, cap 2, no `raised` | `AutoExposure fields -> cap 2 over its base 1 without a "raised": ... note` |
| a budget for nothing | `WGSL code lines`, a line cap the gate no longer counts | `WGSL code lines -> budget for nothing the gate counts: remove it` |
| a raise with its note | `Lighting fields` at base 2, cap 3, `raised` dated with a reason and a name; three fields, one private and one `pub(crate)` | not reported |
| rows that are not flags | a refused row, a row inside `#[cfg(test)]`, a row in `cli/tests.rs` | not counted |
| a count at its cap | `Lighting fields`, three against its raised cap of 3 | not reported |

`node --test scripts/check-budgets.test.mjs` asserts every count and finding, and floors on the
repository's own counts.

## `images/`: for `check-images.mjs`

```
node scripts/check-images.mjs scripts/fixtures/images
```

Expect **exit 1 and exactly five findings**, one per line, then the count line `5 finding(s)`.
The tree is a `README.md`, a `docs/page.md` and a `docs/images/` with a `shots.json` of five
entries (one a draft), one frozen file, and a top-level `readme_cap_bytes` of 2000, lowered from
the 5 000 000 bytes the repository's README is held to so that the total is crossed by small
files. The images are runs of zero bytes, not pictures: the gate reads names and sizes only.

| Case | Seeded as | Expected |
|------|-----------|----------|
| an image reference with empty alt text | `docs/page.md` line 5, `![](images/big.webp)` | `docs/page.md:5 -> image images/big.webp has empty alt text` |
| an image not in the manifest | `docs/images/stray.png`, 100 bytes | `docs/images/stray.png -> an image the manifest neither names nor freezes` |
| a still over the still cap | `docs/images/big.webp`, 301 000 bytes (zeros; a few hundred bytes as a git object) | `docs/images/big.webp -> 301000 bytes, over the still cap of 300000` |
| an entry no markdown references | `orphan` -> `orphan.webp`, 100 bytes | `docs/images/orphan.webp -> entry orphan: no markdown references it` |
| the README's images over the total cap | `README.md` shows `hero.webp` (markdown) and `loop.webp` (`<img>`), 1200 bytes each | `README.md -> its 2 image(s) total 2400 bytes, over the cap of 2000` |
| an unjudged entry | `loop` carries `"unjudged"` | not reported; printed on the `unjudged:` line before the findings |
| a draft entry | `soon` -> `soon.webp`, `"draft": true`, no file and no reference | not reported; counted as the one draft |
| a frozen file no markdown references | `old.png` under `frozen` | not reported |
| a reference inside a fence or a code span | `docs/page.md`: `![](images/orphan.webp)` twice | not reported, and `orphan` stays unreferenced |
| an `<img>` with alt text | `README.md` line 7 | not reported, and counted in the README total |

`node scripts/check-images.mjs --self-test` asserts these five lines in this order, the one
draft and the one unjudged entry (`loop`), and that the repository itself reports nothing; CI runs it beside the plain gate.

## `doc-links/`: for `check-doc-links.mjs`

```
node scripts/check-doc-links.mjs scripts/fixtures/doc-links
```

Expect **exit 1 and exactly two broken links**, both fragments, after the count line
`check-doc-links: 2 broken relative link(s):`:

| Case in `page.md` | Expected |
|-------------------|----------|
| a cross-file fragment whose heading left (line 6) | `page.md:6 -> backlog.md#gone (no heading or anchor #gone in backlog.md)` |
| a same-file fragment with no heading (line 14) | `page.md:14 -> #nowhere (no heading or anchor #nowhere in page.md)` |
| a cross-file fragment whose heading is there | not reported |
| a heading with a code span, a colon, a comma and brackets | not reported; the slug drops them: `#--still-at-a-still-at-frame-n-v2` |
| the second of two headings with one text | not reported as `#notes-1` |
| an HTML anchor `<a id="pinned">` | not reported |
| a fragment in other letter case | not reported; fragments compare lowercased |
| a fragment on a file that is not markdown (`notes.txt#L2`) | not reported; only markdown targets are read for headings |
| a fragment inside a code span | not reported |
| a same-file fragment whose heading is there (`#page-seeded`) | not reported |

`backlog.md` also holds `## A heading in a fence` inside a fenced block; no link names it, and it
is not a heading the gate collects.

## `surface/`: for `check-surface.mjs`

Three trees, each a root with its own `surface-pins.json` (the repository's pins live in the
script); `node scripts/check-surface.mjs --self-test` asserts all three and a clean repository.

| Tree | Command | Expected |
|------|---------|----------|
| `one-more/` | `node scripts/check-surface.mjs scripts/fixtures/surface/one-more` | exit 1, exactly `svet-sim: +Extra`: one name over the pin, named |
| `shared/` | `node scripts/check-surface.mjs scripts/fixtures/surface/shared` | exit 1, exactly `shared root name Foo: svet-world, svet-entity`; the `glam` both re-export is exempt |
| `clean/` | `node scripts/check-surface.mjs scripts/fixtures/surface/clean` | exit 0 |

`clean/` is the silent half: its `svet-world` root holds every item the reader leaves out (a
`#[cfg(doctest)]`, a `#[cfg(feature)]` and a `#[doc(hidden)]` item, `pub(crate)`, an inline
module's indented body, a macro without `#[macro_export]`) and every form it reads (an `as`
rename, a `self` leaf, a nested group, a `const fn`, an exported macro). A reader that counted an
excluded item shows it as a `+` line; one that dropped a read form, as a `-` line. Its `Input`,
shared by `svet-app` and `svet-audio`, is on the tree's allow-list, so it is silent too.

## `spelling/`: for `check-spelling.mjs` and its `--public`

Ten trees, each a root holding one seeded source; `node scripts/check-spelling.mjs
--self-test` asserts the five `--public` trees, the five wide trees and `allowed/` with no flag,
and a clean repository under the wide check.

| Tree | Command | Expected |
|------|---------|----------|
| `public-struct/` | `node scripts/check-spelling.mjs --public scripts/fixtures/spelling/public-struct` | exit 1, exactly `crates/seeded/src/lib.rs:6 -> FooColour: colour -> color` |
| `public-field/` | `node scripts/check-spelling.mjs --public scripts/fixtures/spelling/public-field` | exit 1, exactly `crates/seeded/src/lib.rs:7 -> centre: centre -> center` |
| `public-variant/` | `node scripts/check-spelling.mjs --public scripts/fixtures/spelling/public-variant` | exit 1, exactly `crates/seeded/src/lib.rs:8 -> Grey: grey -> gray` |
| `public-fn/` | `node scripts/check-spelling.mjs --public scripts/fixtures/spelling/public-fn` | exit 1, exactly `crates/seeded/src/lib.rs:6 -> colonise: colonise -> colonize` |
| `allowed/` | `node scripts/check-spelling.mjs --public scripts/fixtures/spelling/allowed` | exit 0: its `Neighbourhood` (a whole identifier) and `armour` (one word) are rows of the tree's own `spelling-allow.txt` |

The silences sit beside each seed: a British word in a comment and in a string, a `pub(crate)`
and a private struct, private fields and a local, a private enum's variant and a variant's doc
comment. A reader that started reading prose or a private name shows it as an extra line.

The wide check (no flag) reads every identifier token and the machine-like string literals:

| Tree | Command | Expected |
|------|---------|----------|
| `wide-local/` | `node scripts/check-spelling.mjs scripts/fixtures/spelling/wide-local` | exit 1, exactly `crates/seeded/src/lib.rs:5 -> colour_sum: colour -> color` |
| `wide-wgsl/` | `node scripts/check-spelling.mjs scripts/fixtures/spelling/wide-wgsl` | exit 1, exactly `crates/seeded/src/shaders/seeded.wgsl:4 -> GREY_LEVEL: grey -> gray` |
| `wide-flag/` | `node scripts/check-spelling.mjs scripts/fixtures/spelling/wide-flag` | exit 1, exactly `apps/seeded/src/main.rs:6 -> "--colour-x": colour -> color` |
| `wide-type/` | `node scripts/check-spelling.mjs scripts/fixtures/spelling/wide-type` | exit 1, exactly `crates/seeded/src/lib.rs:5 -> Spatialiser: spatialiser -> spatializer` |
| `wide-prose/` | `node scripts/check-spelling.mjs scripts/fixtures/spelling/wide-prose` | exit 0: `colour`, `centre` and `grey` only in comments, a rustdoc line and a sentence string |

Each wide tree's silences are a comment, a block comment and a sentence string beside the seed.

## `ci-cheap/`: for `ci-cheap.mjs`

```
node scripts/ci-cheap.mjs scripts/fixtures/ci-cheap
```

Expect **exit 1**, four step lines and the summary `3/4 cheap steps passed ...; 6 skipped`. The
seeded `.github/workflows/ci.yml` holds:

| Step | Seeded as | Expected |
|------|-----------|----------|
| `Passes` | `node scripts/pass.mjs` | `ok` |
| `Fails` | `node scripts/fail.mjs`, exit 3 | `FAIL`, then `exit 3` and its one output line |
| `Reads its env` | the workflow's and the step's `env:`, one an `${{ runner.os ... }}` expression | `ok` only when all three values arrive |
| `Script tests` | `node --test "scripts/*.test.mjs"` over `ok.test.mjs` | `ok` |
| `Another OS only`, `A manual run only` | an `if:` for no runner, and one it cannot read | skipped, each failing if run |
| `Gate tier`, `cargo nextest`, `cargo fmt` | a multi-line `run:` and two cargo commands | skipped, not cheap |

`scripts/ci-cheap.test.mjs` asserts the picks, the reasons and the printed lines.

## `--self-test`: the counts are asserted, not printed

```
node scripts/check-index-rows.mjs --self-test    # expects exit 0, 12 of 12
```

Exit 0 from the green tree and from the repository is not on its own an assertion: a detector whose
row regexes stopped matching reports `0 rows, 0 over cap` and exits 0 from both. The self-test
asserts the green tree's exact 3 regions and 4 rows with nothing reported; the red tree's exact 4
regions, 8 rows, 1 over cap and 2 misshaped, with the over-cap line equal to the one above and each
shape report in its printed form; and a floor of 5 rows in each of `docs/adrs/README.md` and
`docs/plans/README.md` and 15 across the repository, which a dead detector takes to zero. It also
reads `index-words/` on each side of the word cap's fail date (above) and asserts both of the
repository's indexes are measured for words.
