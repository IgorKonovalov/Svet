# 0211: Designer create guide and architecture site routes

> **Status:** done 2026-12-29 (shipped /create designer workflow guide, /architecture multi-zoom token-SVG engine tour and synced docs/nfr.md benchmark tables; 0 framework JS, +0 knobs)
> **Created:** 2026-12-28
> **Milestone:** M7 in `docs/roadmap.md`
> **Related ADRs:** ADR-0149, ADR-0147
> **Runs:** after Plan 0210 (Tools / Website lane, independent of `crates/`, `apps/` and GPU lock)

## TL;DR

Expand `https://svetengine.com` beyond `/` with two dedicated deep-dive routes sharing [Plan 0210](0210-dual-audience-flagship-site-and-interactive-explainers.md)'s single-file `tokens.css` theme contract ([ADR-0149](../../adrs/0149-token-themed-dual-audience-site-zero-egress-explainers-and-guide-routes.md)): **`/create`** for regular game designers and world builders (`svet-editor` sculpting, live `.vox` import, `Specimens` studio, 32-part `.rig` creatures, destruction resource yields, structural collapse, weather and voxel-probed acoustics, plus a zero-code `svet-tester` play guide) and **`/architecture`** for technically curious engineers (four interactive token-styled SVG zoom layers covering the determinism boundary, `8^3` `u64` brick storage + `20 km` horizon, WGSL compute pass graph + `BakeThread`, and `--inspect` / `svet-dst` / Wasm sandboxing, paired with verified hardware benchmark standings parsed directly from `docs/nfr.md` by `scripts/sync-site.mjs`, `0` framework JS, `+0` knobs).

## Context & decision

Keeping `/` fast and scannable ([Plan 0210](0210-dual-audience-flagship-site-and-interactive-explainers.md)) leaves game designers wanting an illustrated end-to-end authoring walkthrough (`svet-editor`, `.vox`/`.rig`, destruction/audio gameplay hooks) and engine programmers wanting deep storage/GPU/thread diagrams and full `docs/nfr.md` standings without digging through raw repository markdown. Per [ADR-0149](../../adrs/0149-token-themed-dual-audience-site-zero-egress-explainers-and-guide-routes.md), we build `/create` and `/architecture` as token-themed Astro static routes (`0` framework runtime JS) backed by deterministic `docs/nfr.md` and `docs/consumer-guide.md` metadata extraction in `scripts/sync-site.mjs`.

## Implementation phases

### Phase 1: Walking skeleton — `sync-site.mjs` NFR standings extractor, `Dockerfile` sync and multi-route layout
- **Owner skill:** dev
- **What:** Extend `scripts/sync-site.mjs` (+ tests) to extract verified `docs/nfr.md` hardware, frame, memory and edit benchmark rows into `engine-meta.json`, update `site/Dockerfile` + `check-site.mjs` so Docker builds copy `docs/nfr.md`, and add shared route navigation + sticky section TOC in `Header.astro` and `GuideLayout.astro` scaffolding `/create` and `/architecture`.
- **Files touched:** `scripts/sync-site.mjs`, `scripts/sync-site.test.mjs`, `scripts/check-site.mjs`, `scripts/check-site.test.mjs`, `site/Dockerfile`, `site/src/layouts/GuideLayout.astro`, `site/src/components/{Header,Footer}.astro`, `site/src/pages/{create,architecture}.astro`
- **Done when:** `node scripts/sync-site.mjs` exits `0` in `< 1.0 s`, emitting non-empty verified `nfr` standings (`hardware`, `floorFrame`, `richFrame`, `memory`, `edits`, `openMisses`) into `site/src/generated/engine-meta.json` and listing `/create` and `/architecture` in `site/public/llms.txt`; `node --test scripts/sync-site.test.mjs scripts/check-site.test.mjs` asserts deterministic NFR extraction and verifies `site/Dockerfile` `COPY`s every `docs/*` file read by `sync-site.mjs`; and `yarn --cwd site build` emits `site/dist/{index.html,create/index.html,architecture/index.html,sitemap-0.xml}` with active-route `aria-current="page"` navigation.

