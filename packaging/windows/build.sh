#!/bin/bash
# Builds the Windows app on Debian 13 (as root, in the rust:1-trixie image), with the libraries of MSYS2.
# Usage: packaging/windows/build.sh <output.zip>
# With WORK set, that folder is used and kept: check.sh needs it, and a second build is faster.
set -euo pipefail
out=$(realpath -m "$1")
cd "$(dirname "$0")/../.."
here=$PWD/packaging/windows
if [ -z "${WORK:-}" ]; then
    WORK=$(mktemp -d)
    trap 'rm -rf "$WORK"' EXIT
fi
mkdir -p "$WORK"
work=$(realpath "$WORK")
sys=$work/msys/clang64
target=x86_64-pc-windows-gnullvm
export LC_ALL=C

fetch() { # <file> <sha256> <url>
    [ -f "$work/$1" ] || curl -fsSL -o "$work/$1" "$3"
    echo "$2  $work/$1" | sha256sum -c --quiet -
}

apt-get update -qq
apt-get install -y -qq --no-install-recommends clang lld llvm meson ninja-build pkg-config \
    pacman-package-manager makepkg zstd zip libglib2.0-bin librsvg2-bin imagemagick wine wine64 >/dev/null
rustup target add $target

# MSYS2's libraries. Every package must be signed with a key from this keyring.
fetch keyring.tar.zst c4ae3241ebf20f7f4a5843ec415e161b1609cae381f960b15b523d499edf1982 \
    https://repo.msys2.org/msys/x86_64/msys2-keyring-1~20261208-1-any.pkg.tar.zst
mkdir -p "$work"/{keyring,nohooks,pkgcache,msys/var/lib/pacman}
tar --zstd -xf "$work/keyring.tar.zst" -C "$work/keyring"
cat > "$work/pacman.conf" <<EOF
[options]
RootDir = $work/msys
DBPath = $work/msys/var/lib/pacman
CacheDir = $work/pkgcache
GPGDir = $work/gnupg
HookDir = $work/nohooks
Architecture = any
ParallelDownloads = 8
SigLevel = Required DatabaseOptional
[clang64]
Server = https://repo.msys2.org/mingw/clang64
EOF
if [ ! -d "$work/gnupg" ]; then
    pacman-key --config "$work/pacman.conf" --gpgdir "$work/gnupg" --init >/dev/null 2>&1
    pacman-key --config "$work/pacman.conf" --gpgdir "$work/gnupg" \
        --populate-from "$work/keyring/usr/share/pacman/keyrings" --populate msys2 >/dev/null 2>&1
fi
# The packages' own install steps are Windows programs: they fail here, and what we need of them is done below.
pacman --config "$work/pacman.conf" -Sy --noconfirm --needed --noscriptlet \
    mingw-w64-clang-x86_64-{gtk4,libadwaita,poppler,openssl,dlfcn,librsvg,adwaita-icon-theme} \
    mingw-w64-clang-x86_64-{crt,headers,winpthreads,compiler-rt,libunwind} > "$work/pacman.log" 2>&1 ||
    { tail -20 "$work/pacman.log"; exit 1; }

# Debian's clang, with MSYS2's runtime.
mkdir -p "$(clang -print-resource-dir)/lib"
ln -sfn "$(echo "$sys"/lib/clang/*/lib/windows)" "$(clang -print-resource-dir)/lib/windows"
cat > "$work/cc" <<EOF
#!/bin/sh
exec clang --target=x86_64-w64-mingw32 --sysroot=$sys -rtlib=compiler-rt -unwindlib=libunwind -fuse-ld=lld -Qunused-arguments "\$@"
EOF
chmod +x "$work/cc"

fetch pkcs11-provider.tar.xz b8bbc30cfb7865603fff1dd0fb516cce90437d8ddb267e331cd89d6121960538 \
    https://github.com/openssl-projects/pkcs11-provider/releases/download/v1.3.0/pkcs11-provider-1.3.0.tar.xz
