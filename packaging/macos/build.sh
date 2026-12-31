#!/bin/bash
# Builds the macOS app on a Mac with Rust and Homebrew. It needs the macOS it is built on, or newer,
# and the same kind of processor, as Homebrew's libraries do.
# Usage: packaging/macos/build.sh <output.dmg>
# With WORK set, that folder is used and kept.
set -euo pipefail
case $1 in /*) out=$1 ;; *) out=$PWD/$1 ;; esac
cd "$(dirname "$0")/../.."
here=$PWD/packaging/macos
if [ -z "${WORK:-}" ]; then
    WORK=$(mktemp -d)
    trap 'rm -rf "$WORK"' EXIT
fi
mkdir -p "$WORK"
work=$(cd "$WORK" && pwd -P)

export HOMEBREW_NO_AUTO_UPDATE=1 HOMEBREW_NO_INSTALL_CLEANUP=1
brew install --quiet gtk4 libadwaita poppler openssl@3 librsvg adwaita-icon-theme pkgconf meson ninja dylibbundler
brew=$(brew --prefix)
PKG_CONFIG_PATH=$(brew --prefix openssl@3)/lib/pkgconfig
OPENSSL_DIR=$(brew --prefix openssl@3)
# Searched before Homebrew's common folder, which has a newer OpenSSL than the one the provider uses.
RUSTFLAGS="-L native=$OPENSSL_DIR/lib"
export PKG_CONFIG_PATH OPENSSL_DIR RUSTFLAGS

curl -fsSL -o "$work/provider.tar.xz" \
    https://github.com/openssl-projects/pkcs11-provider/releases/download/v1.3.0/pkcs11-provider-1.3.0.tar.xz
echo "b8bbc30cfb7865603fff1dd0fb516cce90437d8ddb267e331cd89d6121960538  $work/provider.tar.xz" | shasum -a 256 -c -
rm -rf "$work/provider" "$work/pkcs11-provider-1.3.0"
tar -xf "$work/provider.tar.xz" -C "$work"
meson setup "$work/provider" "$work/pkcs11-provider-1.3.0" --buildtype release >/dev/null
ninja -C "$work/provider" src/pkcs11.dylib

cargo build --release --locked

app=$work/dmg/Rustsign.app/Contents
rm -rf "$work/dmg"
mkdir -p "$app/MacOS" "$app/Frameworks/ossl-modules" "$app/Resources/share/icons" "$app/Resources/share/glib-2.0/schemas"
cp target/release/rustsign "$app/MacOS/"
cp "$work/provider/src/pkcs11.dylib" "$app/Frameworks/ossl-modules/"
cp -RL "$brew/share/icons/Adwaita" "$brew/share/icons/hicolor" "$app/Resources/share/icons/"
glib-compile-schemas --targetdir="$app/Resources/share/glib-2.0/schemas" "$brew/share/glib-2.0/schemas"
cp -RL "$brew/etc/fonts" "$app/Resources/fonts"
cp LICENSE "$app/Resources/"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
sed "s/@VERSION@/$version/; s/@SYSTEM@/$(sw_vers -productVersion | cut -d. -f1).0/" "$here/Info.plist" > "$app/Info.plist"

svg=$(find -L "$brew/lib/gdk-pixbuf-2.0" -name '*pixbufloader*svg*' \( -name '*.so' -o -name '*.dylib' \) | head -1)
loader=$(basename "$svg")
cp "$svg" "$app/Frameworks/"
"$brew/bin/gdk-pixbuf-query-loaders" "$svg" |
    sed "s|^\"/.*/$loader\"|\"@executable_path/../Frameworks/$loader\"|" > "$app/Resources/loaders.cache"
grep -q '^"@executable_path' "$app/Resources/loaders.cache"

mkdir -p "$work/rustsign.iconset"
for size in 16 32 128 256 512; do
    for scale in 1 2; do
        name=icon_${size}x${size}$([ $scale = 1 ] || echo @2x).png
        rsvg-convert -w $((size * scale)) -h $((size * scale)) \
            packaging/appimage/network.qnets.Rustsign.svg -o "$work/rustsign.iconset/$name"
    done
done
iconutil -c icns "$work/rustsign.iconset" -o "$app/Resources/rustsign.icns"

# The libraries they need, and the ones those need.
chmod -R u+w "$app"
dylibbundler -of -b -x "$app/MacOS/rustsign" -x "$app/Frameworks/ossl-modules/pkcs11.dylib" \
    -x "$app/Frameworks/$loader" -d "$app/Frameworks" -p @executable_path/../Frameworks/ \
    -s "$brew/lib" </dev/null >"$work/dylibbundler.log" || { tail -30 "$work/dylibbundler.log"; exit 1; }
# The loader's own name still has Homebrew's path.
install_name_tool -id "@executable_path/../Frameworks/$loader" "$app/Frameworks/$loader"
if find "$app" -type f \( -name '*.dylib' -o -name '*.so' -o -name rustsign \) -exec otool -L {} + |
    grep -E '^\s+(/opt/homebrew|/usr/local|@rpath)'; then
    echo "These would be missing on other computers"
    exit 1
fi
if [ "$(find "$app/Frameworks" -name 'libcrypto.*.dylib' | wc -l)" -ne 1 ]; then
    echo "The app and the card support must use the same OpenSSL"
    exit 1
fi

# Not a developer's signature: an anonymous one, without which Macs refuse to run any program.
find "$app/Frameworks" -type f -exec codesign --force --sign - {} +
codesign --force --sign - "$work/dmg/Rustsign.app"
codesign --verify --deep --strict "$work/dmg/Rustsign.app"

ln -s /Applications "$work/dmg/Applications"
rm -f "$out"
hdiutil create -quiet -volname Rustsign -srcfolder "$work/dmg" -format UDZO "$out"
