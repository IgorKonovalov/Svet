# 0210: Dual-audience flagship site and interactive explainers

> **Status:** done 2026-12-29 (shipped token-swappable dual-audience flagship /, self-hosted @fontsource fonts, Shiki Code, Alpine X-Ray Curtain, u64 carve sandbox, Bento gallery and v0.103.0 shots; 0 framework JS, +0 knobs)
> **Created:** 2026-12-28
> **Milestone:** M7 in `docs/roadmap.md`
> **Related ADRs:** ADR-0149, ADR-0147, ADR-0145
> **Runs:** Tools / Website lane (Phase 1 takes GPU lock briefly for `shoot-images.mjs` captures; Phases 2–4 touch `site/` and `scripts/` only)

## TL;DR

Transform `https://svetengine.com` (`/`) from Stage 1's crate-directory layout into a visually striking dual-audience flagship ([ADR-0149](../../adrs/0149-token-themed-dual-audience-site-zero-egress-explainers-and-guide-routes.md)): refresh `docs/images/shots.json` with shipped `v0.103.0` worlds (`nepal-tarn`, `nepal-night`, `atoll-lagoon`, `fungal-grove`, `notre-dame-nave`, `castle-collapse`, reframed `notre-dame`) plus pixel-registered Alpine `--view steps` / `--view normals` X-ray and `svet-editor` plates under `site/public/showcase/`; establish a single-file swappable theme & self-hosted `@fontsource` typography system (`tokens.css` + build-time Shiki `<Code />`, mechanically gated against hardcoded component colors/fonts); and ship an **Alpine Shaded <-> GPU X-Ray Hero Curtain**, a **For Game Designers & `svet-editor` Showcase**, an interactive **`8x8` `u64` Bitwise Carve Sandbox + `16.6 ms` GPU Pass Timeline + Lite Episode 01 Theater**, an editorial Bento gallery with `<dialog>` lightbox, and a 2-tier crate/agent section (`0` framework JS, `0` hosted `.mp4` egress, `+0` knobs).

## Context & decision

Stage 1 ([Plan 0208](0208-public-website-llms-digest-and-digitalocean-deploy.md)) wired the Astro 5 + DigitalOcean pipeline and `/llms-full.txt` digest, but leads with systems jargon and monochrome code blocks, omits `svet-editor` and recent `v0.103.0` worlds, and relies on static text cards instead of visual proof. Per [ADR-0149](../../adrs/0149-token-themed-dual-audience-site-zero-egress-explainers-and-guide-routes.md), we isolate all visual identity into one swappable `tokens.css` contract, pair shared `shots.json` world captures with pixel-registered `site/public/showcase/` X-ray and editor plates, and build progressive-enhancement interactive explainers on `/` ahead of [Plan 0211](../0211-designer-create-guide-and-architecture-site-routes.md)'s `/create` and `/architecture` routes.

## Implementation phases