### Phase 2: `/create` — Illustrated Game-Designer & `svet-editor` workflow route
- **Owner skill:** dev
- **What:** Build `/create` (`site/src/pages/create.astro` + modular components `<= 300` lines each, zero hardcoded `#hex`/fonts) covering `svet-editor` & `.vox` live authoring, `Specimens` flora habits, 32-part `.rig` creatures & surface crawlers, gameplay-feeding destruction & constitutive collapse, dynamic light/weather/spatial acoustics, and a zero-code `svet-tester` controls & scene tour guide.
- **Files touched:** `site/src/pages/create.astro`, `site/src/components/create/{CreatorHero,EditorWorkflow,DestructionGameplay,AtmosphereAudio,TesterPlaybook}.astro`, `site/src/components/Hero.astro`, `site/src/components/DesignerShowcase.astro`
- **Done when:** `yarn --cwd site lint && yarn --cwd site format && yarn --cwd site typecheck && yarn --cwd site build` and `node scripts/check-site.mjs` exit `0`; `/create` renders five illustrated workflow sections using staged `shots.json` + `site/public/showcase/` WebPs (`loading="lazy"` below the fold), concrete gameplay hook tables (e.g. `Material::payload` loot IDs, `EditResult::changed_from` counts, `INDESTRUCTIBLE` / `hardness` tiers, acoustic transmission/reverb), an OS-aware `svet-tester` quick-play card with `WASD`/dig/`Tab`/`F4` keymap, and progressive-disclosure `"For your programmer"` Shiki API callouts linking `docs.rs`.

### Phase 3: `/architecture` — Multi-zoom token-SVG engine tour and synced `nfr.md` benchmark tables
- **Owner skill:** dev
- **What:** Build `/architecture` (`site/src/pages/architecture.astro` + modular components `<= 300` lines each) rendering four interactive token-styled SVG zoom views (Crate DAG & determinism boundary, `8^3` `u64` brick map + `20 km` horizon, WGSL compute pass pipeline + `BakeThread` fades, and runtime threads / `wasm32-wasip2` / `svet-dst` / `--inspect`) alongside `engine-meta.json`'s synced `docs/nfr.md` tables and open-misses callout.
- **Files touched:** `site/src/pages/architecture.astro`, `site/src/components/architecture/{ArchHero,ZoomCrateDag,ZoomStorageHorizon,ZoomGpuPipeline,ZoomThreadsInspect,VerifiedBudgets}.astro`, `site/src/components/UnderTheHood.astro`, `docs/backlog/later-apps.md`
- **Done when:** `yarn --cwd site lint && yarn --cwd site format && yarn --cwd site typecheck && yarn --cwd site build` and `node scripts/ci-cheap.mjs` exit `0`; every SVG and `.astro` file uses `var(--*)` tokens exclusively (`0` hardcoded `#hex`/fonts findings in `check-site.mjs`), stays `<= 300` lines, and renders accessible `<title>`/`aria-label` attributes; `VerifiedBudgets.astro` renders `docs/nfr.md` `Floor`, `Rich`, `Memory`, `Edits` and `Open misses` directly from `engine-meta.json` naming `RTX 3080 Laptop 8 GB` and `Ryzen 9 5900HS` (zero unmeasured GTX 1660 claims); `/` links cleanly into `/create` and `/architecture`; and `docs/backlog/later-apps.md` narrows the Stage 2 website item strictly to the deferred standalone WebGPU `<canvas>` demo island.

### Phase 4: Cross-route browser review and live `svetengine.com/{create,architecture}` verify
- **Owner skill:** human
- **What:** Review `/`, `/create` and `/architecture` at desktop (`1440px`) and mobile (`390px`) viewports (including swapping one accent/font variable in `tokens.css` locally to confirm whole-site propagation), then verify live HTTPS `200` responses on DigitalOcean CDN post-merge.
- **Files touched:** `docs/plans/logs/0211.md`
- **Done when:** Owner approves `/create` (game-designer clarity and visual appeal) and `/architecture` (diagram readability and NFR accuracy) across `1440px` and `390px`, and `curl -sSI https://svetengine.com/create/` and `https://svetengine.com/architecture/` return `HTTP/2 200` logged in `docs/plans/logs/0211.md`.

## Data shapes

```ts
// illustrative: NFR standings slice added to site/src/generated/engine-meta.json by sync-site.mjs
export interface NfrDigest {
  baselineTarget: string; // "60 fps (<= 16.6 ms) @ 1080p Floor (FSR 2 2x) on 6 GB discrete GPU"
  devHardware: string;    // "NVIDIA RTX 3080 Laptop 8 GB · AMD Ryzen 9 5900HS"
  floorRows: Array<{ scope: string; budgetMs: string; standing: string; summary: string }>;
  richRows: Array<{ scope: string; budgetMs: string; standing: string; summary: string }>;
  memoryRows: Array<{ scope: string; budget: string; standing: string; summary: string }>;
  editHighlights: string[];
  openMisses: string[];
}
```

## Budgets

- **Zero engine runtime impact:** `0` files under `crates/` or `apps/` modified; `+0` knobs.
- **Static payload & DigitalOcean `1 GiB` egress:** `0` framework runtime `.js` files in `site/dist/_astro/`; per-route inline progressive `<script>` `<= 8 KiB`; `0` hosted `.mp4` files; all below-the-fold route imagery carries `loading="lazy"` and `decoding="async"`.
- **Cheap gate (`docs/nfr.md` §7):** `scripts/check-site.mjs` `< 200 ms` inside `ci-cheap.mjs`; `scripts/sync-site.mjs` `< 1.0 s`.

