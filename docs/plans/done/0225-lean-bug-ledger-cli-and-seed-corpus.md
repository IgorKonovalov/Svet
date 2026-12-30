# 0225: Lean bug ledger, CLI and seed corpus

> **Status:** done 2026-12-30 (ephemeral single-file `docs/bugs.md` deleted on fix, `< 20 ms` `scripts/bugs.mjs` CLI/gate, 18 seeded bugs, 7 backlog defects pruned & zero-startup-read `LLM_Skills` pointers)
> **Created:** 2026-12-30
> **Milestone:** M7 in `docs/roadmap.md`
> **Related ADRs:** ADR-0153

## TL;DR

We add a zero-ceremony, ephemeral single-file bug ledger (`docs/bugs.md`) and a tiny Node helper (`scripts/bugs.mjs`) so concrete defects carry stable `BUG-NNNN` IDs, `file:line` citations and reproducible CLI flags while broken — and are **deleted on fix** (`bugs.mjs fix` or automatically by `close-plan.mjs`, leaving `git log` as the archive) with **no** `fixed/` file graveyard, **no** mandatory session-start reads by agents, and **no** forced standalone test per bug, seeded with the 11 `v0.104.0` shoot defects and 7 concrete bugs moved out of `docs/backlog/*.md`.

## Context & decision

Concrete defects need stable IDs and reproducible poses/paths without bloating `docs/backlog.md` (`<= 3,000` words, [Plan 0220](../0220-small-residency-settle-device-lost-and-knob-cleanup.md)), polluting every agent session's startup context, or slowing fixes down with per-bug files, `fixed/` archives and mandatory standalone test gates. We adopt the single-file delete-on-fix `docs/bugs.md` ledger (`<= 8` lines/bug, monotonic `<!-- next-bug: NNNN -->` counter), on-demand `scripts/bugs.mjs list --area` filtering, silent `close-plan.mjs` cleanup, and lightweight `< 20 ms` `ci-cheap` anti-rot checks specified in [ADR-0153](../../adrs/0153-ephemeral-single-file-bug-ledger-and-on-demand-cli.md).

## Implementation phases

Each phase ships as one commit with one `**Owner skill:**` (`dev` or `human`). **Phase 1 is a
walking skeleton**, observable in a test or `flythrough`.

### Phase 1: `docs/bugs.md`, `scripts/bugs.mjs` CLI/gate and silent `close-plan.mjs` cleanup
- **Owner skill:** dev
- **What:** Create `docs/bugs.md` (`<!-- next-bug: 0001 -->`) and zero-dependency `scripts/bugs.mjs` (`list [--area] [--status] [--json]`, `add`, `take`, `fix`, `check`), auto-delete `taken:plan:NNNN` stanzas inside `scripts/close-plan.mjs` with zero preflight blockers, wire `node scripts/bugs.mjs check` into `.github/workflows/ci.yml`, and cover all verbs in `scripts/bugs.test.mjs` and `scripts/close-plan.test.mjs`.
- **Files touched:** `docs/bugs.md`, `scripts/bugs.mjs`, `scripts/bugs.test.mjs`, `scripts/close-plan.mjs`, `scripts/close-plan.test.mjs`, `.github/workflows/ci.yml`, `docs/development.md`, `docs/plans/logs/0225.md`.
- **Done when:** `node --test scripts/bugs.test.mjs scripts/close-plan.test.mjs` passes proving: (a) `add` allocates `BUG-0001`, increments `next-bug: 0002`, and never reuses deleted IDs; (b) `list --area svet-render` prints 1 compact line per matching bug (and `--json` emits structured objects); (c) `fix NNNN` and `close-plan.mjs MMMM` delete the fixed/`taken:plan:MMMM` stanza cleanly without leaving archived files or blocking close; (d) `check` convicts `> 8`-line stanzas, unknown `area` or `severity` (`blocker|major|minor`), missing cited repo files, duplicate/regressed IDs `>= next-bug`, and orphaned `taken:plan:MMMM` entries whose plan is already in `docs/plans/done/`; and `node scripts/ci-cheap.mjs --no-cargo` exits `0`.

