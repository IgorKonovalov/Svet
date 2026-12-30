# 0225: Per-bug tracker, CLI and seed corpus

> **Status:** draft 2026-12-30
> **Created:** 2026-12-30
> **Milestone:** M7 in `docs/roadmap.md`
> **Related ADRs:** ADR-0153

## TL;DR

We add a lightweight, git-tracked bug tracking system (`docs/bugs/NNNN-<slug>.md` -> `docs/bugs/fixed/`, `docs/bugs/README.md`, and zero-dependency `scripts/bugs.mjs`) so concrete visual, shader, physics, protocol and workflow defects carry stable `BUG-NNNN` IDs, reproducible CLI/test commands, verified `file:line` citations and `open -> taken -> fixed` lifecycle checks in `ci-cheap.mjs` and `close-plan.mjs`, seed all 11 bugs from the `2026-12-30` `@svet_voxel` X shoot plus 7 concrete defects migrated out of `docs/backlog/*.md`, and wire `content`, `architect`, `dev` and `orchestrate` in `~/Work/LLM_Skills` within existing `harness-budget.json` line caps (`+0` raises).

## Context & decision

Concrete defects caught during showcase shoots and look windows previously split between unindexed external notes (`~/Work/svet-media/drafts/*-field-test-notes.md`) and feature-oriented `docs/backlog/*.md`, lacking stable IDs, `--json` agent queries, or automated close hygiene. We implement the per-bug frontmatter card layout, deterministic `docs/bugs/README.md` roster sync, `scripts/close-plan.mjs` auto-archival and external `~/Work/svet-live-archive/owner-stills/bugs/` still rule specified in [ADR-0153](../adrs/0153-per-bug-markdown-cards-cli-roster-sync-and-plan-close-archival.md).

## Implementation phases

Each phase ships as one commit with one `**Owner skill:**` (`dev` or `human`). **Phase 1 is a
walking skeleton**, observable in a test or `flythrough`.

### Phase 1: `scripts/bugs.mjs` CLI, `docs/bugs/` schema, `ci-cheap` gate and sparse rule
- **Owner skill:** dev
- **What:** Build zero-dependency `scripts/bugs.mjs` (`new`, `list [--json]`, `show`, `take`, `release`, `fix`, `sync`, `check`) over `docs/bugs/NNNN-<slug>.md` and `docs/bugs/README.md` (`roster:begin cap=320`), add `!/docs/bugs/fixed/` to `scripts/lane.sh` sparse-checkout, wire `node scripts/bugs.mjs check` into `.github/workflows/ci.yml`, and test all verbs in `scripts/bugs.test.mjs`.
- **Files touched:** `scripts/bugs.mjs`, `scripts/bugs.test.mjs`, `docs/bugs/README.md`, `scripts/lane.sh`, `.github/workflows/ci.yml`, `docs/development.md`, `docs/plans/logs/0225.md`.
- **Done when:** `node --test scripts/bugs.test.mjs` passes seeded temporary-git tests proving: (a) `new` allocates the next 4-digit ID across both working files and `git ls-files -- docs/bugs docs/bugs/fixed` (safe in sparse worktrees) and syncs `docs/bugs/README.md`; (b) `list --status --area --severity --owner --json` returns sorted structured records; (c) `take`, `release` and `fix --by <ref> --verify <cmd>` enforce valid transitions, `git mv` fixed cards into `docs/bugs/fixed/` while rewriting incoming/outgoing relative markdown links, and drop fixed rows from `docs/bugs/README.md`; (d) `check` convicts malformed frontmatter, unknown `area` or `severity`, missing repo `cite` paths on active bugs, empty `repro`, tracked images under `docs/bugs/`, drifted `docs/bugs/README.md` rows, `taken` cards missing `owner` or pointing to closed/missing `plan:MMMM`, and `fixed` cards outside `docs/bugs/fixed/` or lacking `fixed_by`/`verify`; `scripts/lane.sh --dry-run new plan-9999` includes `!/docs/bugs/fixed/`; and `node scripts/ci-cheap.mjs --no-cargo` runs `Bugs` and exits `0`.

