#!/bin/bash
# Runs the tests in Wine, with a software smart card, against what build.sh left in WORK.
# Usage: WORK=<folder> packaging/windows/check.sh
set -euo pipefail
cd "$(dirname "$0")/../.."
src=$PWD
work=$(realpath "$WORK")
. "$work/env"
export WINEPREFIX=$work/wine WINEDEBUG=-all LC_ALL=C.UTF-8

fetch() { # <file> <sha256> <url>
    [ -f "$work/$1" ] || curl -fsSL -o "$work/$1" "$3"
    echo "$2  $work/$1" | sha256sum -c --quiet -
}

apt-get install -y -qq --no-install-recommends msitools poppler-utils qpdf unzip openssl >/dev/null
fetch softhsm.zip 85273bcc1a6b90e877f7bb4f7e90221d57103d8f5241d154a79dd730a135b910 \
    https://github.com/disig/SoftHSM2-for-Windows/releases/download/v2.5.0/SoftHSM2-2.5.0-portable.zip
fetch opensc.msi 88ea45e848063ff5f3594a457b7f023223472eae9c9c543f8035f7689bb7b319 \
    https://github.com/OpenSC/OpenSC/releases/download/0.27.1/OpenSC-0.27.1_x64.msi
rm -rf "$work"/{SoftHSM2,opensc,token,samples}
unzip -q "$work/softhsm.zip" -d "$work"
msiextract -C "$work/opensc" "$work/opensc.msi" >/dev/null
tools=$(dirname "$(find "$work/opensc" -name pkcs11-tool.exe | head -1)")

win() { winepath -w "$1" 2>/dev/null; }
mkdir -p "$work/token/tokens" "$work/samples"
echo "directories.tokendir = $(win "$work/token/tokens")" > "$work/token/softhsm2.conf"
export SOFTHSM2_CONF=$(win "$work/token/softhsm2.conf")
export SOFTHSM2_MODULE=$(win "$work/SoftHSM2/lib/softhsm2-x64.dll")
export TOKEN_DIR=$(win "$work/token")
export OPENSSL_MODULES=$(win "$work/Rustsign/ossl-modules")
export WINEPATH="$(win "$work/Rustsign");$(win "$tools");$(win "$work/SoftHSM2/lib")"
card() { wine "$tools/pkcs11-tool.exe" --module "$SOFTHSM2_MODULE" --so-pin 1234 "$@"; }
card --slot-index 0 --init-token --label test
card --token-label test --login --login-type so --init-pin --new-pin 1234

exe=$(cargo test --release --locked --target x86_64-pc-windows-gnullvm --no-run --message-format=json |
    sed -n 's/.*"executable":"\([^"]*\)".*/\1/p' | tail -1)
# The Bit4id driver it would download is for Linux.
(cd "$work/samples" && wine "$exe" --include-ignored --skip downloads_the_bit4id_driver)
"$src/check-samples.sh" "$work/samples/target/samples"
