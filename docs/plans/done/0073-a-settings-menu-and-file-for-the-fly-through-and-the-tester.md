# 0073: TOML settings file and inspector field table

> **Status:** done 2026-12-26 (62-row RenderSettings::FIELDS TOML layer, per-OS settings.toml & SVET_CONFIG, line-numbered warnings, atomic save/reset, and 10th-column inspect::tree / svet-editor metadata shipped; 0 crates/* deps, +0 B VRAM, +0 knobs)
> **Created:** 2026-11-12
> **Milestone:** M7 in `docs/roadmap.md`
> **Related ADRs:** ADR-0058, ADR-0055, ADR-0115
> **Runs:** Tools lane, after Plan 0158 (`RenderSettings` 62-row split) and Plan 0189

## TL;DR

Layer a user-config `settings.toml` file over `svet-render`'s five quality profiles (`Floor..Rich`) through a shared app-side field table in `apps/flythrough` ([ADR-0058](../../adrs/0058-the-apps-keep-render-settings-in-a-toml-file-layered-over-a-profile-through-an-app-side-field-table.md)), joined directly to `apps/flythrough/src/inspect/tree.rs` so `svet-editor` and `--settings` read the same `profile < file < flags < window` layers, metric `[metres]` distance annotations, and `settings save` / `settings reset` actions with **`+0` CLI flags and `+0` `RenderSettings` rows** (`SVET_CONFIG=<path|none>` overrides the per-OS path).

## Context & decision

[ADR-0058](../../adrs/0058-the-apps-keep-render-settings-in-a-toml-file-layered-over-a-profile-through-an-app-side-field-table.md) (accepted) keeps `svet-render` free of `serde` and `toml`, placing TOML serialization and layering in an app-side field table over `RenderSettings::FIELDS`. With [Plan 0158](0158-settings-split-and-expired-arm-removal.md) and [Plan 0138](0138-one-editor-window-around-the-fly-through.md) closed, we join that table onto `inspect/tree.rs` across all five `Profile::ALL` presets (`Floor`, `Portable`, `Performance`, `High`, `Rich`) and expose path overrides via `SVET_CONFIG=<path|none>` (`+0` CLI flags per owner decision Q2, `2026-12-25`).

## Implementation phases

### Phase 1: App-side `FIELDS` table, `Layers`, `inspect/tree.rs` join and `--settings` metres
- **Owner skill:** dev
- **What:** Pin `toml` and `serde` in `apps/flythrough`, build the app-side field table over all `RenderSettings::FIELDS` leaves across `Profile::ALL`, wire `Layers` (`profile < file < flags < window`) into `apps/flythrough/src/inspect/tree.rs`, and print `[source]` plus metric `[metres]` columns in `--settings`.
- **Files touched:** `Cargo.toml`, `Cargo.lock`, `apps/flythrough/Cargo.toml`, `apps/flythrough/src/settings_file/{mod,fields,layers,toml_io}.rs`, `apps/flythrough/src/inspect/tree.rs`, `apps/flythrough/src/cli/{settings,table}.rs`, `apps/flythrough/tests/cpu/`
- **Done when:** CPU unit tests (`< 2 s`) assert exact 1:1 leaf coverage against `RenderSettings::FIELDS` across all 5 `Profile::ALL` presets, `profile < file < flags < window` precedence, metric distance formatting (`102 m full, 154 m lod` at `Floor`, `1024 m` far limit) on `--settings` and `tree`, and `cargo tree -i toml` listing zero `crates/*` packages (`cargo deny check` exits `0`).

### Phase 2: Per-OS `settings.toml` path, `SVET_CONFIG`, line-numbered warnings and `save`/`reset`
- **Owner skill:** dev
- **What:** Resolve per-OS `settings.toml` paths (Linux `XDG_CONFIG_HOME`/`~/.config`, Windows `APPDATA`, macOS `Library/Application Support`) with `SVET_CONFIG=<path|none>` and `--headless`/`--tester` bypass, route line-numbered parse/range warnings to stderr and HUD notices, and add `settings save` and `settings reset` actions.
- **Files touched:** `apps/flythrough/src/settings_file/{path,toml_io}.rs`, `apps/flythrough/src/hud/notice.rs`, `apps/flythrough/src/toggles/`, `apps/flythrough/src/inspect/verbs.rs`, `apps/flythrough/tests/cpu/`
- **Done when:** CPU tests (`< 2 s`) verify Linux, Windows and macOS config paths from injected env maps, confirm `--headless`, `--tester` and `SVET_CONFIG=none` ignore the default disk file while `SVET_CONFIG=/tmp/x.toml` loads it, verify unknown/mistyped/out-of-range keys warn with `line` and keep profile values, and prove atomic `.tmp`-rename `save` writes only profile/file/window deltas (omitting CLI flags) and round-trips every `Profile::ALL`.

### Phase 3: Consumer guide serialization note, `flythrough.md` sync and gates
- **Owner skill:** dev
- **What:** Document consumer TOML settings layering in `docs/consumer-guide.md`, update `docs/flythrough.md` (`--settings` source/metres columns, `SVET_CONFIG`, `settings save`/`reset`), and verify `cargo deny check` plus `node scripts/ci-cheap.mjs` with zero new CLI flags or `RenderSettings` rows.
- **Files touched:** `docs/consumer-guide.md`, `docs/flythrough.md`, `docs/plans/logs/0073.md`
- **Done when:** `apps/flythrough/tests/cpu/` (`< 3 s`), `cargo deny check`, `check-budgets.mjs` (`+0` flags, `+0` rows) and `node scripts/ci-cheap.mjs` (`22/22`) all exit `0`.

## Data shapes

```rust
// illustrative: apps/flythrough/src/settings_file/layers.rs
pub enum Source { Profile, File, Flag, Window }
pub struct Layers {
    pub profile: [Option<Profile>; 3], // file, flag, window (default Floor)
    pub edits: [BTreeMap<&'static str, String>; 3],
}
```

## Budgets

- **`docs/nfr.md` §2 & §7:** Pure startup/action TOML I/O (`0.00 ms` steady-state frame cost, `+0 B` VRAM); adds one workspace app dependency (`toml`, audited by `cargo deny check`).

## Risks & open questions

- **Dev-box config leaking into headless goldens:** Closed by Phase 2's rule (`--headless` and `--tester` never read the default OS path unless `SVET_CONFIG=<path>` is explicitly set; `check-test-tiers.mjs` env-var rules respected).

## What this plan does NOT do

- Add `serde` or string-keyed field access to `crates/svet-render` ([ADR-0055](../../adrs/0055-render-settings-are-one-struct-with-an-apply-class-per-field-and-profiles-are-named-values.md), [ADR-0058](../../adrs/0058-the-apps-keep-render-settings-in-a-toml-file-layered-over-a-profile-through-an-app-side-field-table.md)).
- Draw an in-window HUD settings menu (withdrawn `2026-12-11` in favour of `svet-editor`).

## What this removes

- Removes duplicate ad-hoc field metadata between `--settings` and `apps/flythrough/src/inspect/tree.rs` by driving both from one shared `RenderSettings::FIELDS` table.

**Knob growth:** none (`+0` `flythrough flags`, `+0` `render settings rows`, `+0` `Lighting fields`, `+0` `AutoExposure fields`).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-11 | owner | 3, 5–7 | Withdrew HUD text-grid settings menu and tester menu phases in favour of `svet-editor` (`Plan 0138`). |
| 2026-12-25 | owner | all | Redrafted to 3 phases over post-`0158` 62-row `FIELDS` + `inspect/tree.rs` join + macOS path with `SVET_CONFIG` (`+0` CLI flags, Q2). |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: App-side `FIELDS` table, `Layers`, `inspect/tree.rs` join & `--settings` metres | dev | done |
| 2: Per-OS `settings.toml` path, `SVET_CONFIG`, warnings & `save`/`reset` | dev | done |
| 3: Consumer guide note, `flythrough.md` sync & gates | dev | done |

### Notes

- Kept `serde = "=1.0.229"` and `toml = "=1.1.8"` scoped to `apps/flythrough` only (`cargo tree -i toml` lists zero `crates/*` packages; `cargo deny check` clean).
- Used American `meters` on Rust identifiers (`chunks_to_meters`, `voxels_to_meters`, `entry_meters`, `meters_text`) to pass `check-spelling.mjs` while keeping metric `[metres]` / `m` display annotations.
- Pre-close audit fix pass (stacked on `plan-0193` `92e2a186`): eliminated phantom `[flag]` overrides in `parse_args_with_env` and wired all 62 `settings.toml` leaves (including the 15 non-CLI leaves and custom `AutoExposure` curves) end-to-end into `Args`, `Modes`, `GfxPlan`, and `Frame`; wired `MenuHost::settings_layers` into live `inspect/tree.rs` emitting an optional 10th tab column parsed in `svet-editor::line` and rendered via `ui.weak` without touching `col[4]` (`words`); fixed `apply_file_under_flags`, `live_settings_with`, `settings_reset`, `cycle_profile`, and in-process switches (`open`, `open_source`, `switched_args`, `retreed_args`) to uphold `profile < file < flags < window`; capped `lighting.probe_freeze` at `MAX_AGE` (127), fixed `FIELDS` flag/menu metadata, and rejected malformed `auto:...` exposure tokens.
- Verified CPU-only / 2-thread cap (`lane-run.sh 2 6G`, zero GPU / zero lavapipe per gaming-mode rules): `cargo fmt --all -- --check`, `cargo clippy -p flythrough -p svet-editor --all-targets -- -D warnings`, `cargo nextest run --profile quick -p svet-editor` (63/63 pass), `cargo nextest run -j 1 --profile quick -p flythrough --lib --test cpu -E 'test(settings) | test(inspect) | test(menu) | test(toggle) | test(cli)'` (194/194 pass; `settings_file` 12/12), `cargo deny check`, `check-budgets.mjs` (`+0` flags / `+0` rows), and `node scripts/ci-cheap.mjs --jobs 1` (`22/22`).

### Close triggers

- **Public API changed:** none in `crates/*` (`apps/flythrough` TOML settings file, `SVET_CONFIG`, `settings save`/`reset`)
- **Budget readings:** `cargo deny check` clean, `check-budgets.mjs` `+0` delta (`156/162` flythrough flags, `62/71` render settings rows, `12/12` Lighting fields, `11/11` AutoExposure fields), `0.00 ms` steady-state frame cost, `+0 B` VRAM
- **Tip check:** full lavapipe `gate` (`test-changed --sole` 7/7, `svet-editor`/`svet-tester`/`svet-runtime` 129/129, `flythrough` 872/872, area soak 2/2), doctests, full-feature clippy (`-D warnings`), `cargo deny check` and `ci-cheap.mjs` (`22/22`) exit 0
- **Outstanding `human` phases:** none

## Followups
