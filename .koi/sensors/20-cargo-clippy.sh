#!/usr/bin/env bash
set -euo pipefail
# Source: .koi/run/CONTEXT.md › Verification bar › Language gates; covers Rust lint, warnings as errors.
export CARGO_NET_OFFLINE=true RUSTUP_AUTO_INSTALL=0  # never download a toolchain or crates
exec cargo clippy --all-targets --locked -- -D warnings
