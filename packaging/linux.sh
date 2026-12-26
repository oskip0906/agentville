#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
[ "$(uname -s)" = Linux ] || { echo 'Build this package on Linux.' >&2; exit 1; }
cargo build --locked --release --bin agentville --target-dir target
mkdir -p dist
install -m 755 target/release/agentville dist/agentville
dist/agentville --version
