# 0175: macOS Metal build, CI and tester archive

> **Status:** done, 2026-12-21 (PASS)
> **Created:** 2026-12-20
> **Milestone:** M7 in `docs/roadmap.md`
> **Related ADRs:** ADR-0130, ADR-0001, ADR-0054
> **Runs:** Tools / CI lane, independent of GPU look lanes

## TL;DR

Add macOS on Metal (`aarch64-apple-darwin` and `x86_64-apple-darwin`, `MACOSX_DEPLOYMENT_TARGET=13.0`) as a first-class compilation, CI and unsigned `svet-tester` archive target ([ADR-0130](../../adrs/0130-macos-on-metal-is-a-shipped-build-and-unsigned-tester-target-without-a-frame-time-gate.md)): enable `wgpu`'s `metal` backend, enforce offline Naga WGSL-to-MSL translation and Metal's `31`-buffer-slot cap across every shader on Linux in `gpu_shader_portability`, wire macOS OS/CPU/RAM/RSS telemetry and `"open"` folder launching in `svet-tester` and `flythrough`, run CPU + determinism + Wasm gates on `macos-latest` in `ci.yml`, and build ad-hoc-signed `macos-aarch64` and `macos-x86_64` `.tar.gz` tester archives on one Apple Silicon runner in `release.yml`.

## Context & decision

`Cargo.toml` currently enables only `vulkan` and `dx12` on `wgpu`, `deny.toml` and `dist/about.toml` audit only Linux and Windows, `apps/tester` launches `"xdg-open"` off Windows and reports empty OS/RAM/RSS facts off Linux/Windows, and `scripts/package-tester.sh` rejects `macos`. Per [ADR-0130](../../adrs/0130-macos-on-metal-is-a-shipped-build-and-unsigned-tester-target-without-a-frame-time-gate.md), we target both Apple Silicon and Intel Macs through `wgpu`'s Metal backend, catch Metal shader and buffer-table regressions locally via `naga::back::msl`, and ship ad-hoc-signed `.tar.gz` tester archives without making Metal a frame-time or golden-image gate.

## Implementation phases

