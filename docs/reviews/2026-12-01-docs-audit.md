# Docs audit: the README, the budgets, the fly-through, development and the roadmap

**Verdict:** the five pages a person reads (README, `nfr.md`, `flythrough.md`,
`development.md`, `roadmap.md`) can drop from 3 252 lines to about 1 100, a third, without
losing a budget, a reading or a key; the four readings files under `docs/nfr/` do not shrink,
they take what `nfr.md` sheds and gain headings, because they are the archive the rules protect.

Audit of 2026-12-01 for the owner's request ("a lot of information that is not actionable and
overly verbose, especially in nfr ... can be cut to a third"). This is step 1 of 2: the audit and
worked samples. No page is rewritten here; `docs/nfr.md` section 7, `docs/development.md` and
`docs/flythrough.md` have lanes on them today, so the rewrite runs after they merge. The backlog
is a separate review.

## The three kinds of waste, counted

1. **A reading log where a budget line should be.** `nfr.md` holds 64 bold `**Reading ...**`
   paragraphs, 204 mentions of `Plan NNNN` and 158 commit hashes in 955 lines. Its worst run is
   section 7's test-gate bullet: lines 682 to 713 are 32 paragraphs, one per plan close, each
   100 to 1 600 characters (line 700 is 1 627 characters), all answering "what did the gate
   read at close N" when the budget line needs one answer: 19 min, met at the last quiet
   reading (970.8 s, Plan 0111's close, `26069b0b`). The `docs/nfr/0N-*.md` files exist for
   exactly this and `nfr.md` still carries 170 of section 2's 197 lines as narration.
2. **A second copy of a machine-readable source.** `flythrough.md` lists 177 flags in 341
   lines (267 to 607); every one is a row of the source table (`apps/flythrough/src/cli/*.rs`,
   0 flags appear in the doc and not the table) and `flythrough --help` prints them in
   22 KB where the doc spends 36 KB. The page is the third copy: `--help` one-liners, the
   `flythrough::cli` module docs (310 `//!` lines, which the page itself calls the long form)
   and the page. `nfr.md` section 6 restates nine hash constants from the tests that pin them;
   `development.md` lines 99 to 119 copy `ci.yml`'s 21 commands.
3. **History told in place.** `roadmap.md` has 269 `Plan NNNN` mentions and 110 version
   numbers; M2 is 364 lines (214 to 577) and M10 253 lines (767 to 1019) of per-plan close
   paragraphs ("Plan 0067, the frame's CPU, closed 2026-11-12 (v0.49.0; Outcomes on ...)"),
   which is the CHANGELOG's job (it is 210 KB) and `docs/plans/done/`'s. Four milestone
   headings are rosters of 600 to 1 200 characters. Superseded orderings stay in ("Order
   (owner, 2026-11-03)", then "Order (owner, 2026-11-10; amended ...)", lines 776 to 790).
   `nfr.md` has the same habit: "Noted 2026-11-04: the deferrals above are history" (lines
   463 to 467) is history about history.

## What every cut keeps

- A budget line keeps its number, its standing (met, missed, a guess, not read), the machine,
  the commit and the command. A guess stays a guess. A miss keeps one line of cause and a
  pointer (the readings file, the backlog entry or the plan that takes it).
- A decision is cited by ADR number, not retold.
- `nfr.md` keeps its section numbers 1 to 10: the skills and `development.md` cite "section 7"
  and "§1" by number.
- Nothing is deleted that is not in git history or another file. The moves are listed per file
  under "Moved, not deleted", and the one deletion proposed is put to the owner.
- Every link into the files survives. The inbound anchors are five, listed at the end; the
  rewrite keeps those headings or edits the links in the same commit, and
  `node scripts/check-doc-links.mjs` gates it.

## 1. `README.md` (340 lines)

**Reader:** someone who found the repository. After reading they know what it is, what it looks
like, how to run the testbed and how to depend on a crate. Plan 0093 rewrote it on 2026-11-27 and
put it under test: the first `rust` fence is a `svet-world` doctest, the second is byte-matched
to `crates/svet-app/examples/minimal_window.rs` (`tests/readme_example.rs`), and every image is
a row of `docs/images/shots.json` with alt text and a 5 MB total (`check-images.mjs`). It is
the healthiest of the five.

**Cut or fold:**

- Nine "Try it" blocks (lines 149 to 153, 167 to 171, 185 to 189, 203 to 207, 223 to 228,
  242 to 246, 271 to 275, 289 to 293): 5 to 6 lines each, 47 lines, one pattern. Fold the
  command into the image caption.
- The wishlist (312 to 323): six of ten bullets link to `docs/roadmap.md` with no anchor. Keep
  the list, link once.
- "Use it as a library" prose (51 to 54, 61, 91, 131 to 133): fine, but the second example's
  lead-in and the sentence after it can be one line each.
- The feature bullets (five per section, nine sections) are the page's substance; keep them.

**Structure (unchanged) and target:** title, status line, Quickstart, Use it as a library,
Features (nine sections, each bullets, image, caption with the command), Gallery, Wishlist,
Development, License. **Target about 250 lines.** The owner's third does not hold here: the
page is images and two tested code samples, and both are what a visitor came for.

**Sample, the Lighting section (lines 173 to 189, 17 lines; after, 11):**

Before:

````markdown
### Lighting

- Glowing voxels light the world; a dig re-lights what it opens.
- Light bakes per chunk in the background, off the render thread.
- Up to sixteen point and spot lights, each casting a shadow.
- The headlamp's light bounces off the rock around you.
- Exposure adapts like an eye: quick to light, slow to dark.

![The headlamp's round pool of white light on the cave's stepped rock, amber ore glowing in the dark beyond it](docs/images/lamp-cave.webp)

<sub>The headlamp in the streamed cave, its light falling off into the dark.</sub>

Try it:

```sh
cargo run --release -p flythrough -- --source cave --lamp on --eye 32,32,32,180,0
```
````

After:

```markdown
### Lighting

- Glowing voxels light the world; a dig re-lights what it opens.
- Light bakes per chunk in the background, off the render thread.
- Up to sixteen point and spot lights, each casting a shadow.
- The headlamp's light bounces off the rock around you.
- Exposure adapts like an eye: quick to light, slow to dark.

![The headlamp's round pool of white light on the cave's stepped rock, amber ore glowing in the dark beyond it](docs/images/lamp-cave.webp)

<sub>The headlamp in the streamed cave. `flythrough --source cave --lamp on --eye 32,32,32,180,0`</sub>
```

## 2. `docs/nfr.md` (955 lines)

**Reader:** the architect at a plan's draft and close, `dev` at a phase gate, and the owner
asking "what is the budget for X, is it met, on which machine, measured how". After reading a
section they can name the line, its standing, the machine and commit of the last reading, the
command that reads it, and where the full readings are. They do not need the readings' story.

**Cut or move, by section (lines per section: 1 Hardware 24, 2 Frame 197, 3 Memory 38, 4 Edits
136, 5 Streaming 92, 6 Determinism 53, 7 Startup 227, 8 Collision 81, 9 Audio 84, 10 Not
goals 14):**

- **Narration under the table (section 2, lines 60 to 226).** The budget is the 9-line table
  (50 to 58). The 170 lines after it are eight plans' close paragraphs in the order they
  happened (Plan 0069/0055/0065/0058/0062/0079/0063 at 60 to 90, Plan 0067 at 92 to 104,
  Plan 0074 at 106 to 118, Plan 0086 at 120 to 132, Plan 0095 at 134 to 143, Plan 0096's
  table at 145 to 170, Plan 0099's table at 172 to 195, Plan 0101 at 197 to 226). Line 179
  says the second table supersedes the first's RTX column; both stay. Replace with one
  standing table (the sample below) and move the paragraphs to `02-frame-budget.md` under
  per-line headings.
- **A per-close gate log (section 7, lines 659 to 713).** The test-gate bullet is 55 lines:
  13 lines of tiers and rules, then 32 close readings. The line needs: the tiers in three
  lines, the budgets (quick 60 s, gpu 10 min, gate 19 min, no test over 10 s on lavapipe or
  60 s on CI), the last quiet reading, and the two accepted CI walls (line 714). The 32
  readings become a table in `07-startup-and-build.md`.
- **Time to first frame (section 7, lines 552 to 609):** nine readings from Plan 0001 to
  Plan 0108 in one bullet, 58 lines. Keep the line (3 s, a proposal; met warm on the RTX for
  the forest and the hall, missed by the cave, the RENOIR's hall and every cold start, Plan
  0108 Phase 4) and move the rest to `07`, which already holds Plan 0108's table.
- **Chronological residency readings (section 5, lines 413 to 495):** nine readings, 83
  lines, in a section whose budgets are four bullets. Line 467 says no residency p95 has been
  re-read since Plan 0023 and the next bullet is the re-read. Move to a new
  `docs/nfr/05-streaming.md`; keep the latest standing per line.
- **Mechanism restated from code (section 4).** The component-boundary bullet (368 to 389,
  22 lines) lists fuel rates, charges and four asserted cases; the log-entry bullet (349 to
  360) lists byte sizes per op kind, "all asserted in `crates/svet-world/tests/log.rs`"; the
  parameter-range bullet (390 to 399) lists `WorldLimits` defaults. The budget is one line
  each (2 µs a host call over native; under 2x native a tick; an entry's size is the wire
  format's, pinned by the tests); the rest is the module docs' and the tests'.
- **Readings with no readings file (sections 8 and 9, lines 795 to 856 and 867 to 940):**
  62 and 74 lines of bench medians, loads and commits inline because no `08` and `09` file
  exists. Make the files and move them; the tables at 784 to 793 and the bullets' first
  lines stay.
- **Hashes restated from tests (section 6, lines 504 to 548):** nine `0x...` constants with
  "blessed on Linux; the Windows arm confirms it on the first CI run after ..." seven times.
  The rule is one sentence; the vectors are a list of test files.
- **History (sections 1, 2, 4, 5):** "raised to 2.2 ms by the owner on 2026-10-20 ... and
  returned to 2.0 ms on 2026-10-21" (275 to 277); the pre-rebalance lines (47 to 48); "Noted
  2026-11-04: the deferrals above are history" (463 to 467). One line or nothing.

**Structure and target.** Keep the ten sections and their numbers. Each section: the budget
(a table, or bullets with one figure each), one standing per line with machine and commit, the
command, one pointer to its readings file; a miss has one line of cause and a pointer. A
reading that is accepted by the owner says so in three words. **Target about 280 lines**; the
owner's third (318) holds with room, because sections 2, 5 and 7 are mostly readings and
sections 4, 8 and 9 mostly prose that the tests and benches already carry.

**Sample, section 2 end to end (lines 34 to 230, 197 lines; after, 43):**

```markdown
## 2. Frame budget

Target: **60 fps at 1080p output** on the baseline, the upscaler allowed. The budget is held
per render profile (`svet_render::Profile`, ADR-0055): **Floor** (1080p, FSR 2 at 1.5) is the
gate, 16.6 ms split below; **Portable** (720p, FSR 2 at 1.5) is one line, 33.3 ms; Performance
and High have no gate. Read by the fly-through's exit `frames:` line and `Enter` readings, the
tester's benches (`--path <scene> --report DIR`, `run.json`) and the exit rows the readings
file names; every figure is release under the exclusive perf lock, quiet unless marked loaded.
The standing is the latest reading against the line, with its machine and commit.

| Floor line | ms | RTX 3080 Laptop (dev reference) | RADV RENOIR (below the floor's class) |
|---|---|---|---|
| Streaming, upload, light extraction (CPU and copies) | 1.0 | p50 **met**, 0.038 ms; p99 **missed**, 22.5 to 32.9 ms, the sync's slab (autopilot, Plan 0074 `d20bf31`). Its own line, `update + poll + sync` p99 at most 16.6 ms on the tester's cave bench: **met**, 12.0 ms under the defaults (Plan 0111 `0ba10948`) | not read against the line; the cave at Portable 13.9 ms (Plan 0107) |
| Primary rays (DDA, full detail + LOD) | 3.0 | **met**: a 6.7 ms forest frame holds every Floor line (Plan 0086 `f8cbcb2d`, loaded) | **missed**: the hit pass 10.7 to 21.9 ms outdoors, the perf plan's |
| Lighting (direct, the list lights' shadow rays, the baked read) | 4.0 | **met**: 3.0 to 3.4 ms in the forest at 15:00 under the approach penumbra (Plan 0095 `b46cb3eb`, loaded) | **missed** in the forest under either penumbra: 17.4 ms approach, 5.1 disc at Portable (Plan 0096 `91003891`); the hills at noon met, 1.6 to 2.1 ms at Floor under the calm defaults (Plan 0098) |
| Denoise (temporal + spatial) | 2.0 | **missed at the full lighting tier**: the lamp-on a-trous 3.1 to 3.3 ms (Plan 0065 `03b00ab`); the default half tier: the readings file | not read against the line |
| The live bake's slice: 1.0 once nothing in view waits, the profile's drain value while it does (Floor 1.5, Portable 6.0; Plan 0096) | 1.0 | **met** with the bake thread on (ADR-0083): the render thread's share p50 0.76 to 0.80 ms, p99 1.2 to 1.3 while in view waits (Plan 0099 `cde2e966`). The budget `frame:1.5` and the 1.0 line differ until a plan moves one (owner, Plan 0069) | **met**: p50 0.30 to 0.32, p99 0.53 to 0.59 |
| Upscale (FSR 2), tone map, post | 3.0 | **missed**: FSR 2's passes alone 2.1 to 2.4 ms at 2530 x 1378 (Plan 0065 `03b00ab`); the default stands on the owner's eye (Plan 0055) | **missed**: 15.7 to 16.1 ms |
| Headroom (entities, volumetrics, game work) | 2.6 | drawn on: 16 walkers with eye lights +1.8 to 2.2 ms GPU (Plan 0062 `c872cb1`, accepted 2026-11-16); 64 spiders +3.07 ms of frame CPU (Plan 0079 `e1894054`; the guess was +1.5). The outdoor plans' claim is the profile plan's to arbitrate | 16 walkers +15 to 23 ms |
| **The frame, wall p50, while in view waits** | 16.6 / 33.3 | **met**: 8.3 ms forest, 9.9 hills (Plan 0099 `cde2e966`) | **met at Portable**: 24.0 forest, 28.4 hills (same); at Floor 19.8 to 34.8, over as expected (Plan 0069 `9390b033`) |

The streaming line's parts and the light's landing (Plans 0096 and 0099's lines; headless
`--source outdoor`, RTX at Floor 1920 x 1080, RENOIR at Portable 1280 x 720, quiet; Plan 0099
`cde2e966` unless said):

| Line | RTX 3080 Laptop | RADV RENOIR |
|---|---|---|
| In view landed after the first world frame: RTX at most 10 s, RENOIR 30 s | forest **missed**, 17.9 to 19.0 s: 31 coarse blocks wait behind the chunks with none (ADR-0048's order, kept by Plan 0099's ruling); hills met, 6.5 s | met: 12.7 s forest, 11.5 hills |
| The residency empty: RTX at most 60 s, RENOIR 180 s | met, 23 to 29 s | met, 125 s forest, 93 hills |
| The submits fed at least 0.85 of the drain slice | **missed**, 0.58 to 0.61: a bake step is longer than a frame; the backlog's feed entry names the one cheap change | met, 1.00 |
| Frames over 33.3 ms a minute on the tester's paths in a quiet window: at most 5, none over 100 ms outside a focus jump | **met** at 720p: cave 0, castle 3.8 a minute at a focus jump, outdoor 0 (Plan 0111 Phase 7 `1829ac16`); not read at 1440p | not read |
| `alloc` p99 at most 3.0 ms (the tester's cave bench) | **missed**, 4.88 ms under the defaults (8.56 before them; Plan 0111 `fa3fe4a8`): the per-brick path; the backlog's "Plan 0111's leftovers" | not read |
| `light place` p99 under 2 ms in a glide that evicts | **missed**, 6.2 ms in the window's evicting glide (loaded; 1.03 where nothing evicts); the backlog's "Plan 0096's leftovers" | not read |
| The bake thread's outbox (at most 8 MiB) and its books' shadow (a guess, 0.5 MB) | **not read**: nothing prints either; the outbox is bounded by construction | not read |

Every reading with its conditions, the superseded tables, the drain sweep behind the profiles'
values and the lab modes since removed are in
[`docs/nfr/02-frame-budget.md`](nfr/02-frame-budget.md); new readings go there.
```

## 3. The readings files: `docs/nfr/02`, `03`, `04`, `07`

**Reader:** whoever needs the reading behind a standing: the architect writing a plan's
budget phase, a review checking a claim, `dev` comparing a re-read against its base. After
reading they can find every reading of one line in order, with machine, scene, commit and
load.

**What is wrong is not length, it is shape.** `02-frame-budget.md` is 1 362 lines with one
heading (line 732, "Frame ledger") and 96 bold lead-in paragraphs; a reading of the lighting
line is found by searching for a plan number. `03` and `04` are the same pattern at 436 and
342 lines; `07` has headings but holds only two topics. The rules protect every reading, so
these files do not get the third. They get:

- **A heading per budget line** (`## Primary rays: 3.0 ms`, `## Lighting: 4.0 ms`, ...), a
  one-line standing under it, then the readings in date order as `### date, plan and phase,
  machine` sub-headings. The paragraphs are kept as they are; only the heading is added.
- **The moves in from `nfr.md`** (section 2's 170 lines into `02`; section 7's gate readings
  as one table of 32 rows and the first-frame readings into `07`; section 4's collapse,
  stamp and component readings into `04`, whose `## Stamp cost` and `## Component boundary`
  headings already exist).
- **The one deletion proposed:** `02`'s "Frame ledger (2026-10-31)" block, lines 732 to
  about 1 012 (280 lines), is three frame scenarios read under the engine's own upscaler
  and the field surface, both removed since (line 734's note says the tables "are kept as
  history"). Nothing cites a figure of it; the live figures are the render profiles' rows
  (line 1 013 on). Replace it with three lines naming the commit it can be read at. Owner
  question 1.

**Targets:** `02` 1 362 to about 1 250 (the moves in, the ledger out, headings); `03` 436 to
about 450; `04` 342 to about 420; `07` 228 to about 330; new `05-streaming.md` about 90,
`08-collision-and-coarse-grids.md` about 70, `09-audio.md` about 80.

**Sample, `02`'s opening (lines 8 to 13 re-headed; the text is unchanged):**

```markdown
## Primary rays: 3.0 ms

Standing: met on the RTX 3080 Laptop (a 6.7 ms forest frame inside every Floor line, Plan 0086
`f8cbcb2d`); missed on the RADV RENOIR (the hit pass 10.7 to 21.9 ms outdoors).

### 2026-10-16, Plan 0001 Phase 8, RTX 3080 Laptop

1.59 ms with brick occupancy masks, 1.99 to 2.01 ms without them. Timestamp queries around the
march pass, median of the last 30 of 300 frames, `flythrough --seed 1 --render 1920x1080
--frames 300` from the spawn pose, three runs each. ...
```

**Sample, `07`'s gate table (four of the 32 rows that leave `nfr.md` lines 682 to 713):**

```markdown
## The gate's wall at each close, against the 19 min line (12 min until 2026-11-18)

| Date | Close of | Tree | Tests | Wall s | Load at the lock | Standing and note |
|---|---|---|---|---|---|---|
| 2026-11-28 | Plan 0111 | `26069b0b` | 1519 | 970.8 | 1.4, quiet | met; one test over 10 s was the plan's (`a_source_switch_...`, 107 s, fixed at `b449c4ff` to 12.4 s) |
| 2026-11-27 | Plan 0107 | `c3f71262` | 1506 | 923.5 | 3.4, quiet | met |
| 2026-11-30 | Plan 0089 | `83066e10` | 1585 | 1447.9 | about 50, loaded | indicative, over by 308 s; not the plan's (its tests are CPU, under 11 s); a quiet re-read owed |
| 2026-11-24 | the gate-time chore | `909a2552` | 1361 | 1133.2 | under 2, CPU capped at 3.3 GHz | met; the lavapipe group at two threads (the attribution above) |
```

## 4. `docs/flythrough.md` (718 lines)

**Reader:** someone at the keyboard, or an agent writing a command line. After reading they can
fly, dig, open the menu, find any setting, and know where the flags are listed and where a
flag's long form lives.

**It is a second copy.** The page says `--help` is the source (line 7) and then re-lists every
flag: 177 rows in lines 267 to 607, each a longer paragraph than the help's one-liner (36 KB
against 22 KB), and 0 of them are absent from the source table. The keys section (21 to 266,
246 lines) re-lists what `flythrough --keys` prints in 115 lines, then explains placement mode
for 62 lines (168 to 229) and the entities' HUD row for 14 (153 to 166). Lines 457 to 542 (86
lines) decode the teardown's stdout lines (`bake queue:`, `frames: bake thread dig wait:`,
`slow frame:`), which no `--help` carries but which change with the code that prints them. The
scripts' sections (608 to 718, 111 lines) list `record-clip.sh`'s and `shoot-images.mjs`'s
options, which their `--help` and headers carry.

**Cut or move:**

- The flag tables (267 to 607): gone. In their place, the groups as `--help` prints them, one
  line each on what the group is for, and the sentence that the long form of a flag is the
  `flythrough::cli` module docs (`cargo doc -p flythrough --open`). The few sentences the page
  has and the module docs may not (the `--render` and portable-window paragraph, line 280;
  `--settled-start`'s exit line, 289) move to the module docs: a `dev` chore, listed under
  "Moved".
- The output-line glossary (457 to 542): moves next to the code that prints the lines, as
  module docs of the fly-through's teardown, so one change edits both. Owner question 2.
- Placement mode (168 to 229) and the structures' ghost: cut to 15 lines of what the mode is
  and how to enter and leave it; the geometry rules (3 m, 1.5 times the extent, the 8 x 8
  column lattice) are the code's.
- Recording clips and shooting images: one paragraph and one command each, then `--help`.
- The "Removed flags" section (601 to 606): `--help` says it; gone.

**Structure and target:** Run it (10 lines); Keys: the fixed table, the shortcut table, the
menu in one paragraph, placement and tester modes in one each, the gamepad in one (about 60);
Flags: the group list and where the long form is (20); Output: the `frames:` line and
`run.json` in one paragraph with a pointer (10); Recording clips and Shooting the README's
images (30). **Target about 150 lines**, a fifth; the third holds with room.

**Sample, the Keys section without placement mode (lines 21 to 108 and the gamepad table at
231 to 248, 106 lines; after, 33):**

```markdown
## Keys

The keys are few (ADR-0061): the fixed set below, a shortcut on a handful of menu entries, and
everything else in the menu. `Tab` opens it: a page per group, each entry with its live value
and its key; type on any page to search the whole tree; `Enter` flips or runs an entry, `Esc`
goes back. `F1` opens the Keys page, and `flythrough --keys` prints the same tree with every
entry's start value and key. A grey entry is one the run cannot act on and its row says why
(`needs --audio`). Every toggle shows its new mode in the window and prints it to stdout.

| Key | Does |
|-----|------|
| Mouse | Look |
| `W` `A` `S` `D`, `Space` / `C`, `Shift` | Fly (walk, in walk mode); rise / sink (walking: jump, or climb a ledge); faster |
| Left / right click | Dig / fill at the crosshair; the edit result prints. In placement mode: place the ghost / leave the mode |
| Wheel, `1`..`9` | Enter placement mode at the belt's slot; the belt's slots while it is shown |
| `Tab`, `F1`, `F2` | The menu; the Keys page; the stats overlay |
| `Esc` | Back, close; placing, leave the mode; else `Esc again to quit` within 2 s |

| Shortcut | Does |
|---|---|
| `G` | Fly or walk (bounded worlds) |
| `F4`, `F10` | The next render profile; the upscaler off or FSR 2 |
| `F7` | The headlamp |
| `1`, `4`, `6` | Drop a light; remove the newest light or walker; fire a light along the view |
| `` ` ``, `R`, `Delete`, `Left` / `Right`, `Down` | The entity chooser; turn the ghost; remove the aimed entity; its clip before / after; pause it |
| `F` | A structure's snap: ground or free |
| `Enter` | Sample the next frames and print the frame-time readings |
| `F9`, `X`, `U` | The debug view; the cutaway; the mirror pack |
| `T` | Resume a `--path-mode tour` after a key took the camera |

With the menu open the letters, digits, arrows, wheel and clicks are the menu's; the movement
keys, the mouse and the function keys still act. The gamepad (`--pad`, on by default in a
window) binds the same set: the sticks move and look, `R2` / `L2` dig and fill, `Start` the
menu, `Select` the overlay, `North` walk, `West` the cutaway, `East` back; `--keys` lists them.
```

## 5. `docs/development.md` (156 lines)

**Reader:** someone about to build, test or change the engine. After reading they can build on
Linux and Windows, run the testbed, run the checks CI runs, and know how work is organised.
A lane is editing it today; the sample is a tone sample.

**Cut:**

- The Checks block (lines 99 to 119): 21 commands copied from `ci.yml`, which the page then
  links as "the full list" (130). Keep the three a person runs locally and the link.
- "Examples and benches" (80 to 92): a 13-line tour of `world_budget`'s flags. Three lines and
  `--help`.
- The Layout table (8 to 23): keep (CLAUDE.md is not public, so this is the public map), but
  each cell at one line; the `svet-render` and `svet-world` cells are rosters that `cargo doc`
  carries.
- "The fly-through" (56 to 78): the six commands are the README's three plus `--help`; the
  `frames:` line paragraph (72 to 74) belongs to `flythrough.md`'s Output section.

**Structure and target:** Layout, Building, Checks, The README's images, How the project is
run. **Target about 100 lines**; a third does not hold (the page is already mostly commands),
about 35 % does.

**Sample, Checks (lines 94 to 132, 39 lines; after, 14):**

````markdown
## Checks

CI runs the gate on every push on Linux and Windows ([`ci.yml`](../.github/workflows/ci.yml) is
the list; Windows runs the CPU tests and DX12 pipeline creation on WARP). Locally:

```sh
node scripts/test-changed.mjs --profile quick    # the crates a change touched, no GPU
cargo nextest run --profile gate                 # the gate tier, at a plan's tip and close
cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all --check && cargo deny check
```

GPU tests run headless on a software Vulkan adapter (a pinned lavapipe) on CI's Linux arm, where
the golden baselines are blessed, so every feature has a test that needs no window. The doc and
tree gates are `scripts/check-*.mjs`. The soak tier runs weekly ([`soak.yml`](../.github/workflows/soak.yml));
a `v*` tag builds the tester archives ([`release.yml`](../.github/workflows/release.yml)).
````

## 6. `docs/roadmap.md` (1 083 lines)

**Reader:** the owner and the architect deciding what comes next, and a visitor asking where
the engine is going. After reading they know the milestones, what each one means, which have
shipped (as mechanisms, with the ADR that fixed each), what remains, and the order. They do not
need the date and version of every plan: the CHANGELOG and `docs/plans/README.md` carry those.

**Cut:**

- **Per-plan close paragraphs.** M2, lines 216 to 577: about 30 paragraphs of the form "Plan
  NNNN, <title>, closed <date> (vX.Y.Z; ADR outcomes): <what it found>", 364 lines. M10, 767
  to 1 019: the same for 13 plans, 253 lines. M1 (158 to 213), M5 (619 to 662), M8 (716 to
  759) have shorter runs of it. A milestone keeps what shipped as a list of mechanisms with
  ADR numbers and the version it closed at; the readings quoted in those paragraphs
  ("0.075 ms p50 against 3.26") are `nfr.md`'s.
- **Roster headings.** M2's heading names 30 plans; M6's (663), M7's (681) and M10's (767)
  headings are 600 to 1 200 characters of plan, version and date. A heading is the
  milestone's name and its state.
- **Superseded orderings.** "Order (owner, 2026-11-03)" and "Order (owner, 2026-11-10;
  amended 2026-11-11 and 2026-11-12)" with "Reordered 2026-11-16" inside it (776 to 790).
  One current order, dated.
- **Decisions retold.** "Storage shape (starting proposal, fixed by Plan 0001's ADR)" (95 to
  147, 53 lines) is ADR-0002, ADR-0003, ADR-0011 and ADR-0012 in prose; the decisions table
  (42 to 66) carries amendments inside its cells ("Amended 2026-11-03 (Plan 0055, ADR-0034's
  Outcome)"). Point at the ADRs; a cell holds the decision and the ADR number.
- **Retired risks** (1 045 to 1 070): the upscaler-port risk ends "the risk is retired" after
  four lines of history. A retired risk is one line or gone.

**Structure and target:** What we are building (keep, 29 lines); Decisions (the table, cells
at one line each, 25); The first consumer's needs, mapped (keep, 28); Milestones: each with
its goal, what shipped as mechanisms with ADRs and the closing version, what remains, and for
an open milestone its order and next plan (M0 to M10 and PC VR in about 180 lines); Risks (the
live ones, 12); What the engine will not do (keep, 12). **Target about 300 lines**; the third
holds. The README links `#m9-networking`; that heading keeps its text.

**Sample, M3 (lines 578 to 597, 20 lines; after, 8):**

Before:

```markdown
### M3: Collision, character controller, coarse grids (Plan 0004; done 2026-10-17)

Plan 0004 closed 2026-10-17 (v0.5.0): `svet-sim` sweeps a vertical cylinder (ADR-0005, not a
capsule) and drives a controller with step, slide, fall, jump and ledge climb, pinned by a
course hash; `svet-world` keeps the coarse grid and walkable map from edit results; the
fly-through walks on the bounded level and the owner drove it by hand. Open: the sweep cost
(`nfr.md` section 8, awaiting the owner's call) and wiring the grid to the streamer; Plan
0004's Followups list them. Plan 0016 (closed 2026-10-18, v0.13.0) added depenetration to the
controller (ADR-0005's Outcome addendum). Plan 0009 (collapse) is unblocked.


- `svet-sim`: capsule sweeps against bricks (the raycast stays in `svet-world`, which owns all
  primitive queries); a character controller with steps, slopes and climbing out of holes;
  shape queries for tool reach.
- `svet-world`: a one-cell-per-brick (0.8 m) occupancy and dominant-material grid, updated
  incrementally from touched chunks; region change notifications; walkable-space extraction.
- **Headless proof:** a capsule walking a known course ends where the fixture says; a carve
  under its feet changes the coarse grid cell and emits one notification.
- **Visible proof:** walking instead of flying in the fly-through.
```

After:

```markdown
### M3: Collision, character controller, coarse grids (done, v0.5.0)

- `svet-sim`: a vertical-cylinder sweep against bricks (ADR-0005) and a controller with step,
  slide, fall, jump, ledge climb and depenetration (ADR-0005's Outcome), pinned by a course hash.
- `svet-world`: a one-cell-per-brick (0.8 m) occupancy and dominant-material grid kept from
  edit results, and the walkable map.
- Budgets in `nfr.md` section 8. Open: wiring the grid to the streamer (the backlog).
```

## Moved, not deleted

| From | What | To |
|---|---|---|
| `nfr.md` 60 to 226 | section 2's eight close narrations and two tables | `nfr/02-frame-budget.md`, under per-line headings |
| `nfr.md` 413 to 495 | section 5's nine residency readings | new `nfr/05-streaming.md` |
| `nfr.md` 313 to 348, 368 to 389 | stamp, collapse and component readings | `nfr/04-edits.md` (its headings exist) |
| `nfr.md` 553 to 609, 615 to 629 | first-frame and loading-screen readings | `nfr/07-startup-and-build.md` |
| `nfr.md` 682 to 775 | 32 gate readings, the CI readings, pipeline creation | `nfr/07-startup-and-build.md`, the gate ones as a table |
| `nfr.md` 795 to 856 | section 8's bench readings | new `nfr/08-collision-and-coarse-grids.md` |
| `nfr.md` 867 to 940 | section 9's mixer and acoustics readings | new `nfr/09-audio.md` |
| `nfr.md` 504 to 548 | the nine pinned hashes | stay in the tests they name; the doc lists the files |
| `flythrough.md` 280, 289, 435 to 436 and any flag sentence the module docs lack | the flags' long form | `apps/flythrough/src/cli/*.rs` module docs (a `dev` chore the rewrite plan names) |
| `flythrough.md` 457 to 542 | the teardown lines' glossary | module docs beside the code that prints them (owner question 2) |
| `development.md` 72 to 74 | the `frames:` line | `flythrough.md`'s Output section |
| `roadmap.md` milestone narration | per-plan dates, versions and findings | nothing to move: `CHANGELOG.md` and `docs/plans/done/` hold them |
| `roadmap.md` 95 to 147 | storage shape | nothing to move: ADR-0002, 0003, 0011, 0012 |
| `nfr/02-frame-budget.md` 732 to about 1 012 | the frame ledger under removed mechanisms | git history, the commit named in three lines (owner question 1) |

## Links into the files

`grep -rn` over the repository and the harness for `(file)#anchor` links into the nine files
finds five; `docs/plans/done/` and the CHANGELOG hold none.

| Link | From | Rewrite keeps |
|---|---|---|
| `docs/development.md#building` | README | the `## Building` heading |
| `docs/roadmap.md#m9-networking` | README | the `### M9: Networking` heading text |
| `flythrough.md#recording-clips` | `docs/entities.md` | the heading, or the link edited in the same commit |
| `flythrough.md#shooting-the-readmes-images` | `docs/development.md` | the same |
| `nfr/07-startup-and-build.md#time-to-the-first-frame-...` | `nfr.md` | both files change in one commit |

By number, not anchor: the architect and dev skills cite `nfr.md` "section 7" and "§1",
`development.md` cites "section 7", and `scripts/test-times.mjs` and `test-changed.mjs` name
`nfr.md`. The section numbers 1 to 10 stay. Every rewrite commit runs
`node scripts/check-doc-links.mjs`, `node scripts/check-images.mjs` (the README) and the
`svet-world` doctests and `readme_example` test (the README's fences).

## Rewrite order and the sizes after

1. **`nfr.md` with its readings files, one commit set**, after the section 7 lane merges: the
   moves cross the files, so they go together. The three new files are made first.
2. **`roadmap.md`**: no lane on it; it can go first in time, but the close ceremonies edit it
   at every close, so it takes a short window between merges.
3. **`flythrough.md`**, after its lane merges, with the `dev` chore that moves the long form
   and the output glossary into the module docs, so the page can point at one place.
4. **`development.md`** after its lane, and **`README.md`**, last: the smallest gain.

| File | Lines now | After | Share |
|---|---|---|---|
| `README.md` | 340 | about 250 | 74 % |
| `docs/nfr.md` | 955 | about 280 | 29 % |
| `docs/flythrough.md` | 718 | about 150 | 21 % |
| `docs/development.md` | 156 | about 100 | 64 % |
| `docs/roadmap.md` | 1 083 | about 300 | 28 % |
| **The five pages read by people** | **3 252** | **about 1 080** | **33 %** |
| `docs/nfr/02-frame-budget.md` | 1 362 | about 1 250 | moves in, the ledger out, headings |
| `docs/nfr/03-memory.md` | 436 | about 450 | headings |
| `docs/nfr/04-edits.md` | 342 | about 420 | moves in |
| `docs/nfr/07-startup-and-build.md` | 228 | about 330 | moves in, as a table |
| `docs/nfr/05`, `08`, `09` (new) | 0 | about 240 | moves in |
| **The readings archive** | **2 368** | **about 2 690** | the owner's third does not apply: the rules keep every reading |

## Questions for the owner

1. **The retired ledger.** `02-frame-budget.md`'s frame ledger (about 280 lines) was read under
   the removed `own` upscaler and the removed field surface, and nothing cites it. Delete it
   with the commit named, or keep it in a `docs/nfr/archive/`? **Recommended: delete with the
   commit named**; git is the archive, and a folder of retired readings is a second place to
   look.
2. **The fly-through's output glossary.** The 86 lines that decode the teardown's lines: move
   them into the module docs beside the code that prints them (one copy, edited with the
   code), or keep them as `flythrough.md`'s last section? **Recommended: the module docs**,
   with the page naming the `frames:` line and `run.json` only; an agent reads those lines
   from the code's docs anyway.
3. **The roadmap's history.** A milestone keeps its shipped mechanisms with ADR numbers and
   the closing version, and loses the per-plan dates, findings and readings (the CHANGELOG
   and `docs/plans/done/` keep them). **Recommended: yes**; it is the cut that makes the
   roadmap readable, and it removes the roster headings in the same pass.

## The owner's answers (2026-12-01)

- **Tone: leaner than the sample.** A budget table's cell holds only the standing and the
  figure with its commit (`met 0.04 ms (d20bf31)`, `missed 22.5-32.9 ms (d20bf31)`), with no
  cause words and no plan names. Below each table, an "Open misses" list gives one line per
  miss with a pointer. `nfr.md` section 2 comes to about 30 lines.
- **Question 1, yes:** delete the retired frame ledger in `02-frame-budget.md`, naming the commit
  that holds it.
- **Question 2, yes:** `flythrough.md` points at `--help`. The flag copy leaves the page, and the
  long form and the output glossary move into the `flythrough::cli` module docs, as a dev chore.
- **Question 3, not approved:** the roadmap keeps its per-milestone detail this round. Its
  rewrite is limited to the superseded orderings and the roster headings, or waits for the
  owner.

- **README: light touch only** (owner: "readme should not be touched heavily - its not that
  bad"). The rewrite fixes facts and drops a duplicated line where it finds one, and keeps the
  structure and the length.
