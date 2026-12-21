# 0157: README redesign and post-polish still refresh

> **Status:** done, 2026-12-21
> **Created:** 2026-12-19
> **Milestone:** M7 and M9 in `docs/roadmap.md`
> **Related ADRs:** ADR-0001, ADR-0054, ADR-0115
> **Runs:** after Look Polish Plans 0153, 0154, 0155 and 0156 close, ahead of `v0.99.0` and Plan 0146

## TL;DR

Re-shoot all stale and newly upgraded stills in `docs/images/shots.json` (adding the low-sun far-field hills shot and a fresh hero banner, tightening `castle-candles` tolerance to `0`, and re-judging `walkers` and `ruins-canyon`), then rewrite root `README.md` on the scannable `scallyw4g/bonsai` + `voxelize/voxelize` showcase layout for `v0.99.0`. The first thing seen is `node scripts/shoot-images.mjs --check` passing `100 %` across every `docs/images/*.webp` asset and a concise, visual root `README.md`.

## Context & decision

Across Plans `0134`–`0156`, default `Floor` upscaling, porous far trees, Grand Canyon strata, unified 3D sun shadows, and daylight-transmitting stained glass moved every default `shots.json` image, while `banner.webp` still depicts dropped Plan `0081` grass and root `README.md` buries pre-built `svet-tester` downloads and visual capabilities below long prose. We refresh all `docs/images/` assets past full far-field and light-queue settle in Phase 1, rewrite `README.md` with centered badges/jump-links, physical-scale hook, 5-second ASCII crate map, 2-column HTML `<table>` image grids, headless/agent workflow callout and concise AI disclosure in Phase 2, and verify visual presentation with the owner in Phase 3.

- **Rejected:** hand-capturing unscripted screenshots outside `docs/images/shots.json` (breaks `shoot-images.mjs --check` reproducibility).
- **Rejected:** re-shooting before Plans `0154`–`0156` merge (would require shooting every outdoor and castle still twice).

## Implementation phases

### Phase 1: Manifest update, full post-polish re-shoot and tolerance calibration
- **Owner skill:** dev
- **What:** Add the low-sun far-field hills shot and updated hero pose to `docs/images/shots.json`, set `castle-candles` tolerance to `0`, re-shoot every row on RTX 3080 past far-field and light-queue settle via `scripts/shoot-images.mjs`, and calibrate `walkers`, `hall` and `ruins-canyon` tolerances.
- **Files touched:** `docs/images/shots.json`, `docs/images/*.webp`, `docs/development.md`, `docs/plans/logs/0157.md`
- **Done when:** Every row in `docs/images/shots.json` has `judged` status with zero `unjudged` placeholders (except manual Tracy if kept); `castle-candles` holds tolerance `0`; and `node scripts/shoot-images.mjs --check` exits 0 across all rows under `perf-lock.sh rtx`, with per-row frame counts and cell-share spreads logged in `docs/plans/logs/0157.md`.

### Phase 2: Root `README.md` redesign on Bonsai and Voxelize layout
- **Owner skill:** dev
- **What:** Rewrite root `README.md` with a centered hero, badges and jump links (including `@svet_voxel` at `https://x.com/svet_voxel`), `svet-tester` download callout ahead of `cargo run`, physical-scale hook (`10 cm` voxels, `1 km` clipmap, deterministic ops), ASCII crate diagram, 2-column `<table>` feature galleries, agent/CLI workflow, and concise AI disclosure.
- **Files touched:** `README.md`, `crates/svet-world/src/lib.rs` (if doc-test links reference `README.md` headings), `docs/plans/logs/0157.md`
- **Done when:** `node scripts/check-doc-links.mjs`, `node scripts/check-comment-hygiene.mjs`, `node scripts/check-index-rows.mjs` and `cargo test --workspace --doc` exit 0, every image referenced in `README.md` resolves to a verified `docs/images/*.webp` entry, and `README.md` stays concise (`<= 1,400` words).

