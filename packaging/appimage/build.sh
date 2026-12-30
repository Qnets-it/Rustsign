#!/bin/sh
# Builds the AppImage on Debian 13 (as root, in the rust:1-trixie image).
# Debian 13 is the oldest Debian with the OpenSSL 3.5 we need, so the result needs glibc 2.41 or newer.
# Usage: packaging/appimage/build.sh <output.AppImage>
set -eu
out=$(realpath -m "$1")
cd "$(dirname "$0")/../.."
here=$PWD/packaging/appimage
lib=/usr/lib/x86_64-linux-gnu
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

apt-get update -qq
apt-get install -y -qq --no-install-recommends file libgtk-4-dev libadwaita-1-dev libpoppler-glib-dev \
    libssl-dev pkcs11-provider librsvg2-common adwaita-icon-theme >/dev/null
cargo build --release --locked

app=$work/AppDir
mkdir -p "$app/usr/lib/ossl-modules" "$app/usr/share/mime" "$app/usr/share/glib-2.0/schemas" "$app/usr/share/icons"
cp $lib/ossl-modules/pkcs11.so "$app/usr/lib/ossl-modules/"
cp /usr/share/glib-2.0/schemas/gschemas.compiled "$app/usr/share/glib-2.0/schemas/"
cp -r /usr/share/icons/Adwaita "$app/usr/share/icons/"
# Tells images apart: without it, or the system's own, no SVG icon loads.
cp /usr/share/mime/mime.cache "$app/usr/share/mime/"
# No directory in the cache: the loader is then found next to the other bundled libraries.
svg=$(find $lib/gdk-pixbuf-2.0 -name 'libpixbufloader*svg.so')
$lib/gdk-pixbuf-2.0/gdk-pixbuf-query-loaders "$svg" | sed "s|$(dirname "$svg")/||" > "$app/usr/lib/loaders.cache"

curl -fsSL -o "$work/linuxdeploy" https://github.com/linuxdeploy/linuxdeploy/releases/download/1-alpha-20251107-1/linuxdeploy-x86_64.AppImage
echo "c20cd71e3a4e3b80c3483cef793cda3f4e990aca14014d23c544ca3ce1270b4d  $work/linuxdeploy" | sha256sum -c -
# Clears the AppImage mark: a host that hands AppImages to its own launcher (NixOS) breaks them in containers.
printf '\0\0\0' | dd of="$work/linuxdeploy" bs=1 seek=8 conv=notrunc status=none
chmod +x "$work/linuxdeploy"
export APPIMAGE_EXTRACT_AND_RUN=1 # containers have no FUSE
export LDAI_OUTPUT="$out"
"$work/linuxdeploy" --appdir "$app" --output appimage \
    --executable target/release/opentruesign \
    --library "$svg" \
    --deploy-deps-only "$app/usr/lib/ossl-modules/pkcs11.so" \
    --desktop-file "$here/network.qnets.OpenTrueSign.desktop" \
    --icon-file "$here/network.qnets.OpenTrueSign.svg" \
    --custom-apprun "$here/AppRun"
