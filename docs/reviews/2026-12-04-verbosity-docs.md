# Verbosity review, 2026-12-04: plans, records, indexes and the agent-facing text

> **Written:** 2026-12-04, on main at `4ab64361`, in the `review-verbosity` worktree.
> **Read-only:** no cargo, no GPU. Figures are `wc -w`, `git show <commit>:<file> | wc -w` and
> small scripts over the tree; each table names its source.
> **Asked for by the owner:** "plans and documentation probably overly verbose too, we should
> check it."
> **Lens:** does each document say what its reader needs in the fewest words, and does it have
> a reader. Builds on [the process review](2026-12-04-overcomplication-process.md) (amendment
> stacks, the plan cap, the changelog's cadence: not repeated here) and
> [the docs audit of 2026-12-01](2026-12-01-docs-audit.md) (README, `nfr.md`, `flythrough.md`,
> `development.md`, the roadmap: only what is still owed is listed). The harness files cited
> (`.claude/...`, the memory index) are outside the public repo and named without links.
> **Not a plan or an ADR.** Every change is the owner's pick (questions at the end).

**Verdict: the sentences are not the problem. A fresh plan or ADR is dense, and its done-whens,
figures and rejected alternatives are earned. The words go to three other places: the same
facts written again at every stop of the chain (backlog, ADR, plan, index, changelog), history
kept in the files that are read every session (the plans index, header blocks), and section
lengths that passed the templates' own limits several times over. The cuts that pay are in
the few files every agent reads, not in the 2.5 million words nobody reads twice.**

## The figures

| What | Figure | Source |
|---|---|---|
| Markdown under `docs/` | 2,528,643 words; 1,420,249 on 2026-11-20 | `wc -w`, `git show 2392f16b:` |
| Growth | 1.1 million words in 14 days, about 79,000 a day (5.5 hours of reading a day at 240 words a minute) | the same |
| Where it is | closed plans 1,166k, readings logs 705k, ADRs 218k, active plans 183k, reviews 81k, `nfr/` 58k | `wc -w` per directory |
| A closed plan | median 8,212 words, 90th percentile 21,218, largest 48,493 | `docs/plans/done` |
| A closed plan, by section | phases 30 %, implementation log 21 %, amendments 19 %, the rest 30 % | headings matched by name |
| An active plan | median 4,779 words; the ADRs its header names add a median 10,802 | the header block's `ADR-NNNN` |
| A plan's header block (before the TL;DR) | median 387 words active, 315 closed; the longest status line is 1,029 words (Plan 0096) | script |
| A phase's `What` | median 85 words, 90th percentile 245; the template says one sentence | 1,011 phases |
| A phase's `Done when` | median 135 words, 90th percentile 394 | 1,030 phases |
| An ADR | median 1,547 words; Decision median 306 (template: one paragraph); alternatives median 4, 90th percentile 7 (template: "more than three usually means padding") | 108 ADRs |
| ADR words by section | decision 21 %, consequences 18 %, context 18 %, alternatives 17 % | headings matched by name |
| Sentence length | mean 28 words, 90th percentile 53, in plans and ADRs alike | prose only, tables and code out |
| ADR file names | median 87 characters, longest 143 | `ls docs/adrs` |
| `docs/plans/README.md` | 11,719 words (5,840 on 2026-11-20); it calls itself "the one-minute view" | `wc -w` |
| `CHANGELOG.md` | 40,858 words, 101 versions; the last ten entries average 839 words, the median entry 334 | split on `## [` |
| `docs/flythrough.md` | 16,229 words; 13,210 on the day its cut was approved (2026-12-01) | `git show` |
| `docs/nfr.md` | 4,962 words; 4,091 at its rewrite three days ago (`71c523b4`) | `git show` |
| `docs/backlog.md` | 12,095 words, 100 entries, median 106 words; 8 entries over its own ten-line rule | script |
| Agent-facing text | `CLAUDE.md` 2,593; the three skills 7,673; their references 5,037; the memory index 1,918 | `wc -w` |
| Comment lines against code lines | `svet-render` 0.22, `svet-world` 0.22, WGSL 0.36, `exposure.rs` 0.41 | script |

Tokens below are estimated at 1.5 a word (the tree averages 6.2 characters a word).

**What a session reads before it starts its task** (the skills and `CLAUDE.md` say so):

| Session | Reads | Words | Tokens, about |
|---|---|---|---|
| Any agent | `CLAUDE.md`, the memory index | 4,500 | 7,000 |
| Architect (interview or close) | the above, its skill, roadmap, backlog, plans index, `nfr.md` | 52,800 | 79,000 |
| Dev lane (median plan) | the above, its skill, lane rules, the plan, its ADRs | 24,400 | 37,000 |
| Dev lane on Plan 0033 | the same with a 29,090-word plan and 25,479 words of ADRs | 63,400 | 95,000 |
| Close review (median) | the architect's load, the plan (8,212), its log's tail | 61,000 and up | 92,000 |

The owner's side cannot be measured from the tree. The arithmetic says he does not read most
of it: 79,000 new words a day is more than a working day's reading. So the real readers are an
agent at a plan's start, an agent at its close, and the owner on the TL;DR and the questions.

## Findings, ranked by reading saved over risk

### 1. The plans index is history, and every architect session reads it

**What is verbose.** `docs/plans/README.md`, 11,719 words. By section: six dated sequences
stacked oldest last, 6,100 words, of which the 2026-11-10 one is 4,581 words and names a
closed plan 33 times; "Recently closed", 3,142 words, lists all 106 closed plans under a
convention that reads "a closed plan leaves this table; `done/` records it"; the "Next free
number" line is one 592-word sentence (the ADR index's is 379). The live content, the active
roster, is 989 words.

**Who reads it.** Every architect and orchestrator session ("read this each session"), about
17,000 tokens each time, to find 27 rows.

**The simpler form.** The roster, one current sequence, the next free number as a number, and
the conventions: about 1,500 words. A new sequence replaces the old one. Closed plans are
`ls docs/plans/done`. The ADR index's line gets the same treatment.

**What is lost.** The dated record of why an order changed. It is in `git log -p` on this
file, and the reasons that still bind are in the plans' own `Runs:` lines.
**Effort:** an hour, plus a word cap in `check-index-rows.mjs` (it already parses the file).
**Confidence:** high.

### 2. The same facts are written at every stop of the chain

**What is verbose.** Followed for one change, the landing fade: the reading "3.21 of 3.61 GB,
89 %" and "15.5 to 18.3 MB" stands in the closed Plan 0111, the backlog archive, ADR-0108's
Context (297 words) and Plan 0131's Context (227 words), and again in the plan's TL;DR and
Budgets table. The mechanism (the four fade words) is written in the ADR's Decision (559
words), the plan's Decision, Phase 2's `What` (153 words) and Data shapes. At the close it
will be written twice more, in the changelog and an index row. No copy is padded; there are
five of them.