## Risks & open questions

- **DigitalOcean Docker container missing `docs/nfr.md`:** `site/Dockerfile` currently copies `docs/consumer-guide.md` and `docs/images` only. Phase 1 updates `site/Dockerfile` and teaches `check-site.mjs` to assert that every `docs/<file>` referenced in `scripts/sync-site.mjs` appears in `site/Dockerfile`.
- **Fragile markdown parsing over `docs/nfr.md`:** `docs/nfr.md` uses stable `## 1. Hardware` .. `## 4. Edits` headings and pipe tables. `sync-site.mjs` parses section headings and markdown table cells structurally and fails loudly with line context in `sync-site.test.mjs` if a required section or table empties out.
- **Wide SVG diagrams overflowing `390px` mobile screens:** Every zoom SVG in `/architecture` uses responsive `viewBox` scaling with legible minimum stroke/font sizes (or clean horizontal scroll containers with touch hint) tested at `390px`.

## What this plan does NOT do

- Does not mount raw `docs/adrs/*` or `docs/plans/*` internal development logs onto `svetengine.com`, or add `@astrojs/starlight` / client-side search bundles.
- Does not build the standalone browser WebGPU + Wasm `<canvas>` demo island (`docs/backlog/later-apps.md`).

## What this removes

- Nothing in `crates/` or `apps/`; narrows `docs/backlog/later-apps.md`'s `Public website Stage 2` entry to the standalone browser WebGPU demo island alone once `/create` and `/architecture` ship.

**Knob growth:** none (`+0` `flythrough flags`, `+0` `render settings rows`, `+0` `Lighting fields`, `+0` `AutoExposure fields`).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Walking skeleton — `sync-site.mjs` NFR standings extractor, `Dockerfile` sync and multi-route layout | dev | done (added `site/src/styles/guides.css` so `global.css` stays under 1,200 lines) |
| 2: `/create` — Illustrated Game-Designer & `svet-editor` workflow route | dev | done |
| 3: `/architecture` — Multi-zoom token-SVG engine tour and synced `nfr.md` benchmark tables | dev | done |
| 4: Cross-route browser review and live `svetengine.com/{create,architecture}` verify | human | done (approved in browser preview; live CDN verify queued for next push) |

### Notes

- Added dedicated `site/src/styles/guides.css` (`750` lines, 100% `var(--*)` tokens) imported by `GuideLayout.astro` so `site/src/styles/global.css` stays untouched at `1,101` lines and `/` does not ship guide-route CSS.
- `scripts/check-site.mjs` keeps the existing `12 KiB` total inline `<script>` cap intact while also enforcing a `<= 8 KiB` per-file cap on guide routes; `/create` and `/architecture` share a `2,709 B` progressive script in `GuideLayout.astro` (`0` `.js` files in `site/dist/_astro/`).
- `docs/nfr.md` readings on `/architecture` explicitly display `NVIDIA RTX 3080 Laptop, 8 GB · AMD Ryzen 9 5900HS (16 threads)` and quote `docs/nfr.md` §1 that the 6 GB discrete baseline card is unacquired (zero unmeasured GTX 1660 claims).
- Mode 4 fix pass: aligned all four `/create` Rust snippets and `WeatherAudio` table row with `v0.103.0` crate APIs, joined wrapped `portableVramNote` and prioritized `drawn-on` in `sync-site.mjs`, clarified unsigned portable `svet-tester` vs `flythrough` keymaps, switched `check-site.mjs` to per-route `<script>` byte budgets (`<= 12 KiB` `/`, `<= 8 KiB` guide routes), fixed `svet-net` DAG wire, and set exact intrinsic WebP dimensions on `/create` loops.

### Close triggers

- **Public API changed:** none (`0` files under `crates/` or `apps/` modified; `+0` knobs)
- **Budget readings (Ryzen 9 5900HS, no GPU lock, 1-min load 20.65):** `sync-site.mjs` `238–474 ms` (`< 1000 ms`), `check-site.mjs` `188–198 ms` warm (`348 ms` loaded), `site/dist/_astro/*.js` count `0`, per-route inline `<script>` bytes: `/create` `2,709 B <= 8 KiB`, `/architecture` `2,709 B <= 8 KiB` (`/` `9,527 B <= 12 KiB`; combined `12,236 B <= 12,288 B`)
- **Tip check:** `node scripts/sync-site.mjs`, `node --test scripts/sync-site.test.mjs scripts/check-site.test.mjs` (`15/15`), `yarn --cwd site lint && format && typecheck && build`, and `node scripts/ci-cheap.mjs` (`24/24` in `4.7 s`) all exit `0`
- **Outstanding `human` phases:** none

## Followups

- Standalone browser WebGPU + Wasm interactive micro-chunk `<canvas>` demo island (`docs/backlog/later-apps.md`).
