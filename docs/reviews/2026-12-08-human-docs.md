# Human-facing documentation review, 2026-12-08

> **Written:** 2026-12-08, on `chore-doc-review` from main at `fc67ab60`, by a reviewer who
> wrote none of the docs or the code.
> **Asked for by the owner:** "do an independent human facing documentation review, pick
> recommended and merge", and during the review: "it feels that code examples in readme are
> very large. can we minimize them".
> **Read:** `README.md`, `docs/flythrough.md`, `docs/consumer-guide.md`, `docs/development.md`,
> `docs/entities.md`, `docs/profiling.md`, `dist/README-TESTER.txt`, `CHANGELOG.md`'s head, the
> roadmap's opening and each crate's `//!` header. Plans, ADRs, logs and the backlog were not
> reviewed.
> **Checked against:** `flythrough --help` and `--keys` (the debug binary in the main checkout,
> which carries `--vines` and `--watch-shaders`), `--check-args` on every fly-through command
> line the docs print, and the sources named beside each finding.
> **Not checked:** the long behaviour prose of `docs/flythrough.md` (banner texts, teardown
> lines, placement rules) sentence by sentence; only its flags, defaults and keys.

**Verdict: the docs are accurate where a gate holds them (the guide's quotes, the links, every
printed command line parses) and stale where nothing does: keys that moved into the menu, a
default that changed, a crate and a profile added since. The README's examples were the largest
problem for a newcomer and are now a quarter of their length. Every fix below is applied; what is
left is listed with its reason.**

## Fixed