provider=$work/pkcs11-provider-1.3.0
rm -rf "$provider" "$work/provider" "$work/shim"
tar -xf "$work/pkcs11-provider.tar.xz" -C "$work"
patch -s -d "$provider" -p1 < "$here/pkcs11-provider.patch"
# Two headers of Linux that it asks for.
mkdir "$work/shim"
touch "$work/shim/endian.h"
printf '#define bswap_%d __builtin_bswap%d\n' 16 16 32 32 64 64 > "$work/shim/byteswap.h"
cat > "$work/cross.ini" <<EOF
[binaries]
c = '$work/cc'
ar = 'llvm-ar'
strip = 'llvm-strip'
pkg-config = 'pkg-config'
[properties]
sys_root = '$work/msys'
pkg_config_libdir = '$sys/lib/pkgconfig'
[host_machine]
system = 'windows'
cpu_family = 'x86_64'
cpu = 'x86_64'
endian = 'little'
EOF
meson setup "$work/provider" "$provider" --cross-file "$work/cross.ini" --buildtype release \
    -Dc_args="-include pthread.h -I$work/shim -D_POSIX_THREAD_SAFE_FUNCTIONS -Wno-deprecated-declarations" \
    -Dc_link_args="-ldl -lwinpthread" >/dev/null
ninja --quiet -C "$work/provider" src/pkcs11.dll

# The app, with its icon.
mkdir -p "$work/res"
cp "$here"/rustsign.{rc,manifest} "$work/res/"
rsvg-convert -w 256 -h 256 packaging/appimage/network.qnets.Rustsign.svg -o "$work/res/icon.png"
convert "$work/res/icon.png" -define icon:auto-resize=256,64,48,32,16 "$work/res/rustsign.ico"
(cd "$work/res" && llvm-windres-19 --target=x86_64-w64-mingw32 rustsign.rc -O coff -o rustsign.res.o)
cat > "$work/env" <<EOF
export CARGO_TARGET_DIR=$work/target
export CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER=$work/cc
export CC_x86_64_pc_windows_gnullvm=$work/cc AR_x86_64_pc_windows_gnullvm=llvm-ar
export PKG_CONFIG_ALLOW_CROSS=1 PKG_CONFIG_SYSROOT_DIR=$work/msys PKG_CONFIG_LIBDIR=$sys/lib/pkgconfig
EOF
. "$work/env"
cargo rustc --release --locked --target $target -- -C "link-arg=$work/res/rustsign.res.o"

# Everything in one folder: GTK looks for share and lib next to its own library.
app=$work/Rustsign
rm -rf "$app"
mkdir -p "$app/ossl-modules" "$app/share/icons" "$app/share/glib-2.0/schemas" "$app/lib/gdk-pixbuf-2.0/2.10.0/loaders"
cp "$work/target/$target/release/rustsign.exe" "$app/"
cp "$work/provider/src/pkcs11.dll" "$app/ossl-modules/"
cp "$sys/lib/gdk-pixbuf-2.0/2.10.0/loaders/pixbufloader_svg.dll" "$app/lib/gdk-pixbuf-2.0/2.10.0/loaders/"
cp -r "$sys/share/icons/Adwaita" "$sys/share/icons/hicolor" "$app/share/icons/"
glib-compile-schemas --targetdir="$app/share/glib-2.0/schemas" "$sys/share/glib-2.0/schemas"
cp LICENSE "$app/LICENSE.txt"

# The libraries they need, and the ones those need. What MSYS2 does not have is part of Windows.
todo=$(find "$app" -name '*.dll' -o -name '*.exe')
while [ -n "$todo" ]; do
    next=
    for name in $(llvm-objdump -p $todo | sed -n 's/^ *DLL Name: //p' | sort -u); do
        if [ -f "$sys/bin/$name" ] && [ ! -f "$app/$name" ]; then
            cp "$sys/bin/$name" "$app/"
            next="$next $app/$name"
        fi
    done
    todo=$next
done

# A Windows program lists the image loader, so Wine runs it. Paths in the list are relative to the app.
cp "$sys/bin/gdk-pixbuf-query-loaders.exe" "$app/"
(cd "$app" && WINEPREFIX="$work/wine" WINEDEBUG=-all wine gdk-pixbuf-query-loaders.exe \
    'lib\gdk-pixbuf-2.0\2.10.0\loaders\pixbufloader_svg.dll' > "$work/loaders.cache" 2>"$work/wine.log")
rm "$app/gdk-pixbuf-query-loaders.exe"
grep -q '"svg"' "$work/loaders.cache"
cp "$work/loaders.cache" "$app/lib/gdk-pixbuf-2.0/2.10.0/"

rm -f "$out"
(cd "$work" && zip -qr "$out" Rustsign)