This is where the template drift comes from. The template's `What` is one sentence and the
median is 85 words, because `What` restates the design. The ADR's Decision is "one paragraph"
and the median is 306, because it carries the data layout the plan's Data shapes also carries.

**Who reads it.** The dev agent reads the plan and its ADRs in full, so it reads each fact
three or four times; the close reviewer the same. A copy that drifts (an amended bar in one
place) is the reader's to reconcile.

**The simpler form.** One home per kind of fact, and the others cite it:

- Why and what was rejected: the ADR. A plan with an ADR has no Context or Decision section
  beyond two sentences and the citation.
- Layouts and signatures: the plan's Data shapes. The ADR's Decision states the rule, not the
  word offsets.
- Readings: the log or `docs/nfr/`, cited once with the figure that matters.
- `What`: what this phase adds that the Decision does not say (the scope cut, the setting it
  hides behind), in at most three sentences.

**What is lost.** A plan that reads alone without its ADR open. The dev skill already makes
the agent read both, so nothing an agent uses. The owner loses a self-contained plan; the
TL;DR stays for that. **Effort:** template and skill text, an hour; applies to new plans only.
**Confidence:** high for the rule; the saving is about a fifth of a new plan and a third of a
new ADR by the samples below, not more.

### 3. Header blocks carry relations and history

**What is verbose.** The block above a plan's TL;DR has a median of 387 words. It holds the
status with the owner's answers and the drafting story, the source entry, a gloss for every
related ADR, the slot, and naming notes. Status lines run to 1,029 words. ADR headers carry
full links with 87-character file names and a gloss each. Titles are sentences: ADR-0079's
file name is 143 characters, and every link to it repeats them.

**Who reads it.** Everyone who opens the file, first.

**The simpler form.** `Status:` is one word and a date. `Related ADRs:` is numbers. `Runs:` is
one line. The owner's answers are already in the Owner questions section; the drafting story
is in git. A new title is at most eight words, and the file name follows it. Existing files
keep their names (links, append-only ADRs).

**What is lost.** Nothing that is not elsewhere in the same file. **Effort:** template text,
plus one line in `check-plan-size.mjs` for the status line's length. **Confidence:** high.