| # | Finding | Fix | Commit |
|---|---|---|---|
| 1 | **The owner's request: the README's code examples are very large.** Three fences held about 135 lines, one of them (`one_frame`) the whole file, which the consumer guide quotes again | The world example keeps the carve and its per-material result and drops the ray (20 lines, still compiled as `svet-world`'s doctest). The window example quotes the frame method only (10 lines); the example's `readme:` markers moved to it and `svet-app`'s `tests/readme_example.rs` still holds the two equal. "Render a frame" keeps its command and points at the guide's Render section, where `check-guide-examples.mjs` holds the quote; `svet-render`'s `tests/one_frame.rs` loses its README test | `7c7c47b3` |
| 2 | README quickstart: "a streamed cave, the headlamp on". `--lamp` defaults to off | "F7 lights the headlamp" | `7c7c47b3` |
| 3 | README wishlist lists deterministic simulation testing; `svet-dst` is in the tree | Moved to the features as one line | `7c7c47b3` |
| 4 | README's tooling list misses the shader hot reload | One line, `--watch-shaders` | `7c7c47b3` |
| 5 | `flythrough.md` names keys that are not bound: `End` (day cycle), `Delete` (young filter; `Delete` removes the aimed entity), `Insert` (entity light), `.` (pan). `toggles.rs` and `--keys` show all four as menu entries | Each names its menu entry | `7f43bc67` |
| 6 | `flythrough.md`: the `render scale` lever cites `--scale`; the flag is `--internal-scale` | Renamed | `7f43bc67` |
| 7 | `flythrough.md`, Removed flags: "`--help` lists them". It does not | Points at `apps/flythrough/src/cli/flags.rs` | `7f43bc67` |
| 8 | `flythrough.md`: `F3` (`profiler freeze`) is a shortcut in `--keys` and absent from the shortcuts table | A row | `7f43bc67` |
| 9 | `entities.md`: "`` ` `` places it on the looked-at surface" and "`Insert` in the fly-through" | The chooser, placement mode and the click; the menu's `entity light` | `62cd9977` |
| 10 | `profiling.md`: "the frame's 22 passes", a count in prose | The count is gone | `62cd9977` |
| 11 | `development.md`: the layout table has no `svet-runtime`; the docs row names neither the consumer guide nor the profiling guide | Added | `0c3c599e` |
| 12 | `development.md` and `CHANGELOG.md`'s header say every closed plan gets a changelog entry and a version bump. The close ceremony no longer writes either; both wait for a release tag | Both say so; the header notes the older entries were per plan | `0c3c599e` |
| 13 | The roadmap opens with a founding-interview table of long cells; the milestones start 150 lines down | A paragraph under the intro: where the engine is described, where the statuses are, where to go for today's features and the API | `6ae0d693` |
| 14 | `README-TESTER.txt`: "tour ... the headlamp is on in the cave, the castle and outdoors". The tour passes no lamp flag, the default is off and the tester mode has no lamp key (`apps/flythrough/src/path.rs`) | "the headlamp is off in both" | `f880564b` |
| 15 | `README-TESTER.txt`: four profiles; the launcher cycles five (`rich`). "Two programs" over a list of three | `rich` added; "two programs and their data" | `f880564b` |
| 16 | `svet-world`'s crate doc cites `CLAUDE.md`, which is not in the public repository | Cites ADR-0001 alone | `f14555bc` |

## Left, with the reason

**In the README rows other lanes are editing tonight** (not touched; one token each, for
whoever merges those rows):

- The dig's "Try it" line has no `--lamp on`; its caption and its `shots.json` row have the
  headlamp on, and the default is off. Recommended: add `--lamp on`.
- The chapel's "Try it" line ends `--lamp off` at `--eye 32,32,32,0,15`; its caption says "the
  headlamp on" and its row is `--eye 20,32,34,0,0 --lamp on`. Recommended: the row's flags.
- The audio section shows the castle's nave, which has nothing to do with audio, and has no
  "Try it" of its own (`--audio`).

**Code, which this review does not write.** `--help`'s own text is stale in places where
`flythrough.md` is right (`apps/flythrough/src/cli/table.rs`):

- `--day-cycle`: "as End does in the window". `--young-filter` ends "(Delete)",
  `--entity-light` "(Insert)".
- `--no-record-hold` prints `[seeded]`; the default is `held` (`NoRecordHold`'s `#[default]`,
  and `--keys`).
- `--pre-roll`'s default: "near in a window over the cave or the outdoor hills"; the cave is
  `full` (`cli/tests/outdoor.rs`,
  `the_cave_in_a_window_pre_rolls_full_and_the_outdoor_hills_near`).
- `--sky`: "[on for --source outdoor, else off]" leaves out the ruins.
- `--entities N`: "N walkers"; it places the library's selected entry.
- Comments that name unbound keys: `hud/upscaler.rs` and `hud/modes.rs` (`Period`),
  `run/tests.rs` (`V`, `Z`, `Period`).
- The workspace `Cargo.toml` comment says the version is "bumped once per plan at the
  architect close".

Since `flythrough.md` declares `--help` the authority where the two disagree, the help rows are
worth a `fix(flythrough)` chore. Recommended: one chore, no plan.

**ADR-0057** says the `one_frame` example "is quoted by the crate doc and the README". After
finding 1 the README links to it and the consumer guide quotes it. The ADR is accepted and not
edited here; a dated Outcome line is the architect's.

**`docs/flythrough.md` is a reference and a debugging manual in one file.** Long stretches of it
explain teardown lines (`bake queue slice:`, `frames: bake thread dig wait:`, `slow frame:`),
and the "everything else is a menu entry" paragraph is one paragraph of over 400 words. A reader
looking for a flag scrolls past both. Recommended: move the exit-line reference to its own page
(`docs/flythrough-readings.md`) and break that paragraph into a list by menu page. Not done:
three lanes add flags to this file tonight and a reflow would conflict with each.

**`shoot-images.mjs --candidates`** is in the script's header and not in the guide's option
table. Left to the lanes editing the shot list.

**`svet-entity`'s crate doc** says "up to 16 parts" where `entities.md` names `MAX_PARTS`. A
count in prose; one word, left with the other code items.

**Vegetation** (clumps, flowers, vines; Plan 0115, merged today) has no line in the README's
Outdoors list. Left: the list sits between image rows in flight, and the line belongs with the
still that shows it.

## For the owner

Two items touch the project's public claims. Neither blocks the merge.

1. **The headline figure.** "The forest renders a median frame in 8.3 ms at 1920 x 1080 on an
   RTX 3080 Laptop GPU" matches `docs/nfr.md` (met, `cde2e966`), but the README's status line
   two paragraphs down says pre-alpha and the floor profile on the baseline class is not
   measured on a real card. Recommended: keep the sentence and add "the dev machine, not the
   baseline" so it is not read as the floor.
2. **The wishlist's order.** The far field is first and the README will gain it soon; the
   list otherwise mixes roadmap milestones, a backlog entry, an ADR and a reading list.
   Recommended: keep it, and at the next release cut it to the items with a milestone.

## The newcomer's path, as read

Clone, build and run work in order from the README: the quickstart's three commands parse and
the key table matches `--keys`. "What the engine does" is the feature list; "how a game uses
it" is now a short example and a link per crate into the consumer guide, whose quotes a gate
holds. The one gap left on that path is `flythrough.md`'s length, above.
