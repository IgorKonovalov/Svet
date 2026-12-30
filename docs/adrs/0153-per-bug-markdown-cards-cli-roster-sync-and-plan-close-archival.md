# ADR-0153: Per-bug Markdown cards, CLI roster sync and plan-close archival

> **Status:** proposed
> **Date:** 2026-12-30
> **Related plan(s):** [Plan 0225](../plans/0225-per-bug-tracker-cli-and-seed-corpus.md)

## Context

Showcase shoots, owner look windows and overnight audits surface concrete visual, shader, physics, protocol and workflow defects faster than individual feature plans pick them up — a single four-clip `v0.104.0` media shoot surfaced eleven distinct defects across `apps/flythrough`, `svet-render` and `svet-sim`. Recording defects in ad-hoc external markdown notes (`~/Work/svet-media/drafts/*-field-test-notes.md`) leaves them without stable IDs, machine-queryable lifecycle states or CI link/path verification, while mixing them into `docs/backlog.md` and `docs/backlog/*.md` blurs shipped behavior that is broken with future capabilities we have not built yet and consumes `docs/backlog.md`'s `3,000`-word budget ([Plan 0220](../plans/0220-small-residency-settle-device-lost-and-knob-cleanup.md)).

The engine is operated concurrently by humans and autonomous agent lanes across multiple git worktrees (`docs/roadmap.md` two-workflow goal; [Plan 0213](../plans/done/0213-lean-lane-bootstrap-target-budget-and-sparse-docs.md)). Any in-tree bug tracker must satisfy four constraints at once: parallel `plan-*` and `chore-*` branches fixing or claiming different bugs must not collide on a single monolithic ledger file; both humans and agents need readable multi-line CLI repro commands (`--source`, `--seed`, `--eye`, `--inspect`) alongside sub-100 ms `--json` queries; CI must mechanically convict stale `taken` claims, broken `file:line` citations and drifted index tables without external network dependencies; and megabyte-scale fault stills must remain inspectable on the dev workstation without bloating public git clones.

## Decision

> We track concrete defects as individual Markdown cards at `docs/bugs/NNNN-<slug>.md` carrying strict YAML-delimited `key: value` frontmatter (`id`, `title`, `status: open | taken | fixed`, `severity: blocker | major | minor`, `area`, `found`, `cite`, `repro`, and conditional `still`, `owner`, `fixed_by`, `verify`), sync the active `open`/`taken` table in `docs/bugs/README.md` (`<!-- roster:begin cap=320 -->`) via a zero-dependency Node CLI (`scripts/bugs.mjs`), archive fixed cards via `git mv` into `docs/bugs/fixed/NNNN-<slug>.md` (excluded from sparse `plan-*` worktrees alongside `docs/plans/done/`, and auto-archived by `scripts/close-plan.mjs` for `owner: plan:MMMM` claims), keep raw fault stills outside git under `~/Work/svet-live-archive/owner-stills/bugs/` unless already tracked under `docs/images/`, and gate schema, citation, roster and owner hygiene in `scripts/ci-cheap.mjs` (`node scripts/bugs.mjs check`).

## Consequences

### Positive
- **Zero merge contention on independent fixes:** Two lanes fixing or claiming `BUG-0005` and `BUG-0008` touch separate files (`git mv` into `docs/bugs/fixed/`), and any `docs/bugs/README.md` conflict on `main` resolves deterministically via `node scripts/bugs.mjs sync`.
- **First-class human and agent ergonomics (`+0` dependencies):** Humans read clean Markdown cards and a compact GitHub-rendered `docs/bugs/README.md` table; agents create, filter, claim and close bugs via `node scripts/bugs.mjs {new,list --json,show,take,release,fix,sync,check}` using Node's standard library only.
- **Automated close and CI hygiene:** `scripts/close-plan.mjs MMMM` closes `owner: plan:MMMM` bugs atomically with link rewriting (refusing to close if `verify:` is missing), pure `docs/bugs/` pushes skip 1-hour Cargo CI builds while running `bugs.mjs check` in `< 100 ms`, and sparse `plan-*` worktrees pay zero context or disk cost for `docs/bugs/fixed/`.
- **Lean feature backlog and repository size:** Concrete defects leave `docs/backlog.md` for `docs/bugs/`, and raw debug PNG/JPG fault stills live in durable `~/Work/svet-live-archive/owner-stills/bugs/` rather than git objects.

### Negative
- **One file per archived bug in `docs/bugs/fixed/`:** Over hundreds of closed bugs, `docs/bugs/fixed/` accumulates small Markdown cards in full checkouts (mitigated on active `plan-*` lanes by sparse-skipping `!/docs/bugs/fixed/` in `scripts/lane.sh` and querying via `git ls-files` so ID allocation never collides).
- **Local-only fault stills:** `still:` paths under `~/Work/svet-live-archive/owner-stills/bugs/` exist on the dev machine rather than public GitHub clones; every card must therefore carry a self-contained deterministic `repro:` command (`--source`, `--seed`, `--eye`/`--shot` or test invocation) that regenerates the symptom anywhere.
- **Generated index discipline:** Hand-editing the roster table in `docs/bugs/README.md` without updating card frontmatter fails `bugs.mjs check`; edits must go through `scripts/bugs.mjs` or finish with `node scripts/bugs.mjs sync`.

## Alternatives considered

### Alternative A: Single append/keyed `docs/bugs/bugs.jsonl` ledger with generated `README.md`
Storing all bugs in one `docs/bugs/bugs.jsonl` file makes `jq` one-liners trivial and avoids per-bug files, but multi-line `flythrough` repro commands, stack traces and symptom notes become awkward escaped JSON strings in `git diff`, and parallel worktrees claiming or closing bugs modify adjacent lines of the same file on every status transition.

### Alternative B: Area-sharded Markdown files (`docs/bugs/<area>.md`) mirroring `docs/backlog/`
Grouping bugs as headings inside `docs/bugs/render.md`, `docs/bugs/flythrough.md` and `docs/bugs/world.md` keeps file count constant, but concurrent render or testbed fixes still contend on the same area file, archiving fixed bugs requires custom section-splicing scripts instead of `git mv` + `close-plan.mjs` link rewriting, and open area files grow noisy without frontmatter-driven JSON filtering.

### Alternative C: GitHub Issues or committing downscaled fault stills under `docs/bugs/stills/`
Tracking bugs exclusively in GitHub Issues breaks offline/worktree atomicity, headless CI verification of `owner: plan:MMMM` transitions and branch-local chore fixes. Committing fault PNG/WebP crops under `docs/bugs/stills/` would keep visual evidence inside clones, but permanently inflates `.git` packfiles for ephemeral defects whose ground-truth repro is already a deterministic seeded CLI command.

## Outcome

_(Appended only at acceptance if implementation falsified something above; dated; never rewrite.)_
