#!/usr/bin/env bash
# Judges our signatures with poppler, qpdf and openssl, and signs with a software smart card.
# Run inside `nix develop`.
set -euo pipefail
cd "$(dirname "$0")"

export TOKEN_DIR=$(mktemp -d)
trap 'rm -rf "$TOKEN_DIR"' EXIT
export SOFTHSM2_CONF=$TOKEN_DIR/softhsm2.conf
mkdir "$TOKEN_DIR/tokens"
echo "directories.tokendir = $TOKEN_DIR/tokens" > "$SOFTHSM2_CONF"
softhsm2-util --init-token --free --label test --pin 1234 --so-pin 1234 >/dev/null

cargo test -- --include-ignored

./check-samples.sh target/samples