### Phase 1: Metal backend, supply-chain targets and Naga MSL portability gate
- **Owner skill:** dev
- **What:** Enable `wgpu`'s `metal` feature and pin `naga` (`msl-out`) and `libc` in `Cargo.toml`, add `aarch64-apple-darwin` and `x86_64-apple-darwin` to `deny.toml` and `dist/about.toml`, fall back from `Backends::VULKAN` to `Backends::all()` in `strip.rs` and `gpu_loading.rs`, and translate every shader through `naga::back::msl` in `gpu_shader_portability.rs`.
- **Files touched:** `Cargo.toml`, `Cargo.lock`, `crates/svet-render/Cargo.toml`, `deny.toml`, `dist/about.toml`, `crates/svet-render/tests/gpu_shader_portability.rs`, `crates/svet-render/tests/gpu_loading.rs`, `apps/flythrough/examples/strip.rs`
- **Done when:** `cargo deny check` exits 0 across all four targets (`x86_64-unknown-linux-gnu`, `x86_64-pc-windows-msvc`, `aarch64-apple-darwin`, `x86_64-apple-darwin`) with any Apple crate license exceptions explicitly justified; `cargo about generate --manifest-path apps/tester/Cargo.toml -c dist/about.toml dist/about.hbs` exits 0; and in `gpu_shader_portability` (`< 2 s` on lavapipe/Linux), every composed compute/render entry point and standalone render shader (`hud.wgsl`, `loading.wgsl`, `present.wgsl`) translates cleanly to MSL 2.4 via `naga::back::msl` with explicit per-entry-point resource bindings fitting `<= 31` Metal buffer slots (storage + uniform + Naga's runtime-array `sizes_buffer`), `<= 128` textures, `<= 16` samplers and `<= 8` write storage textures per stage.

### Phase 2: macOS OS facts, Mach RSS counters and `svet-tester` folder opener
- **Owner skill:** dev
- **What:** Implement `#[cfg(target_os = "macos")]` OS, CPU and RAM readers (`sysctl` and `sw_vers`) in `apps/tester/src/system.rs`, Mach resident and peak-resident memory counters (`mach_task_basic_info` and `getrusage`) in `apps/flythrough`, and `"open"` folder launching in `apps/tester/src/main.rs`.
- **Files touched:** `apps/tester/Cargo.toml`, `apps/tester/src/system.rs`, `apps/tester/src/main.rs`, `apps/tester/tests/cpu/system.rs`, `apps/flythrough/Cargo.toml`, `apps/flythrough/src/hud/stats.rs`, `apps/flythrough/src/app.rs`, `apps/flythrough/src/hud/stats/tests.rs`
- **Done when:** A pure `folder_opener_for(os)` helper in `apps/tester` returns `"explorer"` for `"windows"`, `"open"` for `"macos"` and `"xdg-open"` otherwise (asserted in `apps/tester/tests/cpu/system.rs`, `< 1 s`); `apps/tester/tests/cpu/system.rs` asserts non-empty `os`, `os_version`, `cpu`, `logical_cores >= 1` and `ram_bytes > 0` under `cfg!(any(target_os = "linux", windows, target_os = "macos"))`; and `rss_bytes` + `peak_rss_bytes` return `Some(bytes > 0)` on Linux, Windows and macOS (`ru_maxrss` is bytes on macOS, not KiB as on Linux; asserted by unit test in `apps/flythrough/src/hud/stats/tests.rs`, `< 1 s`).

### Phase 3: macOS CI arm, tester archive packaging and release smoke jobs
- **Owner skill:** dev
- **What:** Add `[profile.ci-macos]` and a `macos-latest` CI arm to `.github/workflows/ci.yml`, handle `Darwin` in `scripts/setup-dev.sh`, and extend `scripts/package-tester.sh`, `dist/README-TESTER.txt`, `docs/development.md` and `.github/workflows/release.yml` to build, ad-hoc sign, pack and smoke-start `macos-aarch64` and `macos-x86_64` tester archives.
- **Files touched:** `.config/nextest.toml`, `scripts/check-test-tiers.mjs`, `scripts/setup-dev.sh`, `scripts/package-tester.sh`, `dist/README-TESTER.txt`, `docs/development.md`, `.github/workflows/ci.yml`, `.github/workflows/release.yml`, `docs/plans/logs/0175.md`
- **Done when:** `node scripts/check-test-tiers.mjs` and `node scripts/ci-cheap.mjs` exit 0; `scripts/setup-dev.sh --dry-run` works on `Darwin` (skipping Linux `install-tracy.sh` cleanly unless supported); `scripts/package-tester.sh macos-aarch64 OUT` and `macos-x86_64 OUT` (compatible with macOS Bash 3.2 and `bsdtar`) run `codesign --force --sign -` when `codesign` is on `PATH`, fill `@VERSION@`, `@COMMIT@` and `@GLIBC_FLOOR@` with zero remaining `@...@` placeholders, and write `svet-tester-<version>-macos-{aarch64,x86_64}.tar.gz`; `ci.yml`'s `macos-latest` arm runs `ci-macos`, `svet-tester --system-json`, consumer examples, Wasm component equality, clippy and `pipeline_times` (skipping `pipeline_times` cleanly only if the VM exposes zero Metal adapters); and `release.yml`'s `macos` job sets `MACOSX_DEPLOYMENT_TARGET=13.0`, builds both `aarch64-apple-darwin` and `x86_64-apple-darwin` (`rustup target add x86_64-apple-darwin`), prints `otool -l` `minos`, and unpacks + smoke-runs `--system-json`, `--check-args --tester --path cave` and `--library` on both archives (Intel via Rosetta 2, installing Rosetta if absent on the runner).

### Phase 4: GitHub Actions macOS verification and sporadic physical-Mac handoff
- **Owner skill:** human
- **What:** Push the branch, verify the `macos-latest` CI arm and a `workflow_dispatch` run of `release.yml` produce green `macos-aarch64` and `macos-x86_64` tester artifacts, review `README-TESTER.txt`, and hand the archive to a physical Mac when available.
- **Files touched:** `docs/plans/logs/0175.md`
- **Done when:** Both `ci.yml` (`macos-latest`) and `release.yml` (`workflow_dispatch`) are green on GitHub Actions with `svet-tester-macos-aarch64` and `svet-tester-macos-x86_64` artifacts uploaded and `system.json` showing populated macOS version, CPU, cores and RAM; any physical-Mac report zip received from the friend's Mac is logged in `docs/plans/logs/0175.md` (or follow-up issues filed if received after close).

## Data shapes

```rust
// illustrative: apps/tester/src/system.rs (#[cfg(target_os = "macos")])
// - os.name: "macOS"
// - os.version: `sw_vers -productVersion` (fallback `kern.osproductversion` via sysctlbyname)
// - os.cpu: `machdep.cpu.brand_string` via sysctlbyname
// - os.cores: `hw.logicalcpu` (u32)
// - os.ram_bytes: `hw.memsize` (u64)

// illustrative: apps/flythrough (#[cfg(target_os = "macos")])
// - rss_bytes: mach_task_basic_info.resident_size (bytes)
// - peak_rss_bytes: getrusage(RUSAGE_SELF).ru_maxrss (bytes on Darwin, unlike Linux KiB)
```

Archive outputs added to `scripts/package-tester.sh` and `release.yml`:

```text
svet-tester-<version>-macos-aarch64.tar.gz
svet-tester-<version>-macos-x86_64.tar.gz
```

## Budgets

- **No `docs/nfr.md` frame-time or VRAM line moves:** Metal is enabled in `Cargo.toml` (`wgpu-core-deps-apple` compiles `wgpu-hal/metal` only under `cfg(target_vendor = "apple")`, so Linux and Windows binaries and compile times are untouched).
- **`docs/nfr.md` §7 Test gate:** `gpu_shader_portability`'s Naga MSL pass adds `< 1.5 s` on Linux lavapipe gate; `ci.yml` macOS arm wall time and `release.yml` macOS build time are recorded in `docs/plans/logs/0175.md`.

## Risks & open questions

- **Metal `31`-buffer argument table limit (`[[buffer(0..30)]]`).** Unlike Vulkan/DX12 descriptor sets, Metal flattens all bind groups' storage buffers, uniform buffers and Naga's synthesized runtime-sized-array length buffer (`sizes_buffer`) into a single 31-slot per-stage table. Phase 1's `naga::back::msl` portability test assigns sequential Metal buffer slots across every bind group of each pass plus `sizes_buffer` and asserts `< 31`, catching overflows on Linux before runtime.
- **`getrusage` `ru_maxrss` units on Darwin.** Linux reports `ru_maxrss` in kilobytes, whereas macOS/Darwin reports `ru_maxrss` in **bytes**; multiplying by `1024` on macOS would over-report peak RSS by `1024x` in `run.json`. Phase 2 pins byte units explicitly on `target_os = "macos"`.
- **Virtualized GitHub macOS runners and Rosetta 2.** GitHub-hosted `macos-latest` VMs run under Apple's Virtualization framework (`Apple Paravirtual device` or headless without Metal): `ci.yml` runs `pipeline_times` when an adapter is enumerated and logs a clear notice rather than failing if the VM exposes zero adapters. In `release.yml`, if `arch -x86_64` is not preinstalled on an ARM64 runner image, `softwareupdate --install-rosetta --agree-to-license` enables the `macos-x86_64` smoke run.
- **Apple Silicon ad-hoc code signing and Gatekeeper.** ARM64 macOS kills completely unsigned binaries (`SIGKILL` from `amfid`), while browser downloads attach `com.apple.quarantine`. Ad-hoc signing (`codesign --force --sign -`) in `package-tester.sh` satisfies `amfid`, and `dist/README-TESTER.txt` documents `xattr -cr .` after unpacking to clear Gatekeeper quarantine.

## What this plan does NOT do

- Does not pay for or wire Apple Developer ID signing, notarization, `.app` bundles or `.dmg` installers ([ADR-0130](../../adrs/0130-macos-on-metal-is-a-shipped-build-and-unsigned-tester-target-without-a-frame-time-gate.md) Alternative C).
- Does not bless golden images on Metal or add a macOS millisecond budget gate to `docs/nfr.md` (§1 and §6 keep Linux lavapipe and the Linux/Windows hardware baseline).
- Does not port `scripts/install-tracy.sh`'s viewer build to macOS (`profiler` / puffin works everywhere; external Tracy GUI on macOS can be installed separately by developers who want `profiler-tracy`).

## What this removes

- Removes the Linux/Windows-only refusal in `scripts/package-tester.sh`, the hardcoded `"xdg-open"` non-Windows assumption in `apps/tester/src/main.rs`, and the Vulkan-only adapter restriction in `apps/flythrough/examples/strip.rs` and `crates/svet-render/tests/gpu_loading.rs`.

**Knob growth:** `+0` flags, `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-21 | owner | 4 | Deferred GitHub Actions `macos-latest` CI and `release.yml` verification to the upcoming `main` push / `v0.99.0` release (and physical-Mac handoff post-close); tracked in `docs/backlog/tooling-and-process.md`. |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Metal backend, supply-chain targets and Naga MSL portability gate | dev | done |
| 2: macOS OS facts, Mach RSS counters and `svet-tester` folder opener | dev | done |
| 3: macOS CI arm, tester archive packaging and release smoke jobs | dev | done |
| 4: GitHub Actions macOS verification and sporadic physical-Mac handoff | human | deferred (owner 2026-12-21) |

### Notes

- Phase 1: `cargo-about` is not installed on this machine, so `cargo about generate --manifest-path apps/tester/Cargo.toml -c dist/about.toml dist/about.hbs` was not run locally; `cargo deny check` passed across all four targets with no new license exceptions, and `release.yml` runs `cargo-about` in Phase 4.
- Phase 3: also updated `scripts/package-tester.test.mjs` (to handle `darwin` hosts and verify `macos-aarch64`/`macos-x86_64` archives and placeholder substitution) and `scripts/fixtures/test-tiers/.config/nextest.toml` (adding `[profile.ci-macos]` so the seeded fixture keeps its exact 8 findings).

### Close triggers

- **Public API changed:** none (workspace `wgpu` gains the `metal` backend feature on Apple targets; `svet-tester` gains `system::folder_opener_for` and `flythrough` gains `hud::rusage_maxrss_to_bytes`)
- **Budget readings:** `docs/nfr.md` §7 `gpu_shader_portability` `1.207 s` total (`every_shader_translates_to_msl_within_metal_limits` `0.534 s`, 46 entry points, peak `18/31` Metal buffers) on dev box RTX 3080 laptop / Linux lavapipe (`exclusive` lock, `afeb881a`); `ci.yml` and `release.yml` macOS job wall times deferred to next `main` push / `v0.99.0` release
- **Tip check:** close gate on `afeb881a` (`exclusive` lock, lavapipe): `2,255/2,255` workspace gate, `3/3` Wasm component, `7/7` sole, `21` workspace + `11` standalone `svet-world` doctests, workspace + superset clippy (`-D warnings`), `cargo fmt --all --check`, `cargo deny check` (4 targets), `check-budgets` (`+0` knobs), and `ci-cheap` (`22/22`) exit 0
- **Outstanding `human` phases:** Phase 4 deferred by owner (2026-12-21) to next `main` push / `v0.99.0` release

## Followups
