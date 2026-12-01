#!/usr/bin/env bash
# Installs puffin_viewer, the frame profiler's live viewer (ADR-0092), at the version that
# reads the fly-through's puffin_http 0.17.0 stream, with its own lockfile. It lands in
# cargo's bin directory ($CARGO_HOME/bin, ~/.cargo/bin by default), where
# `flythrough --profiler-viewer` finds it when that directory is on the PATH. Extra arguments
# go to cargo install (e.g. --jobs 4).
#
# The fly-through serves with: cargo run -p flythrough --features profiler -- --profiler-viewer
set -euo pipefail

cargo install puffin_viewer --version =0.23.0 --locked "$@"

bin="${CARGO_HOME:-$HOME/.cargo}/bin"
case ":$PATH:" in
  *":$bin:"*) ;;
  *) echo "install-profiler-viewer: $bin is not on the PATH; add it, or --profiler-viewer will not find puffin_viewer" ;;
esac
