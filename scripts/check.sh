#!/usr/bin/env bash
# 代码检测：格式、静态检查、两种特性组合的测试。
set -euo pipefail
cd "$(dirname "$0")/.."

cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
cargo test --no-default-features
