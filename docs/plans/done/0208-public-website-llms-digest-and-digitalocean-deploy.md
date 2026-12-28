# 0208: Public website, llms digest and DigitalOcean deploy

> **Status:** done 2026-12-28 (svetengine.com live on DigitalOcean CDN with HTTP/2 200 TLS, 301 redirects on svetengine.org and www.*, and /llms-full.txt across all 12 v0.103.0 crates)
> **Created:** 2026-12-28
> **Milestone:** M7 in `docs/roadmap.md`
> **Related ADRs:** ADR-0147, ADR-0001, ADR-0071, ADR-0145
> **Runs:** Tools / Website lane, independent of `crates/`, `apps/` and GPU lock

## TL;DR

Launch Stage 1 of `https://svetengine.com` (with `301` redirects from `svetengine.org` and `www.*`) on DigitalOcean App Platform from an in-tree Astro 5 static site under `site/` ([ADR-0147](../../adrs/0147-in-tree-astro-static-site-llms-digest-and-digitalocean-app-platform.md)), resolving the `homepage` URL already published across all 12 `crates.io` packages ([Plan 0206](0206-crates-io-packaging-umbrella-crate-and-itch-distribution.md)): add pure-Node `scripts/sync-site.mjs` staging `docs/images/*.webp` + a `1200x630` `og-card.jpg`, syncing `[workspace.package].version` and generating deterministic `/llms.txt` + `/llms-full.txt` crate API digests; build a zero-client-framework-JS dark-first landing page (`svet-tester` downloads on `itch.io` & GitHub Releases, `cargo add svet` quickstart, verified `nfr.md` capability pillars, reproducible WebP gallery, 12-crate `docs.rs` map, agent workflow); wire `.do/app.yaml`, cheap gate `scripts/check-site.mjs` and an isolated `site` CI job (`+0` knobs).

## Context & decision

All 12 `svet*` crates on `crates.io` and `README.md` already link `https://svetengine.com`, while both `svetengine.com` and `svetengine.org` sit unhosted and external human/AI consumers lack a generated `/llms-full.txt` public API digest. Per [ADR-0147](../../adrs/0147-in-tree-astro-static-site-llms-digest-and-digitalocean-app-platform.md), we build `site/` in-tree with Astro 5 (`output: 'static'`, exact Yarn semver pins, `0` client framework JS bundles), stage existing `docs/images/*.webp` media and generate `llms.txt` / `llms-full.txt` from `Cargo.toml`, `crates/*/src/` and `docs/consumer-guide.md` via `scripts/sync-site.mjs`, gate manifest/config hygiene in `ci-cheap.mjs`, and deploy `site/dist` to DigitalOcean App Platform via `.do/app.yaml`.

```mermaid
flowchart LR
  subgraph repo["In-tree sources (voxel-engine)"]
    CARGO["Cargo.toml + 12 crates/*/src/"]
    SHOTS["docs/images/*.webp + shots.json"]
    GUIDE["docs/consumer-guide.md + nfr.md"]
  end
  subgraph build["Prebuild & Astro static build"]
    SYNC["scripts/sync-site.mjs\nengine-meta.json · media/ · og-card.jpg\nllms.txt · llms-full.txt"]
    ASTRO["site/ (Astro 5 · Yarn exact pins)\nsite/dist/ (0 KB framework JS)"]
    SYNC --> ASTRO
  end
  subgraph do["DigitalOcean App Platform (.do/app.yaml)"]
    CDN["svetengine.com (200 TLS + CDN)\nsvetengine.org & www.* (301)"]
  end
  CARGO --> SYNC
  SHOTS --> SYNC
  GUIDE --> SYNC
  ASTRO --> CDN
```

## Implementation phases