### Phase 2: Seed `BUG-0001..0018` in `docs/bugs.md` and prune 7 defects from `docs/backlog/`
- **Owner skill:** dev
- **What:** Seed the 11 defects from `~/Work/svet-media/drafts/2026-12-30-x-clips-field-test-notes.md` (`BUG-0001..0011`, marking `BUG-0004` cirrus swirls `taken:plan:0217`) plus the 7 concrete defects from `docs/backlog/*.md` (`BUG-0012..0018`, setting `next-bug: 0019`), copy available shoot stills to `~/Work/svet-live-archive/owner-stills/bugs/`, and delete the 7 migrated defect entries from `docs/backlog.md` and `docs/backlog/{look-and-light,entities,tooling-and-process}.md`.
- **Files touched:** `docs/bugs.md`, `docs/backlog.md`, `docs/backlog/look-and-light.md`, `docs/backlog/entities.md`, `docs/backlog/tooling-and-process.md`, `docs/plans/logs/0225.md`.
- **Done when:** `node scripts/bugs.mjs list --json` returns `18` entries (`17` `open`, `1` `taken:plan:0217` for `BUG-0004`) with `next-bug: 0019`, every entry is `<= 8` lines with an existing repo `Cite` path and runnable `Repro`, `docs/backlog.md` drops the 7 migrated defect bullets (`< 2,400` words, keeping all 9 lavapipe soak exclusions and feature items intact), and `node scripts/ci-cheap.mjs --no-cargo` exits `0`.

### Phase 3: Wire minimal on-demand `LLM_Skills` pointers (`+0` cap raises, `0` startup reads)
- **Owner skill:** dev
- **What:** Update `rules/AGENTS.md` and `skills/{content,architect,orchestrate}/SKILL.md` in `~/Work/LLM_Skills/projects/voxel-engine/` so `content` appends shoot bugs via `scripts/bugs.mjs add`, `architect`/`orchestrate` query `scripts/bugs.mjs list --area` only on demand, no role reads `docs/bugs.md` at startup, and bug fixes require no standalone test, keeping `+0` `harness-budget.json` raises and syncing via `link.sh`.
- **Files touched:** `~/Work/LLM_Skills/projects/voxel-engine/rules/AGENTS.md`, `~/Work/LLM_Skills/projects/voxel-engine/skills/content/SKILL.md`, `~/Work/LLM_Skills/projects/voxel-engine/skills/architect/SKILL.md`, `~/Work/LLM_Skills/projects/voxel-engine/skills/orchestrate/SKILL.md`, `docs/plans/logs/0225.md`.
- **Done when:** `node ~/Work/LLM_Skills/projects/voxel-engine/hooks/harness-budget.mjs` and `node --test "~/Work/LLM_Skills/projects/voxel-engine/hooks/*.test.mjs"` exit `0` with `0` changes to `harness-budget.json` and `0` lines added to `skills/dev/SKILL.md`, no skill instructs reading all of `docs/bugs.md` at session start or writing mandatory per-bug standalone tests, the commit lands in `~/Work/LLM_Skills`, and `~/Work/LLM_Skills/link.sh --check voxel-engine` exits `0` across main and active worktrees.

## Data shapes

```markdown
<!-- next-bug: 0019 -->

### BUG-0008 [major · flythrough · open] `sync_carve_ghost` cannot hide, casts stone shadow and shifts > 2 m
- **Cite:** `apps/flythrough/src/run/placement.rs:506` · **Found:** 2026-12-30 (`3f3b1a694`)
- **Repro:** `cargo run --release -p flythrough -- --castle --headless --settled-start --frames 2 --still-at 1 --still-dir live` (`~/Work/svet-live-archive/owner-stills/bugs/BUG-0008.png`)
- **Symptom:** Ignores `H` / `--headless`, renders a shadow-casting `mat = 1` stone sphere, and clamps `corner` at `2.0 m` (`20` voxels) while sphere radius reaches `3.0 m`.
```