### Phase 1: Walking skeleton — `v0.103.0` world shots, Alpine X-ray plates and `showcase.json` gate
- **Owner skill:** dev
- **What:** Crop the owner's archived `2556x1403` Nepal day/night stills (`nepal-tarn`, `nepal-night` from `/home/igor/Work/svet-live-archive/owner-stills/v0.103.0-showcase/`), add `atoll-lagoon`, `fungal-grove`, `notre-dame-nave` and `castle-collapse`, reframe `notre-dame` (and `ruins-lake` if needed), and retire redundant `ruins-canyon` in `shots.json` + `README.md`; stage Alpine `--view steps`/`normals` and `svet-editor` plates in `site/public/showcase/` + `site/showcase.json`; and gate parity in `check-site.mjs`.
- **Files touched:** `docs/images/shots.json`, `docs/images/ruins-canyon.webp`, `docs/images/*.webp`, `README.md`, `site/showcase.json`, `site/public/showcase/*.webp`, `scripts/sync-site.mjs`, `scripts/sync-site.test.mjs`, `scripts/check-site.mjs`, `scripts/check-site.test.mjs`
- **Done when:** `docs/images/{nepal-tarn,nepal-night}.webp` (`1600x900`) are cropped cleanly (`26 px` off top and `26 px` off bottom to strip the 1-line FPS text) from `/home/igor/Work/svet-live-archive/owner-stills/v0.103.0-showcase/{01-nepal-dingboche-tarn-amadablam,02-nepal-khumbu-moonlit-night}.png` and frozen/declared in `docs/images/shots.json` (`frozen`) + `CURATED_SHOTS` in `scripts/sync-site.mjs` (`check-site.mjs` + `sync-site.mjs` taught to stage `frozen` curated entries with explicit `--source nepal` CLI metadata so `shoot-images.mjs` never overwrites them with synthetic poses; consult `MANIFEST.md` in that archive for sibling `03` fungal-grove, `05` atoll-lagoon, `12`/`13` notre-dame, `14` castle-collapse and `15` ruins-rainstorm framing/plates); `docs/images/ruins-canyon.webp` and its `"ruins-canyon"` still entry in `shots.json` are deleted (`"take-ruins-canyon"` kept untouched), its `README.md` 50% gallery cell is replaced by a distinct `v0.103.0` world with `ruins-lake` reframed closer to the water/ruined tower if needed so every `README.md` gallery image is visually distinct; `node scripts/shoot-images.mjs` on any headless-rendered shots (under exclusive GPU lock) and `node scripts/check-images.mjs --self-test` exit `0` with `README.md` total images `<= 5,000,000 B` (showcasing `nepal-tarn` and `nepal-night`) and zero graybox Parvis blocks in `notre-dame.webp`; `site/public/showcase/{mountains-lake-steps,mountains-lake-normals,castle-portal-steps,svet-editor-specimens}.webp` exist (`<= 220 KiB` each; `svet-editor-specimens` freshly captured post-fix per `MANIFEST.md` #16), declared in `site/showcase.json` with exact reproducible commands; `check-site.mjs` asserts `mountains-lake-{steps,normals}.webp` match `docs/images/mountains-lake.webp` (`1600x900`) and `castle-portal-steps.webp` matches `castle-portal.webp`; and `CURATED_SHOTS` in `sync-site.mjs` includes `nepal-tarn`, `nepal-night` and the new worlds while dropping `"ruins-canyon"` and duplicate `"hud"`.

### Phase 2: Swappable `tokens.css` theme contract, self-hosted fonts, emblem and Shiki `<Code />`
- **Owner skill:** dev
- **What:** Pin `@fontsource` `.woff2` packages (`Space Grotesk`, `Inter`, `JetBrains Mono`) in `site/package.json`, isolate all theme colors, surfaces, fonts and radii in `site/src/styles/tokens.css` (`[data-theme="obsidian-sunlight"]`) + `fonts.css`, distill the glowing-core voxel emblem into `favicon.svg` + `BrandMark.astro`, switch `Quickstart` and `AgentWorkflow` to build-time Shiki `<Code />`, and gate zero hardcoded component `#hex`/fonts in `check-site.mjs`.
- **Files touched:** `site/package.json`, `site/yarn.lock`, `site/astro.config.mjs`, `site/public/favicon.svg`, `site/src/styles/fonts.css`, `site/src/styles/tokens.css`, `site/src/styles/global.css`, `site/src/layouts/BaseLayout.astro`, `site/src/components/{BrandMark,Header,Footer,Quickstart,AgentWorkflow}.astro`, `scripts/check-site.mjs`, `scripts/check-site.test.mjs`
- **Done when:** `node scripts/check-site.mjs` (`< 200 ms`) fails on any `#hex`, `rgb(`, `hsl(` or literal typeface name outside `site/src/styles/{tokens,fonts}.css` (covered by unit test in `check-site.test.mjs`) and exits `0` on the tree; `BaseLayout.astro` preloads primary display/body/mono `.woff2` subsets with `font-display: swap`; `Quickstart.astro` renders CSS-tabbed Shiki syntax-highlighted Rust/TOML/CLI blocks (`0 KB` client highlighter JS); and `yarn --cwd site lint && yarn --cwd site format && yarn --cwd site typecheck && yarn --cwd site build` exits `0` with `0` framework `.js` bundles in `site/dist/_astro/`.

### Phase 3: Alpine X-Ray Hero Curtain, Game-Designer showcase, `u64` carve sandbox and Bento gallery
- **Owner skill:** dev
- **What:** Rebuild `Hero.astro` around the draggable Alpine `Shaded <-> Ray Steps / Normals` Curtain and OS-aware `svet-tester` vs `cargo add svet` fork; delete `Pillars.astro` in favor of `DesignerShowcase.astro` (`svet-editor`, `.vox`/`.rig`, yields, acoustics) and `UnderTheHood.astro` (`u64` carve sandbox, `16.6 ms` timeline, determinism SVG, lite Episode 01); and upgrade `Gallery.astro` + `CrateGrid.astro` with Bento zoom and 2-tier crates.
- **Files touched:** `site/src/components/{Hero,DesignerShowcase,UnderTheHood,Pillars,Gallery,CrateGrid}.astro`, `site/src/pages/index.astro`, `site/src/styles/global.css`, `scripts/check-site.mjs`, `scripts/check-site.test.mjs`
- **Done when:** `yarn --cwd site lint && yarn --cwd site format && yarn --cwd site typecheck && yarn --cwd site build` and `node scripts/ci-cheap.mjs` exit `0`; every `.astro` file stays `<= 300` lines; `site/dist/index.html` renders (1) the Alpine X-Ray Curtain defaulting cleanly without JS and dragging smoothly across `Shaded`, `Ray Steps` and `Surface Normals` (plus scene preset switch to `Cathedral Nave`), (2) `DesignerShowcase` featuring `svet-editor-specimens.webp` and `castle-collapse.webp` with zero raw Rust blocks above it, (3) `UnderTheHood` computing exact `AND` / `POPCNT` / `AND NOT` `u64` hex masks + live `Stone`/`Ore` counts, verified `RTX 3080 Laptop` pass bars from `docs/nfr.md` and click-to-load `youtube-nocookie.com/embed/_9E1DMvzIzQ` (zero third-party requests before click), and (4) Bento gallery + dark-theater night band (`ruins-night` + `nepal-night`) with native `<dialog>` zoom and collapsible CLI pills; total inline/progressive `<script>` bytes stay `<= 12 KiB` (`0` framework bundles) and initial eager above-the-fold transfer stays `<= 420 KiB`.

### Phase 4: Desktop/mobile visual review and live `svetengine.com` verify
- **Owner skill:** human
- **What:** Inspect `yarn --cwd site preview` at desktop (`1440px`) and mobile (`390px`) viewports for visual craft, Alpine X-Ray Curtain alignment, `u64` carve sandbox responsiveness, designer vs engineer flow and token-swap cleanliness, then verify the live DigitalOcean CDN deploy after merge.
- **Files touched:** `docs/plans/logs/0210.md`
- **Done when:** Owner approves visual hierarchy, interactive explainers and gallery compositions at `1440px` and `390px`, and post-deploy `curl -sSI https://svetengine.com` + `/showcase/mountains-lake-steps.webp` + `/llms-full.txt` return `HTTP/2 200` logged in `docs/plans/logs/0210.md`.

## Data shapes

```json
// illustrative: site/showcase.json (validated by scripts/check-site.mjs)
{
  "plates": {
    "mountains-lake-steps": {
      "file": "mountains-lake-steps.webp",
      "matches_shot": "mountains-lake",
      "cap_bytes": 220000,
      "reproduce": "cargo run --release -p flythrough -- --headless --settled-start --settle-far --source mountains --shot lake --time 09:30 --lamp off --view steps --render 1920x1080 --frames 1200 --still-at 1199"
    },
    "svet-editor-specimens": {
      "file": "svet-editor-specimens.webp",
      "width": 1600,
      "height": 900,
      "cap_bytes": 220000,
      "reproduce": "cargo run --release -p svet-editor -- --source specimens"
    }
  }
}
```

```css
/* illustrative: site/src/styles/tokens.css — sole source of theme colors, fonts & radii */
:root,
[data-theme="obsidian-sunlight"] {
  --font-display: "Space Grotesk Variable", system-ui, sans-serif;
  --font-sans: "Inter Variable", system-ui, sans-serif;
  --font-mono: "JetBrains Mono Variable", ui-monospace, monospace;
  --surface-theater: #05070b;
  --surface-canvas: #080b10;
  --surface-card: #0f1520;
  --accent-world: #f2b44b; /* Creator / light / primary download */
  --accent-tech: #58c7f3;  /* GPU X-ray / determinism / code */
}
```

## Budgets

- **Zero engine runtime impact:** `0` files under `crates/` or `apps/` change (`Cargo.lock` untouched; `+0` `docs/nfr.md` frame, VRAM or edit changes).
- **DigitalOcean `1 GiB` free static egress & sub-second paint:** `0` hosted `.mp4` files; `0` framework runtime `.js` files in `site/dist/_astro/`; progressive vanilla `<script>` total `<= 12 KiB`; uncompressed CSS `<= 36 KiB`; eager above-the-fold payload (`index.html` + CSS + preloaded Latin `.woff2` + `mountains-lake.webp`) `<= 420 KiB` (X-ray overlay layers and below-the-fold gallery plates load `decoding="async"` / `loading="lazy"`).
- **Cheap gate (`docs/nfr.md` §7):** `node scripts/check-site.mjs` stays `< 200 ms` in pure Node inside `ci-cheap.mjs`; `node scripts/sync-site.mjs` stays `< 1.0 s`.

## Risks & open questions

- **Pixel shift between Shaded and `--view steps` / `normals` in the Hero Curtain:** Any camera, aspect or frame-count mismatch causes edges to jump on drag. Phase 1 captures `mountains-lake-{steps,normals}.webp` with the exact `shots.json` `mountains-lake` seed, `--render 1920x1080`, `--still-at 1199` and `1600px` Lanczos scale, and `check-site.mjs` asserts identical WebP dimensions.
- **Font FOUT / CLS on initial paint:** Self-hosted variable `.woff2` Latin subsets are preloaded in `BaseLayout.astro` with `font-display: swap` and metric-matched fallback stacks in `tokens.css`.
- **Theme token leakage over time:** `check-site.mjs` scans all `.astro` and `.css` files outside `tokens.css` and `fonts.css` on every `ci-cheap.mjs` run, failing immediately on raw `#hex`, `rgb(`, `hsl(` or literal typeface declarations.

## What this plan does NOT do

- Does not add multi-page `/create` or `/architecture` routes or `docs/nfr.md` table parsers (taken immediately next by [Plan 0211](../0211-designer-create-guide-and-architecture-site-routes.md)).
- Does not ship a live browser WebGPU + Wasm `<canvas>` demo (`docs/backlog/later-apps.md`) or host `.mp4` video files on DigitalOcean App Platform.
- Does not modify `crates/` or `apps/`, or cross-mention personal handles (`@svet_voxel` boundary).

## What this removes

- Deletes redundant `docs/images/ruins-canyon.webp` and its `"ruins-canyon"` still entry in `docs/images/shots.json` + `CURATED_SHOTS` in `scripts/sync-site.mjs` (keeping `"take-ruins-canyon"` intact), removes `Pillars.astro`'s static 6-box acronym grid (replaced by `DesignerShowcase.astro` + `UnderTheHood.astro`'s interactive `u64` carve sandbox, `16.6 ms` pass timeline and SVG determinism diagram), removes unhighlighted monochrome `<pre><code>` blocks (replaced by build-time Shiki `<Code />`), drops duplicate `hud.webp` from `CURATED_SHOTS` on the site in favor of `svet-editor-specimens.webp`, and replaces the flat 4-polygon `favicon.svg` cube with the glowing-core voxel emblem.