### Phase 1: Walking skeleton — `sync-site.mjs`, `llms-full.txt` digest and Astro 5 scaffold
- **Owner skill:** dev
- **What:** Add `.gitignore` rules for generated `site/` outputs, write `scripts/sync-site.mjs` (+ unit tests) generating `engine-meta.json`, staged `site/public/media/*.webp` + `og-card.jpg`, `llms.txt` and `llms-full.txt` from `Cargo.toml`, `shots.json`, `crates/*/src/` and `docs/consumer-guide.md`, and scaffold `site/` (`Astro 5.17.3`, exact Yarn pins) building `/` and `/404.html`.
- **Files touched:** `.gitignore`, `scripts/sync-site.mjs`, `scripts/sync-site.test.mjs`, `site/package.json`, `site/yarn.lock`, `site/astro.config.mjs`, `site/tsconfig.json`, `site/eslint.config.js`, `site/.prettierrc`, `site/public/{robots.txt,favicon.svg}`, `site/src/styles/{tokens,global}.css`, `site/src/layouts/BaseLayout.astro`, `site/src/components/SEO.astro`, `site/src/pages/{index,404}.astro`
- **Done when:** `.gitignore` excludes `site/node_modules/`, `site/dist/`, `site/.astro/`, `site/public/media/`, `site/public/llms.txt`, `site/public/llms-full.txt` and `site/src/generated/`; `node scripts/sync-site.mjs` exits `0` in `< 1.0 s`, writing `site/src/generated/engine-meta.json` (matching `[workspace.package].version` and all 12 published `crates/*` names, descriptions and `docs.rs` URLs), staging curated `docs/images/*.webp` files plus a `1200x630` `site/public/media/og-card.jpg` (`<= 250 KiB`, valid JPEG SOI `FF D8 FF`), and emitting deterministic `site/public/llms.txt` (`<= 16 KiB`) and `site/public/llms-full.txt` (every published crate's `pub` module/type/trait/fn summary plus `docs/consumer-guide.md` recipes); `node --test scripts/sync-site.test.mjs` asserts byte-identical back-to-back runs, `--check` drift detection, and non-empty public API items across all 12 published crates; and `yarn --cwd site install --frozen-lockfile && yarn --cwd site typecheck && yarn --cwd site build` exits `0`, producing `site/dist/{index.html,404.html,llms.txt,llms-full.txt,robots.txt,sitemap-index.xml}` and `site/dist/media/og-card.jpg`.

### Phase 2: Landing page sections — hero, downloads, `cargo add svet` quickstart, gallery and crate map
- **Owner skill:** dev
- **What:** Build the responsive dark-first landing page components (`<= 300` lines each, `0` client framework JS bundles): hero banner with `itch.io` / GitHub Releases `svet-tester` downloads and copyable `cargo add svet` quickstart, verified capability pillars, categorized WebP stills/loops gallery with reproducible CLI commands, 12-crate `docs.rs` grid, and agent/LLM card.
- **Files touched:** `site/src/components/{Header,Hero,Quickstart,Pillars,Gallery,CrateGrid,AgentWorkflow,Footer}.astro`, `site/src/pages/index.astro`, `site/src/styles/{tokens,global}.css`
- **Done when:** `yarn --cwd site lint && yarn --cwd site format && yarn --cwd site typecheck && yarn --cwd site build` exits `0`; `site/dist/index.html` renders the synced `Cargo.toml` version badge, `svet-tester` download buttons (`https://svetengine.itch.io/svet` and `https://github.com/IgorKonovalov/Svet/releases` naming Linux, Windows and macOS), copyable `cargo add svet` + headless `default-features = false` Cargo/Rust quickstart snippets, capability cards citing only verified figures and named hardware from `docs/nfr.md` (`RTX 3080 Laptop 8 GB`, zero unmeasured GTX 1660 numbers), categorized gallery stills and animated `.webp` loops (`fetchpriority="high"` on hero `banner.webp` only, `loading="lazy"` and `decoding="async"` on all below-the-fold media) showing exact `--source` flags from `shots.json`, all 12 published crates linked to `https://docs.rs/<crate>` and `https://crates.io/crates/<crate>`, `/llms.txt` + `/llms-full.txt` + `--inspect` agent workflow card, `@svet_voxel` link (zero personal-handle cross-mention), OpenGraph + Twitter `summary_large_image` tags pointing to `https://svetengine.com/media/og-card.jpg` (`1200x630`), and `SoftwareSourceCode` JSON-LD; every `.astro` file is `<= 300` lines; and `site/dist/_astro/` contains `0` `.js` files (progressive-enhancement inline copy/theme `<script>` total `<= 2 KiB`).

### Phase 3: DigitalOcean `.do/app.yaml` spec, `check-site.mjs` cheap gate and isolated `ci.yml` job
- **Owner skill:** dev
- **What:** Add `.do/app.yaml` configuring the DigitalOcean App Platform static site (`svetengine.com` primary plus `301` authority redirects from `www.svetengine.com`, `svetengine.org` and `www.svetengine.org`), wire pure-Node `scripts/check-site.mjs` (+ tests) into `.github/workflows/ci.yml` (`ci-cheap.mjs`), add an isolated Linux `site` build job in `ci.yml`, and document workflow commands in `docs/development.md`.
- **Files touched:** `.do/app.yaml`, `scripts/check-site.mjs`, `scripts/check-site.test.mjs`, `.github/workflows/ci.yml`, `docs/development.md`
- **Done when:** `.do/app.yaml` declares static site `svet-website` (`source_dir: /`, `environment_slug: node-js`, `build_command: node scripts/sync-site.mjs && yarn --cwd site install --frozen-lockfile && yarn --cwd site build`, `output_dir: site/dist`, `catchall_document: 404.html` or static `404.html` handling) with `domains` and `ingress.rules` routing `svetengine.com` (`/`) to `svet-website` and returning `redirect_code: 301` to `authority: svetengine.com` for `www.svetengine.com`, `svetengine.org` and `www.svetengine.org`; `scripts/check-site.mjs` (`< 200 ms`, pure Node without `node_modules`) and `node --test scripts/check-site.test.mjs` enforce exact three-component pins in `site/package.json` (failing on `^`, `~`, `*`, `>` or `git` specifiers in `dependencies`/`devDependencies`), `<= 300` lines per `.astro` component, existence of every referenced `shots.json` key in `docs/images/`, `.do/app.yaml` domain/`301` rules, absence of personal-handle cross-mentions, and clean `sync-site.mjs --check`; `.github/workflows/ci.yml` runs `node scripts/check-site.mjs` inside `check` (executed by `node scripts/ci-cheap.mjs`) plus a separate `site` job on `ubuntu-latest` (`timeout-minutes: 15`) running `node scripts/sync-site.mjs`, `yarn --cwd site install --frozen-lockfile`, `lint`, `format`, `typecheck`, `build` and `dist/` output assertions; and `node scripts/ci-cheap.mjs` exits `0`.

### Phase 4: Visual browser review and live DigitalOcean App Platform + DNS launch
- **Owner skill:** human
- **What:** Preview `site/` locally across desktop and mobile viewports, create the DigitalOcean App Platform static app from `.do/app.yaml` (`doctl apps create --spec .do/app.yaml` or DigitalOcean dashboard), configure DNS for `svetengine.com` and `svetengine.org`, and verify live HTTPS, `301` redirects, `/llms-full.txt` and social preview headers.
- **Files touched:** `docs/plans/logs/0208.md`
- **Done when:** Owner approves desktop (`1440px`) and mobile (`390px`) visual layout; `curl -sSI https://svetengine.com` returns `HTTP/2 200` with valid Let's Encrypt TLS; `curl -sSI https://svetengine.org`, `https://www.svetengine.org` and `https://www.svetengine.com` each return `301` with `Location: https://svetengine.com/`; `https://svetengine.com/llms.txt`, `https://svetengine.com/llms-full.txt` and `https://svetengine.com/media/og-card.jpg` return `200`; and curl outputs plus App Platform app ID are logged in `docs/plans/logs/0208.md`.

## Data shapes

```ts
// illustrative: site/src/generated/engine-meta.json (emitted by scripts/sync-site.mjs)
export interface EngineMeta {
  version: string; // from [workspace.package].version in Cargo.toml
  repository: string;
  itchUrl: string;
  xUrl: string;
  crates: Array<{
    name: string;
    tier: 'umbrella' | 'headless' | 'gpu-shell' | 'runtime-scripting';
    description: string;
    cratesIoUrl: string;
    docsRsUrl: string;
  }>;
  shots: Array<{
    id: string;
    kind: 'still' | 'loop';
    category: 'outdoors' | 'architecture-light' | 'edits-entities';
    src: string; // "/media/<file>"
    shows: string;
    cli: string; // reproducible `cargo run --release -p flythrough -- ...`
  }>;
}
```

```yaml
# illustrative: .do/app.yaml (DigitalOcean App Platform Static Site spec)
name: svet-website
region: fra
domains:
  - domain: svetengine.com
    type: PRIMARY
  - domain: www.svetengine.com
    type: ALIAS
  - domain: svetengine.org
    type: ALIAS
  - domain: www.svetengine.org
    type: ALIAS
static_sites:
  - name: svet-website
    github:
      repo: IgorKonovalov/Svet
      branch: main
      deploy_on_push: true
    source_dir: /
    environment_slug: node-js
    build_command: node scripts/sync-site.mjs && yarn --cwd site install --frozen-lockfile && yarn --cwd site build
    output_dir: site/dist
    error_document: 404.html
ingress:
  rules:
    - match:
        authority:
          exact: www.svetengine.com
      redirect:
        authority: svetengine.com
        redirect_code: 301
    - match:
        authority:
          exact: svetengine.org
      redirect:
        authority: svetengine.com
        redirect_code: 301
    - match:
        authority:
          exact: www.svetengine.org
      redirect:
        authority: svetengine.com
        redirect_code: 301
    - match:
        authority:
          exact: svetengine.com
        path:
          prefix: /
      component:
        name: svet-website
```

## Budgets

- **No `docs/nfr.md` engine frame-time, VRAM, edit or RSS figure moves:** `0` files under `crates/` or `apps/` are modified, `Cargo.lock` is untouched, and `0` shaders or runtime crates change.
- **Page weight & DigitalOcean `1 GiB` free static egress discipline:** `site/dist/_astro/` ships `0 KB` of client framework JS, CSS stays `<= 24 KiB` uncompressed, initial above-the-fold payload (`index.html` + CSS + `banner.webp` + `favicon.svg`) stays `<= 360 KiB` (all below-the-fold stills/loops carry `loading="lazy"`), and no raw `.mp4` showcase files are hosted on App Platform static storage.
- **`docs/nfr.md` §7 CI cheap gate & standalone `site` CI job:** `scripts/check-site.mjs` runs in `< 200 ms` in pure Node inside `ci-cheap.mjs`; `scripts/sync-site.mjs` runs in `< 1.0 s`; the standalone `ubuntu-latest` `site` CI job runs outside the 3-OS Rust `check` matrix in `< 90 s` warm.

## Risks & open questions

- **Social card WebP unfurl gaps on X / Discord / Slack:** Several link-preview crawlers ignore `.webp` `og:image` URLs even when browsers display them. `scripts/sync-site.mjs` generates a `1200x630` JPEG `site/public/media/og-card.jpg` (`<= 250 KiB`, center-cropped from `docs/images/banner.webp` via `sharp` in `site/` or `ffmpeg` fallback, or checked deterministic encoder) and wires `SEO.astro` to `https://svetengine.com/media/og-card.jpg`.
- **Node version selection inside DigitalOcean App Platform's buildpack:** Without an explicit Node floor, App Platform's `node-js` buildpack can pick an older LTS that Astro 5 rejects. `site/package.json` declares `"engines": { "node": ">=22.12.0" }` (and `site/.nvmrc` pins `22`) so both DO App Platform and GitHub Actions select Node 22+.
- **Repo-wide markdown/doc link gates (`check-doc-links.mjs`):** `check-doc-links.mjs` scans tracked and untracked-non-ignored `*.md` files via `git ls-files`. Gitignoring `site/node_modules/`, `site/dist/` and `site/.astro/` in Phase 1 before running `yarn install` ensures third-party package READMEs never trip `check-doc-links.mjs` or `check-index-rows.mjs`.
- **Deterministic `llms-full.txt` Rust public surface extraction without slow `cargo rustdoc` JSON nightly builds:** Nightly `+nightly rustdoc -Z unstable-options --output-format json` requires a nightly toolchain absent from CI and DigitalOcean's Node container. `scripts/sync-site.mjs` reuses the repository's pure-Node Rust lexer approach (`scripts/check-surface.mjs` / `check-spelling.mjs`) over `crates/*/src/**/*.rs` in topological crate order (`crates/svet` + 11 `svet-*` crates), extracting crate-level `//!` summaries and `pub` item signatures + doc first-lines deterministically in `< 0.5 s` with zero Rust toolchain needed in the DigitalOcean build container.

## What this plan does NOT do

- Does not build Stage 2's full multi-page Markdown documentation book or standalone browser WebGPU + Wasm interactive demo (`docs/backlog/later-apps.md`, deferred until active M8/M10 Look and Physics plans settle).
- Does not modify `crates/`, `apps/`, `Cargo.toml` or `Cargo.lock`, or host multi-megabyte `.mp4` showcase takes directly on DigitalOcean App Platform static egress.
- Does not cross-link or mention the owner's personal website/handle (`@svet_voxel` channel boundary).

## What this removes

- Nothing in `crates/` or `apps/` (greenfield `site/`, `.do/app.yaml`, and `scripts/{sync,check}-site.mjs`); removes the `Offline generated crate API digest and llms-full.txt` entry from `docs/backlog/tooling-and-process.md` and narrows `docs/backlog/later-apps.md`'s website entry to Stage 2.

**Knob growth:** none (`+0` `flythrough flags`, `+0` `render settings rows`, `+0` `Lighting fields`, `+0` `AutoExposure fields`).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-28 | architect | 3, 4 | Switch .do/app.yaml static_sites builder from node-js buildpack to dockerfile_path: site/Dockerfile (output_dir: /app/site/dist) because App Platform Cloud Native Buildpacks fail detection at source_dir: / without a root package.json. |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Walking skeleton — `sync-site.mjs`, `llms-full.txt` digest and Astro 5 scaffold | dev | done (added `site/.nvmrc` per Risks; `sharp` 0.34.5 pinned for DO container `og-card.jpg`) |
| 2: Landing page sections — hero, downloads, `cargo add svet` quickstart, gallery and crate map | dev | done |
| 3: DigitalOcean `.do/app.yaml` spec, `check-site.mjs` cheap gate and isolated `ci.yml` job | dev | done |
| 4: Visual browser review and live DigitalOcean App Platform + DNS launch | human | done (2026-12-28; App ID `bafd1bb5-a374-4a5f-9984-7c1afb12684a`, all 7 HTTPS/301/asset URLs verified) |

### Notes

- Phase 1 deviation: added `site/.nvmrc` (`22`, per Risks section) and pinned `sharp@0.34.5` (matching `astro@5.17.3`) plus `prebuild`/`predev` hooks in `site/package.json` so `og-card.jpg` renders cleanly inside DigitalOcean's `node-js` buildpack without requiring `ffmpeg` (with `ffmpeg` and pure-Node baseline JPEG fallbacks when `site/node_modules` is absent).
- Zero changes under `crates/`, `apps/`, `Cargo.toml` or `Cargo.lock`; `+0` knobs.

### Close triggers

- **Public API changed:** none
- **Budget readings:** `check-site.mjs` `165 ms` cold / `116 ms` warm (`< 200 ms`); `sync-site.mjs` `244 ms` (`< 1000 ms`); `site/dist/_astro/` `0` `.js` files; inline copy `<script>` `619 B` (`<= 2 KiB`); CSS `12,203 B` (`11.9 KiB <= 24 KiB`); initial above-the-fold payload `197,696 B` (`193.1 KiB <= 360 KiB`); `og-card.jpg` `114,420 B` (`111.7 KiB <= 250 KiB`, `1200x630`); `llms.txt` `3,739 B` (`<= 16 KiB`); `llms-full.txt` `260,087 B`
- **Tip check:** `scripts/lane.sh tip` exit `0` at `165ec86bd` (`7/7` sole tests on lavapipe + `24/24` `ci-cheap.mjs` steps in `2.3s`)
- **Outstanding `human` phases:** none

## Followups

- Stage 2 (`docs/backlog/later-apps.md`): multi-page architecture/consumer guides and standalone browser WebGPU + Wasm interactive demo island once active M8/M10 Look and Physics plans stabilise.
