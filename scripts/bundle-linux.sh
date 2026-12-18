#!/usr/bin/env bash
# Builds a Linux release tarball. Usage: scripts/bundle-linux.sh
set -euo pipefail
cd "$(dirname "$0")/.."

cargo build --release
VERSION=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
rm -rf dist && mkdir -p dist
tar -czf "dist/sim-linux-$VERSION.tar.gz" -C target/release sim
echo "dist/sim-linux-$VERSION.tar.gz"