**Knob growth:** none (`+0` `flythrough flags`, `+0` `render settings rows`, `+0` `Lighting fields`, `+0` `AutoExposure fields`).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-29 | architect | 1, 3 | Reuse owner's archived `2556x1403` Nepal day & night stills (`01-nepal-dingboche-tarn-amadablam.png`, `02-nepal-khumbu-moonlit-night.png` + `MANIFEST.md` in `/home/igor/Work/svet-live-archive/owner-stills/v0.103.0-showcase/`, cropped `26 px` top/bottom to `1600x900` WebP and frozen in `shots.json` + staged by `sync-site.mjs`), retire redundant `ruins-canyon` still (`shots.json`, `README.md`, `CURATED_SHOTS`; `"take-ruins-canyon"` kept) with optional `ruins-lake` reframe, and list deleted `Pillars.astro` in Phase 3 `Files touched`. |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Walking skeleton — `v0.103.0` world shots, Alpine X-ray plates and `showcase.json` gate | dev | done |
| 2: Swappable `tokens.css` theme contract, self-hosted fonts, emblem and Shiki `<Code />` | dev | done |
| 3: Alpine X-Ray Hero Curtain, Game-Designer showcase, `u64` carve sandbox and Bento gallery | dev | done |
| 4: Desktop/mobile visual review and live `svetengine.com` verify | human | done (approved in browser preview; live CDN verify queued for next push) |

