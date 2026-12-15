#!/usr/bin/env bash
set -euo pipefail
# Source: .koi/run/CONTEXT.md › Verification bar › Language gates; covers Rust tests, parity ledger and golden screens.
export CARGO_NET_OFFLINE=true RUSTUP_AUTO_INSTALL=0  # never download a toolchain or crates
exec cargo test --locked