### Phase 2: `scripts/close-plan.mjs` auto-archival for `owner: plan:NNNN` bugs
- **Owner skill:** dev
- **What:** Extend `scripts/close-plan.mjs` so closing `Plan NNNN` preflight-checks every `docs/bugs/MMMM-*.md` card with `owner: plan:NNNN` for a non-empty `verify:` field, `git mv`s them to `docs/bugs/fixed/` (`status: fixed`, `fixed_by: plan:NNNN (YYYY-MM-DD)`), rewrites relative markdown links across `docs/` in the same move map, syncs `docs/bugs/README.md`, and runs `bugs.mjs check`.
- **Files touched:** `scripts/close-plan.mjs`, `scripts/close-plan.test.mjs`, `scripts/bugs.mjs`, `docs/plans/logs/0225.md`.
- **Done when:** `node --test scripts/close-plan.test.mjs` proves in a seeded repository that: (a) `close-plan.mjs 0300` with two `status: taken` `owner: plan:0300` cards carrying `verify:` moves the plan and both bug cards in one pass, stamps `status: fixed` and `fixed_by: plan:0300 (<date>)`, rewrites relative links targeting both the plan and moved bug cards, regenerates `docs/bugs/README.md` (`0` active rows), and exits `0` across all doc gates + `bugs.mjs check`; (b) if an `owner: plan:0300` card has no `verify:` value, `close-plan.mjs 0300` exits `1` before mutating git paths and names the blocking `BUG-MMMM` ID.

### Phase 3: Seed 18 concrete bugs (`BUG-0001..0018`) and prune `docs/backlog/`
- **Owner skill:** dev
- **What:** Seed all 11 defects from `~/Work/svet-media/drafts/2026-12-30-x-clips-field-test-notes.md` (`BUG-0001..0011`, marking `BUG-0004` cirrus swirls `taken` by `plan:0217`) plus the 7 concrete defects from `docs/backlog/*.md` (`BUG-0012..0018`), archive available shoot fault stills under `~/Work/svet-live-archive/owner-stills/bugs/`, and remove the 7 migrated defect entries from `docs/backlog.md` and `docs/backlog/{look-and-light,entities,tooling-and-process}.md`.
- **Files touched:** `docs/bugs/README.md`, `docs/bugs/0001-*.md` .. `docs/bugs/0018-*.md`, `docs/backlog.md`, `docs/backlog/look-and-light.md`, `docs/backlog/entities.md`, `docs/backlog/tooling-and-process.md`, `docs/plans/0217-orographic-cloud-seas-skirt-shadows-and-cirrus.md`, `docs/plans/logs/0225.md`.
- **Done when:** `node scripts/bugs.mjs list --json` outputs `18` active bugs (`17` `open`, `1` `taken` with `id: "BUG-0004"` and `owner: "plan:0217"`, cited in `Plan 0217` Phase 4), every card's `cite` resolves to an existing repo file and carries an exact `flythrough`/`cargo`/`nc` `repro` command, `docs/backlog.md` and `docs/backlog/{look-and-light,entities,tooling-and-process}.md` drop the 7 migrated defect entries while keeping all 9 lavapipe soak exclusions and feature items intact (`docs/backlog.md < 2,400` words), and `node scripts/ci-cheap.mjs --no-cargo` exits `0`.

### Phase 4: Wire `LLM_Skills` roles within `harness-budget.json` (`+0` cap raises)
- **Owner skill:** dev
- **What:** Update `rules/AGENTS.md` and `skills/{content,architect,dev,orchestrate}/SKILL.md` in `~/Work/LLM_Skills/projects/voxel-engine/` so `content` files shoot bugs via `scripts/bugs.mjs new` (+ stills in `owner-stills/bugs/`), `architect` triages `docs/bugs/` at Mode 1/4, `dev` records `verify:` / `Fixes: BUG-NNNN`, and `orchestrate` batches open bugs into chores/lanes, committing in `~/Work/LLM_Skills` with `+0` `harness-budget.json` raises and syncing via `link.sh`.
- **Files touched:** `~/Work/LLM_Skills/projects/voxel-engine/rules/AGENTS.md`, `~/Work/LLM_Skills/projects/voxel-engine/skills/content/SKILL.md`, `~/Work/LLM_Skills/projects/voxel-engine/skills/architect/SKILL.md`, `~/Work/LLM_Skills/projects/voxel-engine/skills/dev/SKILL.md`, `~/Work/LLM_Skills/projects/voxel-engine/skills/orchestrate/SKILL.md`, `docs/plans/logs/0225.md`.
- **Done when:** `node ~/Work/LLM_Skills/projects/voxel-engine/hooks/harness-budget.mjs` and `node --test "~/Work/LLM_Skills/projects/voxel-engine/hooks/*.test.mjs"` exit `0` with zero edits to `harness-budget.json` (`rules <= 183`, `architect <= 472`, `dev <= 150`, `orchestrate <= 220`, `content <= 114`), the harness commit lands in `~/Work/LLM_Skills`, and `~/Work/LLM_Skills/link.sh --check voxel-engine` exits `0` on `/home/igor/Work/voxel-engine` and every active `.agents/worktrees/*` checkout.

