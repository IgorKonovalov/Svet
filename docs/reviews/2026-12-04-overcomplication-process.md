# Overcomplication review, 2026-12-04: how the work is specified, measured and tested

> **Written:** 2026-12-04, on main at `cd70ca4b` (v0.96.0), in the `review-overcomplication`
> worktree. **Read-only:** no cargo, no GPU, no nextest run (six lanes held the machine). The
> twelve `scripts/check-*.mjs` gates, `scripts/loc.mjs` and `scripts/velocity.mjs` were run; the
> rest is `git log`, `wc` and `grep` over the tree, plus the lane branch `plan-0124` at
> `f5655dd8` for Plan 0124's amendments, which are not on main yet.
> **Asked for by the owner:** "any other things that we overcomplicate? I want independent
> review on overcomplication."
> **Lens:** plans, bars, readings, amendments, test rigs, tiers, gates and the lane rules. A
> second review written the same day takes the other lens. The harness files cited
> (`.claude/skills/...`) live outside the public repo and are named without links.
> **What this is not:** a plan or an ADR. Every change below is the owner's pick (questions at
> the end).

**Verdict: the rigor that guards determinism, the image tests and the close review is earned.
The overcomplication is in one loop: a look-driven plan carries numeric bars and stop rules
before the owner's window, the bars miss, an architect amendment restates them, and the window
then decides by eye anyway. Everything else on this list is smaller, and most of it is a side
effect of that loop.**

## The figures behind the verdict

All counts are of the tree on the day; the command is named so they can be re-read.

| What | Figure | Source |
|---|---|---|
| Markdown under `docs/` against functional code | 195,350 lines against 137,619 | `node scripts/loc.mjs` |
| The fly-through testbed against the renderer | 52,626 code + 64,818 test lines against 40,261 + 19,416 | `node scripts/loc.mjs` |
| Commits since 2026-11-01, all branches | 2,592: 1,225 `docs`, 396 merges, 763 `feat/fix/perf/test/refactor` | `git log --all --since=2026-11-01` |
| Of those, subjects with "amend" / "restat" / "missed" | 306 / 65 / 38 | the same, `--grep` |
| `## Amended` and `## Re-read` sections, all plans | 120 on main, in 25 plans | `grep -c -E '^## (Amended\|Re-read)'` |
| The longest chains | 0105: 15 sections; 0099: 14; 0086: 11; 0033: 10; 0111: 9 | the same |
| Plan 0124 on its lane | 462 lines at approval, 1,064 six and a half hours later; five sections dated 2026-12-04 | `git show plan-0124:...` |
| Phase labels with a letter or a prime (`6a'`, `7b3`) | 142 of 1,087 phase headings | `grep` over `docs/plans` |
| The readings logs | 71 files, 53,911 lines; 34,339 added since 2026-11-20 | `wc -l docs/plans/logs/*.md` |
| "loaded" or "indicative" / "void" in the readings logs | 183 / 25 mentions | `grep -ciE` |
| Fly-through flags | 247 distinct `"--flag"` literals in `apps/flythrough/src` | `grep -rhoE` |
| The fly-through's test support | 11,997 lines in 20 files; its examples 11,350 | `wc -l` |
| Tests behind `#[ignore = "soak"]` | 143; `sole:` 5; `mod reading` in 63 places | `grep -rn` |
| The twelve doc gates, run together | under 7 s, all exit 0 | timed here |

## Findings, ranked by time saved per week over risk

### 1. Bars, candidate rules and stop rules inside exploration phases

**What is complicated.** Lane rule 2b already says that before the owner's window "bars become
readings, taken when cheap and reported without stopping", and that a stop is only for a
design choice the plan does not make. The plans do not follow it. Plan 0124's Phases 2 and 3
are both marked exploration, and they carry:

