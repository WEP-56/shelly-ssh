#!/bin/sh
# Pre-commit checks: format, Clippy with warnings denied, all tests and features. No iOS check.
set -eu
cd "$(dirname "$0")/.."
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