## Data shapes

```markdown
---
id: BUG-0008
title: sync_carve_ghost cannot hide, casts stone shadow and shifts off-center > 2 m
status: open
severity: major
area: flythrough
found: 2026-12-30 @ 3f3b1a694
cite: apps/flythrough/src/run/placement.rs:506
repro: cargo run --release -p flythrough -- --castle --headless --settled-start --still-at 1,live/bug0008.png
still: ~/Work/svet-live-archive/owner-stills/bugs/BUG-0008-carve-ghost-shadow.png
owner:
fixed_by:
verify:
---

## Symptom
...
```

Seed mapping for Phase 3 (`BUG-0001..0018`):
- `BUG-0001..0011` (`2026-12-30-x-clips-field-test-notes.md` #1..#11): `0001` `nepal` turf/foliage tables (`major`, `flythrough`, `tables.rs:80`); `0002` `--castle` Gothic stone swamp vines (`minor`, `flythrough`, `tables.rs:133`); `0003` `nepal` `FarSkirt` steep snow shadow bands (`minor`, `svet-render`, `far_skirt.wgsl:1`); `0004` `High` cirrus domain-warp swirls (`minor`, `svet-render`, `clouds_common.wgsl:1`, `taken` by `plan:0217`); `0005` synchronous single-threaded 4K PNG deflate (`major`, `flythrough`, `still.rs:1`); `0006` `--inspect` socket undrained during `--settled-start` (`major`, `flythrough`, `run/mod.rs:1`); `0007` `SurfaceMover` `spider.rig` convex-crest leg hover (`minor`, `svet-sim`, `surface.rs:1`); `0008` `sync_carve_ghost` hide/stone-shadow/`>2 m` clamp mismatch (`major`, `flythrough`, `placement.rs:506`); `0009` `--internal-scale 1` bypasses FSR 2 NativeAA & bloom (`major`, `svet-render`, `frame/encode.rs:1`); `0010` `set_number` rejects label-prefixed floats (`minor`, `flythrough`, `inspect/verbs.rs:475`); `0011` `svf_tuft_density` `d <= 0.605` bare grass clearings & missing `MOSS` (`major`, `svet-render`, `subvoxel_fill.wgsl:296`).
- `BUG-0012..0018` (migrated from `docs/backlog/{look-and-light,entities,tooling-and-process}.md`): `0012` black sky after `1 off profile` toggle (`major`, `svet-render`, `sky.rs:1`); `0013` rare white/black sky flash in `32x` turbo flight (`major`, `svet-render`, `sky.rs:1`); `0014` thin exterior wall `8`-voxel `bake::Store` floor seam (`minor`, `svet-render`, `store_read.wgsl:1`); `0015` `Brick::Uniform` emitter gives `0` `LightSample`s (`minor`, `svet-render`, `gpu_world/emitters.rs:1`); `0016` narrow `--far-normal 0,0.01` band stalls bake queue (`minor`, `svet-render`, `bake/queue/tiers.rs:1`); `0017` detached `svet-entity`/`svet-physics` bodies lose `SMOOTH_NORMAL` gradient & rest TAA (`minor`, `svet-render`, `entity.wgsl:204`); `0018` Windows draws `2–3x` darker than Linux on laptop panel (`minor`, `svet-render`, `present.rs:1`).

## Budgets

- **Runtime & GPU (`docs/nfr.md` §§2–4):** `+0 B` VRAM, `+0 B` RAM, `0.00 ms` GPU/CPU frame cost (`crates/` and `apps/` untouched).
- **CI & doc caps (`scripts/ci-cheap.mjs`, `scripts/check-nfr-words.mjs`):** `node scripts/bugs.mjs check` executes in `< 100 ms` using Node stdlib only; `docs/bugs/README.md` stays within `check-index-rows.mjs` (`cap=320` bytes/row, `< 2,000` words outside rosters); migrating 7 defects trims `docs/backlog.md` by `~140` words (`< 2,400 <= 3,000` cap in [Plan 0220](0220-small-residency-settle-device-lost-and-knob-cleanup.md)).
- **Harness prose caps (`harness-budget.json`):** `+0` line-cap raises across all 5 roles (`rules` tightened by 3 lines to stay `<= 183`).

## Risks & open questions

- **Sparse-checkout ID collisions on `plan-*` worktrees:** Because `scripts/lane.sh` sparse-skips `!/docs/bugs/fixed/`, `readdirSync("docs/bugs/fixed")` alone would miss closed bug numbers in a sparse lane. `scripts/bugs.mjs` enumerates `git ls-files -- docs/bugs docs/bugs/fixed` unioned with untracked working-tree files so ID allocation is strictly monotonic in every checkout mode.
- **Allowed `area` vocabulary:** Validate `area` against workspace crate/app directory names (`svet-world`, `svet-render`, `svet-app`, `svet-sim`, `svet-assets`, `svet-net`, `svet-script-wasm`, `svet-audio`, `svet-entity`, `svet-physics`, `svet-dst`, `svet-runtime`, `svet`, `flythrough`, `editor`, `tester`, `atoll`, `castle`, `flora`, `nepal`, `notre-dame`, `ruins`, `terrain`) plus `site` and `scripts` so typos fail fast in `bugs.mjs check`.
- **Harness sync ordering across active lanes:** Run Phase 4 last so `scripts/bugs.mjs` and `docs/bugs/` exist before `LLM_Skills` points agents at them; active pre-merge worktrees (`plan-0216`, `plan-0218`, `plan-0222`) finish their current briefs unaffected and pick up `scripts/bugs.mjs` once `main` merges in.

## What this plan does NOT do

- Does not fix any of `BUG-0001..0018` in engine Rust or WGSL code (those land via subsequent bug-fix chores or targeted plans such as `Plan 0217` for `BUG-0004`).
- Does not move the 9 `2026-12-30` lavapipe overnight soak baseline failures out of `docs/backlog/tooling-and-process.md` (already claimed across `Plans 0218`, `0220` and `0221` and read there as the Mode 4 soak exclusion list).
- Does not add third-party npm packages, external issue-tracker webhooks, or in-repo binary screenshots.

## What this removes

- Removes 7 concrete defect entries from `docs/backlog.md` and `docs/backlog/{look-and-light,entities,tooling-and-process}.md` (relocated to `docs/bugs/0012-*.md` .. `0018-*.md`), and replaces the interim `~/Work/svet-media/drafts/*-field-test-notes.md` bug-filing rule in `LLM_Skills` (`11497e0`) with direct `scripts/bugs.mjs new` filing.

**Knob growth:** none (`+0` `flythrough` flags, `+0` `RenderSettings` rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: `scripts/bugs.mjs` CLI, `docs/bugs/` schema, `ci-cheap` gate and sparse rule | dev | not started |
| 2: `scripts/close-plan.mjs` auto-archival for `owner: plan:NNNN` bugs | dev | not started |
| 3: Seed 18 concrete bugs (`BUG-0001..0018`) and prune `docs/backlog/` | dev | not started |
| 4: Wire `LLM_Skills` roles within `harness-budget.json` (`+0` cap raises) | dev | not started |

### Notes

### Close triggers

- **Public API changed:** none (`scripts/` and `docs/` tooling only)
- **Budget readings:** `node scripts/ci-cheap.mjs --no-cargo` (`bugs.mjs check` wall time `< 100 ms` and `docs/backlog.md` word count) + `node ~/Work/LLM_Skills/projects/voxel-engine/hooks/harness-budget.mjs` (`+0` cap raises) in `docs/plans/logs/0225.md`
- **Tip check:** pending
- **Outstanding `human` phases:** none

## Followups
