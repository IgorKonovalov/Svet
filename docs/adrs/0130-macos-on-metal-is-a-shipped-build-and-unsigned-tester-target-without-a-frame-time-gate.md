# ADR-0130: macOS on Metal is a shipped build and unsigned tester target without a frame-time gate

> **Status:** accepted, 2026-12-21
> **Date:** 2026-12-20
> **Related plan(s):** [Plan 0175](../plans/done/0175-macos-metal-build-ci-and-tester-archive.md)

## Context

[ADR-0001](0001-rust-library-workspace-wgpu-compute-ray-marching.md) chose Rust, `wgpu`, WGSL compute ray marching and `winit` so the engine would remain portable across desktop APIs, while scoping active testing, supply-chain checks and [ADR-0054](0054-the-tester-build-is-a-launcher-that-runs-the-flythrough-per-scene.md) tester archives to Linux (Vulkan) and Windows (Vulkan and DirectX 12). In `Cargo.toml`, `wgpu` enables only `vulkan` and `dx12`, `deny.toml` and `dist/about.toml` audit only `x86_64-unknown-linux-gnu` and `x86_64-pc-windows-msvc`, and `scripts/package-tester.sh` rejects any OS other than `linux` or `windows`.

Nothing in the core engine blocks macOS: `svet-world`, `svet-sim`, `svet-entity`, `svet-assets`, `svet-net`, `svet-dst` and `svet-script-wasm` are pure Rust with integer or fixed-point determinism; `cpal` (CoreAudio), `gilrs` (IOKit) and `winit` / `egui-winit` (AppKit) already ship macOS backends; and `svet-render`'s worst-case shader stage bindings (`13` storage buffers, `20` sampled textures, `4` write-only storage textures) fit inside Metal's per-stage argument table limits (`31` buffer slots including uniforms and Naga's runtime-array size buffer, `128` sampled textures, `8` write storage textures).

Three constraints shape how macOS joins the tree:

1. **Architecture coverage without code bloat.** Both Apple Silicon (`aarch64-apple-darwin`) and Intel Macs (`x86_64-apple-darwin`) share 100% of the Rust source, `#[cfg(target_os = "macos")]` branches, Metal shaders and Xcode macOS SDK, and an Apple Silicon GitHub runner cross-compiles `x86_64-apple-darwin` natively and runs its CLI smoke checks through Rosetta 2.
2. **Virtualized CI runners and Linux development lanes.** All development lanes run on Linux, and GitHub-hosted macOS VMs either expose an `Apple Paravirtual device` or no physical Metal GPU at all, while golden render baselines remain blessed on Linux lavapipe (`docs/nfr.md` §6). Catching WGSL-to-Metal regressions cannot rely solely on a macOS runner having a hardware GPU.
3. **Unsigned distribution.** Apple Developer ID signing and notarization require a paid certificate and CI secrets, whereas Apple Silicon's kernel requires at least an ad-hoc Mach-O signature (`codesign -s -`) and Gatekeeper quarantines browser downloads unless cleared by the tester (`xattr -cr`).

## Decision

We enable `wgpu`'s `metal` backend in `[workspace.dependencies]` and add macOS (`aarch64-apple-darwin` and `x86_64-apple-darwin`, deployment target `MACOSX_DEPLOYMENT_TARGET=13.0`) as a first-class compilation, CI CPU-gate, Naga MSL shader-portability and unsigned `svet-tester` release-archive target, refining [ADR-0001](0001-rust-library-workspace-wgpu-compute-ray-marching.md)'s platform scope and extending [ADR-0054](0054-the-tester-build-is-a-launcher-that-runs-the-flythrough-per-scene.md). Every composed and standalone WGSL shader is translated offline to Metal Shading Language (`naga::back::msl`, MSL 2.4) in `svet-render`'s portability test suite on every host, asserting `<= 31` total Metal buffer slots, `<= 128` textures and `<= 8` storage textures per stage. Push CI adds a `macos-latest` arm running CPU tests (`ci-macos`, including cross-platform determinism vectors and Wasm equality), `svet-tester --system-json` (populated via `sysctl` / `sw_vers` and Mach task RSS counters) and `pipeline_times` whenever the runner exposes a Metal adapter. `release.yml` builds, ad-hoc signs (`codesign --force --sign -`), packs and smoke-starts both `svet-tester-<version>-macos-aarch64.tar.gz` and `svet-tester-<version>-macos-x86_64.tar.gz` on one Apple Silicon runner, with Gatekeeper instructions in `dist/README-TESTER.txt`. Linux lavapipe remains the sole golden-image baseline and Linux/Windows hardware (`docs/nfr.md` §1) remain the sole frame-time budget gates; macOS carries no millisecond gate.

## Consequences

### Positive

- Apple Silicon and Intel Mac developers and testers can build the workspace (`cargo build`, `flythrough`, `svet-editor`, `svet-tester`) and run release tester archives natively on Metal with zero external loader or runtime installation.
- Offline Naga WGSL-to-MSL translation and Metal `31`-buffer-slot verification run on Linux in under two seconds during everyday development lanes, catching Metal shader regressions before code ever reaches a macOS runner.
- Supporting `x86_64-apple-darwin` alongside `aarch64-apple-darwin` adds zero target-specific Rust code and requires no second macOS runner in `release.yml`.
- Determinism vectors (`svet-world`, `svet-sim`, `svet-entity`, `svet-net`, `svet-script-wasm`) are verified on ARM64 macOS in CI alongside x86_64 Linux and Windows.

### Negative

- **CI wall time and supply-chain surface.** Adding a third OS arm to `ci.yml` and Apple's `objc2-*` / `metal` / `core-foundation` dependency tree to `deny.toml` and `dist/about.toml` widens license auditing and CI runner usage (free on the public repository, slower cold cache).
- **No automated hardware-Metal pixel test in CI.** Because GitHub-hosted macOS VMs lack guaranteed physical Metal hardware and goldens belong to Linux lavapipe, Metal driver quirks beyond Naga MSL compilation and paravirtual pipeline creation rely on sporadic runs of the `svet-tester` archive on physical Macs.
- **Gatekeeper prompt on unsigned archives.** Because archives are ad-hoc signed rather than Developer-ID notarized, testers who download the `.tar.gz` in a browser must run `xattr -cr` (or approve the binary in System Settings) once after unpacking.

## Alternatives considered

### Alternative A: Apple Silicon (`aarch64-apple-darwin`) only, omitting Intel (`x86_64-apple-darwin`)

Ship and audit only `aarch64-apple-darwin`. Rejected because `x86_64-apple-darwin` shares every line of Rust and WGSL with `aarch64-apple-darwin`, cross-compiles cleanly from the same Apple Silicon runner's Xcode SDK, and executes its unpack smoke check on that runner via Rosetta 2; dropping Intel saves only one `cargo build --release --target x86_64-apple-darwin` step in `release.yml`.

### Alternative B: Vulkan on macOS through MoltenVK instead of `wgpu`'s Metal backend

Keep `wgpu` Vulkan-only on Unix and link or load MoltenVK on macOS. Rejected because MoltenVK translates SPIR-V to MSL over Metal anyway while adding an external C++ runtime dependency (`libMoltenVK.dylib` / LunarG loader) to packaging and supply-chain notices, whereas `wgpu` targets Metal directly through Naga MSL.

### Alternative C: Developer-ID signed and notarized `.app` / `.dmg` bundles

Wrap `svet-tester` and `flythrough` in a macOS `.app` bundle, sign with an Apple Developer ID certificate, and notarize via `notarytool` in `release.yml`. Rejected for now because it requires a paid Apple Developer membership, CI certificate/notarization secrets, and `.app` bundle resource path layout changes for a developer/friend-facing tester archive where ad-hoc signing plus a documented `xattr -cr` step matches the existing unsigned Windows SmartScreen flow ([ADR-0054](0054-the-tester-build-is-a-launcher-that-runs-the-flythrough-per-scene.md)).