### 4. The docs audit's approved cuts are half done and untracked

The owner approved on 2026-12-01 that `flythrough.md` points at `--help` and loses its flag
copy. The page has grown from 13,210 to 16,229 words since, and Plan 0130 added five more
flags to it. The roadmap's roster headings (approved as the limited rewrite) still stand: the
M7 heading is one 300-word line, M6's about 200. Neither item is in the backlog or a plan.
`nfr.md` was cut as approved and has grown 21 % in three days, by the close ceremonies.

**The simpler form.** Do the two owed cuts as one docs chore, add them to the backlog today,
and hold `nfr.md` with a word cap in a gate, since a rule alone did not hold it for a week.
The roadmap's per-milestone detail stays, as the owner answered. **Effort:** the page is half
a day with its `dev` chore (the long form into the module docs); the headings twenty minutes.
**Confidence:** high; this is already decided.

### 5. Changelog entries grow, for one consumer

**What is verbose.** The last ten entries average 839 words against a median of 334. An entry
lists fly-through flags, script changes, example paths and test moves beside the API changes.

**Who reads it.** A consumer upgrading; today that is the owner's own game. The architect
writes it at every close.

**The simpler form.** An entry is what a consumer must act on: breaking changes with the new
call, added API, changed defaults that move the image. The testbed, scripts and tests are in
the plan. About 150 words. If the process review's question 8 (changelog at release tags) is
taken, this is the format of the release entry.

**What is lost.** The changelog as a diary of the testbed. **Effort:** skill text.
**Confidence:** medium, for the reason the process review gives: the owner may read it.

### 6. Close-review leftovers are a quarter of the backlog

The backlog was trimmed on 2026-12-03 and its entries are the right length (median 106
words). The exception is "Close-review leftovers, by plan": 3,080 of 12,095 words, with
entries of 396 and 489 words that list small code fixes. The architect reads the whole file
at every interview and close. A leftover is one line with a file and a symbol; a list of
more than five is a chore plan (Plan 0130 was one), not a backlog entry. **Effort:** skill
text. **Confidence:** medium.

### 7. Default constants document their own decision history

**What is verbose.** Comments are in proportion across the crates (0.22 lines a code line)
and almost none narrate history. The exception is the defaults: `exposure.rs` documents
`DEFAULT_SKY_ANCHOR_FLOOR` in 69 words that name two plans, a window, the arm it beat and
readings on a forest "Plan 0116 regrew", and the same text is repeated on the associated
constant thirty lines below. About 20 comment lines in `svet-render/src` cite the owner or a
window. This is the decision record `CLAUDE.md` says stays in `docs/`.

**The simpler form.** The value, what it means, one citation; the alias constant says
"see" and the name. Sample 4 below. **What is lost.** Nothing: the plan holds the window.
**Effort:** fold into the next chore that touches each file; no sweep. **Confidence:** medium
(the gate cannot tell a mechanism from a verdict, so this stays a review item).

### 8. The memory index is mostly old restart points

The memory index is 85 lines and 1,918 words, loaded by every agent, sub-agents included. 27
lines are standing feedback, which is its purpose. About 30 are dated states of lanes and
drafts from October and November, most superseded ("superseded by the entry below" appears in
the index itself). **The simpler form:** feedback and reference entries, and the one current
restart point; the rest deleted (the tree and git hold what happened). About 700 words.
**Effort:** twenty minutes. **Confidence:** high.

## Samples: before and after

Each "after" is what I judge the right length. Counts are `wc -w`.

### Sample 1: a plan's header block (Plan 0131), 233 words to 56

Before: the status with three owner answers and the drafting story, the source entry with two
logs, seven ADRs each with a gloss, the slot with the files shared with Plan 0124, the commit
it was drafted on and six post-merge names.

After:

```text
> **Status:** approved 2026-12-03
> **Milestone:** cross-cutting (the bake thread's cost on streamed scenes, `docs/nfr.md` section 2)
> **Related ADRs:** ADR-0108 (link; proposed with this plan); touches ADR-0053,
> ADR-0076, ADR-0079, ADR-0082, ADR-0083, ADR-0103
> **Runs:** after Plan 0124 merges (same store reads and landing branch), beside Plan 0129
> **Names:** Plan 0125's post-merge forms (`svet_render::bake::*`)
```

Lost: the owner's answers (they stand in the plan's Owner questions) and the source entry
(the ADR names it).

### Sample 2: a plan phase (Plan 0131 Phase 2), 415 words to 316

