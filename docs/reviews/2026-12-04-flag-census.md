# Flag census, 2026-12-04: who uses each fly-through flag

> **Written:** 2026-12-04, on main at `56022a4a`, in the `chore-growth-gates` worktree.
> **Asked for by the owner:** answer 6 (a) of the
> [process review](2026-12-04-overcomplication-process.md): a flag census now, the removal
> chore after Plan 0129.
> **What this is:** a reading. No flag is removed here; the candidates at the end are the
> removal chore's input, and each is the owner's pick.

## How it was read

- **The flags:** every `Flag::switch`, `Flag::value` and `Flag::optional` row under
  `apps/flythrough/src/`, the `#[cfg(test)]` items and `tests.rs` files left out, refused
  (removed) rows not counted, one flag per row (an alias is the same flag). That is the count
  `scripts/check-budgets.mjs` caps: **212**. The process review's 247 counted every distinct
  `"--flag"` literal; the 35 more are 17 refused names, one alias and 17 others in test tables,
  messages and refusals.
- **The users:** each flag (and its aliases) as a whole word in:
  - the tracked tree, sorted into the tester launcher and `dist/`; the user docs (README,
    `development.md`, `profiling.md`, `consumer-guide.md`, `entities.md`); tests (`tests/`
    directories and `*tests.rs` files outside the flag table's own parse tests); CI workflows;
    `scripts/`; `docs/images/shots.json`; examples; plans; and records (CHANGELOG, nfr,
    backlog, reviews, ADRs, roadmap);
  - the runner files (`.sh`, `.py`, `.mjs`, `.json`, under 2 MB) of the live archives
    (`~/Work/svet-live-archive/*/`, from 2026-11-21 on), the main checkout's `live/`, and the
    other lane worktrees' `live/`. A runner's date is its file's modification time.
- **The adding plan:** the oldest commit whose diff adds the quoted flag
  (`git log -S` over `apps/flythrough/src` and `examples`). Its plan comes from the subject,
  the body, or the commit's SHA in a plan's Implementation log. The `--color-*` flags were
  traced through their `--colour-*` names from before the 2026-12-03 spelling rename.
- **Not counted as use:** the definition, the flag table's parse tests, `docs/flythrough.md`
  (it lists every flag), mentions in other fly-through source (banners, errors), plans and
  records.

**Caveats.** `--profile`, `--bench` and `--path` share names with cargo's flags, so their runner
counts are high. A flag built from pieces in a runner (`--key-$x`) is missed. A "dead" flag
means nobody passes the flag; the setting behind it can still be reached through a named
profile, the menu or a test that fills `Args` directly. Runner files show which flags were
passed, not whether the run was read.

## Headline

| Class | Flags | What puts a flag here |
|-------|------:|-----------------------|
| Shipped or user-facing | 37 | the tester launcher passes it (7), or a user doc names it (30) |
| Reading rig, a committed user | 99 | a test (81), a script (27), an example (23), `shots.json` (6) or CI (2) passes it; 50 are passed only by tests |
| Reading rig, runners only | 56 | only live runner scripts pass it: 21 since 2026-11-27, 35 last before |
| Dead | 20 | nothing passes it |
| **Total** | **212** | 209 added by plans now closed, 2 by active plans (0115, 0116), 1 by a chore (`--lamp-kelvin`, 2026-12-02) |

The plans that added the most: 0032 (12), 0020 (10), 0086 (10), 0059 (9), 0112 (9), 0024 (8),
0096 (8). Nine of the dead flags set a `RenderSettings::FIELDS` row (`--sky-rays`,
`--young-filter`, `--light-cap`, `--sky-history`, `--key-history`, `--key-cap`,
`--sky-down-skip`, `--dig-hold`, `--landing-fade`) and two set an `AutoExposure` field
(`--sky-anchor-share`, `--sky-anchor-lift`): if the removal goes past the flag to the setting,
the [engine review](2026-12-04-overcomplication-engine.md) is where that is weighed.

## Dead: nothing passes it (20)

| Flag | Added by | What it sets |
|---|---|---|
| `--sky-rays` | Plan 0032 | cosine-weighted sky rays a lighting pixel casts where no baked sky visibility is fresh, ... |
| `--bench-at` | Plan 0059 | a bench input at each of these frames |
| `--young-filter` | Plan 0062 | the a-trous weights at a pixel younger than 4 frames: all, or plane and normal only ... |
| `--light-cap` | Plan 0069 | slots of the list of lights shaded, the headlamp's included, 1 to 16 [the profile's] |
| `--loading-fade` | Plan 0075 | fade the loading frame out over the first world frames; 0 cuts [250] |
| `--vox-clear` | Plan 0083 | carve --vox's box (and 1 m on its sides and above) to air before placing it [on] |
| `--structures-dir` | Plan 0083 | the structures library: every DIR/<name>/<name>.vox is a belt item, its palette rows in ... |
| `--sky-history` | Plan 0086 | frames the sky rays' running mean holds at most, 1 to 1024 [64] |
| `--key-history` | Plan 0086 | frames the key light's visibility mean holds at most, 1 to 1024 [256] |
| `--sky-anchor-share` | Plan 0094 | the share of the metered view that is sky (0 to 1) at and over which the sky anchor ... |
| `--key-cap` | Plan 0096 | the key light's shadow ray's length in voxels, past which a face counts lit (a slow ... |
| `--sky-down-skip` | Plan 0096 | no sky ray from a face whose normal points down: its sky visibility reads 0 (a slow ... |
| `--light-hooks` | Plan 0096 | the light passes' reading hooks (a reading lever): keyoff (no key light ray), skyalways ... |
| `--light-samples` | Plan 0096 | the mirror's light-sample buffer in samples, 1024 to 1048576 (a reading lever: a smaller ... |
| `--sky-anchor-lift` | Plan 0097 | by day, where the sky anchor releases (no sky in view, little over the floor), the auto ... |
| `--dig-hold` | Plan 0098 | what a dig shows until its re-bake lands, with no light history: on, the store holds ... |
| `--landing-fade` | Plan 0098 | a landing block's sky visibilities ride the store's fade with its light; off, they ... |
| `--queue-rule-audit` | Plan 0101 | the zero rule writes no record; compare each job it would answer with its record (a ... |
| `--color-drift-amount` | Plan 0112 | the drift's brightness amount on every preset row, 0 to 1: the factor 1 + A n, n the ... |
| `--vines` | Plan 0115 (active) | vines hung under the lips of the outdoor hills and their trees: the hills stream through ... |


## Reading rig, runners only, last passed before 2026-11-27 (35)

The ten audio flags of Plan 0020 and Plan 0006's `--audio-debug` are the owner's headphone
rig; their last runner is from the 2026-11-12 batch in the main checkout's `live/`.

| Flag | Added by | Last runner | What it sets |
|---|---|---|---|
| `--sync-budget` | Plan 0002 | 2026-11-12 | the mirror's upload bytes a frame |
| `--autopilot` | Plan 0002 | 2026-11-14 | dig, fly 300 m out and back, print the streaming readings |
| `--walk` | Plan 0004 | 2026-11-12 | start in walk mode (on a bounded world) |
| `--audio-debug` | Plan 0006 | 2026-11-12 | --audio plus the callback's readings and a recording |
| `--vault` | Plan 0008 | 2026-11-12 | the 16-voxel vault room 10 m ahead of the spawn |
| `--room-line` | Plan 0020 | 2026-11-12 | print the room line whenever a fan completes |
| `--absorption` | Plan 0020 | 2026-11-12 | the cave row's absorption per metre, 0 to 1 |
| `--mic` | Plan 0020 | 2026-11-12 | play the input device at the listener (implies --audio) |
| `--echo-db` | Plan 0020 | 2026-11-12 | the echoes' trim |
| `--tail-db` | Plan 0020 | 2026-11-12 | the tail's trim |
| `--predelay-ms` | Plan 0020 | 2026-11-12 | the tail's pre-delay |
| `--tail-glide` | Plan 0020 | 2026-11-12 | the tail's lines glide instead of handing over |
| `--flat-mix` | Plan 0020 | 2026-11-12 | both room curves flat at 0 dB |
| `--direct-delay` | Plan 0020 | 2026-11-12 | the direct path's propagation delay |
| `--emissive-ore` | Plan 0024 | 2026-11-12 | the ore glows and lights the cave |
| `--cutaway` | Plan 0025 | 2026-11-12 | the cutaway view's start state |
| `--pad` | Plan 0026 | 2026-11-12 | read a gamepad in a window |
| `--probe-rays` | Plan 0029 | 2026-11-12 | rays each updated probe traces, 1 to 64 |
| `--probe-slices` | Plan 0029 | 2026-11-12 | the probes refreshed a frame, one in N (8, 16 or 32) |
| `--face-mix` | Plan 0039 | 2026-11-12 | the preset's face mix, 0 to 0.5 |
| `--adaptation` | Plan 0040 | 2026-11-12 | the auto exposure's preset |
| `--adapt` | Plan 0040 | 2026-11-12 | the preset's time constants and cone floor |
| `--thin-rig` | Plan 0054 | 2026-11-12 | the bounded thin-feature scene |
| `--seam-rig` | Plan 0054 | 2026-11-12 | the bounded seam scene |
| `--crisp` | Plan 0054 | 2026-11-12 | the table rows marked crisp |
| `--atrous-iterations` | Plan 0058 | 2026-11-13 | the a-trous iterations a frame runs while the filter is on (the menu steps them) |
| `--lights-bounce` | Plan 0058 | 2026-11-13 | the --lights ring's lights feed the lamp's bounce channel (off) |
| `--edit-ms` | Plan 0059 | 2026-11-12 | the slice's growth while a dig waits, 0 to 100 ms |
| `--dig-reach` | Plan 0059 | 2026-11-12 | a dig re-bakes the chunks within the light radius |
| `--exposure-rate` | Plan 0094 | 2026-11-20 | the most the auto exposure moves toward its target a second, 0 to 64, 0 for no cap (a ... |
| `--day-cycle` | Plan 0095 | 2026-11-21 | start with the day cycle running, as End does in the window (a reading lever for the key ... |
| `--pre-roll-drain` | Plan 0095 | 2026-11-26 | from the first frame hold the camera and bake at 40 ms a frame until the queue is idle ... |
| `--key-far-mix` | Plan 0095 | 2026-11-21 | inside the far normal's band under --key-far baked or column: the ray's mean blended to ... |
| `--bake-depth` | Plan 0099 | 2026-11-26 | the bake thread's submits in flight, 1 to 8 |
| `--bake-slots` | Plan 0099 | 2026-11-26 | the bake thread's table slots, 16 to 64 |

## Reading rig, runners only, passed since 2026-11-27 (21)

Live levers of recent plans. Not candidates yet: each is a candidate once its plan's window
has picked.

| Flag | Added by | Last runner |
|---|---|---|
| `--lamp-kelvin` | chore 2026-12-02 | 2026-12-03 |
| `--castle-out` | Plan 0042 | 2026-12-04 |
| `--materials` | Plan 0083 | 2026-12-03 |
| `--column-wait` | Plan 0086 | 2026-11-27 |
| `--exposure-max` | Plan 0086 | 2026-12-02 |
| `--sky-anchor-floor` | Plan 0097 | 2026-12-03 |
| `--exposure-highlight` | Plan 0097 | 2026-12-02 |
| `--light-history` | Plan 0098 | 2026-12-04 |
| `--source-fade` | Plan 0098 | 2026-12-04 |
| `--dig-estimate` | Plan 0105 | 2026-11-27 |
| `--mirror-pack` | Plan 0107 | 2026-11-27 |
| `--pipeline-threads` | Plan 0108 | 2026-11-27 |
| `--apply-mib` | Plan 0111 | 2026-11-28 |
| `--tree-form` | Plan 0116 (active) | 2026-12-04 |
| `--exposure-highlight-pull` | Plan 0119 | 2026-12-02 |
| `--bloom` | Plan 0119 | 2026-12-02 |
| `--bloom-threshold` | Plan 0119 | 2026-12-02 |
| `--bloom-knee` | Plan 0119 | 2026-12-02 |
| `--bloom-strength` | Plan 0119 | 2026-12-02 |
| `--beacon-lights` | Plan 0126 | 2026-12-03 |
| `--beacon-light-intensity` | Plan 0126 | 2026-12-03 |


## Reading rig with a committed user (99)

Passed by a test, a script, an example, `shots.json` or CI. Removing one means changing that
user first, so none is a candidate here:

`--color-speckle`, `--color-drift`, `--color-drift-cell`, `--color-drift-octave`, `--color-ramp`, `--color-grain`, `--color-grain-px`, `--color-grain-cells`, `--lamp-bounce`, `--shadow-walk`, `--store-read`, `--light-weights`, `--filter`, `--light-floor`, `--light-radius`, `--history`, `--lighting`, `--probe-spacing`, `--check-args`, `--pace`, `--sync-ms`, `--workers`, `--residency`, `--mirror-budget`, `--adapter`, `--save`, `--replay`, `--room`, `--pose`, `--castle`, `--look`, `--far-normal`, `--band-census`, `--view`, `--translucent-layers`, `--internal-scale`, `--sharpen`, `--upscaler`, `--pan`, `--jitter-phases`, `--dither`, `--lamp-toggle`, `--lights`, `--fade-reading`, `--exposure`, `--exposure-comp`, `--metering`, `--bake-slice`, `--bake-budget`, `--coarse`, `--near`, `--full-first`, `--missing-light`, `--reach`, `--bake-ring1-stretch`, `--read-missing`, `--audio`, `--ore-kinds`, `--beacon-share`, `--loading-screen`, `--load-slice`, `--quit-at-loading-frame`, `--pre-roll-stepped`, `--vox-op`, `--library-dir`, `--library`, `--leaf-shadow`, `--sun`, `--day-length`, `--sun-radius`, `--moon-radius`, `--sky`, `--switch-at`, `--switch-to`, `--spawn-hash`, `--pre-roll`, `--woods`, `--leaf-fill`, `--penumbra`, `--key-far`, `--sky-normal`, `--key-cover`, `--sky-bounce`, `--sky-anchor`, `--dump-black`, `--queue-order`, `--queue-weights`, `--queue-withdraw`, `--bake-thread`, `--queue-census`, `--queue-rule-reading`, `--settings`, `--bake-tiers`, `--bake-drain`, `--still-at`, `--still-dir`, `--settled-start`, `--still`, `--mode-text`

## Shipped or user-facing (37)

The tester launcher passes `--lamp`, `--render`, `--path`, `--path-mode`, `--report`,
`--tester` and `--profile`; the user docs name the rest:

`--lamp`, `--entity-light`, `--help`, `--seed`, `--render`, `--frames`, `--bench`, `--dig-at`, `--headless`, `--hud`, `--census`, `--logic`, `--path`, `--path-mode`, `--report`, `--tester`, `--level`, `--shot`, `--glide`, `--castle-shot`, `--entities`, `--entities-walk`, `--model`, `--clip`, `--vox`, `--source`, `--spawn`, `--time`, `--trees`, `--keys`, `--profile`, `--eye`, `--profiler-dump`, `--profiler-freeze-at`, `--profiler-dump-wgpu`, `--profiler-dump-all`, `--profiler-tracy-sampling`

## Candidates for the removal chore

1. **The 20 dead flags**, with their parse tests and their `docs/flythrough.md` rows. Whether
   the setting behind each goes too is a separate question for each (above).
2. **The 35 runner-only flags last passed before 2026-11-27**, by group. The groups are the
   owner's call:
   - audio (`--room-line`, `--absorption`, `--mic`, `--echo-db`, `--tail-db`, `--predelay-ms`,
     `--tail-glide`, `--flat-mix`, `--direct-delay`, `--audio-debug`): the headphone rig;
   - old scenes and modes (`--walk`, `--vault`, `--thin-rig`, `--seam-rig`, `--crisp`,
     `--cutaway`, `--pad`, `--autopilot`, `--emissive-ore`, `--face-mix`);
   - light and bake levers of closed plans (`--probe-rays`, `--probe-slices`,
     `--atrous-iterations`, `--lights-bounce`, `--edit-ms`, `--dig-reach`, `--sync-budget`,
     `--adaptation`, `--adapt`, `--exposure-rate`, `--day-cycle`, `--pre-roll-drain`,
     `--key-far-mix`, `--bake-depth`, `--bake-slots`). `--pre-roll-drain` is barred from window
     runs by the owner already (2026-11-25).
3. **The 50 flags only tests pass** are the next look after those two: a test that reaches a
   setting through a flag can usually set the setting directly.

Together the first two are 55 of the 212 flags, about a quarter. The budget in
`scripts/budgets.json` is lowered by the removal chore's commit.