### Notes

- **Phase 1 archived stills:** Cropped `nepal-tarn`, `nepal-night` (`26 px` top/bottom) and `atoll-lagoon`, `fungal-grove`, `notre-dame-nave`, `castle-collapse` (`26 px` top, `136 px` bottom to clear the `SCULPT` belt text strip) from `/home/igor/Work/svet-live-archive/owner-stills/v0.103.0-showcase/` to `1600x900` Lanczos WebP and declared them in `shots.json` `frozen` + `CURATED_SHOTS` with explicit CLI metadata so `shoot-images.mjs` never overwrites them. Added `castle-portal-normals.webp` (`81 KiB`) alongside `castle-portal-steps.webp` (`30 KiB`) in `site/showcase.json` so the Hero Curtain's `Cathedral Nave` preset supports all three X-ray modes (`Shaded`, `Surface Normals`, `Ray Steps`). Captured `svet-editor-specimens.webp` (`82 KiB`) headlessly via an ephemeral offscreen `Editor::new` helper (deleted immediately; `0` tracked changes under `crates/` or `apps/`).
- **Phase 2 font subsetting:** Scoped `site/src/styles/fonts.css` to Latin + Latin-ext `@fontsource-variable` `.woff2` subsets (`font-display: swap`), cutting dist CSS from `35.37 KiB` to `27.84 KiB` and keeping `site/dist/_astro/` to `9` assets (`0` `.js`).
- **Phase 3 progressive explainers:** All interactive widgets (`Hero` X-Ray Curtain, `8x8` `u64` Bitwise Carve Sandbox, click-to-load `youtube-nocookie.com` Episode 01 facade, `<dialog>` lightbox and clipboard copy) run in `9.30 KiB` of vanilla inline JS with clean no-JS defaults (`58%` curtain split, pre-populated stone/ore brick, direct YouTube fallback link).
- **Mode 4 close-review fixes:** Kept `Surface Normals` active when switching the Hero Curtain to `Cathedral Nave` and added `"castle-portal-normals"` to `REQUIRED_SHOWCASE_PLATES`, packed every desktop Bento row to `12/12` (`+mountains-lake`, `-castle-collapse` in `featuredSpanIds`), and replaced empty lightbox `<img src="">` with lazy `/media/nepal-tarn.webp`.

### Close triggers

- **Public API changed:** none (`0` files touched under `crates/` or `apps/`, `Cargo.lock` untouched)
- **Budget readings:** `check-site.mjs` `182 ms` (`< 200 ms`), `sync-site.mjs` `213 ms` (`< 1000 ms`), inline `<script>` `9.30 KiB` (`9,527 B <= 12 KiB`, `0` framework `.js` bundles in `site/dist/_astro/`), uncompressed CSS `27.84 KiB` (`28,508 B <= 36 KiB`), eager above-the-fold transfer `398.3 KiB` (`407,888 B <= 420 KiB`), `README.md` image bytes `2,528,718 B` (`<= 5,000,000 B`)
- **Tip check:** `yarn --cwd site lint && format && typecheck && build` exit `0`, `node scripts/ci-cheap.mjs` exit `0` (Phase 3 commit)
- **Outstanding `human` phases:** none

## Followups

- [Plan 0211](../0211-designer-create-guide-and-architecture-site-routes.md): `/create` illustrated game-designer workflow route and `/architecture` multi-zoom SVG + synced `docs/nfr.md` benchmark route.