The `What` goes from 153 words to 54. The done-when (240 words: four named tests with their
counts, tolerances and wall times) is kept word for word.

```text
- **What:** ADR-0108 for the refade case only (a block replacing one of the same layout),
  behind `QueueSettings::bake_fade`: `cpu` (the default this phase) or `shader`. A first
  landing still fades on the CPU. Every value read of a record in `temporal.wgsl` and
  `hit.wgsl` goes through the read helper; flags and masks stay direct reads.
```

Lost: the restatement of where `refade` places the block and when the old place is freed,
which is the ADR's Decision and the first done-when. This is the honest size of the cut on a
phase: a quarter, all of it from `What`.

### Sample 3: an ADR section (ADR-0108, Context), 297 words to 138

```text
## Context

A landing that fades (a block replacing one of the same layout, or a first block where the
missing-light chain answered) is written 18 times: `BakeQueue::advance_fades` mixes every
fading block on the CPU each step for `FADE` = 16 frames, and `Store::show` writes the block,
its summary and its parents again. On the quiet headless outdoor (RTX 3080 Laptop,
`5301e227`) the shows are 89 % of the bytes applied (3.21 of 3.61 GB), and a window move's
slab lands 7 to 9 frames late behind them (`docs/plans/logs/0117.md`).

The light pass already knows the frame a block reached the GPU: the render half stamps
`LANDED_AT` at apply and `pair.wgsl` fades by it.

The constraint: the image must match today's fade to within the CPU repack's rounding and
never step (stable image first; ADR-0076 rules 3 and 6).
```

Lost: the per-step byte averages and the waiting megabytes (in the log and the plan's Budgets
table). The five alternatives of this ADR are one short paragraph each and stay as they are.

### Sample 4: a backlog entry ("Auto exposure moves too hard"), 225 words to 118

```text
The owner wants the eye to compensate half as much: where it now moves 3 EV, 1.5. That is a
strength `k` on the metered target around a pivot (the sky anchor's sunlit exposure):
`target = pivot + k (metered - pivot)`, `k` 1 today. It is how far the eye moves, not how
fast; narrowing the clamps instead would stop hard at the range's edge. Same eye as the
pit-mouth entry below. **Pick up:** a chore: `k` as a render setting (default 1), then a
window with 1, 0.75 and 0.5 at a pit mouth, the cave and a forest turn; re-bless the auto
exposure goldens at the pick.
```

Lost: the wobble reading that prompted it and the clamp names (the triage review holds both).

### Sample 5: a default's doc comment (`exposure.rs`), 69 words to 34

```text
/// [`AutoExposure::sky_anchor_floor`]'s default: the anchor holds in full while 1/16 of the
/// floor's hemisphere is open sky. A forest floor reads 0.10 to 0.17, a deep tunnel 0.012
/// (Plan 0128 Phase 5).
```

Lost: which window picked it and the arm it beat, which Plan 0128 records.

## Keep as is

- **Done-whens.** A median of 135 words buys a named test, the claim it defends, the worked
  figure and the wall time. This is what the close review reads against. Do not cap it.
- **ADR alternatives and Negative consequences.** One paragraph each in the recent ADRs, with
  the decisive reason. Four is the median; the ones over seven are the long light ADRs, and
  those rejections were real.
- **Budgets tables** in plans: base, bar, how. Dense and used.
- **The readings logs** (705k words). They are the dump the plans and `nfr.md` were emptied
  into, raw tables with machine and commit, and lane rule 9a already stops agents reading
  them whole. Their size costs disk, not attention.
- **Closed plans.** 1.17 million words that nobody should rewrite. They are read by `grep`.
- **The skills and `CLAUDE.md`.** 15,300 words in all, 354 lines added in two weeks while the
  docs doubled. They are short for what they govern. The process review's finding 8 (lane
  rules as scripts) is the right cut there; a condensing pass would save about 2,000 tokens a
  session and risk dropping a rule that an incident paid for.
- **README, the consumer guide, `development.md`.** Sized for a person, checked by gates, and
  the owner said to leave the README.
- **The backlog's entry format** and its archive: the 2026-12-03 trim worked.
- **The roadmap's per-milestone detail:** the owner's answer of 2026-12-01 stands.

## What this adds up to

| Change | Words saved | Who saves them |
|---|---|---|
| The plans index to its roster and one sequence | about 10,000 a session | every architect and orchestrator session |
| The memory index trimmed | about 1,200 a session | every agent |
| One home per fact, short headers (new plans and ADRs) | about a fifth of a plan, a third of an ADR: some 3,000 a lane | each dev lane and close review |
| `flythrough.md` to its approved form | about 13,000 off the page | whoever opens it; agents grep it |
| Changelog entries at 150 words | about 700 a close | the architect writing, a consumer reading |

