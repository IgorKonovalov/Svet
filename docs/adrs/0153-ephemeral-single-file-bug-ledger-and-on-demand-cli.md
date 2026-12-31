# ADR-0153: Ephemeral single-file bug ledger and on-demand CLI

> **Status:** accepted
> **Date:** 2026-12-30
> **Related plan(s):** [Plan 0225](../plans/done/0225-lean-bug-ledger-cli-and-seed-corpus.md)

## Context

Showcase shoots and look windows regularly uncover concrete defects (eleven during the `2026-12-30` `v0.104.0` X shoot alone), while seven older defects sit mixed into feature-oriented `docs/backlog/*.md`. We need stable `BUG-NNNN` IDs, `file:line` citations and reproducible `--source`/`--seed`/`--eye` commands so bugs do not vanish into external scratch files or consume `docs/backlog.md`'s `3,000`-word feature budget ([Plan 0220](../plans/done/0220-small-residency-settle-device-lost-and-knob-cleanup.md)).

At the same time, heavy bug-tracking ceremony slows development down. A directory of per-bug files and permanent `fixed/` archives bloats the repository; loading the full bug list at every agent session start wastes context on unrelated work; and requiring a dedicated regression test or verification-field gate for every bug inflates test compile/gate times when many visual, rig or scene-table fixes are better folded into an existing test or checked visually.

## Decision

> We store only active (`open` or `taken:plan:MMMM`) defects in a single compact file, `docs/bugs.md`, headed by a monotonic `<!-- next-bug: NNNN -->` counter, cap each entry at `<= 8` lines (`### BUG-NNNN [severity · area · state] Title` plus `Cite`, `Repro` and 1–2 symptom lines), delete entries immediately on fix (`scripts/bugs.mjs fix` in chores, or automatic removal in `scripts/close-plan.mjs MMMM` with zero preflight blockers — leaving `git log -S BUG-NNNN` as the sole archive), require no agent to read `docs/bugs.md` at session start (agents query `node scripts/bugs.mjs list --area <target>` only on demand), require no standalone test per bug (fold assertions into existing tests where cheap, or verify manually/visually), keep fault stills outside git under `~/Work/svet-live-archive/owner-stills/bugs/`, and enforce only fast anti-rot invariants in `ci-cheap.mjs` (`node scripts/bugs.mjs check`).

## Consequences

### Positive
- **Zero file or archive sprawl:** One file (`docs/bugs.md`) holds only what is broken right now; fixed bugs add `0` permanent files because `git log -S BUG-NNNN -p docs/bugs.md` preserves history for free.
- **Zero default agent context tax:** No skill reads `docs/bugs.md` on startup; `node scripts/bugs.mjs list --area svet-render` returns 1 line per matching bug in `< 20 ms` only when planning or sweeping that area.
- **Zero test or close bureaucracy:** `dev` adds no standalone test just to appease a tracker field (folding into an existing test or checking visually as appropriate), and `scripts/close-plan.mjs` cleans up `taken:plan:MMMM` entries automatically without blocking plan close.
- **Mechanical anti-bloat & path hygiene:** `bugs.mjs check` convicts `> 8`-line bug essays, missing cited repo files, regressed `next-bug` counters and orphaned `taken:plan:MMMM` pointers to closed plans in `< 20 ms`.

### Negative
- **History lives in `git log` rather than browsable files:** Inspecting a fixed bug requires `git log -S BUG-NNNN -p docs/bugs.md` or reading the fixing commit/plan rather than opening an archived markdown file.
- **Shared file on simultaneous chore edits:** Two concurrent branches editing adjacent stanzas in `docs/bugs.md` can conflict on merge (mitigated because `taken:plan:MMMM` is set on `main` at plan approval and deleted on `main` by `close-plan.mjs`, so active `plan-*` worktrees never touch `docs/bugs.md`).

## Alternatives considered

### Alternative A: Per-bug Markdown cards (`docs/bugs/NNNN-*.md`) with a `docs/bugs/fixed/` archive and `verify:` gate
Giving every bug its own YAML-frontmatter file, synced `docs/bugs/README.md` roster, `docs/bugs/fixed/` archive directory and mandatory `verify:` close-plan preflight avoids single-file conflicts, but multiplies repository file count forever, needs sparse-checkout exclusions and link-rewriting machinery, and slows plan closes with verification-metadata ceremony.

### Alternative B: Single `docs/bugs.jsonl` ledger keeping closed records
Storing all open and closed bugs as JSONL lines makes `jq` queries easy, but closed rows accumulate forever, multi-line CLI repro commands read poorly in human diffs, and JSONL still conflicts when adjacent lines change.

### Alternative C: External scratch notes (`~/Work/svet-media/drafts/`) plus `docs/backlog.md`
Keeping shoot notes outside git and parking engine defects in `docs/backlog/*.md` adds no script, but mixes broken shipped behavior into the feature backlog (`<= 3,000` words), gives bugs no stable IDs, and leaves stale `file:line` paths unchecked after refactors.

## Outcome

_(Appended only at acceptance if implementation falsified something above; dated; never rewrite.)_