### Phase 3: Owner visual review of `README.md` and refreshed gallery stills
- **Owner skill:** human
- **What:** Inspect the rendered `README.md` layout and refreshed `docs/images/*.webp` gallery sheet (`banner`, `ruins-canyon`, `ruins-lake`, `castle`, `castle-skyline`, `castle-candles`, low-sun hills, `woods-dawn`, `hall`) and confirm final copy and image picks for `v0.99.0`.
- **Files touched:** `README.md`, `docs/plans/logs/0157.md`
- **Done when:** The owner approves the `README.md` layout, captions and refreshed stills (or names minor copy/crop tweaks applied before close).

## Data shapes

No Rust or WGSL types change; `docs/images/shots.json` keeps its existing schema.

## Budgets

- **`docs/nfr.md` §2–§9:** No runtime engine code or budget moves. Repository image footprint (`docs/images/*.webp`) is logged before and after in `docs/plans/logs/0157.md` (target `<= 6 MB` total WebP assets).

## Risks & open questions

- **Cross-session `hall` variance:** Log 3 back-to-back `--check` runs on `hall` in Phase 1 to confirm whether post-0149 `Rgba16Float` / bloom tiling eliminated the `0.003–0.005` spread noted on `2026-12-15`, tightening tolerance if stable.
- **Crate doctest inclusion of `README.md`:** Verify `cargo test --doc` so HTML `<table>` tags and relative `docs/images/` links render cleanly in both GitHub Markdown and `rustdoc`.

## What this plan does NOT do

- Does not record or encode MP4 showcase video takes (that is Plan 0146).
- Does not build an external `mdBook` or WebGPU website (`docs/backlog-archive.md`).

## What this removes

- Removes the outdated dropped-Plan-0081 grass `banner.webp`, stale pre-0136/0153/0154/0155 `.webp` stills, and verbose wall-of-text paragraphs in root `README.md`.

**Knob growth:** `+0` flags, `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-20 | owner | 2 | Include the X/Twitter badge/link for Svet's separate engine account (`@svet_voxel`, `https://x.com/svet_voxel`) in the `README.md` header row. |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Manifest update, full post-polish re-shoot and tolerance calibration | dev | done |
| 2: Root `README.md` redesign on Bonsai and Voxelize layout | dev | done |
| 3: Owner visual review of `README.md` and refreshed gallery stills | human | done |

### Notes

- Owner note from Plan 0162 Phase 3 (2026-12-20): reshoot / add an outdoor smooth-crawling spider shot for the README once `shots.json` is refreshed in Phase 1.
- Owner note from Plan 0155 Phase 5 (2026-12-20): add the cave/night castle nave-looking-toward-candlelit-apse-chandelier shot (`~/Work/svet-live-archive/owner-stills/plan-0155/0155-p5-run7-cave-castle-hero.jpg`) and the sunset/morning golden-portal nave shaft shot (`~/Work/svet-live-archive/owner-stills/plan-0155/0155-p5-4c-golden-portal-shaft-hero.jpg`) as README stills in Phase 1.

### Close triggers

- **Public API changed:** none
- **Budget readings:** `docs/images/*.webp` `1,119,398 B -> 1,512,300 B` (`1.44 MiB`, `<= 6 MB` budget; `README.md` referenced images `1,391,990 B <= 5,000,000 B`); `shoot-images.mjs --no-build --check` `15/15` ok after post-`0159`/`0176` refresh (`0` unjudged, `castle-candles` tolerance `0`, `hall` `0.000000` x5 tightened to `0.001`, `castle-skyline` `seed 2` `0.007920 <= 0.02`, `castle-portal` `0.001991 <= 0.01`, `spider-walk` `0.042728 <= 0.08`, `walker-walk` `0.000000 <= 0.005`) on ROG Zephyrus G15 GA503QS RTX 3080 Laptop (`NVIDIA 615.78.08`) in `docs/plans/logs/0157.md`
- **Tip check:** `ci-cheap.mjs` `22/22`, `check-images.mjs`, `cargo test --workspace --doc`, `svet-app::cpu::readme_example`, `cargo fmt --all --check` exit 0
- **Outstanding `human` phases:** none (Phase 3 passed 2026-12-21; post-`0159`/`0176` reshoot verified at `8804279a`)

## Followups