The first two are worth more than the rest together, and neither changes how anything is
written.

## Owner questions

1. **The plans index (finding 1).**
   (a) Cut it now to the roster, one current sequence, the number and the conventions, and
   cap it at 2,000 words in `check-index-rows.mjs`; the ADR index's "next free" line likewise.
   (b) Cut it now, no cap.
   (c) Leave it.
   **Recommended: (a).** The file's own convention already says this, and it did not hold
   without a gate.

2. **One home per fact (finding 2).** A style rule in the architect skill and the templates:
   a plan with an ADR cites it instead of restating Context and Decision; layouts live in
   Data shapes only; `What` is at most three sentences.
   (a) Adopt it for new plans and ADRs. (b) Adopt it, and make `check-plan-size.mjs` warn on
   a `What` over 60 words. (c) Leave as is.
   **Recommended: (a).** A word gate on `What` would push detail into the done-when, where
   it is harder to tell from the contract. Read two plans written under the rule, then decide
   on (b).

3. **Headers and titles (finding 3).** Status as one word and a date, ADRs as numbers, new
   titles of at most eight words.
   (a) Yes, with the status line's length in the plan-size gate. (b) Yes for headers, leave
   titles. (c) Leave as is.
   **Recommended: (a).** The long titles came from wanting the index row to explain the plan;
   the TL;DR does that.

4. **The docs audit's owed cuts (finding 4).** `flythrough.md` to `--help`, the roadmap's
   roster headings, and a word cap on `nfr.md`.
   (a) One docs chore now for the headings and the cap, the `flythrough.md` chore after Plan
   0129 moves its files, both entered in the backlog today.
   (b) Backlog entries only.
   **Recommended: (a).**

5. **Changelog entries (finding 5).** Consumer-facing changes only, about 150 words.
   (a) Yes. (b) Decide with the process review's question 8. (c) Leave as is.
   **Recommended: (b),** then (a) whichever cadence is picked.

6. **Close-review leftovers (finding 6).** One line each; more than five become a chore plan.
   (a) Yes. (b) Leave as is.
   **Recommended: (a).**

7. **The memory index (finding 8).** Trim to standing feedback, references and the current
   restart point.
   (a) Yes, now, with the owner glancing at the deletions. (b) Leave as is.
   **Recommended: (a).**

8. **A condensing pass on the skills and `CLAUDE.md`.**
   (a) No pass; take the process review's lane wrappers instead. (b) A one-time pass.
   **Recommended: (a).** They are the one place where the text is already at its length.

9. **What do you read?** This review assumes the owner reads a plan's TL;DR and its Owner
   questions, and little else. If that is right, a draft could be judged by those two
   sections alone and the rest written for the dev agent, more tersely still. If you read
   the phases, say so, and finding 2's rule keeps them readable alone.

## Owner answers (2026-12-04)

1. **(a)** The plans index is cut now to the roster, one sequence, the next number and the
   conventions, under a 2,000-word cap; the ADR index likewise.
2. **Not adopted as a rule** (one home per fact). The gate's warning on a phase `What` over 60
   words is wanted.
3. **(a)** Short headers and titles: the status is one word and a date, related ADRs are
   numbers, a new title is at most eight words, and the plan-size gate checks the status
   line's length.
4. **(a)** One docs chore now for the roadmap's roster headings and a word cap on `nfr.md`;
   the `flythrough.md` cut after Plan 0129; both in the backlog today.
5. Changelog entries are consumer-facing only, about 150 words, written at release tags.
6. **Not adopted** (the close-review leftovers rule).
7. The memory index is trimmed; the orchestrator does it.
8. **(a)** No condensing pass on the skills.
9. The owner reads the TL;DR and the owner questions only.

**What carries them.** 1: done with these answers (the plans index from 11,719 words to under
1,500; the ADR index's "next free" line a number); the cap itself in
`scripts/check-index-rows.mjs` is a dev chore. The ADR index's roster alone is over 2,000
words, one row an ADR, so its cap is set by that chore, not here. 2 and 3: the architect
skill and its plan template; the two checks in `scripts/check-plan-size.mjs` are a dev
chore. 4: the roadmap's headings done with these answers; the `nfr.md` cap and the
`flythrough.md` cut are backlog entries of this date. 5 and 9: the architect skill.