Seed entries for Phase 2 (`BUG-0001..0018`):
- `BUG-0001..0011` (`2026-12-30-x-clips-field-test-notes.md` #1..#11): `0001` `nepal` turf/foliage tables (`major`, `flythrough`, `apps/flythrough/src/run/tables.rs:80`); `0002` `--castle` Gothic stone swamp vines (`minor`, `flythrough`, `apps/flythrough/src/run/tables.rs:133`); `0003` `nepal` `FarSkirt` steep snow shadow bands (`minor`, `svet-render`, `crates/svet-render/src/shaders/far_skirt.wgsl:1`); `0004` `High` cirrus domain-warp swirls (`minor`, `svet-render`, `crates/svet-render/src/shaders/clouds_common.wgsl:1`, `taken:plan:0217`); `0005` synchronous single-threaded 4K PNG deflate (`major`, `flythrough`, `apps/flythrough/src/run/still.rs:1`); `0006` `--inspect` socket undrained during `--settled-start` (`major`, `flythrough`, `apps/flythrough/src/run/mod.rs:1`); `0007` `SurfaceMover` `spider.rig` convex-crest leg hover (`minor`, `svet-sim`, `crates/svet-sim/src/surface.rs:1`); `0008` `sync_carve_ghost` hide/stone-shadow/`>2 m` clamp mismatch (`major`, `flythrough`, `apps/flythrough/src/run/placement.rs:506`); `0009` `--internal-scale 1` bypasses FSR 2 NativeAA & bloom (`major`, `svet-render`, `crates/svet-render/src/frame/encode.rs:1`); `0010` `set_number` rejects label-prefixed floats (`minor`, `flythrough`, `apps/flythrough/src/inspect/verbs.rs:475`); `0011` `svf_tuft_density` `d <= 0.605` bare grass clearings & missing `MOSS` (`major`, `svet-render`, `crates/svet-render/src/shaders/subvoxel_fill.wgsl:296`).
- `BUG-0012..0018` (migrated from `docs/backlog/{look-and-light,entities,tooling-and-process}.md`): `0012` black sky after `1 off profile` toggle (`major`, `svet-render`, `crates/svet-render/src/sky.rs:1`); `0013` rare white/black sky flash in `32x` turbo flight (`major`, `svet-render`, `crates/svet-render/src/sky.rs:1`); `0014` thin exterior wall `8`-voxel `bake::Store` floor seam (`minor`, `svet-render`, `crates/svet-render/src/shaders/store_read.wgsl:1`); `0015` `Brick::Uniform` emitter gives `0` `LightSample`s (`minor`, `svet-render`, `crates/svet-render/src/gpu_world/emitters.rs:1`); `0016` narrow `--far-normal 0,0.01` band stalls bake queue (`minor`, `svet-render`, `crates/svet-render/src/bake/queue/tiers.rs:1`); `0017` detached `svet-entity`/`svet-physics` bodies lose `SMOOTH_NORMAL` gradient & rest TAA (`minor`, `svet-render`, `crates/svet-render/src/shaders/entity.wgsl:204`); `0018` Windows draws `2–3x` darker than Linux on laptop panel (`minor`, `svet-render`, `crates/svet-render/src/present.rs:1`).

## Budgets

- **Runtime & test suite (`docs/nfr.md` §§2–4, §7):** `+0 B` VRAM/RAM, `0.00 ms` GPU/CPU frame cost, and `+0 s` added to Cargo test tiers (bug fixes fold into existing tests or manual/still checks rather than mandating new test binaries).
- **Doc & CI caps (`scripts/ci-cheap.mjs`):** `1` file (`docs/bugs.md`, `<= 8` lines/bug, `<= 2,500`-word hard ceiling in `bugs.mjs check`); `node scripts/bugs.mjs check` finishes in `< 20 ms`; `docs/backlog.md` shrinks by `~140` words (`< 2,400 <= 3,000`).
- **Agent context & harness caps (`harness-budget.json`):** `0` tokens loaded at session start (on-demand `--area` CLI filter only); `+0` line-cap raises across all roles (`skills/dev` untouched).

## Risks & open questions

- **Zero lane churn on `docs/bugs.md`:** `taken:plan:MMMM` is marked on `main` at plan approval and deleted on `main` by `close-plan.mjs MMMM`, so active `plan-*` worktrees never edit `docs/bugs.md` mid-lane.
- **Allowed `area` names:** Check `area` against workspace crate/app directory names (`svet-*`, `svet`, `flythrough`, `editor`, `tester`, `atoll`, `castle`, `flora`, `nepal`, `notre-dame`, `ruins`, `terrain`, `site`, `scripts`) so `--area` filters never miss due to typos.

## What this plan does NOT do

- Does not create per-bug files, a `docs/bugs/fixed/` archive directory, `verify:` close blockers, or mandatory standalone regression tests per bug.
- Does not fix `BUG-0001..0018` in Rust/WGSL here, and does not move the 9 `2026-12-30` lavapipe soak baseline exclusions out of `docs/backlog/tooling-and-process.md`.

## What this removes

- Removes 7 concrete defect entries from `docs/backlog.md` and `docs/backlog/{look-and-light,entities,tooling-and-process}.md` (moved into `docs/bugs.md`), and replaces commit `11497e0`'s external `*-field-test-notes.md` rule in `LLM_Skills` with direct `scripts/bugs.mjs add`.

**Knob growth:** none (`+0` `flythrough` flags, `+0` `RenderSettings` rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: `docs/bugs.md`, `scripts/bugs.mjs` CLI/gate and silent `close-plan.mjs` cleanup | dev | done |
| 2: Seed `BUG-0001..0018` in `docs/bugs.md` and prune 7 defects from `docs/backlog/` | dev | done |
| 3: Wire minimal on-demand `LLM_Skills` pointers (`+0` cap raises, `0` startup reads) | dev | done |

### Notes

- Phase 2 seeded exact `BUG-0001..0018` (`next-bug: 0019`, `17` `open` + `BUG-0004` `taken:plan:0217`, `4` lines/stanza `<= 8`) and copied 9 available shoot/fault stills into `~/Work/svet-live-archive/owner-stills/bugs/`; items #12..#15 appended later to `2026-12-30-x-clips-field-test-notes.md` (`--pan` headless `dt`, `FarField` ring pop, `LoadGraph` castle slate roof fracture, `x-post.sh` `setsid`) were left out of the 18-entry seed to preserve Phase 2's exact count bar and surfaced for post-merge `bugs.mjs add`.
- Phase 3 landed in `~/Work/LLM_Skills` commit `896fa2ddc` (`rules: 183/183`, `skills/architect: 465/472`, `skills/content: 112/114`, `skills/dev: 136/150` untouched, `skills/orchestrate: 214/220`, `+0` `harness-budget.json` raises) and synced via `link.sh` across `main` and all active worktrees.

### Close triggers

- **Public API changed:** none
- **Budget readings:** `node scripts/bugs.mjs check` `3.2 ms < 20 ms` (`18` active, `1,304 / 2,500` words), `docs/backlog.md` `2,296 < 2,400 <= 3,000` words, `node ~/Work/LLM_Skills/projects/voxel-engine/hooks/harness-budget.mjs` exit `0` (`+0` cap raises, `0` lines added to `skills/dev/SKILL.md`), `node --test "~/Work/LLM_Skills/projects/voxel-engine/hooks/*.test.mjs"` `416/416` pass (`docs/plans/logs/0225.md`)
- **Tip check:** `node scripts/ci-cheap.mjs --no-cargo` exit `0` (`24/24` cheap steps; `0` Rust and `0` WGSL files touched)
- **Outstanding `human` phases:** none

## Followups
