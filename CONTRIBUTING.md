# Contributing to Svet

Svet is **open-source, not open-contribution**.

The codebase is dual-licensed under [Apache-2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT) so anyone can study the architecture, depend on the crates, or maintain their own fork. However, **we do not accept external pull requests**, and unsolicited PRs are closed automatically.

## Why no pull requests?

Every change to Svet runs through an internal design, determinism, knob-budget, and hardware frame-time verification pipeline ([docs/architecture.md](docs/architecture.md), [docs/nfr.md](docs/nfr.md)). Reviewing unsolicited or AI-generated diffs against those invariants takes more maintainer time than reproducing a well-reported problem and fixing it directly inside the engine's workflow.

Forks for your own experiments, learning, or downstream projects are welcome under the license terms.

## How to help: open an Issue

Bug reports, hardware/driver findings, deterministic failure cases, and concise library-consumer feedback are very welcome via [GitHub Issues](https://github.com/IgorKonovalov/Svet/issues/new/choose).

The most actionable reports include:

- **Exact command, flags, or seed** — e.g. `cargo run --release -p flythrough -- --headless --source ruins --seed 1`, an attached `.dst` shrunk scenario file, or a minimal Rust snippet when using `svet-*` crates as a library.
- **Hardware and OS context** — OS, GPU model, driver/backend (Vulkan, DX12, Metal, Lavapipe, WARP), or a zip produced by `svet-tester` (`system.json` + per-scene `run.json`).
- **Expected vs. actual behavior** — panic/validation text, visual artifacts (screenshots welcome), or timing regressions (`--profiler-dump` output welcome).

## Library & API feedback

If you are building on `svet-*` crates ([docs/consumer-guide.md](docs/consumer-guide.md)) and hit a missing hook or awkward boundary, open an issue describing **the concrete problem you are trying to solve** rather than proposing a large surface expansion. Svet stays strictly game-agnostic and keeps its knob and API surface intentionally small.

## Security reports

If you discover a memory-safety, sandbox (`svet-script-wasm`), or untrusted-input parser vulnerability, please report it privately via GitHub's **Report a vulnerability** button on the repository's Security tab rather than posting an exploit in a public issue.
