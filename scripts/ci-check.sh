#!/usr/bin/env bash
set -euo pipefail

echo "1/4 Checking formatting..."
cargo fmt --all -- --check

echo "2/4 Running Clippy (-D warnings)..."
cargo clippy --workspace --all-targets -- -D warnings

echo "3/4 Running full workspace tests (1,000-card coverage, rules, progression, AI, net, client)..."
cargo test --workspace

echo "4/4 Running 10-year supply economy verification..."
cargo run --release -p fcg-cli -- supply-sim

echo "All checks passed!"
