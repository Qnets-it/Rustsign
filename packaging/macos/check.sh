#!/bin/bash
# Runs all the checks on a Mac, with the card support that build.sh left in WORK.
# Usage: WORK=<folder> packaging/macos/check.sh
set -euo pipefail
WORK=$(cd "$WORK" && pwd -P)
cd "$(dirname "$0")/../.."
brew install --quiet softhsm opensc qpdf
openssl=$(brew --prefix openssl@3)
export OPENSSL_DIR=$openssl PKG_CONFIG_PATH=$openssl/lib/pkgconfig PATH=$openssl/bin:$PATH
export RUSTFLAGS="-L native=$openssl/lib" # as in build.sh
export OPENSSL_MODULES=$WORK/provider/src
SOFTHSM2_MODULE=$(brew --prefix softhsm)/lib/softhsm/libsofthsm2.so
export SOFTHSM2_MODULE
./check.sh