- an expectation with a stop rule ("G2 and G3 read black where lit well over half ... If they
  do not, the defect is not what the review read: stop");
- a candidate rule that picks the arm for the window by arithmetic (bright-where-dark at most
  today's plus 0.01, the lowest black-where-lit, the cheaper hold breaks a tie within 0.01);
- a landing bar (`|e - r| / 16 + 2 / 255`) and a cost bar (0.5 ms, labelled a guess);
- 48 runs to fill the table (8 arm and hold pairs at 6 poses).

The lane stopped at Phase 2, 3 and 4, and again after a re-read. Each stop cost an architect
amendment of 100 to 150 lines. The first one found that the Phase 2 expectation could not be
met by construction: the figure is bounded by the share shown 0, which was 0.63. The landing
bar missed, was re-read on a new rig, missed again, and was moved to Plan 0131. The window
(Phase 6) has not happened yet; when it does, the owner picks the arm by eye.

Plan 0105 is the same loop to the end. It took fifteen amendments in two days and closed at
2,612 lines beside a 2,403-line readings log. The decisive entries are the owner's: "take it
to the window", then the window's pick, then a blind look answered "b is acceptable as well".
The headless figure that started the chain (4.53 levels against a floor of 4) is disclosed in
the status line as accepted by eye.

**Why it got that way.** Two good rules collide. "Decide by measurement" and "do the
arithmetic on every numeric done-when" (architect skill, Step 4) push the architect to write a
number wherever a phase has an outcome. The orchestrate rule "a fix that misses its bar once
goes to the architect" then turns every miss into an amendment. Rule 2b was added to stop
this, but the plan template still asks every phase for a behavioral done-when, so the bars
come back under other names: "Expected", "The candidate rule", "The landing".

**The simpler alternative.** In a phase marked exploration:

- The done-when is three things only: the arm is built behind a setting, its mode shows in the
  window, and a named reading table is in the log.
- No "expected" figure, no stop rule on a reading, no rule that picks the candidate. The
  window gets every arm that costs nothing when off (the owner's standing rule already keeps
  them as settings).
- The reading table goes to the owner with the window, as context for what he sees.
- An architect amendment before the window needs a design choice the plan does not make, or
  code that cannot work. A surprising reading is a log entry and a line in the window brief.
- Bars are written once, after the pick, by the last dev phase. That phase exists already.

**What it loses.** The stops did produce real knowledge. Plan 0124's first amendment found
that no pixel shows a ray's value and that a vertical face records 0.5, both of which changed
the horizon's form. That came from an architect reading the code, though, not from the bar: it
could have been the plan's own Phase 1 (the skill already asks for a spike that names the
source before a mechanism is written). The risk is a window that shows the owner arms that are
all wrong; the headless rehearsal sheet is the guard against that, and it stays.

**Effort.** About two hours: a paragraph in the architect skill and the plan template, one
line in the orchestrate skill, and a pass over the pre-window phases of the active look plans
(0124's remaining phases, 0131, 0127, 0116, 0081). **Confidence:** high. The loop is visible
in five closed plans and one open one, and the rule that fixes it is already written.

**Time saved.** On the 0124 and 0105 evidence, between half a night and a day of lane time for
each look plan, plus the owner's reading of each amendment's questions.

### 2. Amendments are appended, so a plan becomes a stack of patches

**What is complicated.** An amendment is a new dated `##` section at the end of the plan, or
in the middle. The phases above it are not edited, so the reader applies the patches in his
head. Plan 0033 is 2,137 lines with ten such sections. Its Phase 6 is written three times
(the body, "Phase 6, rewritten" in the 2026-11-26 re-read, and again as brief 6 under each
outcome in the 2026-12-01 section). It carries a name-mapping table from the plan's names to
the tree's. The
file has 40 commits and its render half has not started. Lane rule 9a tells every dev agent to
read its plan in full, so each fresh agent on 0033 pays for all of it.

`scripts/check-plan-size.mjs` caps the Implementation log at 150 lines and bans resume notes
in the body. It does not look at the plan's length, which is where the growth went: Plan
0124's log is inside the cap while the plan doubled overnight.

**Why it got that way.** ADRs are append-only once accepted, for good reason, and the habit
moved over to plans. A plan is not a decision record. It is an instruction to a dev agent, and
the history of an instruction is what `git log -p` is for.

**The simpler alternative.**

- An amendment edits the phase it changes, in place. It leaves one row in an `## Amendments`
  table: date, who, the phase, one sentence, the commit. The reasoning and the readings that
  led to it go to the readings log, where the lane's evidence already lives.
- A plan re-read against a changed tree (the 0033 kind) rewrites the plan and says so in the
  status line.
- The plan-size gate gains a cap on the whole plan. The median closed plan is 646 lines, so
  800 would bite only on the chains.
- Plan 0033 is rewritten once, after brief 0's pick, to the phases still to run.

**What it loses.** The in-file trail of why a bar moved, which a close review reads today. The
amendments table and the readings log keep the trail; the review follows a commit instead of
scrolling. One real hazard: a dev agent in flight must not find its phase changed under it.
That is already handled, since amendments are committed in a side worktree and the lane is
resumed with the commit named.

**Effort.** One hour for the skill text and the gate, then about half a day of architect time
for 0033. Closed plans stay as they are. **Confidence:** high for the rule, medium for the cap
(it wants a week of use before it becomes a CI failure).

### 3. Bars derived to the unit on quantities that vary from run to run

**What is complicated.** Plan 0124 Phase 4 set the footprint bar at 2,033 + 8 = 2,041 chunks.
The runs read 2,048 to 2,052. The same flags gave 6,018, 7,864 and 11,146 no-record rows in
three runs, because the stream workers' progress by frame 60 depends on the machine's load.
The owner's amendment restated the bar as 2,033 + 64, judged on fast starts only, with slow
starts listed apart. Plan 0121's bars were restated as milliseconds per chunk after
Phase 1, then three were missed, then re-read under the temperature gate. Plan 0111 has
phases 6a, 6a', 6a'' and 6e', with the bars of 6a' and 6e' restated after their readings.

**Why it got that way.** "Do the arithmetic on every numeric done-when" is exactly right for a
deterministic quantity: a radius-10 carve returns 4,169 voxels on every machine. It is wrong
for anything that depends on thread timing, streaming order or the clock, and the skill does
not separate the two.

**The simpler alternative.** Two classes of bar, named in the template:

- **Exact:** counts and hashes from deterministic code. Worked out to the unit, asserted in a
  test.
- **Noisy:** anything timed or order-dependent. Stated as a ratio against a control read in
  the same batch, with a margin no tighter than the spread of three control runs, which the
  phase reads first. Or stated as a property ("the footprint's chunks are all taken before any
  other full job"), which Plan 0124's take-order counter turned out to be able to check
  exactly.

**What it loses.** Nothing the bars were delivering: a bar tighter than the run-to-run spread
decides by luck. **Effort.** Thirty minutes of skill text. **Confidence:** high.

### 4. Absolute timing readings on a laptop that is running six lanes

**What is complicated.** A timed reading needs the perf lock, a load under 2, the CPU under
70 C, a stamp before and after, a profiler dump, and the label "loaded (indicative)" when it
could not wait (lane rules 6, 7 and 7b, `quiet-gate.sh`). The same binary read 16.4 and
21.4 ms a frame in one batch because the chip was at 94 C. The logs say "loaded" or
"indicative" 183 times and "void" 25 times. Meanwhile the orchestrator's job is to keep
several lanes building, which is what makes the machine loud.

**Why it got that way.** Each rule answers a real incident, and each is correct. Together they
try to make a thermally limited laptop into a benchmark rig while it compiles.

**The simpler alternative.**

- Inside a phase, a timing claim is a pair: base and change interleaved in one batch, judged
  as a ratio on the changed profiler scope. A pair survives load and heat, because both arms
  see the same machine. No quiet wait.
- Where a count stands in for time (scope calls, jobs, bytes uploaded, chunks taken), use the
  count. It is exact and needs no lock.
- Absolute milliseconds against `docs/nfr.md` are read once per plan, at the tip, in one quiet
  batch the orchestrator schedules when the lanes are idle.

**What it loses.** The per-phase absolute figure. A regression in absolute time that is not in
the changed scope shows up at the tip rather than at the phase; the profiler diff then names
it. **Effort.** One hour of rule text. **Confidence:** medium: perf plans (0117, 0121) are
where this matters, and one of them should try it before it becomes the rule.

### 5. Reading rigs land in the shipped testbed and stay

**What is complicated.** The fly-through is larger than the renderer, and its tests are larger
than both. Rule 2b says a reading runs from the untracked `live/`, a `mod reading` or the
strip tool. Plan 0124 nevertheless names `apps/flythrough/src/run/` for its rig, and the lane
branch has `no_record.rs` at 1,002 lines with four flags (`--read-no-record`, `-arms`,
`-steps`, `-rows`) and a section in `docs/flythrough.md`, all for one plan's exploration
phases. The flag count stands at 247. `apps/flythrough/tests/support/` holds settle, stillness,
aliasing, defects, wobble, cover and terms rigs, close to 12,000 lines.

**Why it got that way.** A rig needs the real frame loop, the flag is the quickest way to
reach it, and nothing removes a flag when its plan closes.

**The simpler alternative.** A reading rig that needs the frame loop goes in behind a cargo
feature (`readings`) or as an example, never as a default flag with a docs row. The close
ceremony gains one line: every flag and support module the plan added for a reading is
deleted, or promoted by name with the test that now uses it. A one-off census of flags with no
caller in `tests/`, `scripts/`, the tester or the docs' commands would say how many of the 247
are dead.

**What it loses.** Re-running an old reading without checking out its commit. That is rare,
and the readings log names the commit. **Effort.** A census is two hours; removing what it
finds is a chore of a day or two, best taken after Plan 0129 moves the runtime layer out of
the testbed. **Confidence:** medium. The size is certain; how much is dead needs the census.
The second review of today may cover the same code from the other side.

### 6. A soak tier of 143 tests that nothing runs on a schedule

**What is complicated.** Eight nextest profiles (quick, gpu, gate, soak, full, ci, ci-windows,
ci-soak) and four marks (the `gpu_` prefix, soak, sole, reading), with a 633-line
`scripts/test-changed.mjs` to select among them. The quick, gpu and gate tiers earn their
keep every phase. The soak tier does not: it left CI's schedule on 2026-12-01, the dev box's
weekly run has not happened since, and three soak tests were found red on main only because
Plan 0128 happened to run them. The triage of those three is itself a review document that
could not decide without a run.

**Why it got that way.** The owner cut soak from every gate for iteration speed (correctly:
across 43 plan logs it caught stale goldens, never an engine bug the gate missed). The tests
were kept, and their schedule was left to a manual habit.

**The simpler alternative.** Pick one of two, since the middle is the worst of both:

- Run it for real: a systemd timer on the dev box, weekly, at night, under the perf lock, with
  the failures appended to the backlog by name.
- Or cull it: each soak test is either shortened into the gate, kept as the `sole:` test of
  its mechanism, or deleted. The `full` and `ci-soak` profiles go with it.

**What it loses.** The cull loses long-series coverage of settle and stillness, which is the
owner's first priority (a stable image), so the timer is the safer pick. **Effort.** The timer
is an hour. The cull is a day of reading 143 tests. **Confidence:** high that the present
state is wrong, medium on which way to go.

### 7. Close ceremony and bookkeeping sized for a release, run twice a day

**What is complicated.** A close flips the status, moves the file, repairs links, runs four
doc gates twice, accepts ADRs, refreshes the plans index, the roadmap and `nfr.md`, bumps the
version, writes a changelog entry, checks the README's images and commits. 31 plans closed
since 2026-11-20, so this runs about twice a day. The version is at 0.96.0 after seven weeks,
`CHANGELOG.md` is 1,818 lines, the plans index is 594 lines, and `check-index-rows.mjs` (558
lines) exists to cap how much narration an index row may hold. Nearly half of all commits are
`docs`.

**Why it got that way.** Every step was added after something went stale.

**The simpler alternative.** Keep the fresh-session review and the gate run exactly as they
are. Thin the bookkeeping:

- The version and the changelog move at a release tag (when a tester archive or the consumer
  takes a build), not at every plan. Between tags a plan is named by its number and SHA.
- The roadmap is touched when a milestone's state changes, not at every close.
- The index row is the status and one line; the gate on its width then has little to do.

**What it loses.** A version per plan, which nothing consumes today (one consumer, the same
owner, tags only at releases). **Effort.** One hour of skill text. **Confidence:** medium: the
owner may value the changelog as his own reading of what landed.

### 8. Lane rules as prose incantations

**What is complicated.** `lane-rules.md` is 193 lines numbered 1, 2, 2a, 2b, 3 to 7, 7b, 8, 9,
9a, 9b, 9c, 10 to 13, most carrying an owner date. Rule 4 is one 25-line paragraph holding
three tiers of commands. Rules 5 and 6 spell out `systemd-run` with memory caps that depend on
the lane count and a `flock` that must sit outside the scope. Every dev agent reads all of it
and retypes the commands; two lanes have already broken the `pgrep` rule.

**Why it got that way.** Each incident added a sentence. The project's own rule says a rule
that keeps getting broken needs a mechanical gate, not another paragraph.

**The simpler alternative.** Two wrappers. `scripts/lane-run.sh [--gpu] -- <command>` takes
the lane count from an environment variable the orchestrator sets, applies the caps and takes
the lock. `scripts/lane-check.sh phase|tip` runs the right tiers. The rules then say "run
everything through `lane-run`; check a phase with `lane-check phase`", and rules 4 to 7 shrink
to a few lines. `shoot-images.mjs`, `rehearse-window.mjs` and `record-clip.sh` each build the
same command line by hand today and could call it.

**What it loses.** Nothing. **Effort.** Half a day with its test. **Confidence:** high.

### 9. Gates: cheap to run, a few heavier than their rule

**What is complicated.** Twelve `check-*.mjs` scripts and their fixtures come to about 4,000
lines of gate code, each with a seeded tree and most with a self-test. They run in under seven
seconds together and all pass, so their cost is only in writing and changing them. Three look
heavier than what they guard:

- `check-spelling.mjs`: 507 lines, a lexer and two fixture trees to keep a table of British
  spellings out of identifiers. Its allow-list has four rows. A word-list `grep` in CI would
  catch nearly all of it.
- `check-index-rows.mjs`: 558 lines to cap a row at 320 bytes (see finding 7).
- `check-file-size.mjs` is 78 lines and fine, but its caps are being hugged: 20 `src/` files
  sit between 1,100 and 1,200 lines and seven test files between 1,800 and 2,000. A plan note
  explains that a reading went into a new module because `planted.rs` "stood at 1,927 lines of
  the 2,000 cap". The gate moves lines between files; it does not make a module smaller.

**The simpler alternative.** Leave the gates. Stop writing a fixture tree and a self-test for
a gate whose rule is one regular expression. Read the file-size cap as a signal for the close
review (the largest-files list already feeds it), not as a target.

**What it loses.** Nothing measurable. **Effort.** None now; a habit for the next gate.
**Confidence:** medium. This one saves little, and is listed so the owner sees it was looked
at.

## Earned rigor: leave it

- **The determinism wall.** `check-determinism.mjs`, the clippy clock ban, the cross-platform
  vectors and `svet-dst`. It guards a non-negotiable, it is mechanical and it costs seconds.
- **The fresh-session close review that opens each named test and reads the assertion.** The
  2026-12-02 health review found no hollow test in the gate tier. That is this rule working.
- **The quick tier and `test-changed.mjs` per phase, the gate once at the close.** The re-cut
  of 2026-11-03 already took the cost out. Finding 6 is about soak only.
- **`check-test-clocks.mjs` and its allow-list.** A test that passes by a clock is a flake on
  a loaded laptop, and the gate is the only thing that will see the next one.
- **The perf lock, the memory caps and the deny hooks.** Each has a dated incident behind it
  (the oomd kill, the closed window). Finding 8 wraps them; it does not remove them.
- **Exploration mode itself, and "arms that cost nothing stay settings".** These are the
  simplifications. Finding 1 asks that the plans obey them.
- **The spike before a mechanism for a visual defect, and the profiler diff before acting on a
  timing surprise.** Both replaced nights of guessing (Plans 0047 and 0098).
- **The headless rehearsal before a window.** The owner's time is the scarce resource, and a
  window with two runs that render the same picture wastes it.
- **Goldens on lavapipe, readings on the RTX.** One adapter for proof keeps CI and the dev box
  comparable.
- **Doc links, comment hygiene, guide examples and the image manifest.** Sub-second gates
  over things that rot silently.

## Owner questions

1. **Exploration phases without bars (finding 1).**
   (a) Adopt it: no expected figure, stop rule or candidate rule before the window; every
   cheap arm goes to the window with the reading table; bars are written after the pick.
   (b) Keep bars before the window but cap the loop: one architect amendment for each plan
   before the window, and a second miss goes straight to the window.
   (c) Leave as is.
   **Recommended: (a).** It is rule 2b as already written.

2. **Amendments edit the plan in place (finding 2).**
   (a) Yes, with an amendments table and a whole-plan size cap in the gate (800 lines, as a
   warning for a week and a failure after).
   (b) Yes for new plans only, no cap.
   (c) Keep appending.
   **Recommended: (a).**

3. **Plan 0033.** Rewrite it once to the phases still to run, after brief 0's pick?
   (a) Yes, after brief 0. (b) Yes, now, with each option as a short branch. (c) No.
   **Recommended: (a).** Rewriting before the pick would write Phase 6 a fourth time.

4. **Two classes of bar, exact and noisy (finding 3).**
   (a) Adopt it. (b) Leave as is.
   **Recommended: (a).**

5. **Timing inside a phase as an interleaved pair or a count, absolute milliseconds once at
   the tip (finding 4).**
   (a) Try it on the next perf plan and judge after. (b) Adopt it now for every plan.
   (c) Leave the quiet gate at every timed phase.
   **Recommended: (a).**

6. **Reading rigs out of the default testbed (finding 5).**
   (a) A flag census now, the removal chore after Plan 0129, and the close-ceremony line from
   today. (b) The close-ceremony line only. (c) Leave as is.
   **Recommended: (a).**

7. **The soak tier (finding 6).**
   (a) A weekly timer on the dev box, at night, failures to the backlog.
   (b) Cull: shorten, mark `sole:` or delete each of the 143, and drop the `full` and
   `ci-soak` profiles.
   (c) Leave it manual.
   **Recommended: (a)**, because long series are what watch for flicker.

8. **Version and changelog at release tags, not at every close (finding 7).**
   (a) Yes. (b) Keep a version for each plan but drop the roadmap and index narration.
   (c) Leave as is.
   **Recommended: (a)**, unless the changelog is something the owner reads.

9. **Lane wrappers `lane-run` and `lane-check` (finding 8).**
   (a) Yes, as a chore now. (b) Later.
   **Recommended: (a).** It is half a day and removes the rules that get mistyped.

## Owner answers (2026-12-04)

1. **(a)** Exploration phases carry no bars before the window. A phase is done when the arm
   is built, shows its mode, and its reading table is logged. Bars are written once, after
   the pick. Code facts come from a Phase 1 spike.
2. **(a)** Amendments edit the plan in place with an amendments table; the reasoning goes to
   the readings log; a whole-plan cap of 800 lines, a warning for a week and a failure after.
3. **(a)** Plan 0033 is rewritten once, after brief 0's pick.
4. **(a)** Two classes of bar: exact, and noisy (a ratio against a same-batch control, or a
   property).
5. **(a)** Try in-phase timing as interleaved A/B pairs or counts on the next perf plan,
   absolute milliseconds once at the tip.
6. **(a)** A flag census now, a rig removal chore after Plan 0129, and from today a
   close-ceremony line: a plan's reading rigs go behind a feature or into an example, or are
   deleted, at its close.
7. **(a)** A weekly night soak timer on the dev box, failures to the backlog.
8. **(a)** Version bump and changelog at release tags only (the owner asks for a release),
   not per plan.
9. **(a)** `lane-run` and `lane-check` wrappers, as a chore now.

**New, from the owner's message of the same day** ("More code means less performance and more
bugs. We need a rule that would prevent such situations in the future, and scheduled
independent review."):

- **A weekly independent review.** Every week and at each milestone close, a fresh reviewer
  that wrote none of the code runs three lenses (engine mechanisms and knobs, process, doc
  verbosity) on the week's diff and writes `docs/reviews/<date>-weekly.md` with numbered owner
  questions. The orchestrator starts it in the first session of each week.
- **The growth rule**, in three parts. Every close review reads the plan's net added lines
  (code, tests, WGSL, flags, settings rows, from `scripts/loc.mjs`) and justifies the growth
  or lists what the plan removed. A plan whose mechanism replaces another removes the old one
  in the same plan or names the question it still answers; every plan has a required "What
  this removes" section beside "What this plan does NOT do". Budget caps sit in a gate,
  `scripts/check-budgets.mjs` with a caps file.

**What carries them.** 1, 2, 4, 6's close line, 8, the weekly review and the growth rule: the
architect and orchestrate skills, edited this day. 2's cap: `scripts/check-plan-size.mjs`,
owed to a dev chore. 3: a dated note in Plan 0033. 5 and 6's census and chore: backlog entries
of this date. 7: the timer, owed to the orchestrator. 9 and the budgets gate: dev chores, each
its own agent's.
