#!/usr/bin/env bash
# 覆盖率门槛：全项目含 GUI，行覆盖率不得低于 90%。
set -euo pipefail
cd "$(dirname "$0")/.."

mkdir -p target/coverage
cargo llvm-cov --all-features --workspace \
    --lcov --output-path target/coverage/lcov.info \
    --fail-under-lines 90
